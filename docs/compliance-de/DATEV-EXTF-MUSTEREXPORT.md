# DATEV EXTF v700 Musterexport (38 Spalten · DUO-Beleglink · KOST1/KOST2)

Statera erzeugt nativ einen **DATEV-Format-Buchungsstapel (`EXTF`, Version `700`, Formatkategorie `21`, Formatversion `13`)** in der 38-Spalten-Ausprägung für **DATEV Kanzlei-Rechnungswesen** und **DATEV Unternehmen online (`DUO`)**.

Eine sofort importierbare **Windows-1252-Testdatei (`SKR03`)** liegt direkt neben dieser Dokumentation:
- **[`EXTF_Buchungsstapel_SKR03_Muster.csv`](EXTF_Buchungsstapel_SKR03_Muster.csv)**

> **Hinweis (`§ 5 UWG`):** Statera ist technisch ausgelegt zur Unterstützung einer GoBD-konformen Buchführung (Unveränderbarkeit, lückenlose Protokollierung, Z1/Z3-Export, BStBK/AWV-Muster-Verfahrensdokumentation). Bitte testen Sie den Import vor dem produktiven Monatswechsel einmalig in einem DATEV-Testmandanten Ihrer Steuerkanzlei.

---

## 1. Technische Spezifikation der Exportdatei

| Merkmal | Wert in Statera (`v0.16.0`) |
|---|---|
| **Zeichensatz & Zeilenende** | Windows-1252 (`ANSI` / `CP1252`) mit `CRLF` (`\r\n`) für reibungslose deutsche Umlaute (`ä`, `ö`, `ü`, `ß`) in DATEV |
| **Trennzeichen** | Semikolon `;` (Textfelder in doppelten Anführungszeichen `"..."`) |
| **Dezimaltrennzeichen** | Komma `,` (z. B. `1190,00` — ohne Tausenderpunkt) |
| **Header-Zeile 1** | 31 Felder: `"EXTF";700;21;"Buchungsstapel";13;<Zeitstempel>;;"ST";"Statera";"";<BeraterNr>;<MandantenNr>;<WJBeginn>;4;<DatumVon>;<DatumBis>;"<Mandant>";"ST";1;0;0;"EUR";;;;;"<SKR>";;;;"Statera"` |
| **Unterstützte Kontenrahmen** | `"03"` (`SKR03`), `"04"` (`SKR04`), `"42"` (`SKR42` für gemeinnützige Vereine `e.V.`) |
| **Belegdatum (Spalte 10)** | 4-stelliges DATEV-Format `TTMM` (z. B. `1501` für den 15. Januar) |
| **Selbstbuchungs-Schutz** | Der eingebaute Linter (`lint_datev_extf_csv`) blockiert jede Zeile mit `Konto == Gegenkonto`, fehlendem Dezimalkomma oder ungültigem `S`/`H`-Kennzeichen. |
| **Excel-Formelschutz** | Buchungstexte, die mit `=`, `+`, `-` oder `@` beginnen, werden sicher entschärft, damit beim Öffnen in Tabellenkalkulationen keine Formelausführung entsteht. |

---

## 2. Belegte Schlüsselspalten (38-Spalten-Format)

| Spalte | DATEV-Feldname | Inhalt aus Statera |
|---:|---|---|
| 1 | `Umsatz (ohne Soll/Haben-Kz)` | Positiver Betrag in Euro mit Komma (`1190,00`) |
| 2 | `Soll/Haben-Kennzeichen` | `S` (Soll) oder `H` (Haben) bezogen auf das Konto in Spalte 7 |
| 3 | `WKZ Umsatz` | `EUR` |
| 7 | `Konto` | Sachkonto oder Personen-/Kreditorenkonto (4-stellig bei Standard-SKR) |
| 8 | `Gegenkonto (ohne BU-Schluessel)` | Gegenkonto (bei Splitbuchungen automatisches Verrechnungskonto `1590` in SKR03 bzw. `1370` in SKR04) |
| 9 | `BU-Schluessel` | `40` (Aufhebung der Automatikfunktion), sobald ein DATEV-Automatikkonto bereits mit getrennt gebuchter USt/VSt exportiert wird |
| 10 | `Belegdatum` | `TTMM` |
| 11 | `Belegfeld 1` | Rechnungs- bzw. Belegnummer (max. 36 Zeichen) |
| 14 | `Buchungstext` | Klarer Geschäftsvorfall (max. 60 Zeichen) |
| 20 | `Beleglink` | Deterministische RFC-4122-UUID im DATEV-DUO-Format `BEDI "<uuid>"` für die direkte Belegverknüpfung |
| 21 | `Beleginfo - Art 1` | `"Statera-Archiv"` |
| 22 | `Beleginfo - Inhalt 1` | Kanonischer relativer Pfad des unveränderbaren Originalbelegs im GoBD-Belegarchiv |
| 37 | `KOST1 - Kostenstelle` | Standort- oder Projekt-Kostenstelle (max. 8 Zeichen, z. B. `"HAUPT"`, `"HALLE1"`) |
| 38 | `KOST2 - Kostenstelle` | Optionale sekundäre Kostenträger-Zuordnung (max. 8 Zeichen) |

---

## 3. Inhalt der Musterdatei (`EXTF_Buchungsstapel_SKR03_Muster.csv`)

Die Testdatei enthält **6 realistische Geschäftsvorfälle (`SKR03`, Wirtschaftsjahr `2026`)**, die typische Prüfpunkte einer deutschen Kanzlei abdecken:

1. **Ausgangsrechnung 19 % USt (B2B-Dienstleistung):** Netto `1.000,00 €` auf `8400` (`BU 40`) + `190,00 €` USt auf `1776` gegen Forderung `1400`.
2. **Gastronomie-Tageskasse 7 % Speisen (`§ 12 Abs. 2 Nr. 15 UStG` ab 2026):** Netto `400,00 €` auf `8300` (`BU 40`) + `28,00 €` USt auf `1771` gegen Kasse `1000`.
3. **Eingangsrechnung Büromaterial 19 % VSt:** Netto `120,00 €` auf `4930` + `22,80 €` VSt auf `1576` gegen Verbindlichkeiten `1600`, inkl. `Beleglink`, `Statera-Archiv`-Pfad und `KOST1 = "VERWALT"`.
4. **Geschäftliche Bewirtung (70 % abzugsfähig / 30 % nicht abzugsfähig, 19 % VSt):** `70,00 €` auf `4650` + `30,00 €` auf `4654` + `19,00 €` VSt auf `1576` gegen Bank `1200`.
5. **Mehrzweckgutschein (`§ 3 Abs. 15 UStG`, umsatzsteuerneutral bei Ausgabe):** `100,00 €` Bank `1200` an Gutscheinverbindlichkeit `1718` (in Statera konfigurierbar auf `1718`/`1796` bei SKR03 bzw. `3272` bei SKR04/SKR42).
6. **Zahlungseingang Debitorenrechnung per Bank:** `1.190,00 €` Bank `1200` an Forderungen `1400`.

---

## 4. Export aus einer laufenden Statera-Instanz

```bash
# Direkt per CLI (SKR entsprechend Mandanteneinstellung)
statera --db ./company.db ledger datev-export --out ./EXTF_Buchungsstapel_2026_01.csv

# Vollständiges Steuerberater-Paket (DATEV CSV + GoBD Z3 + Verfahrensdokumentation)
statera --db ./company.db ledger gobd-export --out-dir ./gobd-z3-2026
```

In der Web-Oberfläche findet Ihre Kanzlei denselben Export unter **Buchhaltung → Steuer & DATEV** (auch mit schreibgeschützter Rolle `TaxAdvisor`).
