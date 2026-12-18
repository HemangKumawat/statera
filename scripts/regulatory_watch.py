#!/usr/bin/env python3
"""Weekly Germany & EU Regulatory Self-Polling Radar for Statera.

Checks:
1. `rules/de-statutory.toml` expiry horizon and upcoming effective-date cliffs
   (Mindestlohn, Minijob, Gastronomy VAT, E-Rechnung €800k, EU PPWR).
2. Official upstream GitHub releases for KoSIT XRechnung Schematron & ZUGFeRD/Mustang
   so Statera opens an automated review PR before any statutory schema drift hits users.
"""

from __future__ import annotations

import argparse
import datetime as dt
import json
import os
import pathlib
import sys
import urllib.error
import urllib.request

try:
    import tomllib  # Python 3.11+
except ModuleNotFoundError as exc:  # pragma: no cover
    raise SystemExit(f"Python 3.11+ tomllib required: {exc}")

UPSTREAM_REPOS = (
    ("kosit_xrechnung", "itplr-kosit/xrechnung-schematron"),
    ("zugferd_mustang", "ZUGFeRD/mustangproject"),
)

STATUTORY_SOURCES = (
    ("Mindestlohn & Minijob", "https://www.mindestlohn-kommission.de/"),
    ("BMF E-Rechnung (§ 14 UStG) & § 146a AO", "https://www.bundesfinanzministerium.de/"),
    ("KoSIT XRechnung Releases", "https://github.com/itplr-kosit/xrechnung-schematron/releases"),
    ("FeRD ZUGFeRD / Factur-X", "https://www.ferd-net.de/"),
    ("Bundesbank SEPA / VoP", "https://www.bundesbank.de/"),
)


def fetch_latest_github_release(repo: str, token: str | None) -> dict[str, object]:
    url = f"https://api.github.com/repos/{repo}/releases/latest"
    headers = {
        "Accept": "application/vnd.github+json",
        "User-Agent": "statera-regulatory-watch/1.0",
    }
    if token:
        headers["Authorization"] = f"Bearer {token}"
    req = urllib.request.Request(url, headers=headers)
    try:
        with urllib.request.urlopen(req, timeout=15) as resp:
            data = json.loads(resp.read().decode("utf-8"))
        return {
            "repo": repo,
            "ok": True,
            "tag": data.get("tag_name", ""),
            "published_at": data.get("published_at", ""),
            "html_url": data.get("html_url", ""),
        }
    except (urllib.error.URLError, urllib.error.HTTPError, TimeoutError, json.JSONDecodeError) as err:
        return {"repo": repo, "ok": False, "error": str(err)}


def inspect_rulepack(rulepack_path: pathlib.Path, today: dt.date) -> dict[str, object]:
    raw = rulepack_path.read_text(encoding="utf-8")
    doc = tomllib.loads(raw)
    rulepack_id = str(doc.get("rulepack_id", ""))
    rulepack_seq = int(doc.get("rulepack_seq", 0))
    expires_raw = str(doc.get("expires_utc", ""))
    days_until_expiry: int | None = None
    if len(expires_raw) >= 10:
        exp_date = dt.date.fromisoformat(expires_raw[:10])
        days_until_expiry = (exp_date - today).days

    upcoming_cliffs: list[dict[str, object]] = []
    for section_key in ("mindestlohn_schedule", "gastro_food_vat_schedule", "est_grundfreibetrag_schedule"):
        for row in doc.get(section_key, []):
            eff = str(row.get("effective_from", ""))
            if len(eff) >= 10:
                eff_date = dt.date.fromisoformat(eff[:10])
                delta = (eff_date - today).days
                if 0 <= delta <= 120:
                    upcoming_cliffs.append(
                        {
                            "section": section_key,
                            "effective_from": eff[:10],
                            "days_until": delta,
                            "row": row,
                        }
                    )
    for k, v in doc.get("cliffs", {}).items():
        if isinstance(v, str) and len(v) == 10 and v[4:5] == "-":
            eff_date = dt.date.fromisoformat(v)
            delta = (eff_date - today).days
            if 0 <= delta <= 120:
                upcoming_cliffs.append(
                    {"section": f"cliffs.{k}", "effective_from": v, "days_until": delta, "row": {k: v}}
                )

    alerts: list[str] = []
    if days_until_expiry is None or days_until_expiry <= 120:
        alerts.append(
            f"Rulepack {rulepack_id} seq={rulepack_seq} "
            f"expires in {days_until_expiry} days ({expires_raw}) — re-sign & extend schedule."
        )
    for cliff in upcoming_cliffs:
        alerts.append(
            f"Statutory schedule flip in {cliff['days_until']}d ({cliff['effective_from']}): {cliff['section']}"
        )

    return {
        "rulepack_id": rulepack_id,
        "rulepack_seq": rulepack_seq,
        "expires_utc": expires_raw,
        "days_until_expiry": days_until_expiry,
        "upcoming_cliffs": upcoming_cliffs,
        "alerts": alerts,
    }


def render_markdown(report: dict[str, object]) -> str:
    rp = report["rulepack"]
    lines = [
        f"# Statera Regulatory Rate & Standard Watch ({report['checked_date']})",
        "",
        f"- **Active Rulepack:** `{rp['rulepack_id']}` (seq `{rp['rulepack_seq']}`, expires `{rp['expires_utc']}`, {rp['days_until_expiry']}d remaining)",
        "",
        "## Alerts & Upcoming Cliffs (≤120 days)",
    ]
    alerts = rp["alerts"]
    if alerts:
        for item in alerts:
            lines.append(f"- {item}")
    else:
        lines.append("- None within the next 120 days.")

    lines.extend(["", "## Upstream Official Standards Snapshot"])
    for key, info in report["upstream"].items():
        if info.get("ok"):
            lines.append(f"- **{key}** (`{info['repo']}`): `{info['tag']}` ({info['published_at']}) — {info['html_url']}")
        else:
            lines.append(f"- **{key}** (`{info['repo']}`): probe failed (`{info.get('error', 'unknown')}`)")

    lines.extend(["", "## Official Primary Sources"])
    for label, url in STATUTORY_SOURCES:
        lines.append(f"- {label}: {url}")
    lines.append("")
    return "\n".join(lines)


def main() -> int:
    parser = argparse.ArgumentParser(description="Statera Germany/EU Regulatory Radar")
    parser.add_argument("--rulepack", default="rules/de-statutory.toml")
    parser.add_argument("--offline", action="store_true", help="Skip live GitHub release probes")
    parser.add_argument("--markdown", action="store_true", help="Print Markdown report instead of JSON")
    parser.add_argument("--write-snapshot", default="", help="Optional JSON snapshot output path")
    args = parser.parse_args()

    today = dt.datetime.now(dt.timezone.utc).date()
    rp_info = inspect_rulepack(pathlib.Path(args.rulepack), today)
    token = os.environ.get("GH_TOKEN") or os.environ.get("GITHUB_TOKEN")

    upstream: dict[str, dict[str, object]] = {}
    if not args.offline:
        for key, repo in UPSTREAM_REPOS:
            upstream[key] = fetch_latest_github_release(repo, token)

    report = {
        "ok": True,
        "checked_date": today.isoformat(),
        "rulepack": rp_info,
        "upstream": upstream,
    }

    if args.write_snapshot:
        out_path = pathlib.Path(args.write_snapshot)
        out_path.parent.mkdir(parents=True, exist_ok=True)
        out_path.write_text(json.dumps(report, indent=2, sort_keys=True) + "\n", encoding="utf-8")

    if args.markdown:
        print(render_markdown(report))
    else:
        print(json.dumps(report, indent=2, sort_keys=True))
    return 0


if __name__ == "__main__":
    sys.exit(main())
