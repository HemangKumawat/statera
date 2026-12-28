#!/usr/bin/env python3
"""Unit tests for Statera Science Lab Filesystem Watcher & RO-Crate 1.1 / BagIt builder."""
from __future__ import annotations

import hashlib, io, json, sys, tempfile, threading, unittest
from contextlib import redirect_stdout
from http.server import BaseHTTPRequestHandler, HTTPServer
from pathlib import Path

sys.dont_write_bytecode = True
sys.path.insert(0, str(Path(__file__).resolve().parent))
import lab_ingest_watcher as watcher  # noqa: E402


class LabIngestWatcherTests(unittest.TestCase):
    def setUp(self) -> None:
        self._tmp = tempfile.TemporaryDirectory(prefix="statera-lab-test-")
        self.root = Path(self._tmp.name)
        self.watch_dir = self.root / "staging"
        self.out_dir = self.root / "archives"
        self.watch_dir.mkdir()
        self.out_dir.mkdir()

    def tearDown(self) -> None:
        self._tmp.cleanup()

    def _create_ome_zarr(self, name: str = "actin_live.ome.zarr", v3: bool = False) -> Path:
        store = self.watch_dir / name
        (store / "0").mkdir(parents=True)
        multiscales = [{
            "version": "0.5" if v3 else "0.4", "name": "actin_live",
            "axes": [
                {"name": "c", "type": "channel"},
                {"name": "z", "type": "space", "unit": "micrometer"},
                {"name": "y", "type": "space", "unit": "micrometer"},
                {"name": "x", "type": "space", "unit": "micrometer"},
            ],
            "datasets": [{"path": "0", "coordinateTransformations": [{"type": "scale", "scale": [1.0, 0.25, 0.108, 0.108]}]}],
        }]
        if v3:
            (store / "zarr.json").write_text(json.dumps({"zarr_format": 3, "node_type": "group", "attributes": {"ome": {"version": "0.5", "multiscales": multiscales}}}), encoding="utf-8")
            (store / "0" / "zarr.json").write_text(json.dumps({"zarr_format": 3, "node_type": "array", "shape": [2, 16, 256, 256], "data_type": "uint16"}), encoding="utf-8")
        else:
            (store / ".zgroup").write_text(json.dumps({"zarr_format": 2}), encoding="utf-8")
            (store / ".zattrs").write_text(json.dumps({"multiscales": multiscales}), encoding="utf-8")
            (store / "0" / ".zarray").write_text(json.dumps({"zarr_format": 2, "shape": [2, 16, 256, 256], "chunks": [1, 8, 128, 128], "dtype": "<u2"}), encoding="utf-8")
        (store / "0" / "0.0.0.0").write_bytes(b"\x01\x02\x03\x04" * 256)
        return store

    def test_scan_magic_streaming_hashes_and_zarr_metadata(self) -> None:
        self._create_ome_zarr("sample_v4.ome.zarr", v3=False)
        self._create_ome_zarr("sample_v5.ome.zarr", v3=True)

        # > 64 KiB HDF5 fixture exercises multi-chunk streaming SHA-256 and SHA3-256
        h5_bytes = b"\x89HDF\r\n\x1a\n" + (b"NEXUS_DATA_BLOCK" * 5000)
        (self.watch_dir / "beamline_run.h5").write_bytes(h5_bytes)
        (self.watch_dir / "[G:DFG-SFB1444][S:MOUSE-C04][E:ELN-042]_stack.czi").write_bytes(b"ZISRAWFILE" + b"\x00" * 54 + b"FRAME")
        (self.watch_dir / "organoid_z01.ome.tif").write_bytes(b"II*\x00\x08\x00\x00\x00OME-XML")
        (self.watch_dir / "tile_scan.tiff").write_bytes(b"II+\x00\x08\x00\x00\x00BIGTIFF")
        (self.watch_dir / "reads_R1.fastq.gz").write_bytes(b"\x1f\x8b\x08\x00\x00\x00\x00\x00")
        (self.watch_dir / "broken_header.hdf5").write_bytes(b"NOT_AN_HDF5_FILE")

        datasets = watcher.scan_directory(
            self.watch_dir, instrument="ZEISS-LSM980", grant_code="DFG-DEFAULT-99",
            project="superres-core", operator="hphys",
        )
        by_name = {d.name: d for d in datasets}
        self.assertEqual(set(by_name), {
            "sample_v4.ome.zarr", "sample_v5.ome.zarr", "beamline_run.h5",
            "[G:DFG-SFB1444][S:MOUSE-C04][E:ELN-042]_stack.czi",
            "organoid_z01.ome.tif", "tile_scan.tiff", "reads_R1.fastq.gz", "broken_header.hdf5",
        })

        h5_rec = by_name["beamline_run.h5"]
        self.assertTrue(h5_rec.magic_valid)
        self.assertEqual(h5_rec.size_bytes, len(h5_bytes))
        self.assertEqual(h5_rec.sha256, hashlib.sha256(h5_bytes).hexdigest())
        self.assertEqual(h5_rec.sha3_256, hashlib.sha3_256(h5_bytes).hexdigest())
        self.assertEqual(h5_rec.grant_code, "DFG-DEFAULT-99")

        czi_rec = by_name["[G:DFG-SFB1444][S:MOUSE-C04][E:ELN-042]_stack.czi"]
        self.assertTrue(czi_rec.magic_valid)
        self.assertEqual((czi_rec.source_format, czi_rec.grant_code, czi_rec.sample_uid, czi_rec.eln_code),
                         ("czi", "DFG-SFB1444", "MOUSE-C04", "ELN-042"))

        self.assertTrue(by_name["organoid_z01.ome.tif"].magic_valid)
        self.assertEqual(by_name["organoid_z01.ome.tif"].source_format, "ome_tif")
        self.assertTrue(by_name["tile_scan.tiff"].magic_valid)
        self.assertIn("BigTIFF", by_name["tile_scan.tiff"].magic_detail)
        self.assertTrue(by_name["reads_R1.fastq.gz"].magic_valid)
        self.assertFalse(by_name["broken_header.hdf5"].magic_valid)

        for zname, src in (("sample_v4.ome.zarr", ".zattrs"), ("sample_v5.ome.zarr", "zarr.json")):
            zrec = by_name[zname]
            self.assertTrue(zrec.is_dir_store and zrec.magic_valid)
            self.assertEqual(zrec.zarr_metadata["metadata_file"], src)
            self.assertEqual(zrec.zarr_metadata["pixel_dimensions"], {"c": 2, "z": 16, "y": 256, "x": 256})
            self.assertAlmostEqual(zrec.zarr_metadata["pixel_scales"]["x"], 0.108)

    def test_rocrate_bag_build_verify_and_tamper_detection(self) -> None:
        self._create_ome_zarr("mito_stack.ome.zarr", v3=False)
        czi_path = self.watch_dir / "[G:DFG-SFB1444]_mito.czi"
        czi_path.write_bytes(b"ZISRAWFILE" + b"M" * 2048)

        czi_bag_dir: Path | None = None
        for target in (self.watch_dir / "mito_stack.ome.zarr", czi_path):
            ds = watcher.inspect_dataset(target, instrument="ZEISS-LSM980", grant_code="DFG-SFB1444")
            built = watcher.build_rocrate_bag(ds, self.out_dir)
            bag_dir = Path(built["bag_dir"])
            if target == czi_path:
                czi_bag_dir = bag_dir
            for rel in ("bagit.txt", "manifest-sha256.txt", "tagmanifest-sha256.txt", "data/ro-crate-metadata.json"):
                self.assertTrue((bag_dir / rel).is_file(), rel)

            report = watcher.verify_rocrate_bag(bag_dir)
            self.assertTrue(report["ok"], report)
            self.assertGreaterEqual(report["checked_files"], 2)

            rc = json.loads((bag_dir / "data" / "ro-crate-metadata.json").read_text(encoding="utf-8"))
            self.assertEqual(rc["@context"], "https://w3id.org/ro/crate/1.1/context")
            nodes = {n["@id"]: n for n in rc["@graph"]}
            self.assertEqual(nodes["./"]["@type"], "Dataset")
            self.assertEqual(nodes["#grant-DFG-SFB1444"]["@type"], "Grant")
            self.assertEqual(nodes["#instrument-ZEISS-LSM980"]["@type"], "IndividualProduct")
            props = {p["name"]: p["value"] for p in nodes["./"]["additionalProperty"]}
            self.assertRegex(props["dfgRetentionUntil"], r"^\d{4}-12-31$")
            file_nodes = [n for n in rc["@graph"] if n.get("@type") == "File"]
            self.assertGreaterEqual(len(file_nodes), 1)
            for fn in file_nodes:
                self.assertEqual(len(fn["sha256"]), 64)
                self.assertGreater(int(fn["contentSize"]), 0)
                self.assertTrue(fn["encodingFormat"])

        # Mutating 1 payload byte must break BagIt verification
        assert czi_bag_dir is not None
        payload = next(p for p in (czi_bag_dir / "data").iterdir() if p.name.endswith(".czi"))
        payload.write_bytes(payload.read_bytes()[:-1] + b"X")
        tampered = watcher.verify_rocrate_bag(czi_bag_dir)
        self.assertFalse(tampered["ok"])
        self.assertTrue(any("sha256 mismatch" in e for e in tampered["errors"]))

    def test_url_policy_cli_and_autosort_dry_run_vs_apply(self) -> None:
        for ok_url in ("https://statera.uni.example/", "http://127.0.0.1:8432", "http://localhost:8432",
                       "http://192.168.10.20:8432", "http://10.0.1.5:8432", "http://[::1]:8432"):
            self.assertTrue(watcher.validate_statera_url(ok_url).startswith(("http://", "https://")))
        for bad in ("http://statera.uni.example", "http://203.0.113.5:8432", "http://8.8.8.8:8432",
                    "http://0.0.0.0:8432", "ftp://127.0.0.1", "https://user:pass@statera.uni.example"):
            with self.assertRaises(ValueError, msg=bad):
                watcher.validate_statera_url(bad)

        captured: list[dict] = []

        class StubHandler(BaseHTTPRequestHandler):
            def do_POST(self) -> None:
                raw = self.rfile.read(int(self.headers.get("Content-Length", "0")))
                captured.append({
                    "path": self.path, "cookie": self.headers.get("Cookie", ""),
                    "origin": self.headers.get("Origin", ""), "body": json.loads(raw.decode("utf-8")),
                })
                body = json.dumps({"ok": True, "dataset_id": 42, "decision": {"ingest_state": "sorted"}}).encode()
                self.send_response(201)
                self.send_header("Content-Type", "application/json")
                self.end_headers()
                self.wfile.write(body)

            def log_message(self, _fmt: str, *_args: object) -> None:
                return

        srv = HTTPServer(("127.0.0.1", 0), StubHandler)
        threading.Thread(target=srv.serve_forever, daemon=True).start()
        try:
            url = f"http://127.0.0.1:{srv.server_address[1]}"
            czi = self.watch_dir / "[G:DFG-SFB1444]_live.czi"
            czi.write_bytes(b"ZISRAWFILE" + b"\x00" * 32)
            ds = watcher.inspect_dataset(czi, instrument="ZEISS-LSM980", project="actin")

            dry = watcher.post_autosort(ds, statera_url=url, cookie="statera_sess=abc", dry_run=True)
            self.assertEqual(dry["mode"], "dry_run")
            self.assertEqual(len(captured), 0)

            live = watcher.post_autosort(ds, statera_url=url, cookie="statera_sess=abc", dry_run=False)
            self.assertTrue(live["ok"] and live["status"] == 201)
            self.assertEqual(len(captured), 1)
            self.assertEqual(captured[0]["path"], "/api/v3/science/datasets/autosort")
            self.assertEqual(captured[0]["cookie"], "statera_sess=abc")
            self.assertEqual(captured[0]["origin"], url)
            self.assertEqual(captured[0]["body"]["instrument_ref"], "ZEISS-LSM980")
            self.assertEqual(captured[0]["body"]["active_booking_grant"], "DFG-SFB1444")

            buf = io.StringIO()
            with redirect_stdout(buf):
                rc = watcher.main([
                    "--watch-dir", str(self.watch_dir), "--once", "--instrument", "ZEISS-LSM980",
                    "--export-rocrate", str(self.out_dir), "--statera-url", url, "--dry-run",
                ])
            self.assertEqual(rc, 0)
            cli_out = json.loads(buf.getvalue())
            self.assertEqual(cli_out["processed"], 1)
            bag_dir = cli_out["results"][0]["rocrate_bag"]["bag_dir"]
            vbuf = io.StringIO()
            with redirect_stdout(vbuf):
                self.assertEqual(watcher.main(["--verify-bag", bag_dir]), 0)
            self.assertTrue(json.loads(vbuf.getvalue())["ok"])
        finally:
            srv.shutdown()
            srv.server_close()


if __name__ == "__main__":
    unittest.main()
