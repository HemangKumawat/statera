# Statera — Lokale, modulare Buchhaltungs- & Betriebssoftware in Rust

> **Eine einzige statische Rust-Binärdatei für doppelte Buchführung, Kasse, Belegarchiv, CRM und deutsche Compliance-Exporte — 0 € pro Nutzer, selbst gehostet, formal verifiziert.**

[English README](README.md) · [Steuerberater-Prüfpaket](docs/compliance-de/README.md) · [Self-Hosting-Anleitung](docs/SELF-HOSTING.md) · [Migrations-Guides](docs/migration/from-cloud-accounting-csv.md) · [Änderungsprotokoll](CHANGELOG.md)

**Statera** (lateinisch für Präzisionswaage) vereint doppelte Buchführung (`SKR03` / `SKR04` / `SKR42` / `Drittmittel`), `DATEV EXTF v700`-Export, `GoBD Z3`-Prüfexport, E-Rechnungen (`XRechnung 3.0.2` / `ZUGFeRD 2.3`), 3-stufiges DIN-5008-Mahnwesen, Gastronomie-Kasse mit Cloud-TSE-Anbindung, ruhiges E-Mail-Postfach, CRM, Vereins- und Hochschul-Module in einer kompakten Open-Source-Binärdatei (`MIT OR Apache-2.0`).

> **Rechtlicher Hinweis (`§ 5 UWG`):** Statera ist **technisch ausgelegt zur Unterstützung einer GoBD-konformen Buchführung** (Unveränderbarkeit festgeschriebener Buchungen, lückenlose Protokollierung, Z1/Z3-Export, BStBK/AWV-Muster-Verfahrensdokumentation). Eine pauschale Zertifizierung einer Software ersetzt nicht die betriebliche Organisations- und Verfahrensdokumentation des jeweiligen Unternehmens oder Vereins.

---

## Warum Statera für den deutschen Mittelstand, Vereine & Hochschulen?

| Eigenschaft | Überprüfbarer Stand (`v0.16.0`) |
|---|---|
| **Kein Abo pro Arbeitsplatz** | Dual lizenziert (`MIT OR Apache-2.0`), 0 €/Nutzer, keine Cloud-Pflicht, kein Vendor-Lock-in |
| **Technisch auf GoBD & DATEV ausgelegt** | Festgeschriebene Buchungen unveränderbar (Storno nur über Gegenbuchung), 38-Spalten `DATEV EXTF v700` DUO (`Beleglink` + `KOST1`/`KOST2`), `GoBD Z3` IDEA-ZIP (`gdpdu-01-08-2002.dtd`) |
| **E-Rechnung & Mahnwesen nativ** | `XRechnung 3.0.2` & `ZUGFeRD 2.3` Ein- und Ausgang, automatischer Eingangsrechnungs-Entwurf, 3-stufige DIN-5008-Mahnung inkl. EPC-GiroCode-QR |
| **Datensparsames Self-Hosting** | ~40 MB statische Binärdatei ohne `unsafe`-Rust, `FROM scratch`-Container (`1000:1000`, 0 CVEs), 100 % eigener Server / eigenes Rechenzentrum (kein SaaS-AVV für Eigenbetrieb nötig) |
| **Maschinell geprüfte Rechenkerne** | **527 maschinell geprüfte Theoreme** in **55 Prüfmodulen** (Soll = Haben, USt-Rundung, Festschreibungsdaten, Bestandsgleichheit, Buchungsüberschneidungen) |
| **Modulare Profile** | **1 fester Buchhaltungskern** + **30 einzeln schaltbare Module** + **15 Startprofile** (Gastronomie, gemeinnütziger e.V. mit `SKR42`, Lehrstuhl/Labor mit `Drittmittel`, Agentur, Handwerk, Holding) |

---

## Steuerberater-, Vereins- & Hochschul-Prüfpaket (`docs/compliance-de/`)

Geben Sie dieses Prüfpaket direkt an Ihre Steuerkanzlei, Ihren Vereinsvorstand oder den behördlichen Datenschutzbeauftragten weiter:

1. **[Übersicht & Prüfpaket-Einstieg](docs/compliance-de/README.md)** — Schnellorientierung für Steuerberater, Gastronomen, Vereine und Hochschulen.
2. **[Muster-Verfahrensdokumentation (BStBK/AWV-Struktur)](docs/compliance-de/MUSTER-VERFAHRENSDOKUMENTATION.md)** — 5-Kapitel-Vorlage zum direkten Ausfüllen (Allgemeines, Berechtigungskonzept/Passkeys, Beleg-/Kassen-/DATEV-Prozess, Datensicherheit & 8-/10-Jahres-Aufbewahrung nach `§ 147 AO` / BEG IV, Hosting).
3. **[DATEV EXTF v700 Musterexport + Testdatei](docs/compliance-de/DATEV-EXTF-MUSTEREXPORT.md)** — Beschreibung aller 38 DUO-Spalten plus sofort importierbare Windows-1252-Testdatei [`EXTF_Buchungsstapel_SKR03_Muster.csv`](docs/compliance-de/EXTF_Buchungsstapel_SKR03_Muster.csv) für den DATEV-Testmandanten.
4. **[KassenSichV, ELSTER-Kassenmeldung & DSFinV-K Checkliste](docs/compliance-de/KASSENSICHV-ELSTER-DSFINVK-CHECKLISTE.md)** — `§ 146a Abs. 4 AO` Meldepflicht (Bruttomethode / 1-Monats-Frist), BSI-TSE-Zertifizierungs-IDs, `DSFinV-K 2.3`-Export, 7 %/19 %-Gastronomie-Steuersätze ab 2026.
5. **[DSGVO-Vorlagenpaket (AVV, TOMs, VvV)](docs/compliance-de/DSGVO-AVV-TOMS-VVV-VORLAGE.md)** — Warum im reinen Eigenbetrieb kein AVV mit dem Softwarehersteller erforderlich ist, plus Muster-AVV (Art. 28 DSGVO) für IT-Dienstleister/Agenturen, Verzeichnis von Verarbeitungstätigkeiten (Art. 30) und TOMs (Art. 32).
6. **[Kurzprofil für Hochschul-DSB & Personalrat](docs/compliance-de/HOCHSCHULE-DSB-KURZPROFIL.md)** — 2-seitige Vorlage für Lehrstühle und Forschungslabore (DFG Gute Wissenschaftliche Praxis, FAIR-Forschungsdaten, 100 % On-Premise im Rechenzentrum, keine Leistungs-/Verhaltenskontrolle).

---

## Schnellstart in 60 Sekunden

### Interaktive Demo (lokal, ohne Registrierung)
```bash
curl -fsSL https://raw.githubusercontent.com/HemangKumawat/statera/main/install.sh | sh
statera demo --port 8080
# Im Browser öffnen: http://localhost:8080
```

### Produktiver Container-Start (Docker Compose)
```bash
git clone https://github.com/HemangKumawat/statera.git && cd statera
cp .env.example .env
# In .env mindestens STATERA_WEBHOOK_SECRET und STATERA_PUBLIC_URL setzen
docker compose up -d
```

Das offizielle Multi-Arch-Image liegt unter `ghcr.io/hemangkumawat/statera:0.16.0` (`linux/amd64` und `linux/arm64`). Ausführliche Beispiele für Caddy, Nginx, Traefik, Tailscale Serve und verschlüsselte Wiederherstellungstests stehen in [docs/SELF-HOSTING.md](docs/SELF-HOSTING.md).

---

## Ehrliche Funktionsübersicht (Status `v0.16.0`)

- **Sofort produktiv im Kern & in den Modulen:** Doppelte Buchführung (`SKR03`/`SKR04`/`SKR42`/`Drittmittel`), 38-Spalten `DATEV EXTF v700` DUO, `GoBD Z3`, `XRechnung 3.0.2` / `ZUGFeRD 2.3`, 3-stufiges DIN-5008-Mahnwesen + GiroCode-QR, Fiskaly Cloud TSE v2, POS/KDS/Tischreservierungen/Gutscheine, ruhiges E-Mail-Postfach + Gmail/Microsoft-365-OAuth2, Meeting-CRM, Excel-`.xlsx`- & CSV-Import/Export, OpenUI Studio, 82-Tool-MCP-Server und verschlüsselte Backups mit automatischer Wiederherstellungsprüfung (`--verify-restore`).
- **Optionale lokale Sidecar-Brücken:** Lokale deutsche FinTS/HBCI/SEPA-Bankanbindung über `deploy/bridges/aqbanking_bridge.py` (`aqbanking-cli`/Hibiscus), ELSTER-ERiC-Direktversand über `deploy/bridges/eric_sidecar.py` (der XML-Export für *Mein ELSTER* funktioniert auch komplett ohne Sidecar), externe Social-Scheduler-Brücke sowie Tailscale-Remote-Desk-Erkennung.
- **Register- & Nachweismodule (Hardware-Brücken geplant):** Standort-Register für DSGVO-Kamera-/WLAN-Compliance, Hardware-IP-KVM-Schaltprotokoll sowie Labor-Dateinamenskonvention & ELN/`TRGS 510`-Gefahrstoffregister.

---

## Umstieg in 10 Minuten

- [Umstieg von einem Legacy-Python-ERP](docs/migration/from-legacy-erp.md)
- [Umstieg von SaaS-Tischreservierungsportalen](docs/migration/from-booking-portals.md)
- [Umstieg aus Cloud-Buchhaltungs-CSV / DATEV-Exporten](docs/migration/from-cloud-accounting-csv.md)
- [Umstieg von SaaS-Marketing-CRMs](docs/migration/from-marketing-crm.md)

---

## Mitwirken, Sicherheit & Lizenz

- **Lizenz:** `MIT OR Apache-2.0` (`LICENSE-MIT`, `LICENSE-APACHE`)
- **Sicherheitshinweise:** Bitte Sicherheitslücken vertraulich über [GitHub Security Advisories](SECURITY.md) melden.
- **Mitwirken & Erweiterungen:** [CONTRIBUTING.md](CONTRIBUTING.md) · [AI_POLICY.md](AI_POLICY.md) · [GOVERNANCE.md](GOVERNANCE.md) · [cartridges/REGISTRY-SCHEMA.md](cartridges/REGISTRY-SCHEMA.md)
