# Statera — Deutsches Steuerberater-, Vereins- & Hochschul-Prüfpaket

Dieses Prüfpaket richtet sich direkt an **Steuerkanzleien**, **Gastronomie- und Mittelstandsbetriebe**, **gemeinnützige Vereine (`e.V.`)** sowie **Datenschutzbeauftragte und Personalräte an deutschen Hochschulen**. Alle Vorlagen sind frei anpassbar (`MIT OR Apache-2.0`) und spiegeln den überprüfbaren technischen Stand von Statera `v0.16.0` wider.

> **Rechtlicher Hinweis (`§ 5 UWG`):** Statera ist **technisch ausgelegt zur Unterstützung einer GoBD-konformen Buchführung** (Unveränderbarkeit festgeschriebener Buchungen, lückenlose Protokollierung, Z1/Z3-Export, BStBK/AWV-Muster-Verfahrensdokumentation). Eine Software allein kann rechtlich nicht „GoBD-konform“ sein — entscheidend ist das Zusammenspiel aus Software, dokumentierten betrieblichen Prozessen und ordnungsgemäßem Betrieb. Diese Vorlagen ersetzen keine individuelle Rechts- oder Steuerberatung.

---

## Inhalt des Prüfpakets

| Dokument | Zielgruppe | Zweck |
|---|---|---|
| [MUSTER-VERFAHRENSDOKUMENTATION.md](MUSTER-VERFAHRENSDOKUMENTATION.md) | Steuerberater, Geschäftsführung, Vereinsvorstand | Bearbeitbare 5-Kapitel-Verfahrensdokumentation in BStBK/AWV-Struktur (Allgemeines, Berechtigungskonzept/Passkeys, Beleg-/Kassen-/DATEV-Prozess, Datensicherheit & 8-/10-Jahres-Aufbewahrung nach `§ 147 AO` / BEG IV, Hosting). |
| [DATEV-EXTF-MUSTEREXPORT.md](DATEV-EXTF-MUSTEREXPORT.md) | Steuerkanzlei / Buchhaltung | Dokumentation des 38-Spalten `DATEV EXTF v700` (`v13`) DUO-Exports inkl. `Beleglink`, `KOST1`/`KOST2`, BU-Schlüssel-Logik und Prüfanleitung. |
| [EXTF_Buchungsstapel_SKR03_Muster.csv](EXTF_Buchungsstapel_SKR03_Muster.csv) | Steuerkanzlei (DATEV-Testmandant) | Validierte Windows-1252-Musterdatei (`SKR03`, Header `v700`, Formatkategorie `21`, Semikolon `;`, Dezimalkomma `,`, `TTMM`) für den direkten Probeimport in DATEV Kanzlei-Rechnungswesen. |
| [KASSENSICHV-ELSTER-DSFINVK-CHECKLISTE.md](KASSENSICHV-ELSTER-DSFINVK-CHECKLISTE.md) | Gastronomie, Einzelhandel, Kassenverantwortliche | Praxis-Checkliste zu `§ 146a Abs. 4 AO` ELSTER-Kassenmeldepflicht (Bruttomethode / 1-Monats-Frist), BSI-TSE-Zertifizierungs-IDs, `DSFinV-K 2.3`-Export und 7 %/19 %-Umsatzsteuer in der Gastronomie. |
| [DSGVO-AVV-TOMS-VVV-VORLAGE.md](DSGVO-AVV-TOMS-VVV-VORLAGE.md) | Unternehmen, Vereine (`e.V.`), IT-Dienstleister | Erklärung des AVV-freien Eigenbetriebs (Self-Hosting), Muster-AVV (Art. 28 DSGVO) für externe Hoster/Agenturen, Verzeichnis von Verarbeitungstätigkeiten (Art. 30) und TOMs (Art. 32). |
| [HOCHSCHULE-DSB-KURZPROFIL.md](HOCHSCHULE-DSB-KURZPROFIL.md) | Hochschul-DSB, Personalrat, Lehrstühle & Labore | 2-seitiges Kurzprofil für Forschungsinstitute: DFG Gute Wissenschaftliche Praxis, FAIR-Forschungsdaten, 100 % On-Premise im Rechenzentrum, OIDC/SSO-Ausrichtung und keine Leistungs-/Verhaltenskontrolle. |

---

## Schnellprüfung für Steuerkanzleien (5 Minuten)

1. **Testdatei importieren:** Laden Sie [`EXTF_Buchungsstapel_SKR03_Muster.csv`](EXTF_Buchungsstapel_SKR03_Muster.csv) in einen DATEV-Testmandanten (`SKR03`, Wirtschaftsjahr `2026`, 4-stellige Sachkonten) und prüfen Sie die Buchungssätze inkl. `Beleglink` und `KOST1`.
2. **Kontenrahmen prüfen:** Statera unterstützt nativ `SKR03`, `SKR04`, `SKR42` (4-Sphären-Gemeinnützigkeit für `e.V.` / `gGmbH`) und `Drittmittel` (Hochschulen/Lehrstühle).
3. **GoBD-Z3 & Read-Only-Prüferrolle:** Für Betriebsprüfungen stellt Statera einen schreibgeschützten Prüferzugang (`Betriebsprüfer`) sowie einen `GoBD Z3` IDEA-Export (`gdpdu-01-08-2002.dtd` + `index.xml` + CSV-Tabellen) bereit.
4. **E-Rechnung (`§ 14 UStG`):** Eingangs- und Ausgangsrechnungen in `XRechnung 3.0.2` und `ZUGFeRD 2.3` werden nativ geparst, im Belegarchiv unveränderbar abgelegt und als Buchungsentwurf vorgeschlagen.
5. **Verfahrensdokumentation anpassen:** Füllen Sie die Platzhalter `[...]` in [`MUSTER-VERFAHRENSDOKUMENTATION.md`](MUSTER-VERFAHRENSDOKUMENTATION.md) gemeinsam mit dem Mandanten aus und archivieren Sie die freigegebene Version im Statera-Belegarchiv.
