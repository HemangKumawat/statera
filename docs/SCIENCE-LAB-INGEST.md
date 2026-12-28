# Science Lab Ingest Watcher & FAIR RO-Crate 1.1 Archive Guide (DE / EN)

**Statera Science Lab Companion (`deploy/bridges/lab_ingest_watcher.py`)**
Zero-dependency Python 3 standard-library watcher for microscopy core facilities, wet labs, and physics/neuroscience instrument PCs. Streams cryptographic checksums (**SHA3-256** & **SHA-256** in 64 KiB chunks), validates binary file headers and OME-Zarr metadata, builds **DFG 10-year FAIR RO-Crate 1.1 + BagIt 1.0** archives, and optionally registers datasets with Statera's `POST /api/v3/science/datasets/autosort` API.

---

## 1. Übersicht / Overview

**Deutsch:** Messrechner (z. B. Zeiss LSM, Leica STELLARIS, Nikon Ti2, MEG/EEG oder Sequenzierer) schreiben Rohdaten typischerweise auf ein lokales Zwischenlaufwerk oder eine isolierte NAS-Freigabe. `lab_ingest_watcher.py` läuft auf dem Linux-Ingest-Knoten oder NAS (ohne Software auf dem Windows-Steuerrechner zu verändern), prüft Dateisignaturen im Streaming-Verfahren (konstanter RAM-Verbrauch auch bei 100-GB-Stapeln), erstellt revisionssichere **RO-Crate 1.1 + BagIt**-Pakete mit 10-jähriger DFG-Aufbewahrungsfrist (DFG-Leitlinie 17 — Gute wissenschaftliche Praxis) und meldet Metadaten optional per `--apply` an Statera.

**English:** Acquisition PCs (Zeiss LSM, Leica STELLARIS, Nikon Ti2, MEG/EEG, flow cytometers, sequencers) typically write raw captures to a staging drive or air-gapped VLAN NAS share. `lab_ingest_watcher.py` runs on a Linux NAS or ingest host without touching vendor acquisition software, verifies binary signatures and OME-Zarr metadata via 64 KiB streaming reads (constant memory even on 100 GB stacks), packages **RO-Crate 1.1 + BagIt 1.0** DFG 10-year FAIR archives, and optionally posts metadata to Statera in `--apply` mode.

### Supported Formats & Native Header Inspection

| Format / Extension | Typical Instrument | Native Binary / Structure Check |
|---|---|---|
| `.ome.zarr` (directory) | OME-NGFF Bioimaging / Bioformats2raw | Parses `.zattrs` (v0.4) or `zarr.json` (v0.5): `multiscales`, `axes`, physical pixel `scale`, and array `shape`/`dtype` |
| `.czi` | Zeiss LSM / Elyra / Lattice | Verifies `ZISRAWFILE` segment header |
| `.lif` | Leica LAS X / STELLARIS | Verifies Leica LIF memory-block magic (`0x70 ... 0x2A`) |
| `.nd2` | Nikon NIS-Elements | Verifies ND2 chunk magic (`0xDA 0xCE 0xBE 0x0A`) |
| `.ome.tif`, `.ome.tiff`, `.tif`, `.tiff` | OME-TIFF / Widefield / EM | Verifies classic TIFF (`II*\0`, `MM\0*`) & BigTIFF (`II+\0`, `MM\0+`) |
| `.h5`, `.hdf5` | HDF5 / NeXus / Beamline / Microscopy | Verifies `\x89HDF\r\n\x1a\n` superblock signature |
| `.fif` | Neuromag / Elekta MEG & EEG | Verifies `FIFF_FILE_ID` tag header |
| `.fcs` | Flow Cytometry (BD / Cytek / Sony) | Verifies `FCS2.` / `FCS3.` ASCII header |
| `.fastq.gz` | Next-Generation Sequencing | Verifies GZIP (`\x1f\x8b`) header |

---

## 2. Filename Tagging & Dry-Run Quickstart / Dateinamen-Tags & Schnellstart

**Deutsch:** Für automatische Projektzuordnung ohne manuelle Nacharbeit nutzen Operator optionale Bracket-Tags im Dateinamen:
`[G:<Förderkennzeichen>][S:<Proben-ID>][E:<ELN-Code>]_<beschreibung>.czi`
Fehlt sowohl ein `[G:...]`-Tag als auch `--grant-code`, sortiert Statera den Datensatz sicher nach `_quarantine/<instrument>/` statt Daten still zu verwerfen.

**English:** For zero-touch routing, operators may embed optional bracket tags in filenames:
`[G:<GrantCode>][S:<SampleID>][E:<ELNCode>]_<description>.czi`
If neither a `[G:...]` tag nor `--grant-code` is provided, Statera routes the dataset to `_quarantine/<instrument>/` for 24-hour triage instead of dropping files.

### Step 1: Dry-Run Scan + Local FAIR RO-Crate Archive (Default Safe Mode)

```bash
python3 /opt/statera/bridges/lab_ingest_watcher.py \
  --watch-dir /mnt/microscope-nas/staging/zeiss-lsm980 \
  --once \
  --instrument ZEISS-LSM980 \
  --grant-code DFG-SFB1444 \
  --project actin-superres \
  --export-rocrate /srv/lab/fair-archives \
  --statera-url https://statera.lab.uni.example \
  --dry-run
```

> **Transport Security / Transportsicherheit:** Non-HTTPS (`http://`) URLs are strictly rejected for remote hosts. Plain `http://` is permitted only for loopback (`127.0.0.1`, `::1`, `localhost`) or RFC 1918 / ULA private lab VLANs.

### Step 2: Live Registration (`--apply`) with Protected Session Cookie

Store the Statera session cookie in a root/service-readable `0600` file (never pass credentials directly on shared multi-user command lines):

```bash
install -m 0600 /dev/null /etc/statera/lab-watcher.env
cat <<'EOF' > /etc/statera/lab-watcher.env
STATERA_COOKIE="statera_session=<your-session-token>"
EOF
```

Run once with `--apply`:

```bash
set -a && source /etc/statera/lab-watcher.env && set +a
python3 /opt/statera/bridges/lab_ingest_watcher.py \
  --watch-dir /mnt/microscope-nas/staging/zeiss-lsm980 \
  --once \
  --instrument ZEISS-LSM980 \
  --grant-code DFG-SFB1444 \
  --export-rocrate /srv/lab/fair-archives \
  --statera-url https://statera.lab.uni.example \
  --apply
```

---

## 3. Microscope Acquisition PC / NAS Automation (`systemd` & `cron`)

### Option A: Continuous `systemd` Watcher Service (Recommended for Core Facilities)

Install `/etc/systemd/system/statera-lab-ingest@.service` (one instance per instrument share, e.g. `zeiss-lsm980`):

```ini
[Unit]
Description=Statera Lab Ingest Watcher (%i)
After=network-online.target remote-fs.target
Wants=network-online.target

[Service]
Type=simple
User=statera-ingest
Group=lab-data
EnvironmentFile=/etc/statera/lab-watcher.env
ExecStart=/usr/bin/python3 -B /opt/statera/bridges/lab_ingest_watcher.py \
  --watch-dir /mnt/microscope-nas/staging/%i \
  --poll-interval 15 \
  --instrument %i \
  --export-rocrate /srv/lab/fair-archives/%i \
  --statera-url https://statera.lab.uni.example \
  --apply
Restart=on-failure
RestartSec=10
NoNewPrivileges=true
ProtectSystem=strict
ReadOnlyPaths=/mnt/microscope-nas/staging/%i
ReadWritePaths=/srv/lab/fair-archives/%i

[Install]
WantedBy=multi-user.target
```

Enable and monitor:
```bash
sudo systemctl daemon-reload
sudo systemctl enable --now statera-lab-ingest@ZEISS-LSM980.service
sudo journalctl -u statera-lab-ingest@ZEISS-LSM980.service -f
```

### Option B: Periodic `cron` Sweep (Every 15 Minutes via `--once`)

```cron
# /etc/cron.d/statera-lab-ingest
*/15 * * * * statera-ingest /bin/sh -c '. /etc/statera/lab-watcher.env && /usr/bin/python3 -B /opt/statera/bridges/lab_ingest_watcher.py --watch-dir /mnt/microscope-nas/staging/zeiss-lsm980 --once --instrument ZEISS-LSM980 --export-rocrate /srv/lab/fair-archives --statera-url https://statera.lab.uni.example --apply >> /var/log/statera-lab-ingest.jsonl 2>&1'
```

> **Air-Gapped Acquisition PCs / Isolierte Messrechner:** Mount the acquisition PC's read-only SMB/CIFS export onto the Linux ingest node (VLAN 50, zero WAN access on the microscope). Keep `ReadOnlyPaths=` on the staging mount so the watcher can never alter or delete original raw captures.

---

## 4. DFG 10-Year FAIR RO-Crate 1.1 + BagIt 1.0 Archive Anatomy

**Deutsch:** Nach DFG-Leitlinie 17 („Archivierung“) müssen Forschungsdaten mindestens 10 Jahre nachvollziehbar, unverändert und maschinenlesbar aufbewahrt werden. Jeder Export erzeugt einen eigenständigen BagIt-1.0-Ordner (`RFC 8493`) mit eingebettetem RO-Crate-1.1-Kontext:

**English:** Following DFG Guideline 17 (Good Research Practice — 10-year retention), each `--export-rocrate` export creates a self-contained BagIt 1.0 bag (`RFC 8493`) wrapping an RO-Crate 1.1 root under `data/`:

```text
<dataset>_bag/
├── bagit.txt                      # BagIt-Version: 1.0, UTF-8
├── bag-info.txt                   # Bagging-Date, Payload-Oxum, DFG retention summary
├── manifest-sha256.txt            # Streaming SHA-256 for every file under data/
├── tagmanifest-sha256.txt         # SHA-256 over BagIt tag files
└── data/
    ├── ro-crate-metadata.json     # RO-Crate 1.1 JSON-LD (Dataset, File, Grant, Instrument, DFG retention)
    └── <raw_file_or_.ome.zarr/>   # Bit-exact archived payload
```

Verify archive integrity at any time (e.g. during annual tape/NAS bit-rot audits):

```bash
python3 /opt/statera/bridges/lab_ingest_watcher.py \
  --verify-bag /srv/lab/fair-archives/G_DFG-SFB1444_stack.czi_bag
```

Returns exit code `0` and `{"ok": true, ...}` when every payload checksum, tag manifest, and RO-Crate 1.1 `File` entity matches; returns exit code `1` with exact mismatch diagnostics on any bit-rot or tampering.

---

## 5. OMERO & Nextcloud Integration Workflow / OMERO- & Nextcloud-Anbindung

1. **Zero-Copy OMERO In-Place Import (Microscopy Core):**
   Point OMERO's managed repository to the read-only verified BagIt `data/` directory using symbolic links (`--transfer=ln_s`) so bioimaging analysts browse pyramids in OMERO.web while the DFG BagIt archive stays immutable:
   ```bash
   omero import --transfer=ln_s /srv/lab/fair-archives/<dataset>_bag/data/<dataset>.ome.zarr
   ```
   For vendor files (`.czi`, `.lif`, `.nd2`), convert to OME-Zarr via `bioformats2raw` into a sibling derived directory, then archive both raw and OME-Zarr bags.

2. **Nextcloud / Institutional Tape & S3 Replication:**
   - **Nextcloud External Storage (Read-Only):** Mount `/srv/lab/fair-archives/<grant>/` as a read-only Local or SFTP External Storage folder in your university Nextcloud so PIs and doctoral researchers can browse `ro-crate-metadata.json` and download verified datasets without modifying originals.
   - **Cold Archive Sync:** Replicate complete `*_bag/` folders nightly to institutional tape (TSM/Spectra) or S3 Object Lock via `rsync --archive --checksum` or `rclone copy --immutable`, and run `--verify-bag` after restore drills.
