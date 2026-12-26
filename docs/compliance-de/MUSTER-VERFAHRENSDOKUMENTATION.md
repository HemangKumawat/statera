# Muster-Verfahrensdokumentation nach GoBD (BStBK / AWV-Struktur)

> **Bearbeitbare Vorlage für den Einsatz von Statera (`v0.16.0`)**
> Bitte alle mit `[ ... ]` markierten Platzhalter durch die tatsächlichen Angaben Ihres Unternehmens, Ihres Vereins (`e.V.`) oder Ihrer Einrichtung ersetzen, anschließend mit Version und Datum freigeben und unveränderbar im Belegarchiv ablegen.
>
> **Rechtlicher Hinweis (`§ 5 UWG`):** Statera ist technisch ausgelegt zur Unterstützung einer GoBD-konformen Buchführung (Unveränderbarkeit, lückenlose Protokollierung, Z1/Z3-Export, BStBK/AWV-Muster-Verfahrensdokumentation). Diese Mustervorlage orientiert sich an der Gliederung der Bundessteuerberaterkammer (BStBK) und der AWV e.V., ersetzt aber keine individuelle Prüfung durch Ihre Steuerkanzlei.

---

## Dokumentenkontrolle

| Feld | Eintrag |
|---|---|
| **Organisation / Mandant** | `[Vollständiger Firmen- oder Vereinsname, Rechtsform]` |
| **Anschrift** | `[Straße, PLZ, Ort]` |
| **Steuernummer / USt-IdNr.** | `[Steuernummer]` / `[DE123456789]` |
| **Kontenrahmen & Gewinnermittlung** | `[SKR03 / SKR04 / SKR42 / Drittmittel]` · `[Bilanzierung / EÜR]` · `[Soll- / Ist-Versteuerung]` |
| **Steuerkanzlei (Berater- / Mandanten-Nr.)** | `[Kanzleiname]` · `[Beraternummer]` / `[Mandantennummer]` |
| **Eingesetzte Statera-Version** | `Statera v0.16.0` (Einzelbinärdatei / Container-Digest: `[sha256:...]`) |
| **Verantwortliche Person** | `[Vor- und Nachname, Funktion]` |
| **Version / Gültig ab** | `v1.0` · `[TT.MM.JJJJ]` |

---

## Kapitel 1 — Allgemeine Beschreibung

### 1.1 Organisationsprofil und Anwendungsbereich
Diese Verfahrensdokumentation beschreibt den organisatorischen und technischen Ablauf der Erfassung, Prüfung, Buchung, Archivierung und Bereitstellung steuerrelevanter Unterlagen und Kassendaten (soweit das Kassenmodul aktiviert ist) mit **Statera**.

- **Geschäftszweck / Satzungszweck:** `[z. B. Gastronomiebetrieb mit zwei Standorten / Gemeinnütziger Bildungsverein e.V. / Agentur]`
- **Aktiviertes Statera-Profil:** `[z. B. hospitality-de / ngo-verein-de / agency-crm / minimal-books]`
- **Erfasste Vorsysteme und Schnittstellen:**
  - Hauptbuchhaltung, Rechnungsstellung (`XRechnung 3.0.2` / `ZUGFeRD 2.3`), Belegarchiv: **Statera Core Spine**
  - Bankdaten: `[CAMT.053 / MT940-Import oder lokaler AqBanking/Hibiscus-Bridge-Betrieb]`
  - Kasse (falls aktiv): `[Statera POS + Fiskaly Cloud TSE v2, BSI-Zertifizierungs-ID: ...]`
  - Steuerberatung: `[Übergabe per DATEV EXTF v700 DUO / GoBD Z3 / Mein ELSTER XML]`

### 1.2 Rechtliche Grundlagen
Die Einrichtung orientiert sich an `§§ 145–147 AO`, `§§ 238, 257 HGB`, `§ 14 UStG` (E-Rechnungspflicht im B2B-Bereich seit 01.01.2025 für den Empfang), `§ 146a AO` / `KassenSichV` (bei elektronischer Kassenführung), dem **Bürokratieentlastungsgesetz IV (BEG IV)** sowie dem BMF-Schreiben zu den **GoBD** (in der jeweils geltenden Fassung).

---

## Kapitel 2 — Berechtigungskonzept & Authentifizierung

### 2.1 Rollenmodell (Policy-gestützte Zugriffskontrolle)
Statera erzwingt Rollenrechte serverseitig über alle Oberflächen (Web-UI, REST-API, `/json/2/`, MCP). Schreibrechte sind streng nach dem Minimalprinzip getrennt:

| Statera-Rolle | Zuständige Personen (Muster) | Berechtigungen |
|---|---|---|
| **Owner (Inhaber / Vorstand)** | `[Name 1, Name 2]` | Vollzugriff, Festschreibung von Perioden, SEPA-Freigabe (mit Step-Up), Nutzer-Einladungen, Backup-/Wiederherstellung. |
| **Manager (Betriebsleitung)** | `[Name]` | Tagesgeschäft, Belegprüfung, optional auf einzelne Standorte (`allowed_venues`) begrenzt. |
| **TaxAdvisor (Steuerberatung)** | `[Kanzleikontakt]` | Lesezugriff auf Buchungsjournal, SuSa, Belegarchiv, `DATEV EXTF v700` & `GoBD Z3`-Exporte; kein Ändern festgeschriebener Buchungen. |
| **Betriebsprüfer (Z1-Rolle)** | `[Nur zeitlich befristet bei Prüfung]` | Strikter Nur-Lese-Zugriff auf den geprüften Mandanten und Zeitraum für den unmittelbaren Datenzugriff (Z1). |
| **HostDesk / KitchenKds / Staff** | `[Kassen-/Serviceteam]` | Ausschließlich operativer Zugriff (POS, Tischplan, KDS); kein Zugriff auf Buchhaltung, Bankdaten oder Exporte. |

### 2.2 Authentifizierung, Passkeys & Zwei-Faktor-Step-Up
- **Passkey-First (WebAuthn / FIDO2):** Neue Nutzer werden über zeitlich begrenzte Einmal-Einladungslinks (`statera auth invite --ttl-hours 48`) an ihre Hardware- oder Geräte-Passkeys gebunden.
- **Step-Up-Bestätigung:** Kritische Vorgänge (SEPA-Zahlungsfreigabe, Schlüsselexport, Konfigurationsänderungen) erfordern eine frische WebAuthn- oder TOTP-Bestätigung mit Replay-Schutz.
- **Ausscheiden von Mitarbeitenden:** Beim Ausscheiden wird der Zugang noch am selben Arbeitstag durch die Rolle `Owner` gesperrt; bestehende Audit-Einträge bleiben unverändert erhalten.

---

## Kapitel 3 — Geschäftsprozesse: Beleg-, Kassen- & DATEV-Ablauf

### 3.1 Rechnungseingang & Ersetzendes Scannen
1. **Elektronische Rechnungen (`XRechnung 3.0.2` / `ZUGFeRD 2.3` / PDF per E-Mail):**
   - Eingehende E-Rechnungen werden über die Import-Funktion (`POST /api/v3/accounting/einvoice-import`) unverändert im Originalformat im **GoBD-Belegarchiv** gespeichert.
   - Statera berechnet beim Eingang den `SHA3-256`-Prüfwert, ordnet das Dokument systematisch im Archivpfad zu und erzeugt einen **Buchungsentwurf** (Entwürfe lösen noch keine Festschreibung aus).
2. **Papierbelege (falls vorhanden):**
   - Papierbelege werden zeitnah (spätestens innerhalb von `[10 Werktagen]`) vollständig, lesbar und farbig gescannt, auf Vollständigkeit geprüft (Sichtkontrolle) und in das Belegarchiv hochgeladen.
   - `[Auswählen: Papieroriginale werden nach erfolgreicher Prüfung und Archivierung vernichtet / bis zum Ablauf der Aufbewahrungsfrist geordnet aufbewahrt.]`
   - Rechnungen mit hohem Wert oder behördliche Bescheide mit Original-Siegel verbleiben stets im Papieroriginal.

### 3.2 Rechnungsausgang, Festschreibung & Unveränderbarkeit
- Ausgangsrechnungen und Mahnungen (3-stufig nach DIN 5008 inkl. EPC-GiroCode-QR) erhalten eine lückenlose, fortlaufende Belegnummer.
- **Unveränderbarkeit:** Sobald ein Buchungssatz den Status `Posted` (festgeschrieben) erreicht, verhindern Datenbank-Trigger und verifizierte Buchungskerne jedes nachträgliche Ändern oder Löschen (`UPDATE`/`DELETE` gesperrt).
- **Korrekturen:** Fehlerhafte Buchungen werden ausschließlich über eine nachvollziehbare **Stornobuchung (`Reverse`)** mit Referenz auf den Ursprungsbeleg korrigiert.
- **Periodensperren (5-stufig monoton):** Sperrdaten (`fiscalyear`, `tax`, `sale`, `purchase`, `hard`) lassen sich ausschließlich vorwärts setzen; Rückdatierungen vor ein gesetztes Sperrdatum werden abgewiesen.

### 3.3 Kassenführung (nur falls Kassenmodul aktiv)
- Alle elektronischen Kassenvorgänge im Produktivmodus (`STATERA_FISCAL_MODE=de_prod`) erfordern eine zertifizierte Technische Sicherheitseinrichtung (z. B. Fiskaly Cloud TSE v2); unzertifizierte Test-TSEs werden im Produktivmodus automatisch abgewiesen.
- Tägliche Kassenabschlüsse (`Z-Abschlag`) erzeugen automatisch eine Kassenbuchung; negative Kassenbestände werden durch die eingebaute Kassenminusprüfung erkannt.
- Siehe ergänzend die [KassenSichV-, ELSTER- & DSFinV-K-Checkliste](KASSENSICHV-ELSTER-DSFINVK-CHECKLISTE.md).

### 3.4 Datenübergabe an die Steuerkanzlei (`DATEV EXTF v700` & `GoBD Z3`)
- Zum `[Monatsende / 5. Werktag des Folgemonats]` wird der geprüfte Zeitraum festgeschrieben und der 38-Spalten-Buchungsstapel (`DATEV EXTF v700`, `v13`, inkl. Spalte 20 `Beleglink`, Spalten 21–22 `Statera-Archiv` und Spalten 37–38 `KOST1`/`KOST2`) exportiert.
- Vor jeder Ausgabe prüft Stateras eingebauter DATEV-Linter Header, Dezimalkomma, Soll/Haben-Kennzeichen, Währung und Ausschluss unzulässiger Selbstbuchungen (`Konto == Gegenkonto`).
- Für Betriebsprüfungen steht der vollständige **GoBD-Z3-Export** (`gdpdu-01-08-2002.dtd`, `index.xml`, Kontenplan, Journal, Buchungszeilen) per Knopfdruck oder CLI (`statera ledger gobd-export`) zur Verfügung.

---

## Kapitel 4 — Datensicherheit, Protokollierung & Aufbewahrungsfristen

### 4.1 Manipulationssichere Audit-Kette & Selbstprüfung
- Jede buchungsrelevante Zustandsänderung wird in einer fortlaufenden, kryptographisch signierten `SHA3-256`-Audit-Kette protokolliert (externer Signaturschlüssel mit Rechten `0600`).
- Die Integrität der gesamten Datenbank (Audit-Kette, Summen- und Salden-Gleichheit, Signaturschlüssel) wird regelmäßig per `statera verify --json` überprüft und im Betriebsprotokoll dokumentiert.

### 4.2 Aufbewahrungsfristen nach `§ 147 AO` / `§ 257 HGB` (Stand BEG IV)
Statera führt die aktuellen gesetzlichen Aufbewahrungsfristen in seinem signierten Regelwerk (`rules/de-statutory.toml`) mit:

| Dokumentenklasse | Gesetzliche Frist (BEG IV) | Umsetzung in Statera |
|---|---|---|
| **Jahresabschlüsse, Eröffnungsbilanzen, Handelsbücher, Verfahrensdokumentation** | **10 Jahre** | Löschsperre im Belegarchiv & Langzeit-Backups |
| **Buchungsbelege (Rechnungen, Kontoauszüge, Kassenbelege)** | **8 Jahre** *(seit BEG IV verkürzt von 10 auf 8 Jahre; Hinweis: bei laufenden Prüfungen oder Vorsteuerberichtigung `§ 15a UStG` ggf. länger)* | Mindestaufbewahrung im GoBD-Belegarchiv (`buchungsbelege_years = 8`) |
| **Handels- und Geschäftsbriefe** | **6 Jahre** | Archivierung in Calm Mail / Dokumentenarchiv (`geschaeftsbriefe_years = 6`) |

*Die Frist beginnt jeweils mit dem Schluss des Kalenderjahres, in dem der letzte Eintrag vorgenommen oder der Beleg entstanden ist.*

### 4.3 Datensicherung & Wiederherstellungstest (Disaster Recovery)
- **Tägliche verschlüsselte Online-Sicherung:** `statera backup --out <ziel> --recipient <public-key> --verify-restore` erstellt eine konsistente SQLite-WAL-Sicherung (ohne Betriebsunterbrechung), verschlüsselt sie mit `age` und prüft sofort durch automatische Test-Entschlüsselung + `verify_all()`, dass die Sicherung lesbar und integer ist.
- **3-2-1-Regel:** `[Beschreibung der Speicherorte, z. B. lokaler Server + verschlüsselte Offsite-Storage-Box in Deutschland, Rechenzentrumstandort: ...]`
- **Schlüsseltrennung:** Der Wiederherstellungsschlüssel wird physisch getrennt vom Backup-Speicher aufbewahrt (`[Tresor / Passwortmanager der Geschäftsführung]`).
- **Quartalsweiser Wiederherstellungstest:** Mindestens einmal pro Quartal wird eine vollständige Wiederherstellung auf einem Testsystem durchgeführt und protokolliert.

---

## Kapitel 5 — Technisches Systemumfeld & Hosting

| Komponente | Konfiguration im Betrieb |
|---|---|
| **Betriebsart** | `[Eigener Linux-Server / Rootless Docker/Podman Container / Rechenzentrums-VM]` |
| **Serverstandort (EU/DE)** | `[Rechenzentrum / Anbieter, z. B. Deutschland / eigenes Büro-NAS]` |
| **Datenbank** | `[SQLite WAL in /storage/statera.db (UID 1000:1000) / optional PostgreSQL 16 SERIALIZABLE]` |
| **Transportverschlüsselung** | Obligatorisches HTTPS (TLS 1.3) über `[Caddy / Nginx / Traefik / Tailscale Serve]` mit gesetzter `STATERA_PUBLIC_URL` |
| **Container-Härtung** | `FROM scratch` (keine Shell, kein Paketmanager, Non-Root `1000:1000`, `read_only: true`, `cap_drop: ALL`) |
| **Update-Prozess** | Änderungen und Updates erfolgen geplant nach vorherigem verschlüsseltem Backup; wesentliche Prozessänderungen werden in einer neuen Version dieser Verfahrensdokumentation fortgeschrieben. |

---

## Änderungshistorie & Freigabe

| Version | Datum | Änderungsgrund | Freigegeben durch |
|---|---|---|---|
| `v1.0` | `[TT.MM.JJJJ]` | Erstfassung zur Inbetriebnahme von Statera `v0.16.0` | `[Name, Unterschrift]` |
