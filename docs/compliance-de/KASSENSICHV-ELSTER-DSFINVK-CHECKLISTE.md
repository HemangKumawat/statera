# Checkliste: KassenSichV, ELSTER-Kassenmeldung (`§ 146a Abs. 4 AO`) & DSFinV-K

Diese praxisnahe Checkliste unterstützt Gastronomie-, Veranstaltungs- und Einzelhandelsbetriebe bei der ordnungsgemäßen Einrichtung und dem laufenden Betrieb des Statera-Kassenmoduls (`hospitality-pos`).

> **Rechtlicher Hinweis (`§ 5 UWG`):** Statera ist technisch ausgelegt zur Unterstützung einer GoBD-konformen Buchführung (Unveränderbarkeit, lückenlose Protokollierung, Z1/Z3-Export, BStBK/AWV-Muster-Verfahrensdokumentation). Die steuerliche Meldepflicht nach `§ 146a Abs. 4 AO` liegt beim Steuerpflichtigen bzw. dessen Steuerberatung.

---

## 1. Produktivmodus & Zertifizierte TSE (`§ 146a AO` / `KassenSichV`)

- [ ] **Produktivmodus aktiv:** Umgebungsvariable `STATERA_FISCAL_MODE=de_prod` gesetzt (Standardwert im Container).
  - *Technischer Schutz:* Im Modus `de_prod` verweigert Statera automatisch den Kassenbetrieb mit unzertifizierten Test- oder Entwicklungs-TSEs.
- [ ] **Zertifizierte TSE angebunden:** Fiskaly Cloud TSE v2 eingerichtet (oder angebundene BSI-zertifizierte lokale TSE mit gültiger BSI-Zertifizierungs-ID).
- [ ] **BSI-Zertifizierungs-ID hinterlegt:** Die offizielle BSI-Zertifizierungsnummer (z. B. `BSI-K-TR-...`) ist im Kassenregister (`config_json.bsi_cert_id`) echt gepflegt — Statera erfindet niemals Platzhalter-IDs.
- [ ] **Belegausgabepflicht erfüllt (`§ 146a Abs. 2 AO`):** Jeder Kassiervorgang enthält Transaktionsnummer, Seriennummer der TSE, Signaturzähler, Beginn/Ende des Vorgangs, Prüfwert und QR-Code (Papier oder digitaler Beleg).

---

## 2. ELSTER-Kassenmeldepflicht (`§ 146a Abs. 4 AO` · Bruttomethode)

Seit dem **01.01.2025** steht das elektronische Meldeverfahren über *Mein ELSTER* / ERiC bereit; seit dem **01.07.2025** gilt die gesetzliche **1-Monats-Frist (30 Tage)** für jede neue Meldung:

| Ereignis | Frist | Wichtiger Hinweis (*Bruttomethode*) |
|---|---|---|
| Anschaffung / Inbetriebnahme einer neuen Kasse | **1 Monat** nach Anschaffung | Immer **alle** aktiven elektronischen Aufzeichnungssysteme der jeweiligen **Betriebsstätte** gemeinsam melden (*Bruttomethode*). |
| TSE-Wechsel (Ablauf Zertifikat / Defekt) | **1 Monat** nach Wechsel | Neue TSE-Seriennummer und BSI-Zertifizierungs-ID für die betroffene Kasse nachmelden. |
| Außerbetriebnahme / Verkauf / Stilllegung | **1 Monat** nach Außerbetriebnahme | Grund der Außerbetriebnahme in der Meldung angeben; letzte Kassenabschlüsse + DSFinV-K vorher archivieren! |

### Umsetzung in Statera
1. Prüfen Sie unter **POS / Kasse → Kassenmeldung (§ 146a Abs. 4 AO)** die Ampel aller registrierten Kassen (`PendingWithinWindow`, fristgerecht gemeldet, überfällig).
2. Exportieren Sie die vorbereitete Bruttomethode-XML-Meldung für Ihre Betriebsstätte.
3. Übermitteln Sie die Meldung entweder:
   - direkt im Portal **Mein ELSTER** (*Mitteilung über elektronische Aufzeichnungssysteme nach § 146a Abs. 4 AO*), oder
   - über den optionalen lokalen ERiC-Sidecar (`deploy/bridges/eric_sidecar.py`) bzw. Ihre Steuerkanzlei.
4. Tragen Sie das **ELSTER-Transferticket** und das Meldedatum in Statera ein — damit dokumentiert das System lückenlos die Fristeinhaltung.

---

## 3. Umsatzsteuer-Aufteilung in der Gastronomie (ab `01.01.2026`)

Statera pflegt die gesetzlichen Steuersätze datumsgenau im signierten Regelwerk (`rules/de-statutory.toml`):

| Leistung | Steuersatz ab `01.01.2026` | Rechtsgrundlage |
|---|---|---|
| **Speisen im Restaurant (Dine-In)** | **7 %** | `§ 12 Abs. 2 Nr. 15 UStG` (dauerhafte Senkung ab 2026) |
| **Speisen zum Mitnehmen / Lieferung** | **7 %** | `§ 12 Abs. 2 Nr. 15 UStG` |
| **Getränke (alkoholisch & alkoholfrei)** | **19 %** | `§ 12 Abs. 1 UStG` (Ausnahme z. B. Milchmischgetränke nach Artikelstamm) |
| **Kombi-Menüs (Speise + Getränk)** | Aufteilung nach Einzelverkaufspreis bzw. hinterlegtem Anteil | In Statera pro Menüartikel transparent trennbar |

- [ ] Prüfen Sie Ihren Artikelstamm vor dem Jahreswechsel auf korrekte Zuordnung von Speisen (`7 %`) und Getränken (`19 %`).
- [ ] Prüfen Sie Gutscheine: **Einzweckgutschein** (`§ 3 Abs. 14 UStG`, USt bei Ausgabe) vs. **Mehrzweckgutschein** (`§ 3 Abs. 15 UStG`, steuerneutral auf Konto `1718`/`1796` bei SKR03 bzw. `3272` bei SKR04/SKR42, USt erst bei Einlösung).

---

## 4. Kassen-Nachschau (`§ 146b AO`) & `DSFinV-K 2.3`-Export

Bei einer unangekündigten **Kassen-Nachschau** durch das Finanzamt müssen aktuelle Kassen- und TSE-Daten unverzüglich im Format **DSFinV-K** vorgelegt werden können:

```bash
# Sofortiger DSFinV-K-Export für Betriebsprüfung oder Kassen-Nachschau
statera --db ./company.db pos dsfinvk-export --out-dir ./dsfinvk-export --company 1
```

### Sofort-Checkliste für das Personal vor Ort
- [ ] Wer darf bei einer Kassen-Nachschau den **Kassensturz** begleiten und den Export ziehen? (`[Name Betriebsleitung / Stellvertretung]`)
- [ ] Liegt die aktuelle **[Verfahrensdokumentation](MUSTER-VERFAHRENSDOKUMENTATION.md)** (inkl. Bedienungsanleitung, Programmierprotokoll der Artikel-/Steueränderungen und TSE-Seriennummer) griffbereit?
- [ ] Werden tägliche **Z-Abschläge** vollständig abgeschlossen und gezählte Kassenbestände dokumentiert (keine Kassenminusbestände)?
- [ ] Sind **Stornos**, **Privatentnahmen**, **Privateinlagen** und **Trinkgelder** über die vorgesehenen Kassenfunktionen getrennt erfasst?
- [ ] Werden die `DSFinV-K`-Exporte und TSE-Archive zusammen mit dem verschlüsselten Statera-Backup mindestens **8 Jahre** (Buchungsbelege) bzw. **10 Jahre** (Kassenbücher/Aufzeichnungen) nach `§ 147 AO` revisionssicher aufbewahrt?
