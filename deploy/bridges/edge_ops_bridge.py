#!/usr/bin/env python3
"""Statera Local Edge Ops Hardware Bridge (Frigate, UniFi, FRITZ!Box TR-064, PiKVM/JetKVM).

Zero external dependencies (Python 3 stdlib only). Binds 127.0.0.1:9436 by default,
verifies constant-time HMAC-SHA256 `X-Statera-Signature` (refusing to start when
`STATERA_WEBHOOK_SECRET` is unset or shorter than 16 bytes), enforces a strict
local-LAN target allowlist (blocking cloud metadata and public Internet SSRF), and
defaults every mutating action to `dry_run=True` unless explicitly armed.
"""
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from typing import Any
from urllib.error import HTTPError, URLError
from urllib.parse import urlencode, urlsplit
from urllib.request import (
    HTTPDigestAuthHandler, HTTPPasswordMgrWithDefaultRealm, HTTPRedirectHandler,
    HTTPSHandler, Request, build_opener,
)
import base64, hashlib, hmac, ipaddress, json, os, re, socket, ssl
import xml.etree.ElementTree as ET

MIN_SECRET_BYTES, MAX_BODY_BYTES, MAX_UPSTREAM_BYTES = 16, 262_144, 1_048_576
DEFAULT_PORT, DEFAULT_TIMEOUT_S = 9436, 10.0

ALLOWED_LAN_NETS = tuple(
    ipaddress.ip_network(cidr)
    for cidr in ("127.0.0.0/8", "::1/128", "10.0.0.0/8", "172.16.0.0/12", "192.168.0.0/16", "100.64.0.0/10")
)

SAFE_TOKEN_RE = re.compile(r"^[A-Za-z0-9_-]{1,64}$")
FRIGATE_EVENT_ID_RE = re.compile(r"^[A-Za-z0-9._-]{3,80}$")
WLAN_ID_RE = re.compile(r"^[A-Za-z0-9_-]{4,64}$")
KVM_ATX_ACTIONS = frozenset({"on", "off", "off_hard", "reset_hard"})


class _NoRedirectHandler(HTTPRedirectHandler):
    def redirect_request(self, req, fp, code, msg, headers, newurl):
        raise ValueError("upstream HTTP redirects are blocked on LAN hardware bridge")


def _is_env_armed(name: str) -> bool:
    return os.environ.get(name, "0").strip() == "1"


def _http_timeout() -> float:
    try:
        return max(1.0, min(30.0, float(os.environ.get("EDGE_OPS_HTTP_TIMEOUT_S", DEFAULT_TIMEOUT_S))))
    except ValueError:
        return DEFAULT_TIMEOUT_S


def get_webhook_secret() -> bytes:
    return os.environ.get("STATERA_WEBHOOK_SECRET", "").encode("utf-8")


def verify_sig(raw: bytes, sig_hdr: str, secret: bytes | None = None) -> bool:
    key = get_webhook_secret() if secret is None else secret
    if len(key) < MIN_SECRET_BYTES or not sig_hdr:
        return False
    clean = sig_hdr.strip()
    if clean.lower().startswith("sha256="):
        clean = clean[7:]
    if len(clean) != 64:
        return False
    return hmac.compare_digest(hmac.new(key, raw, hashlib.sha256).hexdigest(), clean.lower())


def _ip_is_allowed_lan(raw_ip: str) -> bool:
    ip = ipaddress.ip_address(raw_ip.split("%", 1)[0])
    if isinstance(ip, ipaddress.IPv6Address) and ip.ipv4_mapped is not None:
        ip = ip.ipv4_mapped
    return not (ip.is_link_local or ip.is_multicast or ip.is_unspecified) and any(ip in n for n in ALLOWED_LAN_NETS)


def validate_lan_target_url(url: str) -> str:
    """Allow only http/https URLs targeting loopback, RFC1918 LAN, or CGNAT 100.64/10."""
    if not isinstance(url, str):
        raise ValueError("target URL must be a string")
    clean = url.strip()
    if not clean or len(clean) > 2048 or any(ord(c) < 32 for c in clean):
        raise ValueError("target URL must be a non-empty single-line URL")
    parsed = urlsplit(clean)
    if parsed.scheme.lower() not in ("http", "https"):
        raise ValueError("only http:// and https:// URLs are allowed")
    if parsed.username is not None or parsed.password is not None:
        raise ValueError("embedded URL credentials are forbidden; pass auth fields separately")
    host = (parsed.hostname or "").strip()
    if not host:
        raise ValueError("target URL must include a hostname or IP address")
    try:
        port = parsed.port
    except ValueError as exc:
        raise ValueError("target URL has an invalid port") from exc
    if port is not None and not (1 <= port <= 65535):
        raise ValueError("target URL port out of range")
    try:
        if not _ip_is_allowed_lan(host):
            raise ValueError(f"target IP '{host}' is outside allowed local-LAN ranges")
        return clean
    except ValueError as exc:
        if "outside allowed local-LAN ranges" in str(exc):
            raise
    try:
        infos = socket.getaddrinfo(host, port or (443 if parsed.scheme == "https" else 80), type=socket.SOCK_STREAM)
    except OSError as exc:
        raise ValueError(f"target host '{host}' could not be resolved on local LAN") from exc
    if not infos:
        raise ValueError(f"target host '{host}' resolved to no addresses")
    for info in infos:
        if not _ip_is_allowed_lan(info[4][0]):
            raise ValueError(f"target host '{host}' resolved to blocked address '{info[4][0]}'")
    return clean


def _build_ssl_context(req: dict[str, Any]) -> ssl.SSLContext:
    ctx = ssl.create_default_context(cafile=os.environ.get("STATERA_EDGE_CA_BUNDLE", "").strip() or None)
    if req.get("verify_tls") is False:
        ctx.check_hostname = False
        ctx.verify_mode = ssl.CERT_NONE
    return ctx


def _lan_request(
    method: str, url: str, req_opts: dict[str, Any], headers: dict[str, str] | None = None,
    body: bytes | None = None, digest_auth: tuple[str, str] | None = None,
) -> tuple[int, bytes]:
    validated = validate_lan_target_url(url)
    handlers: list[Any] = [_NoRedirectHandler(), HTTPSHandler(context=_build_ssl_context(req_opts))]
    if digest_auth and digest_auth[0]:
        mgr = HTTPPasswordMgrWithDefaultRealm()
        mgr.add_password(None, validated, digest_auth[0], digest_auth[1])
        handlers.append(HTTPDigestAuthHandler(mgr))
    http_req = Request(validated, data=body, method=method.upper())
    for k, v in (headers or {}).items():
        http_req.add_header(k, v)
    try:
        with build_opener(*handlers).open(http_req, timeout=_http_timeout()) as resp:
            return int(resp.status), resp.read(MAX_UPSTREAM_BYTES)
    except HTTPError as exc:
        try:
            err_body = exc.read(4096).decode("utf-8", errors="replace").strip()
        finally:
            exc.close()
        raise RuntimeError(f"upstream HTTP {exc.code}: {err_body[:300] or exc.reason}") from exc
    except URLError as exc:
        raise RuntimeError(f"upstream LAN request failed: {exc.reason}") from exc


def _parse_json_or_text(raw: bytes) -> Any:
    text = raw.decode("utf-8", errors="replace").strip()
    if not text:
        return {}
    try:
        return json.loads(text)
    except json.JSONDecodeError:
        return {"raw_text": text[:1000]}


def _resolve_base_url(req: dict[str, Any], env_key: str, default_port: int | None = None) -> str:
    raw = str(req.get("base_url") or os.environ.get(env_key, "")).strip()
    if not raw:
        raise ValueError(f"base_url (or {env_key}) is required")
    validated = validate_lan_target_url(raw).rstrip("/")
    if default_port is not None:
        parsed = urlsplit(validated)
        if parsed.port is None and parsed.hostname:
            host_part = f"[{parsed.hostname}]" if ":" in parsed.hostname else parsed.hostname
            validated = f"{parsed.scheme}://{host_part}:{default_port}{parsed.path}".rstrip("/")
    return validated


def _guard_or_dry_run(
    req: dict[str, Any], adapter: str, action: str, preview: dict[str, Any], extra_env: str | None = None,
) -> tuple[int, dict[str, Any]] | None:
    """Enforce dry_run default and live arming flags; return response or None to proceed live."""
    if req.get("dry_run") is not False:
        out: dict[str, Any] = {"ok": True, "adapter": adapter, "action": action, "mode": "dry_run", "live_armed": _is_env_armed("STATERA_EDGE_BRIDGE_LIVE"), **preview}
        if extra_env:
            out["kvm_power_armed"] = _is_env_armed(extra_env)
        return 200, out
    if not _is_env_armed("STATERA_EDGE_BRIDGE_LIVE"):
        return 403, {"ok": False, "error": "Live edge mutation blocked: set STATERA_EDGE_BRIDGE_LIVE=1 on the bridge host"}
    if extra_env and not _is_env_armed(extra_env):
        return 403, {"ok": False, "error": f"Destructive edge action blocked: set {extra_env}=1 on the bridge host"}
    return None


def _frigate_headers(req: dict[str, Any]) -> dict[str, str]:
    token = str(req.get("api_token") or os.environ.get("STATERA_FRIGATE_TOKEN", "")).strip()
    return {"Authorization": f"Bearer {token}"} if token else {}


def _handle_frigate_events(req: dict[str, Any]) -> tuple[int, dict[str, Any]]:
    base = _resolve_base_url(req, "STATERA_FRIGATE_URL")
    params: dict[str, Any] = {}
    for key in ("camera", "label"):
        val = str(req.get(key) or "").strip()
        if val:
            if not SAFE_TOKEN_RE.match(val):
                raise ValueError(f"invalid Frigate {key} filter")
            params[key] = val
    limit = req.get("limit", 25)
    if not isinstance(limit, int) or isinstance(limit, bool) or not (1 <= limit <= 200):
        raise ValueError("limit must be an integer between 1 and 200")
    params["limit"] = limit
    if "has_clip" in req:
        params["has_clip"] = 1 if bool(req["has_clip"]) else 0
    up_status, raw = _lan_request("GET", f"{base}/api/events?{urlencode(params)}", req, headers=_frigate_headers(req))
    data = _parse_json_or_text(raw)
    events = data if isinstance(data, list) else data.get("events", []) if isinstance(data, dict) else []
    return 200, {"ok": True, "adapter": "frigate", "action": "frigate_events", "upstream_status": up_status, "count": len(events), "events": events}


def _handle_frigate_legal_hold(req: dict[str, Any]) -> tuple[int, dict[str, Any]]:
    base = _resolve_base_url(req, "STATERA_FRIGATE_URL")
    event_id = str(req.get("event_id") or "").strip()
    if not FRIGATE_EVENT_ID_RE.match(event_id) or ".." in event_id or event_id.startswith("."):
        raise ValueError("event_id must be 3..80 safe characters without path traversal")
    url = f"{base}/api/events/{event_id}/retain"
    guarded = _guard_or_dry_run(req, "frigate", "frigate_legal_hold", {"method": "POST", "url": url, "event_id": event_id})
    if guarded is not None:
        return guarded
    up_status, raw = _lan_request("POST", url, req, headers=_frigate_headers(req), body=b"")
    return 200, {"ok": True, "adapter": "frigate", "action": "frigate_legal_hold", "mode": "live", "event_id": event_id, "upstream_status": up_status, "response": _parse_json_or_text(raw)}


def _unifi_headers(req: dict[str, Any]) -> dict[str, str]:
    headers: dict[str, str] = {"Accept": "application/json"}
    api_key = str(req.get("api_key") or os.environ.get("STATERA_UNIFI_API_KEY", "")).strip()
    cookie = str(req.get("cookie") or os.environ.get("STATERA_UNIFI_COOKIE", "")).strip()
    if api_key:
        headers["X-API-KEY"] = api_key
    if cookie:
        headers["Cookie"] = cookie
    return headers


def _unifi_site_prefix(req: dict[str, Any]) -> tuple[str, str]:
    site = str(req.get("site") or "default").strip()
    if not SAFE_TOKEN_RE.match(site):
        raise ValueError("site must be 1..64 safe identifier characters")
    return site, ("/proxy/network/api" if req.get("unifi_os", True) is not False else "/api")


def _handle_unifi_site_health(req: dict[str, Any]) -> tuple[int, dict[str, Any]]:
    base = _resolve_base_url(req, "STATERA_UNIFI_URL")
    site, prefix = _unifi_site_prefix(req)
    up_status, raw = _lan_request("GET", f"{base}{prefix}/s/{site}/stat/health", req, headers=_unifi_headers(req))
    parsed = _parse_json_or_text(raw)
    return 200, {"ok": True, "adapter": "unifi", "action": "unifi_site_health", "site": site, "upstream_status": up_status, "subsystems": parsed.get("data", []) if isinstance(parsed, dict) else []}


def _handle_unifi_guest_wifi(req: dict[str, Any]) -> tuple[int, dict[str, Any]]:
    base = _resolve_base_url(req, "STATERA_UNIFI_URL")
    site, prefix = _unifi_site_prefix(req)
    wlan_id = str(req.get("wlan_id") or "").strip()
    if not WLAN_ID_RE.match(wlan_id):
        raise ValueError("wlan_id must be 4..64 safe identifier characters")
    enabled = req.get("enabled")
    if not isinstance(enabled, bool):
        raise ValueError("enabled must be a boolean")
    url, payload = f"{base}{prefix}/s/{site}/rest/wlanconf/{wlan_id}", {"enabled": enabled}
    guarded = _guard_or_dry_run(req, "unifi", "unifi_guest_wifi", {"method": "PUT", "url": url, "site": site, "wlan_id": wlan_id, "payload": payload})
    if guarded is not None:
        return guarded
    headers = {**_unifi_headers(req), "Content-Type": "application/json"}
    up_status, raw = _lan_request("PUT", url, req, headers=headers, body=json.dumps(payload).encode("utf-8"))
    return 200, {"ok": True, "adapter": "unifi", "action": "unifi_guest_wifi", "mode": "live", "site": site, "wlan_id": wlan_id, "enabled": enabled, "upstream_status": up_status, "response": _parse_json_or_text(raw)}


def build_fritz_tr064_soap(operation: str, enabled: bool | None = None, wlan_index: int = 3) -> tuple[str, str, str]:
    """Build genuine AVM FRITZ!Box TR-064 SOAP envelope for WLANConfiguration3."""
    if not isinstance(wlan_index, int) or isinstance(wlan_index, bool) or wlan_index not in (1, 2, 3):
        raise ValueError("wlan_index must be 1, 2, or 3")
    service = f"urn:dslforum-org:service:WLANConfiguration:{wlan_index}"
    control_path = f"/upnp/control/wlanconfig{wlan_index}"
    op = operation.strip().lower()
    if op in ("get_info", "getinfo"):
        soap_op, inner = "GetInfo", f'<u:GetInfo xmlns:u="{service}"/>'
    elif op in ("set_enable", "setenable"):
        if not isinstance(enabled, bool):
            raise ValueError("enabled must be a boolean for SetEnable")
        soap_op = "SetEnable"
        inner = f'<u:SetEnable xmlns:u="{service}"><NewEnable>{"1" if enabled else "0"}</NewEnable></u:SetEnable>'
    else:
        raise ValueError("operation must be 'get_info' or 'set_enable'")
    envelope = (
        '<?xml version="1.0" encoding="utf-8"?>'
        '<s:Envelope xmlns:s="http://schemas.xmlsoap.org/soap/envelope/" '
        's:encodingStyle="http://schemas.xmlsoap.org/soap/encoding/">'
        f"<s:Body>{inner}</s:Body></s:Envelope>"
    )
    return control_path, f'"{service}#{soap_op}"', envelope


def _parse_soap_fields(raw_xml: bytes) -> dict[str, str]:
    text = raw_xml.decode("utf-8", errors="replace").strip()
    if "<!DOCTYPE" in text.upper() or "<!ENTITY" in text.upper():
        raise ValueError("upstream SOAP response contained forbidden XML declaration")
    try:
        root = ET.fromstring(text)
    except ET.ParseError:
        return {"raw_xml": text[:600]}
    return {el.tag.rsplit("}", 1)[-1]: el.text.strip() for el in root.iter() if el.tag.rsplit("}", 1)[-1].startswith("New") and el.text is not None}


def _handle_fritz_tr064_guest_wlan(req: dict[str, Any]) -> tuple[int, dict[str, Any]]:
    raw_url = str(req.get("base_url") or os.environ.get("STATERA_FRITZ_URL", "")).strip()
    base = _resolve_base_url(req, "STATERA_FRITZ_URL", default_port=49443 if raw_url.lower().startswith("https://") else 49000)
    op = str(req.get("operation") or ("set_enable" if "enabled" in req else "get_info")).strip().lower()
    enabled = req.get("enabled")
    control_path, soap_action, envelope = build_fritz_tr064_soap(op, enabled=enabled, wlan_index=req.get("wlan_index", 3))
    url = f"{base}{control_path}"
    is_mutating = op in ("set_enable", "setenable")
    if is_mutating:
        guarded = _guard_or_dry_run(req, "fritz_tr064", "fritz_tr064_guest_wlan", {
            "operation": "SetEnable", "url": url, "soap_action": soap_action, "new_enable": 1 if enabled else 0, "soap_envelope": envelope,
        })
        if guarded is not None:
            return guarded
    elif req.get("dry_run") is True:
        return 200, {"ok": True, "adapter": "fritz_tr064", "action": "fritz_tr064_guest_wlan", "operation": "GetInfo", "mode": "dry_run", "url": url, "soap_action": soap_action, "soap_envelope": envelope}
    user = str(req.get("username") or os.environ.get("STATERA_FRITZ_USER", "")).strip()
    pwd = str(req.get("password") or os.environ.get("STATERA_FRITZ_PASSWORD", ""))
    headers = {"Content-Type": 'text/xml; charset="utf-8"', "SOAPAction": soap_action}
    up_status, raw = _lan_request("POST", url, req, headers=headers, body=envelope.encode("utf-8"), digest_auth=(user, pwd))
    return 200, {
        "ok": True, "adapter": "fritz_tr064", "action": "fritz_tr064_guest_wlan",
        "operation": "SetEnable" if is_mutating else "GetInfo", "mode": "live",
        "upstream_status": up_status, "soap_action": soap_action, "fields": _parse_soap_fields(raw),
    }


def _kvm_headers(req: dict[str, Any]) -> dict[str, str]:
    headers: dict[str, str] = {"Accept": "application/json"}
    user = str(req.get("username") or os.environ.get("STATERA_KVM_USER", "")).strip()
    pwd = str(req.get("password") or os.environ.get("STATERA_KVM_PASSWORD", ""))
    token = str(req.get("api_token") or os.environ.get("STATERA_KVM_TOKEN", "")).strip()
    if token:
        headers["Authorization"] = f"Bearer {token}"
    elif user:
        headers["X-KVMD-User"] = user
        headers["X-KVMD-Passwd"] = pwd
        headers["Authorization"] = "Basic " + base64.b64encode(f"{user}:{pwd}".encode("utf-8")).decode("ascii")
    return headers


def _handle_kvm_info(req: dict[str, Any]) -> tuple[int, dict[str, Any]]:
    base = _resolve_base_url(req, "STATERA_KVM_URL")
    up_status, raw = _lan_request("GET", f"{base}/api/info", req, headers=_kvm_headers(req))
    return 200, {"ok": True, "adapter": "kvm", "action": "kvm_info", "upstream_status": up_status, "info": _parse_json_or_text(raw)}


def _handle_kvm_atx_power(req: dict[str, Any]) -> tuple[int, dict[str, Any]]:
    base = _resolve_base_url(req, "STATERA_KVM_URL")
    power_action = str(req.get("power_action") or "").strip()
    if power_action not in KVM_ATX_ACTIONS:
        raise ValueError(f"power_action must be one of: {', '.join(sorted(KVM_ATX_ACTIONS))}")
    url = f"{base}/api/atx/power?{urlencode({'action': power_action})}"
    guarded = _guard_or_dry_run(req, "kvm", "kvm_atx_power", {"method": "POST", "url": url, "power_action": power_action}, extra_env="STATERA_EDGE_KVM_POWER_ARMED")
    if guarded is not None:
        return guarded
    up_status, raw = _lan_request("POST", url, req, headers=_kvm_headers(req), body=b"")
    return 200, {"ok": True, "adapter": "kvm", "action": "kvm_atx_power", "mode": "live", "power_action": power_action, "upstream_status": up_status, "response": _parse_json_or_text(raw)}


ACTION_DISPATCH = {
    "frigate_events": _handle_frigate_events, "frigate_legal_hold": _handle_frigate_legal_hold,
    "unifi_site_health": _handle_unifi_site_health, "unifi_guest_wifi": _handle_unifi_guest_wifi,
    "fritz_tr064_guest_wlan": _handle_fritz_tr064_guest_wlan,
    "kvm_info": _handle_kvm_info, "kvm_atx_power": _handle_kvm_atx_power,
}


class EdgeOpsHandler(BaseHTTPRequestHandler):
    def log_message(self, fmt: str, *args: Any) -> None:
        if os.environ.get("EDGE_OPS_QUIET", "0") != "1":
            super().log_message(fmt, *args)

    def _send_json(self, status: int, payload: dict[str, Any]) -> None:
        out = json.dumps(payload).encode("utf-8")
        self.send_response(status)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(out)))
        self.end_headers()
        self.wfile.write(out)

    def do_GET(self) -> None:
        if self.path.rstrip("/") == "/health":
            self._send_json(200, {
                "ok": True, "bridge": "edge-ops", "live_armed": _is_env_armed("STATERA_EDGE_BRIDGE_LIVE"),
                "kvm_power_armed": _is_env_armed("STATERA_EDGE_KVM_POWER_ARMED"), "actions": sorted(ACTION_DISPATCH),
            })
            return
        self._send_json(404, {"ok": False, "error": "use GET /health or signed POST /"})

    def do_POST(self) -> None:
        try:
            length = int(self.headers.get("Content-Length", "0"))
            if length <= 0 or length > MAX_BODY_BYTES:
                raise ValueError("invalid Content-Length")
        except ValueError:
            self._send_json(400, {"ok": False, "error": "invalid Content-Length header"})
            return
        raw = self.rfile.read(length)
        if not verify_sig(raw, self.headers.get("X-Statera-Signature", "")):
            self._send_json(401, {"ok": False, "error": "invalid HMAC signature"})
            return
        try:
            body = json.loads(raw.decode("utf-8"))
            if not isinstance(body, dict):
                raise ValueError("JSON body must be an object")
            action = str(body.get("action") or "").strip()
            handler = ACTION_DISPATCH.get(action)
            if handler is None:
                raise ValueError(f"unsupported action: {action or '<empty>'}")
            status, res = handler(body)
            self._send_json(status, res)
        except ValueError as exc:
            self._send_json(400, {"ok": False, "error": str(exc)})
        except Exception as exc:
            self._send_json(502, {"ok": False, "error": str(exc)})


def main() -> None:
    if len(get_webhook_secret()) < MIN_SECRET_BYTES:
        raise SystemExit(f"STATERA_WEBHOOK_SECRET must be set and at least {MIN_SECRET_BYTES} bytes")
    host = os.environ.get("EDGE_OPS_BRIDGE_HOST", "127.0.0.1").strip() or "127.0.0.1"
    port = int(os.environ.get("EDGE_OPS_BRIDGE_PORT", str(DEFAULT_PORT)))
    print(f"Statera Edge Ops Hardware Bridge listening on http://{host}:{port}", flush=True)
    ThreadingHTTPServer((host, port), EdgeOpsHandler).serve_forever()


if __name__ == "__main__":
    main()
