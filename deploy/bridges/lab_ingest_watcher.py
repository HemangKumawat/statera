#!/usr/bin/env python3
"""Statera Science Lab Filesystem Watcher & FAIR RO-Crate 1.1 / BagIt Packager.

Python 3 stdlib only (zero pip deps). Scans scientific staging folders, streams
64 KiB SHA3-256 & SHA-256 checksums, validates binary magic headers & OME-Zarr
metadata, builds DFG 10-year RO-Crate 1.1 + BagIt 1.0 archives, and optionally
posts metadata to `/api/v3/science/datasets/autosort` (dry-run by default).
"""
from __future__ import annotations

import argparse, hashlib, ipaddress, json, mimetypes, os, re, sys, time
import urllib.error, urllib.parse, urllib.request
from dataclasses import asdict, dataclass, field
from datetime import datetime, timezone
from pathlib import Path
from typing import Any

CHUNK_SIZE, HTTP_TIMEOUT_SECONDS = 65536, 30
FILE_FORMATS = (
    (".ome.tiff", "ome_tif", "image/tiff"), (".ome.tif", "ome_tif", "image/tiff"),
    (".fastq.gz", "fastq_gz", "application/gzip"), (".czi", "czi", "application/x-zeiss-czi"),
    (".lif", "lif", "application/x-leica-lif"), (".nd2", "nd2", "application/x-nikon-nd2"),
    (".tiff", "tif", "image/tiff"), (".tif", "tif", "image/tiff"), (".hdf5", "hdf5", "application/x-hdf5"),
    (".h5", "hdf5", "application/x-hdf5"), (".fif", "fif", "application/x-fiff"), (".fcs", "fcs", "application/vnd.isac.fcs"),
)
TIFF_MAGICS = {b"II*\x00": "TIFF LE", b"MM\x00*": "TIFF BE", b"II+\x00": "BigTIFF LE", b"MM\x00+": "BigTIFF BE"}
PREFIX_MAGICS = {
    "hdf5": (b"\x89HDF\r\n\x1a\n", "HDF5 superblock"), "czi": (b"ZISRAWFILE", "Zeiss ZISRAWFILE"),
    "fastq_gz": (b"\x1f\x8b", "GZIP"), "nd2": (b"\xda\xce\xbe\x0a", "Nikon ND2 chunk"), "fif": (b"\x00\x00\x00d", "FIFF FILE_ID"),
}
LAN_NETS = tuple(ipaddress.ip_network(c) for c in (
    "127.0.0.0/8", "10.0.0.0/8", "172.16.0.0/12", "192.168.0.0/16", "169.254.0.0/16", "::1/128", "fc00::/7", "fe80::/10",
))
TAG_CLEAN_RE, SAFE_SEG_RE = re.compile(r"[^A-Za-z0-9_-]+"), re.compile(r"[^A-Za-z0-9._-]+")


@dataclass
class FileEntry:
    rel_path: str; abs_path: str; size_bytes: int; sha256: str; sha3_256: str; encoding_format: str

@dataclass
class DatasetRecord:
    name: str; path: str; is_dir_store: bool; source_format: str; encoding_format: str; size_bytes: int
    sha256: str; sha3_256: str; magic_valid: bool; magic_detail: str; instrument: str
    grant_code: str = ""; sample_uid: str = ""; eln_code: str = ""; project: str = ""; operator: str = "lab_watcher"
    files: list[FileEntry] = field(default_factory=list); zarr_metadata: dict[str, Any] = field(default_factory=dict)


def _safe_segment(raw: str, fallback: str = "dataset") -> str:
    s = SAFE_SEG_RE.sub("_", raw.strip())
    while ".." in s:
        s = s.replace("..", "_")
    return s.strip("._") or fallback

def extract_bracket_tag(filename: str, prefix: str) -> str:
    needle = f"[{prefix}:"
    idx = filename.find(needle)
    if idx < 0 or (end := filename.find("]", idx + len(needle))) < 0:
        return ""
    return TAG_CLEAN_RE.sub("_", filename[idx + len(needle) : end].strip()).strip("_")

def match_file_format(filename: str) -> tuple[str, str] | None:
    low = filename.lower()
    return next(((fmt, mime) for ext, fmt, mime in FILE_FORMATS if low.endswith(ext)), None)

def hash_file_streaming(path: Path) -> tuple[str, str, int]:
    """Stream-hash a file in 64 KiB chunks, returning (sha256, sha3_256, size_bytes)."""
    h256, h3, total = hashlib.sha256(), hashlib.sha3_256(), 0
    with path.open("rb") as fh:
        while chunk := fh.read(CHUNK_SIZE):
            h256.update(chunk)
            h3.update(chunk)
            total += len(chunk)
    return h256.hexdigest(), h3.hexdigest(), total

def validate_file_magic(path: Path, fmt: str) -> tuple[bool, str]:
    """Validate real binary format signatures without third-party dependencies."""
    try:
        with path.open("rb") as fh:
            hdr = fh.read(32)
    except OSError as exc:
        return False, f"unreadable file: {exc}"
    if fmt in PREFIX_MAGICS:
        sig, label = PREFIX_MAGICS[fmt]
        return (True, f"{label} header") if hdr.startswith(sig) else (False, f"invalid {label} header")
    if fmt in ("ome_tif", "tif"):
        return (True, TIFF_MAGICS[hdr[:4]]) if hdr[:4] in TIFF_MAGICS else (False, "invalid TIFF/BigTIFF magic header")
    if fmt == "lif":
        ok = len(hdr) >= 9 and hdr[:4] == b"\x70\x00\x00\x00" and hdr[8:9] == b"\x2a"
        return ok, "Leica LIF memblock header" if ok else "invalid Leica LIF header"
    if fmt == "fcs":
        ok = hdr.startswith((b"FCS2.", b"FCS3."))
        return (True, f"FCS header ({hdr[:6].decode('ascii', 'replace')})") if ok else (False, "invalid FCS header")
    return False, f"unsupported format '{fmt}'"

def inspect_ome_zarr(store_dir: Path) -> tuple[bool, str, dict[str, Any]]:
    """Parse OME-Zarr `.zattrs` (v0.4) or `zarr.json` (v0.5) multiscales metadata."""
    root, src_file, ms_list, ome_ver = store_dir.resolve(), "", None, ""
    for cand in ("zarr.json", ".zattrs"):
        if not (mp := root / cand).is_file():
            continue
        try:
            doc = json.loads(mp.read_text(encoding="utf-8"))
        except (OSError, json.JSONDecodeError) as exc:
            return False, f"corrupt {cand}: {exc}", {}
        if not isinstance(doc, dict):
            return False, f"{cand} must be a JSON object", {}
        if cand == "zarr.json":
            attrs = doc.get("attributes") if isinstance(doc.get("attributes"), dict) else {}
            ome = attrs.get("ome") if isinstance(attrs.get("ome"), dict) else {}
            ms_list, ome_ver = ome.get("multiscales") or attrs.get("multiscales") or doc.get("multiscales"), str(ome.get("version") or "")
        else:
            ms_list = doc.get("multiscales")
        if ms_list is not None:
            src_file = cand
            break
    if not isinstance(ms_list, list) or not ms_list or not isinstance(ms_list[0], dict):
        return False, "missing OME-Zarr multiscales in .zattrs or zarr.json", {}
    ms = ms_list[0]
    axes = [{k: str(ax[k]) for k in ("name", "type", "unit") if ax.get(k) or k != "unit"} if isinstance(ax, dict)
            else {"name": str(ax), "type": ""} for ax in (ms.get("axes") if isinstance(ms.get("axes"), list) else [])]
    datasets = ms.get("datasets") if isinstance(ms.get("datasets"), list) else []
    scale_vals, shape_vals, dtype_str = [], None, ""
    if datasets and isinstance(datasets[0], dict):
        scale_vals = next(([float(x) for x in tr["scale"] if isinstance(x, (int, float))]
                           for tr in datasets[0].get("coordinateTransformations", [])
                           if isinstance(tr, dict) and tr.get("type") == "scale" and isinstance(tr.get("scale"), list)), [])
        if ds_path := str(datasets[0].get("path") or "").strip():
            cdir = (root / ds_path).resolve()
            if cdir == root or root in cdir.parents:
                for af in (cdir / "zarr.json", cdir / ".zarray"):
                    if af.is_file():
                        try:
                            adoc = json.loads(af.read_text(encoding="utf-8"))
                            if isinstance(adoc.get("shape"), list) and all(isinstance(v, int) for v in adoc["shape"]):
                                shape_vals, dtype_str = adoc["shape"], str(adoc.get("data_type") or adoc.get("dtype") or "")
                                break
                        except (OSError, json.JSONDecodeError):
                            continue
    anames = [a.get("name") or f"axis_{i}" for i, a in enumerate(axes)]
    meta = {
        "metadata_file": src_file, "version": str(ms.get("version") or ome_ver), "name": str(ms.get("name") or root.name),
        "multiscales_count": len(ms_list), "resolution_levels": len(datasets), "axes": axes, "scale": scale_vals,
        "shape": shape_vals, "dtype": dtype_str,
        "pixel_scales": dict(zip(anames, scale_vals)) if scale_vals and len(anames) == len(scale_vals) else {},
        "pixel_dimensions": dict(zip(anames, shape_vals)) if shape_vals and len(anames) == len(shape_vals) else {},
    }
    return True, f"OME-Zarr ({src_file}, {len(ms_list)} multiscale, {len(axes)} axes, {len(datasets)} levels)", meta

def inspect_dataset(
    target: Path, *, instrument: str = "LAB-INSTRUMENT", grant_code: str = "", project: str = "", operator: str = "lab_watcher",
) -> DatasetRecord:
    """Inspect a single scientific file or `.ome.zarr` directory store."""
    resolved = target.resolve()
    name = resolved.name
    common = dict(
        name=name, path=str(resolved), instrument=instrument.strip() or "LAB-INSTRUMENT",
        grant_code=extract_bracket_tag(name, "G") or grant_code.strip(), sample_uid=extract_bracket_tag(name, "S"),
        eln_code=extract_bracket_tag(name, "E"), project=project.strip(), operator=operator.strip() or "lab_watcher",
    )
    if resolved.is_dir() and name.lower().endswith(".ome.zarr"):
        magic_ok, magic_detail, zarr_meta = inspect_ome_zarr(resolved)
        entries, c256, c3, total = [], hashlib.sha256(), hashlib.sha3_256(), 0
        for root_str, dirnames, filenames in os.walk(resolved, followlinks=False):
            dirnames.sort()
            for fname in sorted(filenames):
                fp = Path(root_str) / fname
                if fp.is_symlink() or not fp.is_file():
                    continue
                rel, (s256, s3, sz) = fp.relative_to(resolved).as_posix(), hash_file_streaming(fp)
                mime = ("application/json" if fname in (".zattrs", ".zgroup", ".zarray", "zarr.json")
                        else ((m := match_file_format(fname)) and m[1]) or mimetypes.guess_type(fname)[0] or "application/octet-stream")
                entries.append(FileEntry(rel, str(fp), sz, s256, s3, mime))
                line = f"{rel}:{s256}:{sz}\n".encode("utf-8")
                c256.update(line)
                c3.update(line)
                total += sz
        return DatasetRecord(
            is_dir_store=True, source_format="ome_zarr", encoding_format="application/vnd.ome-zarr", size_bytes=total,
            sha256=c256.hexdigest(), sha3_256=c3.hexdigest(), magic_valid=magic_ok, magic_detail=magic_detail,
            files=entries, zarr_metadata=zarr_meta, **common,
        )
    if not (matched := match_file_format(name)) or not resolved.is_file():
        raise ValueError(f"Unsupported or missing scientific dataset: {resolved}")
    fmt, mime = matched
    (s256, s3, sz), (magic_ok, magic_detail) = hash_file_streaming(resolved), validate_file_magic(resolved, fmt)
    return DatasetRecord(
        is_dir_store=False, source_format=fmt, encoding_format=mime, size_bytes=sz, sha256=s256, sha3_256=s3,
        magic_valid=magic_ok, magic_detail=magic_detail, files=[FileEntry(name, str(resolved), sz, s256, s3, mime)], **common,
    )

def scan_directory(
    watch_dir: Path | str, *, instrument: str = "LAB-INSTRUMENT", grant_code: str = "", project: str = "", operator: str = "lab_watcher",
) -> list[DatasetRecord]:
    """Recursively scan a lab staging folder for supported scientific datasets."""
    if not (root := Path(watch_dir).resolve()).is_dir():
        raise FileNotFoundError(f"Watch directory does not exist: {root}")
    kw, found = dict(instrument=instrument, grant_code=grant_code, project=project, operator=operator), []
    for cur_str, dirnames, filenames in os.walk(root, followlinks=False):
        cur, keep = Path(cur_str), []
        for dname in sorted(dirnames):
            dp = cur / dname
            if not dp.is_symlink() and dname.lower().endswith(".ome.zarr"):
                found.append(inspect_dataset(dp, **kw))
            elif not dp.is_symlink() and not dname.startswith(".") and dname != "_quarantine":
                keep.append(dname)
        dirnames[:] = keep
        found.extend(inspect_dataset(cur / fn, **kw) for fn in sorted(filenames)
                     if not fn.startswith(".") and not (cur / fn).is_symlink() and (cur / fn).is_file() and match_file_format(fn))
    return found

def build_rocrate_bag(dataset: DatasetRecord, out_dir: Path | str) -> dict[str, Any]:
    """Package a dataset into a DFG 10-year FAIR RO-Crate 1.1 + BagIt 1.0 archive."""
    now = datetime.now(timezone.utc)
    retention, safe_store = f"{now.year + 10}-12-31", _safe_segment(dataset.name)
    bag_dir = Path(out_dir).resolve() / f"{safe_store}_bag"
    data_dir = bag_dir / "data"
    data_dir.mkdir(parents=True, exist_ok=True)
    manifest, file_nodes, part_refs, payload_bytes = [], [], [], 0
    for entry in dataset.files:
        rel = f"{safe_store}/{entry.rel_path}" if dataset.is_dir_store else _safe_segment(entry.rel_path)
        dst = (data_dir / rel).resolve()
        if data_dir.resolve() not in dst.parents:
            raise ValueError(f"Unsafe archive member path: {entry.rel_path}")
        dst.parent.mkdir(parents=True, exist_ok=True)
        h256, sz = hashlib.sha256(), 0
        with Path(entry.abs_path).open("rb") as inp, dst.open("wb") as out:
            while chunk := inp.read(CHUNK_SIZE):
                out.write(chunk)
                h256.update(chunk)
                sz += len(chunk)
        if (copied_sha := h256.hexdigest()) != entry.sha256:
            raise RuntimeError(f"Checksum drift while archiving {entry.rel_path}")
        manifest.append((f"data/{rel}", copied_sha))
        payload_bytes += sz
        file_nodes.append({
            "@id": rel, "@type": "File", "name": Path(entry.rel_path).name, "contentSize": str(sz),
            "encodingFormat": entry.encoding_format, "sha256": copied_sha,
            "additionalProperty": [{"@type": "PropertyValue", "name": "sha3_256", "value": entry.sha3_256}],
        })
        part_refs.append({"@id": rel})
    inst_id = f"#instrument-{_safe_segment(dataset.instrument, 'instrument')}"
    props = [{"@type": "PropertyValue", "name": k, "value": v} for k, v in (
        ("dfgRetentionUntil", retention), ("dfgGuideline", "DFG GWP Leitlinie 17 (10-year retention)"),
        ("sourceFormat", dataset.source_format), ("sha256", dataset.sha256), ("sha3_256", dataset.sha3_256),
        ("magicHeaderValid", dataset.magic_valid), ("magicDetail", dataset.magic_detail),
    )] + ([{"@type": "PropertyValue", "name": "omeZarrMetadata", "value": dataset.zarr_metadata}] if dataset.zarr_metadata else [])
    root_node: dict[str, Any] = {
        "@id": "./", "@type": "Dataset", "name": dataset.name, "datePublished": now.strftime("%Y-%m-%dT%H:%M:%SZ"),
        "description": f"FAIR dataset on {dataset.instrument} (DFG 10-year archive until {retention})",
        "identifier": f"sha3-256:{dataset.sha3_256[:24]}", "license": {"@id": "https://spdx.org/licenses/CC-BY-4.0"},
        "isBasedOn": {"@id": inst_id}, "hasPart": [{"@id": f"{safe_store}/"}] if dataset.is_dir_store else part_refs,
        "additionalProperty": props,
    }
    graph: list[dict[str, Any]] = [
        {"@type": "CreativeWork", "@id": "ro-crate-metadata.json",
         "conformsTo": {"@id": "https://w3id.org/ro/crate/1.1"}, "about": {"@id": "./"}},
        root_node, {"@id": inst_id, "@type": "IndividualProduct", "name": dataset.instrument},
    ]
    if dataset.grant_code:
        gid = f"#grant-{_safe_segment(dataset.grant_code, 'grant')}"
        root_node["funding"] = [{"@id": gid}]
        graph.append({"@id": gid, "@type": "Grant", "identifier": dataset.grant_code, "name": dataset.grant_code})
    if dataset.is_dir_store:
        graph.append({"@id": f"{safe_store}/", "@type": "Dataset", "name": dataset.name,
                      "encodingFormat": "application/vnd.ome-zarr", "hasPart": part_refs})
    graph.extend(file_nodes)
    rc_bytes = (json.dumps({"@context": "https://w3id.org/ro/crate/1.1/context", "@graph": graph}, indent=2) + "\n").encode("utf-8")
    rc_path = data_dir / "ro-crate-metadata.json"
    rc_path.write_bytes(rc_bytes)
    manifest.append(("data/ro-crate-metadata.json", hashlib.sha256(rc_bytes).hexdigest()))
    manifest.sort(key=lambda item: item[0])
    payload_bytes += len(rc_bytes)
    bagit_p, manifest_p, info_p, tag_p = (bag_dir / n for n in ("bagit.txt", "manifest-sha256.txt", "bag-info.txt", "tagmanifest-sha256.txt"))
    bagit_p.write_text("BagIt-Version: 1.0\nTag-File-Character-Encoding: UTF-8\n", encoding="utf-8")
    manifest_p.write_text("".join(f"{d}  {r}\n" for r, d in manifest), encoding="utf-8")
    info_p.write_text(
        f"Bag-Software-Agent: statera-lab-ingest-watcher/1.0\nBagging-Date: {now.strftime('%Y-%m-%d')}\n"
        f"Payload-Oxum: {payload_bytes}.{len(manifest)}\nExternal-Identifier: {dataset.instrument}:{dataset.sha3_256[:16]}\n"
        f"Internal-Sender-Description: DFG 10-year FAIR archive until {retention}\n", encoding="utf-8",
    )
    tag_p.write_text("".join(f"{hash_file_streaming(bag_dir / n)[0]}  {n}\n" for n in ("bag-info.txt", "bagit.txt", "manifest-sha256.txt")), encoding="utf-8")
    return {
        "bag_dir": str(bag_dir), "bagit_txt": str(bagit_p), "bag_info_txt": str(info_p),
        "manifest_sha256": str(manifest_p), "tagmanifest_sha256": str(tag_p), "rocrate_metadata": str(rc_path),
        "retention_until": retention, "payload_files": len(manifest), "payload_bytes": payload_bytes,
    }

def verify_rocrate_bag(bag_dir: Path | str) -> dict[str, Any]:
    """Verify BagIt 1.0 payload/tag checksums and RO-Crate 1.1 JSON-LD consistency."""
    root, errors = Path(bag_dir).resolve(), []
    def check_mf(mpath: Path, prefix: str) -> dict[str, str]:
        out: dict[str, str] = {}
        for line in mpath.read_text(encoding="utf-8").splitlines():
            if parts := line.split(None, 1):
                if len(parts) != 2 or (prefix and not parts[1].startswith(prefix)):
                    errors.append(f"malformed manifest line in {mpath.name}: {line}")
                    continue
                rel, exp = parts[1].strip(), parts[0].strip().lower()
                out[rel], fp = exp, (root / rel).resolve()
                if root not in fp.parents or not fp.is_file():
                    errors.append(f"missing file: {rel}")
                elif (act := hash_file_streaming(fp)[0]) != exp:
                    errors.append(f"sha256 mismatch for {rel}: expected {exp}, got {act}")
        return out
    if not (root / "bagit.txt").is_file() or "BagIt-Version: 1.0" not in (root / "bagit.txt").read_text(encoding="utf-8"):
        errors.append("missing or invalid bagit.txt")
    listed = check_mf(root / "manifest-sha256.txt", "data/") if (root / "manifest-sha256.txt").is_file() else (errors.append("missing manifest-sha256.txt") or {})
    if (data_root := root / "data").is_dir():
        unlisted = [(Path(c) / fn).relative_to(root).as_posix() for c, _, fns in os.walk(data_root, followlinks=False) for fn in fns]
        errors.extend(f"unlisted file in data/: {r}" for r in unlisted if r not in listed)
    if (tm := root / "tagmanifest-sha256.txt").is_file():
        check_mf(tm, "")
    rc_entities, rc_path = 0, data_root / "ro-crate-metadata.json"
    if not rc_path.is_file():
        errors.append("missing data/ro-crate-metadata.json")
    else:
        doc = json.loads(rc_path.read_text(encoding="utf-8"))
        if doc.get("@context") != "https://w3id.org/ro/crate/1.1/context":
            errors.append("invalid RO-Crate 1.1 @context")
        graph = doc.get("@graph") if isinstance(doc.get("@graph"), list) else []
        rc_entities, ids = len(graph), {n.get("@id"): n for n in graph if isinstance(n, dict)}
        if "./" not in ids or "ro-crate-metadata.json" not in ids:
            errors.append("RO-Crate missing root Dataset './' or descriptor")
        errors.extend(f"RO-Crate sha256 mismatch for {n['@id']}" for n in graph
                      if isinstance(n, dict) and n.get("@type") == "File" and listed.get(f"data/{n['@id']}") != n.get("sha256"))
    return {"ok": not errors, "errors": errors, "checked_files": len(listed), "rocrate_entities": rc_entities}

def validate_statera_url(url: str) -> str:
    """Require HTTPS for remote Statera URLs; allow HTTP only on loopback or RFC1918/ULA LAN."""
    clean = url.strip()
    p = urllib.parse.urlparse(clean)
    if p.scheme not in ("http", "https") or not p.netloc or not p.hostname:
        raise ValueError(f"Invalid Statera URL: {url!r}")
    if p.username or p.password:
        raise ValueError("Embedded credentials in Statera URL are forbidden")
    host = p.hostname.lower()
    if p.scheme == "https" or host in ("localhost", "localhost.localdomain") or host.endswith(".local"):
        return clean.rstrip("/")
    try:
        if any(ipaddress.ip_address(host) in net for net in LAN_NETS):
            return clean.rstrip("/")
    except ValueError:
        pass
    raise ValueError(f"Refusing non-HTTPS remote URL '{url}': HTTPS required outside loopback/LAN")

def post_autosort(
    dataset: DatasetRecord, *, statera_url: str, cookie: str = "", company_slug: str = "uni-lab", dry_run: bool = True,
) -> dict[str, Any]:
    """Post dataset metadata to Statera `POST /api/v3/science/datasets/autosort`."""
    base = validate_statera_url(statera_url)
    parsed, endpoint = urllib.parse.urlparse(base), f"{base}/api/v3/science/datasets/autosort"
    payload: dict[str, Any] = {
        "company_slug": company_slug, "instrument_ref": dataset.instrument,
        "original_filename": dataset.name, "operator_short": dataset.operator, "size_bytes": dataset.size_bytes,
        **{k: v for k, v in (("active_booking_grant", dataset.grant_code), ("active_booking_project", dataset.project),
                             ("active_booking_sample", dataset.sample_uid)) if v},
    }
    if dry_run:
        return {"ok": True, "mode": "dry_run", "endpoint": endpoint, "payload": payload}
    headers = {"Content-Type": "application/json", "Accept": "application/json",
               "Origin": f"{parsed.scheme}://{parsed.netloc}", "User-Agent": "statera-lab-ingest-watcher/1.0"}
    if clean_cookie := cookie.replace("\r", "").replace("\n", "").strip():
        headers["Cookie"] = clean_cookie
    req = urllib.request.Request(endpoint, data=json.dumps(payload).encode("utf-8"), headers=headers, method="POST")
    try:
        with urllib.request.urlopen(req, timeout=HTTP_TIMEOUT_SECONDS) as resp:
            body = resp.read().decode("utf-8", errors="replace")
            return {"ok": True, "mode": "applied", "status": resp.status, "response": json.loads(body) if body else {}}
    except urllib.error.HTTPError as exc:
        return {"ok": False, "mode": "applied", "status": exc.code, "error": exc.read().decode("utf-8", "replace")[:400]}
    except urllib.error.URLError as exc:
        return {"ok": False, "mode": "applied", "status": 0, "error": str(exc.reason)}

def run_pass(args: argparse.Namespace, seen: dict[str, str]) -> list[dict[str, Any]]:
    datasets = scan_directory(args.watch_dir, instrument=args.instrument, grant_code=args.grant_code, project=args.project, operator=args.operator)
    results, dry_run = [], (not args.apply or args.dry_run)
    for ds in datasets:
        if seen.get(ds.path) == ds.sha3_256:
            continue
        seen[ds.path] = ds.sha3_256
        item: dict[str, Any] = {"dataset": asdict(ds)}
        if args.export_rocrate:
            item["rocrate_bag"] = build_rocrate_bag(ds, args.export_rocrate)
        if args.statera_url:
            item["autosort"] = post_autosort(ds, statera_url=args.statera_url, cookie=args.cookie, company_slug=args.company_slug, dry_run=dry_run)
        results.append(item)
    return results

def build_parser() -> argparse.ArgumentParser:
    p = argparse.ArgumentParser(description="Statera Science Lab Watcher & FAIR RO-Crate 1.1 / BagIt Packager")
    for flg, h in (("--once", "Single scan pass"), ("--dry-run", "Preview autosort (default)"), ("--apply", "Live POST to Statera")):
        p.add_argument(flg, action="store_true", help=h)
    p.add_argument("--poll-interval", type=float, default=5.0, help="Polling interval seconds (default: 5.0)")
    for flg, default, h in (
        ("--watch-dir", None, "Staging directory to scan/watch"), ("--export-rocrate", None, "RO-Crate 1.1 + BagIt output dir"),
        ("--verify-bag", None, "Verify an existing BagIt/RO-Crate dir"), ("--statera-url", "", "Statera URL (HTTPS if remote)"),
        ("--cookie", os.environ.get("STATERA_COOKIE", ""), "Session cookie (or STATERA_COOKIE)"),
        ("--instrument", "LAB-INSTRUMENT", "Instrument code"), ("--grant-code", "", "Grant code (e.g. DFG-SFB1444)"),
        ("--project", "", "Project slug"), ("--company-slug", "uni-lab", "Org slug"), ("--operator", "lab_watcher", "Operator handle"),
    ):
        p.add_argument(flg, default=default, help=h)
    return p

def main(argv: list[str] | None = None) -> int:
    args = build_parser().parse_args(argv)
    if args.verify_bag:
        report = verify_rocrate_bag(args.verify_bag)
        print(json.dumps(report, indent=2))
        return 0 if report["ok"] else 1
    if not args.watch_dir:
        print("Error: --watch-dir is required unless --verify-bag is set", file=sys.stderr)
        return 2
    seen: dict[str, str] = {}
    while True:
        if (batch := run_pass(args, seen)) or args.once:
            print(json.dumps({"ok": True, "processed": len(batch), "results": batch}, indent=2), flush=True)
        if args.once:
            return 0
        try:
            time.sleep(max(0.5, args.poll_interval))
        except KeyboardInterrupt:
            return 0

if __name__ == "__main__":
    raise SystemExit(main())
