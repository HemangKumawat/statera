# Kurzprofil für Hochschul-Datenschutzbeauftragte (DSB) & Personalrat

**Betreff:** Einsatz der Open-Source-Software **Statera (`v0.16.0`, Profil `university-lab-de`)** für Lehrstuhl-, Labor- und Drittmittel-Organisation im eigenen Hochschul-Rechenzentrum  
**Lizenz:** `MIT OR Apache-2.0` (0 € Lizenzkosten, kein Hersteller-Abo, voller Quellcode einsehbar)

---

## 1. Zweck & Einordnung in der Hochschulpraxis

Lehrstühle, Forschungsgruppen und Core Facilities jonglieren häufig mit verstreuten Excel-Listen für **Drittmittel-Budgets (DFG / BMBF / EU Horizon)**, **Gerätebuchungen (Mikroskope, Reinraum, Messplätze)**, **Gefahrstoffverzeichnisse (`GefStoffV § 6 Abs. 12` / `TRGS 510`)**, **Elektronische Laborbücher (ELN)** und **HiWi-/Promotionsverträge (`WissZeitVG`-Fristen)**.

**Statera (`university-lab-de`)** bündelt diese organisatorischen Abläufe in einer einzigen, schlanken Open-Source-Binärdatei (~40 MB, Rust, `#![forbid(unsafe_code)]`), die vollständig im **eigenen Rechenzentrum oder auf einem Lehrstuhl-Server** betrieben wird — ohne Cloud-Abhängigkeit, ohne Nutzungsdatenabfluss und ohne laufende Sitzplatzlizenzen.

> **Vergaberechtlicher Hinweis für Pilotprojekte:** Durch die freie Open-Source-Lizenz (`MIT OR Apache-2.0`, 0 € Beschaffungskosten) löst ein lokaler Labor- oder Lehrstuhl-Pilot auf vorhandener Hochschul-Hardware keine kommerzielle Software-Lizenzbeschaffung aus. (Interne IT-Betriebs- und Mitbestimmungsfreigaben der Hochschule bleiben selbstverständlich unberührt.)

---

## 2. Datenschutz & Rechenzentrumsbetrieb (Prüfpunkte für den behördlichen DSB)

| Prüfpunkt | Bewertung für Statera (`v0.16.0`) |
|---|---|
| **Hosting & Datensouveränität** | **100 % On-Premise** (Linux-VM, Podman/Docker `FROM scratch`-Container, Non-Root `1000:1000`, `read_only: true`). Kein Cloud-Zwang, keine Drittlandübermittlung, keine Telemetrie. |
| **Kein Hersteller-AVV nötig** | Da die Software vollständig im Verantwortungsbereich der Hochschule läuft, greift kein externer Anbieter auf Daten zu — es ist kein AVV mit dem Open-Source-Projekt erforderlich. |
| **Authentifizierung & Zugriff** | Passkeys (WebAuthn / FIDO2) + optionale TOTP-Step-Up-Prüfung. Für Hochschul-Identity-Provider (Shibboleth / Keycloak / DFN-AAI) erfolgt die Einbindung sauber über vorgelagerten OIDC-Reverse-Proxy oder die eingebaute SSO-Route; Rollenrechte trennen Lehrstuhlleitung, Labor-Admin, Forschende und Prüfer streng. |
| **Datensparsamkeit (Art. 25 DSGVO)** | Modularer Aufbau: Im Profil `university-lab-de` sind ausschließlich benötigte Module aktiv (Drittmittel-Kern, Science Lab OS, Lager/Bestand, Projekte, Verträge/Fristen). Nicht benötigte Module (z. B. POS, Marketing) bleiben serverseitig gesperrt. |
| **Verschlüsselte Sicherung** | Konsistente Online-Backups mit hybrider `age`-Verschlüsselung und automatischem Wiederherstellungstest (`--verify-restore`), integrierbar in das bestehende Rechenzentrums-Backup. |
| **Offene Datenformate (kein Lock-in)** | Export aller Tabellen und Protokolle jederzeit als `SQLite`, `CSV`, `XLSX`, `PDF`, `DATEV` oder `GoBD Z3`. |

---

## 3. Wissenschaftliche Integrität: DFG-Kodex & FAIR-Forschungsdaten

Statera unterstützt die **Leitlinien zur Sicherung guter wissenschaftlicher Praxis (DFG-Kodex)** sowie die **FAIR-Prinzipien** (*Findable, Accessible, Interoperable, Reusable*):

- **Manipulationssicheres ELN- & Nachweisregister:** Einträge und Metadaten-Fingerabdrücke werden mit fortlaufenden `SHA3-256`-Prüfketten und kryptographischen Signaturen protokolliert — nachträgliche Änderungen sind nur als transparente Ergänzung sichtbar.
- **10-Jahres-Archivierungsfrist (DFG Leitlinie 17):** Datensatz-Metadaten, standardisierte Dateinamenskonventionen (`.czi`, `.lif`, `.nd2`, `.ome.zarr`, `.h5`) und zugehörige Experiment-IDs werden strukturiert erfasst und für die 10-jährige Aufbewahrung vorbereitet.
- **Sicherheitsgekoppelte Gerätebuchung:** Die Buchung von Großgeräten (z. B. Laser-/Elektronenmikroskope, kryogene Anlagen) prüft deterministisch das Vorliegen einer gültigen Sicherheitsunterweisung und verhindert Doppelbelegungen durch mathematisch geprüfte halboffene Zeitintervalle (`[start, end)`).
- **Transparenz zu Ausbaustufen:** Die Kernbuchhaltung, Drittmittel-Kostenstellen, Gerätebuchung, ELN-Nachweiskette und Gefahrstoff-Register laufen nativ in Statera; direkte Hardware-Anbindungen an Laborsensoren oder physische Zutrittskontroller sind als optionale externe Brücken geplant und aktuell nicht Teil des Grundpakets.

---

## 4. Mitbestimmung & Personalrat (Keine Leistungs- oder Verhaltenskontrolle)

Ein zentraler Prüfpunkt für Personalräte (z. B. nach Landespersonalvertretungsgesetzen / `§ 87 Abs. 1 Nr. 6 BetrVG` analog) ist der Ausschluss verdeckter Verhaltens- oder Leistungskontrolle von Beschäftigten und Studierenden:

1. **Keine Überwachungsfunktionen:** Statera enthält **keine** Aktivitäts-Tracker, keine Bildschirmaufnahmen, keine Tastatur-/Maus-Auswertungen und keine personenbezogenen Produktivitäts-Rankings.
2. **Zweckgebundenes Audit-Log:** Die unveränderbare Protokollierung dokumentiert ausschließlich sachbezogene fachliche Zustandsänderungen (z. B. Buchung eines Drittmittelbelegs, Freigabe einer Gefahrstoff-Entnahme, Abschluss eines ELN-Eintrags) zur Erfüllung von DFG-Kodex, `GefStoffV` und Haushaltsrecht.
3. **Vertrags- und Arbeitsschutz-Hilfe statt Kontrolle:** Die `HiWi`/`WissZeitVG`-Übersicht dient als Fristenwarner (60-Tage-Hinweis vor Vertragsende, Einhaltung zulässiger Monatsstunden-Obergrenzen zum Schutz vor unbezahlter Überlastung) und ist auf die berechtigte Rolle beschränkt.
4. **Abschaltbare Module:** Sollte der Personalrat einzelne Komponenten (z. B. das Arbeitszeit- oder Teammodul) für einen Pilotbetrieb ausschließen wollen, lässt sich `team-hr-de` mit einem Befehl serverseitig deaktivieren (`statera module disable team-hr-de`), sodass weder Oberfläche noch API darauf zugreifen können.

---

## 5. Überprüfbare Fakten & Kontakt für Rückfragen

- **Quellcode & Sicherheitsrichtlinie:** [`https://github.com/HemangKumawat/statera`](https://github.com/HemangKumawat/statera) (`SECURITY.md`)
- **Formale Kernprüfung:** 527 maschinell geprüfte Theoreme über 55 Prüfmodule (`bash proof/check.sh`), 0 CVEs im veröffentlichten Container-Image (`Trivy`-geprüft vor Auslieferung)
- **Lokaler Pilot-Test (ohne Datenübertragung):** `statera demo --port 8080` startet in 3 Sekunden eine vollständig isolierte lokale Testinstanz auf `127.0.0.1`.
- **Ansprechpartner im Lehrstuhl / Institut:** `[Name, Institut, E-Mail, Telefon]`
