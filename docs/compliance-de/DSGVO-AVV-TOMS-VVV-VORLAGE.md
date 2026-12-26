# DSGVO-Vorlagenpaket: Eigenbetrieb (kein AVV), Muster-AVV (Art. 28), VvV (Art. 30) & TOMs (Art. 32)

Dieses Dokument unterstützt deutsche Unternehmen, gemeinnützige Vereine (`e.V.`) und IT-Dienstleister bei der datenschutzrechtlichen Dokumentation von Statera nach der **EU-Datenschutz-Grundverordnung (DSGVO)** und dem **BDSG**.

> **Hinweis:** Diese Vorlage ist eine technische und organisatorische Arbeitshilfe — keine Rechtsberatung. Bitte lassen Sie alle ausgefüllten Dokumente durch Ihren Datenschutzbeauftragten oder Rechtsbeistand prüfen.

---

## 1. Der entscheidende Vorteil beim Self-Hosting: Kein AVV mit Statera erforderlich

Bei Cloud-SaaS-Anbietern müssen Unternehmen und Vereine einen Auftragsverarbeitungsvertrag (AVV nach Art. 28 DSGVO), Unterauftragsverarbeiter-Listen und häufig Drittlandtransfers (EU–US Data Privacy Framework / SCCs) prüfen und verwalten.

**Beim Eigenbetrieb (Self-Hosting) von Statera entfällt all dies gegenüber den Statera-Entwicklern:**
- Statera läuft als einzelne lokale Binärdatei auf Ihrer eigenen Hardware oder Ihrem eigenen gemieteten Server.
- Statera enthält **keine Telemetrie**, **kein Tracking** und **keine Pflicht-Cloud**.
- Die Statera-Maintainer haben zu keinem Zeitpunkt Zugriff auf Ihre Datenbank, Ihre Belege oder personenbezogene Daten Ihrer Kunden, Mitglieder oder Mitarbeitenden.
- **Ergebnis:** Zwischen Ihnen und dem Statera-Projekt besteht **keine Auftragsverarbeitung nach Art. 28 DSGVO**. Ein AVV wird ausschließlich mit dem von Ihnen gewählten Infrastruktur-Hoster (z. B. deutsches Rechenzentrum) oder einem externen IT-Betreuer benötigt, falls Sie Statera nicht auf eigener Hardware betreiben.

---

## 2. Kurz-Muster: Auftragsverarbeitungsvertrag (Art. 28 DSGVO) — Nur für Agenturen / externe Hoster

*Verwenden Sie diesen Abschnitt nur, wenn ein externer IT-Dienstleister oder eine Agentur eine Statera-Instanz im Auftrag eines Kunden oder Vereins betreibt.*

| Regelungsgegenstand | Festlegung (Muster) |
|---|---|
| **Verantwortlicher (Auftraggeber)** | `[Name der Organisation / des Vereins, Anschrift]` |
| **Auftragsverarbeiter (Auftragnehmer)** | `[Name des IT-Dienstleisters / Hosters, Anschrift]` |
| **Gegenstand & Dauer** | Technischer Betrieb, Sicherung und Wartung der selbst gehosteten Instanz `Statera v0.16.0` für die Dauer des Hauptvertrags. |
| **Art & Zweck der Verarbeitung** | Bereitstellung von Buchhaltung, Belegarchiv, Mitglieder-/Kontaktverwaltung, Kurs-/Veranstaltungsorganisation und Kommunikation im Auftrag des Verantwortlichen. |
| **Art der personenbezogenen Daten** | Stammdaten (Name, Anschrift), Kontaktdaten (E-Mail, Telefon), Zahlungs-/IBAN-Daten, Vertrags-/Spenden-/Belegdaten, Kommunikationsverläufe, Protokolldaten (Audit-Log). *(Besondere Kategorien nach Art. 9 DSGVO nur bei ausdrücklicher Freigabe, z. B. Allergiehinweise in der Gastronomie oder Gesundheitskurs-Teilnahmen nach § 20 SGB V.)* |
| **Kreis der Betroffenen** | Kunden, Gäste, Lieferanten, Vereinsmitglieder, Spender, Kursteilnehmende, Mitarbeitende, Ehrenamtliche. |
| **Verarbeitungsort** | Ausschließlich in Rechenzentren innerhalb der EU / des EWR (`[Land / Rechenzentrum eintragen]`). |
| **Weisungsbindung & Vertraulichkeit** | Verarbeitung ausschließlich auf dokumentierte Weisung des Verantwortlichen (Art. 28 Abs. 3 lit. a DSGVO); alle eingesetzten Personen sind auf Vertraulichkeit verpflichtet. |
| **Löschung & Rückgabe bei Vertragsende** | Vollständige Übergabe der SQLite-Datenbank, des Belegarchivs und aller Exporte (`DATEV`, `GoBD Z3`, `CSV`/`XLSX`), gefolgt von nachweisbarer Löschung aller Kopien beim Auftragnehmer (vorbehaltlich gesetzlicher Pflichten). |
| **Unterauftragsverarbeiter** | `[z. B. Rechenzentrumsanbieter XY GmbH, Deutschland — oder: Keine]` |

---

## 3. Verzeichnis von Verarbeitungstätigkeiten (VvV nach Art. 30 DSGVO)

| # | Verarbeitungstätigkeit | Zweck & Rechtsgrundlage | Betroffene & Datenkategorien | Empfänger | Lösch- / Aufbewahrungsfrist |
|---|---|---|---|---|---|
| 1 | **Buchhaltung, Rechnungen & Belegarchiv** | Erfüllung gesetzlicher Buchführungspflichten (`Art. 6 Abs. 1 lit. c DSGVO` i. V. m. `§ 147 AO`, `§ 257 HGB`) | Kunden, Lieferanten, Spender (Stamm-, Rechnungs-, Zahlungsdaten) | Steuerkanzlei, Finanzamt (bei Prüfung), Bank | 8 Jahre (Buchungsbelege) / 10 Jahre (Abschlüsse) nach BEG IV |
| 2 | **CRM, Anfragen & Reservierungen** | Vertragsanbahnung & -durchführung (`Art. 6 Abs. 1 lit. b DSGVO`) | Interessenten, Gäste, Mitglieder (Name, Kontakt, Buchungshistorie) | Intern (rollenbasiert); kein Verkauf an Dritte | Nach Wegfall des Zwecks bzw. Ablauf gesetzlicher Fristen |
| 3 | **Newsletter, Kampagnen & Einwilligungen** | Direktwerbung nur nach nachweisbarem Double-Opt-In (`Art. 6 Abs. 1 lit. a DSGVO`, `§ 7 UWG`) | Kontakte mit dokumentierter Einwilligung; permanente Sperrliste (`DND`) | Eigener Mailserver / konfigurierter SMTP-OAuth-Provider | Bis zum Widerruf; Sperrvermerk (`DND`) verbleibt als Nachweis |
| 4 | **Vereinsverwaltung, Spenden & Ehrenamt (`e.V.`)** | Mitgliedschaft, `§ 10b EStG`-Zuwendungsbestätigungen, `§ 3 Nr. 26a`-Pauschalen (`Art. 6 Abs. 1 lit. b, c DSGVO`) | Mitglieder, Spender, Ehrenamtliche | Finanzamt (bei Nachweis), Vorstand, Kassenwart | 10 Jahre für Zuwendungsbestätigungen (`§ 50 EStDV`); freiwillige Profile 12 Monate nach Austritt |
| 5 | **Dienstplanung & Zeiterfassung** | Beschäftigungsverhältnis & Arbeitszeitdokumentation (`§ 26 BDSG`, `ArbZG`, `MiLoG`) | Mitarbeitende, Minijobber, HiWis | Lohnbüro (`DATEV LODAS`), Sozialversicherungsträger | 2 Jahre (Mindestlohn-Arbeitszeitnachweis) / 6–10 Jahre (Lohnkonten) |

---

## 4. Technische und Organisatorische Maßnahmen (TOMs nach Art. 32 DSGVO)

Diese Übersicht beschreibt die in Statera `v0.16.0` technisch vorhandenen Schutzmaßnahmen (zu ergänzen um Ihre lokalen physischen Gebäudeschutzmaßnahmen):

### 4.1 Vertraulichkeit (Art. 32 Abs. 1 lit. b DSGVO)
- **Zugangskontrolle:** Passkey-basierte Authentifizierung (WebAuthn / FIDO2), optionale TOTP-Zwei-Faktor-Bestätigung (Step-Up) für sensible Aktionen, gehashte Secrets (`Argon2id`) und Dateiberechtigungen `0600` für Schlüsseldateien.
- **Zugriffskontrolle:** Rollenbasiertes Berechtigungskonzept (`Owner`, `Manager`, `TaxAdvisor`, `Betriebsprüfer`, `HostDesk`, `KitchenKds`), standortbezogene Datenfilter (`allowed_venues`), serverseitige Sperrung deaktivierter Module über alle APIs und MCP.
- **Transportverschlüsselung:** Obligatorisches HTTPS / TLS 1.3 (mit moderner hybrider Schlüsselaushandlung) sowie strikte CSRF- und Origin-Prüfung (`STATERA_PUBLIC_URL`, `STATERA_ALLOWED_ORIGINS`).
- **Trennungskontrolle:** Strikte Mandantentrennung (`company_id`) in allen Abfragen und Exporteinschränkungen; Erweiterungspakete sind auf isolierte `x_*`-Objekte beschränkt.

### 4.2 Integrität (Art. 32 Abs. 1 lit. b DSGVO)
- **Eingabekontrolle:** Kryptographisch signierte, fortlaufende `SHA3-256`-Audit-Kette für buchungs- und sicherheitsrelevante Ereignisse; festgeschriebene Buchungen sind unveränderbar (nur Storno per Gegenbuchung).
- **Weitergabekontrolle:** Ausgehende HTTP-Anfragen unterliegen einer DNS-gepinnten SSRF-Schutzschicht; optionale lokale Brücken (`aqbanking_bridge.py`, `eric_sidecar.py`) binden standardmäßig nur auf `127.0.0.1` und prüfen `HMAC-SHA256`-Signaturen.
- **Speichersicherheit & minimale Angriffsfläche:** `#![forbid(unsafe_code)]` Rust-Codebasis, `FROM scratch`-Container ohne Shell oder Paketmanager (Non-Root `1000:1000`, `read_only: true`, `cap_drop: ALL`, Trivy 0-CVE-Prüfung vor jedem Release).

### 4.3 Verfügbarkeit & Belastbarkeit (Art. 32 Abs. 1 lit. b, c DSGVO)
- **Verschlüsselte Backups:** Konsistente Online-SQLite-WAL-Snapshots, hybrid verschlüsselt mit `age`, getrennt gelagerte Schlüssel.
- **Automatisierte Wiederherstellungsprüfung:** `statera backup --verify-restore` entschlüsselt und validiert jede Sicherung sofort automatisch.
- **Offline-Schreibschutz:** Der Browser-Client erkennt Verbindungsabbrüche und verhindert unkontrollierte Doppelbuchungen.

### 4.4 Betroffenenrechte & Datenschutz durch Technikgestaltung (Art. 15–21, 25 DSGVO)
- **Datensparsamkeit:** 30 Module standardmäßig deaktiviert — aktiviert wird nur, was die Organisation tatsächlich braucht.
- **Auskunft & Datenportabilität:** Vollständiger Export in offenen Standardformaten (`CSV`, `XLSX`, `PDF`, `DATEV`, `GoBD Z3`, `SQLite`).
- **Löschkonzept vs. Aufbewahrungspflicht:** Statera trennt löschbare personenbezogene Marketing-/Kontaktdaten (mit permanentem `DND`-Sperrvermerk und Nachweisprotokoll) sauber von gesetzlich aufbewahrungspflichtigen Buchungsbelegen (`Art. 17 Abs. 3 lit. b DSGVO`).
