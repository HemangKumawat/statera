//! Second half of the zero-PII hospitality demo seeder: E-Sign, Workflows, HR/Shifts,
//! Multi-line Orders, Vendor Bills, KDS, Inventory/FIFO, Multi-Entity HGB § 290/§ 311,
//! and Argon2id Demo Users.

use std::path::Path;

use statera_core::banking::Role;
use statera_core::operations::ProductKind;
use statera_core::security::ConsolidationMode;

use crate::db::{StateraDb, StoreError};
use crate::slice34::NewProduct;
use crate::slice10::{NewOrderLine, NewVendorBill};

impl StateraDb {
    pub(super) fn seed_hospitality_demo_ops(
        &mut self,
        vault_root: &Path,
        cids: &[u64],
        opp_ids: &[u64],
        table_ids: &[u64],
    ) -> Result<(), StoreError> {
        // 10. 3 German E-Sign Templates + 2 Signing Requests
        let t1 = self.upsert_sign_template(
            1,
            "Bankettvertrag Lindenhof Gartenhaus",
            "Banquet",
            "BANKETTVERTRAG — LINDENHOF GARTENHAUS\n\nZwischen Lindenhof Gastro Group GmbH (Seestraße 1, 10115 Berlin) und dem Veranstalter wird die verbindliche Raumbelegung samt Bewirtung vereinbart.\n\n1. Anzahlung: 30% bei Vertragsabschluss per SEPA GiroCode.\n2. Finale Gästezahl: verbindlich bis 7 Werktage vor Veranstaltungsbeginn.\n3. Stornierungsbedingungen gemäß Gastro-AGB.",
            r#"[{"label":"Unterschrift Veranstalter","required":true},{"label":"Datum","required":true}]"#,
        )?;
        let _ = self.upsert_sign_template(
            1,
            "Catering-AGB & Anzahlungsvereinbarung",
            "Catering",
            "CATERING-VEREINBARUNG — LINDENHOF GASTRO GROUP GMBH\n\nLieferung, Aufbau, Servicepersonal und Geschirr gemäß vereinbartem Angebot.",
            r#"[{"label":"Unterschrift Auftraggeber","required":true}]"#,
        )?;
        let _ = self.upsert_sign_template(
            1,
            "Mitarbeiter-Vertraulichkeit & DSGVO-Verpflichtung",
            "HR",
            "VERPFLICHTUNG AUF DAS DATENGEHEIMNIS (Art. 28 / 32 DSGVO)\n\nHiermit verpflichte ich mich zur strikten Vertraulichkeit hinsichtlich aller Gäste-, Kassen- und Buchhaltungsdaten.",
            r#"[{"label":"Unterschrift Mitarbeiter/in","required":true}]"#,
        )?;
        let _ = self.create_sign_request(
            1,
            t1.id,
            "Bankettvertrag Nordstern Jahresauftakt (85p)",
            "Nordstern Robotics GmbH (Demo)",
            "events.nordstern@example.de",
            opp_ids.get(1).copied(),
        );
        if let Ok(req2) = self.create_sign_request(
            1,
            t1.id,
            "Bankettvertrag Hochzeit Becker (110p)",
            "Anna & Lukas Becker (Demo)",
            "becker.demo@example.de",
            opp_ids.first().copied(),
        ) {
            let _ = self.complete_sign_request(
                &req2.token,
                "Anna & Lukas Becker (Demo)",
                "Anna & Lukas Becker",
                Some(vault_root),
            );
        }

        // 11. 4 Visual Workflow Automations + Trigger Links + Ad Spend
        let wf_specs = [
            (
                "Banquet Enquiry Instant Concierge",
                "Replies via WhatsApp within 30s when an event enquiry lands, creates CRM deal & alerts manager.",
                "banquet.enquiry_created",
                "DSGVO Consent == Granted AND Global DND == False",
                r#"[{"kind":"action","label":"Send WhatsApp welcome snippet"},{"kind":"action","label":"Create Deal in Anfrage"},{"kind":"action","label":"Notify Bankettleitung"}]"#,
            ),
            (
                "Post-Event 5-Star Google Review Request",
                "Waits 24h after confirmed banquet, checks anti-storm guard, sends personalized Google Review link.",
                "event.completed",
                "1 Invite Max per Event · DND Check",
                r#"[{"kind":"wait","label":"Wait 24 hours"},{"kind":"action","label":"Send GBP Review Invite via WhatsApp"}]"#,
            ),
            (
                "EN 16931 Invoice -> Meta CAPI True Cash Signal",
                "Fires SHA-256 hashed server-side conversion to Meta CAPI ONLY after real invoice posting in SKR03.",
                "invoice.posted",
                "Consent Verified · Posted Revenue > 0",
                r#"[{"kind":"action","label":"Hash PII (SHA-256)"},{"kind":"action","label":"Dispatch Meta CAPI Purchase Event"}]"#,
            ),
            (
                "Document Drop -> GoBD Auto-Sort & Draft Bill",
                "Extracts supplier/EUR/date from dropped PDF, files into 01_Eingangsrechnungen, prepares draft bill.",
                "doc.autosorted",
                "GoBD Lock + Signed Audit Chain",
                r#"[{"kind":"action","label":"Auto-Rename Canonical GoBD Path"},{"kind":"action","label":"Notify Buchhaltung"}]"#,
            ),
        ];
        for (name, desc, trig, cond, steps) in wf_specs {
            let _ = self.upsert_workflow_rule(1, name, desc, trig, cond, steps, true);
        }
        let _ = self.create_trigger_link(1, "hochzeit-2027", "Lindenhof Gartenhaus Hochzeiten 2027", "https://lindenhof.example.de/hochzeit");
        let _ = self.create_trigger_link(1, "kaminhaus-tisch", "Kaminhaus Tischreservierung", "https://kaminhaus.example.de");
        let _ = self.record_ad_spend(1, "meta_ads", "Lindenhof Hochzeiten 2027", 95_000, "2026-12");
        let _ = self.record_ad_spend(1, "google_ads", "Tagung Berlin Nord", 62_000, "2026-12");

        // 12. Team Roster, Weekly Shift Gantt & Attendance Clock
        let emps: &[(&str, &str, &str, &str, u64, bool)] = &[
            ("Laura Bergmann", "Bankettleitung", "Lindenhof Gartenhaus", "laura@example.de", 2400, true),
            ("Daniel Schuster", "Küchenchef", "Lindenhof Gartenhaus", "daniel@example.de", 2600, true),
            ("Mina Demir", "Serviceleitung", "Kaminhaus Bistro", "mina@example.de", 2100, false),
            ("Jonas Richter", "Chef de Rang", "Kaminhaus Bistro", "jonas@example.de", 1850, false),
            ("Sofia Lindner", "Bar & Schichtleitung", "Ecklokal Nord", "sofia@example.de", 1950, false),
            ("Leon Wagner", "Service & Bankett", "Lindenhof Gartenhaus", "leon@example.de", 1650, false),
        ];
        let mut eids = Vec::new();
        for (name, role, venue, email, rate, clock_in) in emps {
            let eid = self.upsert_staff_employee(1, name, role, venue, email, *rate)?;
            if *clock_in {
                let _ = self.clock_staff_attendance(1, eid);
            }
            eids.push(eid);
        }
        let shifts: &[(usize, &str, &str, &str, &str, &str)] = &[
            (0, "Lindenhof Gartenhaus", "Bankettleitung", "2026-12-09", "08:00", "16:30"),
            (0, "Lindenhof Gartenhaus", "Bankettleitung", "2026-12-10", "08:30", "18:00"),
            (0, "Lindenhof Gartenhaus", "Bankettleitung", "2026-12-12", "12:00", "23:30"),
            (1, "Lindenhof Gartenhaus", "Küche", "2026-12-10", "09:00", "21:00"),
            (1, "Lindenhof Gartenhaus", "Küche", "2026-12-12", "11:00", "23:00"),
            (2, "Kaminhaus Bistro", "Serviceleitung", "2026-12-11", "16:00", "23:30"),
            (2, "Kaminhaus Bistro", "Serviceleitung", "2026-12-12", "16:00", "23:30"),
            (3, "Kaminhaus Bistro", "Service", "2026-12-11", "17:00", "23:30"),
            (4, "Ecklokal Nord", "Bar", "2026-12-11", "17:00", "01:00"),
            (4, "Ecklokal Nord", "Bar", "2026-12-13", "16:00", "23:30"),
            (5, "Lindenhof Gartenhaus", "Bankett", "2026-12-12", "13:00", "23:30"),
            (5, "Lindenhof Gartenhaus", "Bankett", "2026-12-14", "14:00", "21:30"),
        ];
        for (eidx, venue, role, date, s, e) in shifts {
            let _ = self.create_staff_shift(1, eids.get(*eidx).copied(), venue, role, date, s, e, "");
        }

        // 13. Multi-Line Quote, Vendor Bills, KDS, Inventory/FIFO, Fixed Assets, Subscriptions, Projects, Campaigns, Forms
        let _ = self.create_multiline_order(
            1,
            "QT-2026-8801",
            "Markus & Elena Vogt (Demo)",
            "",
            &[
                NewOrderLine { description: "Seesaal Raummiete Wochenende".to_owned(), qty: 1, unit_net_minor: 100_000, vat_rate_bps: 1900, discount_bps: 0 },
                NewOrderLine { description: "Hochzeitsbuffet Deluxe (140 Personen)".to_owned(), qty: 140, unit_net_minor: 7500, vat_rate_bps: 1900, discount_bps: 500 },
                NewOrderLine { description: "Getränkepauschale 6h (140 Personen)".to_owned(), qty: 140, unit_net_minor: 4500, vat_rate_bps: 1900, discount_bps: 0 },
                NewOrderLine { description: "Kuchenbox zum Mitnehmen (7% MwSt)".to_owned(), qty: 20, unit_net_minor: 1100, vat_rate_bps: 700, discount_bps: 0 },
            ],
        );
        if let Ok(vb1) = self.create_vendor_bill(
            1,
            &NewVendorBill {
                reference: "RE-4481".to_owned(),
                supplier_name: "Metro Cash & Carry Berlin".to_owned(),
                venue_name: "Lindenhof Gartenhaus".to_owned(),
                bill_date: "2026-12-05".to_owned(),
                due_date: "2026-12-19".to_owned(),
                net_minor: 119_370,
                vat_rate_bps: 1900,
                doc_vault_id: Some(1),
            },
        ) {
            let _ = self.post_vendor_bill(1, vb1.id);
        }
        let _ = self.create_vendor_bill(
            1,
            &NewVendorBill {
                reference: "FP-2026-712".to_owned(),
                supplier_name: "Frischeparadies Berlin".to_owned(),
                venue_name: "Kaminhaus Bistro".to_owned(),
                bill_date: "2026-12-08".to_owned(),
                due_date: "2026-12-22".to_owned(),
                net_minor: 64_000,
                vat_rate_bps: 700,
                doc_vault_id: None,
            },
        );
        if let Some(&t1) = table_ids.first() {
            let _ = self.fire_kitchen_ticket(1, t1, "Hauptgang", "Schnitzel ohne Preiselbeeren, extra Zitrone");
        }
        if let Some(&t6) = table_ids.get(5) {
            let _ = self.fire_kitchen_ticket(1, t6, "Vorspeise", "Burrata zuerst, Zander nach Abruf");
        }
        for (sku, bc, name, price, cost, qty) in [
            ("BEV-RIESLING-075", "4006381333948", "Riesling Grauburgunder 0.75l", 3400, 890, 48_i64),
            ("BEV-PILS-KEG30", "4006381333955", "Pilsner 30L Fass", 18_500, 7200, 14_i64),
            ("FOOD-KALB-KG", "4006381333962", "Kalbsrücken Frisch (kg)", 4200, 2450, 22_i64),
            ("SUP-SERVIETTE", "4006381333979", "Stoffservietten Bankett Weiß", 250, 110, 320_i64),
        ] {
            if let Ok(p) = self.create_product(&NewProduct {
                company_id: 1,
                sku,
                barcode_gs1: bc,
                name,
                unit_price_minor: price,
                vat_rate_bps: 1900,
                standard_cost_minor: cost,
            }) {
                let _ = self.adjust_stock_and_fifo(1, p.id, qty, cost);
            }
        }
        let _ = self.create_purchase_order(1, "PO-2026-301", "Getränke Fachhandel Berlin", "BEV-PILS-KEG30", "Pilsner 30L Fass", 10, 7200);
        let _ = self.create_purchase_order(1, "PO-2026-302", "Frischeparadies Berlin", "FOOD-KALB-KG", "Kalbsrücken Frisch (kg)", 15, 2450);
        let _ = self.create_fixed_asset(1, "Rational iCombi Pro 10-1/1 (Hauptküche)", 1_450_000, 50_000, 60);
        let _ = self.create_fixed_asset(1, "Sonnenterrasse Sonnenschirme & Bestuhlung", 680_000, 20_000, 48);
        let _ = self.create_subscription(1, "Havel Consult Partners (Demo)", "Monatliche Tagungs-Flatrate (4 Termine)", ProductKind::Service, 180_000, 1900);
        let _ = self.create_subscription(1, "Nordstern Robotics GmbH (Demo)", "Team-Lunch Abo Kaminhaus", ProductKind::Service, 125_000, 1900);
        for (idx, stamps, pts) in [(0_usize, 7_u64, 340_u64), (2, 4, 180), (6, 9, 520)] {
            if let Some(&cid) = cids.get(idx) {
                let _ = self.award_loyalty_points(1, cid, stamps, pts);
            }
        }
        for (proj, venue, title, desc, assignee, prio, due) in [
            ("Hochzeit Becker", "Lindenhof Gartenhaus", "Sitzplan Großer Saal finalisieren", "110 Gäste inkl. Kindertisch & DJ-Pult", "Laura Bergmann", "high", "2026-12-10"),
            ("Hochzeit Becker", "Lindenhof Gartenhaus", "Vegane Vorspeisen-Vorbereitung bestätigen", "Zutaten über Frischeparadies bestellen", "Daniel Schuster", "high", "2026-12-11"),
            ("Mitarbeiteranfragen", "Kaminhaus Bistro", "Urlaubsantrag Weihnachten prüfen (Staff Request)", "Schichtübergabe mit Jonas abstimmen", "Mina Demir", "normal", "2026-12-12"),
            ("Mitarbeiteranfragen", "Ecklokal Nord", "Neue Espressomühle Wartung anfragen", "Siebträger-Druck schwankt leicht", "Sofia Lindner", "normal", "2026-12-13"),
            ("Jahresabschluss 2026", "Lindenhof Gartenhaus", "DATEV EXTF & GoBD Belege für Steuerberater prüfen", "Alle 9 Ordner vollständig signiert", "Laura Bergmann", "normal", "2026-12-20"),
        ] {
            let _ = self.create_project_task(1, proj, venue, title, desc, assignee, prio, due, None);
        }
        let _ = self.create_and_send_campaign_with_quiet(
            1,
            "Wintermenü & Weihnachtsfeiern 2026",
            "email",
            "All",
            "Exklusive Termine für Ihre Weihnachtsfeier am See",
            "Sichern Sie sich jetzt die letzten freien Termine im Kaminzimmer oder Seesaal.",
            Some(false),
        );
        // Mark synthetic demo-seeded campaign outbox jobs as historical (`demo-seed`) so connecting live SMTP never emails demo addresses.
        let _ = self.conn_ref().execute(
            "UPDATE outbox_jobs SET status = 'sent', external_id = 'demo-seed', sent_at = created_at
             WHERE company_id = 1 AND thread_key LIKE 'campaign:%' AND status = 'pending'",
            [],
        );
        let _ = self.upsert_custom_form(
            1,
            "banquet-enquiry",
            "Bankett- & Veranstaltungsanfrage",
            "Offizielle Anfrage für Hochzeiten, Firmenfeiern & Tagungen.",
            r#"[{"name":"name","label":"Name","type":"text","required":true},{"name":"email","label":"E-Mail","type":"email","required":true},{"name":"guests","label":"Gästezahl","type":"number","required":true}]"#,
        );
        let _ = self.upsert_custom_form(
            1,
            "staff-request",
            "Mitarbeiteranfrage / Staff Request",
            "Interne Dienstplan-, Urlaubs- und Materialanfragen für alle Betriebe.",
            r#"[{"name":"name","label":"Mitarbeiter/in","type":"text","required":true},{"name":"venue","label":"Betrieb","type":"text","required":true},{"name":"message","label":"Anliegen","type":"textarea","required":true}]"#,
        );

        // Multi-Entity HGB § 290 / § 311 Group Showcase (3 controlled + 1 29% minority associate excluded from consolidation)
        let mut all_cids = vec![1_u64];
        for (name, lf, vat, iban, mode, bps) in [
            ("Lindenhof Gastro Group GmbH", "Holding GmbH", "DE299112233", "DE89370400440532013000", ConsolidationMode::ControlledFull, 10_000_u32),
            ("Lindenhof Gartenhaus Events GmbH", "GmbH", "DE299112244", "DE89370400440532013001", ConsolidationMode::ControlledFull, 10_000_u32),
            ("Kaminhaus Gastronomie GmbH", "GmbH", "DE299112255", "DE89370400440532013002", ConsolidationMode::ControlledFull, 10_000_u32),
            ("Hafen-Beteiligung Nord GmbH (29% Associate)", "GmbH", "DE299112266", "DE89370400440532013003", ConsolidationMode::EquityExcluded, 2_900_u32),
        ] {
            if let Ok(co) = self.upsert_company_entity(name, lf, vat, iban, "Berlin", mode, bps) {
                if !all_cids.contains(&co.id) { all_cids.push(co.id); }
                let _ = self.update_company_letterhead(co.id, "Am Seeufer 12", "13507", "+49 30 5550100", "buchhaltung@lindenhof.example.de", "HRB 210488 B", "Laura Bergmann", "Amtsgericht Charlottenburg");
            }
        }

        // Seed Passkey-Only Staff & Owner Accounts across every hospitality tier
        // (zero passwords stored; enrolled with WebAuthn passkeys in production & sandbox preview)
        let _ = self.set_auth_policy(1, true, true, "Lindenhof Gastro Group", "seed");
        for (email, dn, role, comps, venues) in [
            ("owner@statera.demo", "Inhaber / Owner (Passkey)", Role::Owner, all_cids.as_slice(), &[][..]),
            ("manager@statera.demo", "Laura Bergmann · Bankettleitung", Role::Manager, &[1_u64, 2_u64][..], &[][..]),
            ("waiter@statera.demo", "Jonas Richter · Waiter POS (Cashier + Tables)", Role::WaiterPos, &[1_u64][..], &["Lindenhof Gartenhaus", "Kaminhaus Bistro"][..]),
            ("pos@statera.demo", "Mina Demir · Service & POS", Role::WaiterPos, &[1_u64][..], &[][..]),
            ("ordertaker@statera.demo", "Leon Wagner · Order Taker (No Checkout/Void)", Role::OrderTaker, &[1_u64][..], &["Lindenhof Gartenhaus"][..]),
            ("kitchen@statera.demo", "Daniel Schuster · Kitchen KDS & Auto-86", Role::KitchenKds, &[1_u64][..], &[][..]),
            ("host@statera.demo", "Sofia Lindner · Host Desk (Reservations & Floor)", Role::HostDesk, &[1_u64][..], &[][..]),
            ("steuerberater@statera.demo", "Steuerberater (Read-Only GoBD)", Role::TaxAdvisor, all_cids.as_slice(), &[][..]),
        ] {
            let venue_vec: Vec<String> = venues.iter().map(|s| (*s).to_owned()).collect();
            let _ = self.create_passkey_invite(1, email, dn, role, comps, &venue_vec, "seed", 168);
        }

        // Seed Hospitality Service Shifts, Pacing Rules, Waitlist & Verified Reviews
        for venue in ["Lindenhof Gartenhaus", "Kaminhaus Bistro", "Ecklokal Nord"] {
            let _ = self.upsert_dining_service_shift(
                1, venue, "Mittag / Lunch", "Mon-Sun", "12:00", "14:00", 30, 90, 24, 1, 12, 0,
            );
            let _ = self.upsert_dining_service_shift(
                1, venue, "Abend / Dinner", "Mon-Sun", "18:00", "21:00", 30, 120, 28, 1, 14, 2500,
            );
        }
        let today = chrono::Utc::now().format("%Y-%m-%d").to_string();
        let _ = self.add_waitlist_entry(
            1,
            "Lindenhof Gartenhaus",
            &today,
            "19:00",
            "Miriam & Paul König (Waitlist Demo)",
            "koenig@demo.local",
            "+49 170 5550912",
            4,
            "Gerne Sonnenterrasse · 1× Vegetarisch",
        );
        let _ = self.submit_dining_review(
            1,
            "Lindenhof Gartenhaus",
            None,
            "Dr. Katrin Richter",
            "k.richter@example.de",
            5,
            5,
            5,
            5,
            "Hervorragender Service am See, perfekte Tischzuweisung und blitzschnelle Abrechnung.",
        );
        let _ = self.submit_dining_review(
            1,
            "Kaminhaus Bistro",
            None,
            "Thomas Hoffmann",
            "t.hoffmann@example.de",
            5,
            5,
            5,
            4,
            "Bestes Wiener Schnitzel der Stadt — wir kommen jederzeit wieder!",
        );

        let _ = self.seed_support_desk_demo(1);
        let _ = self.seed_omarchy_workflows_demo(1);
        let _ = self.seed_delivery_aggregators_demo(1);
        self.seed_reputation_and_presence_demo(1);
        self.seed_phase17_demo(1);
        self.seed_phase18_demo(1);
        Ok(())
    }

    fn seed_reputation_and_presence_demo(&mut self, company_id: u64) {
        use crate::reputation_store::{IngestReviewInput, UpsertListingInput};
        let reviews = [
            ("Lindenhof Gartenhaus", "google_maps", "gmaps-demo-1", "Julia Becker", 50, "Traumhafte Aussicht am See, das Essen war frisch und super lecker, Personal sehr freundlich und aufmerksam!", "de", "https://maps.google.com/?cid=lindenhof-1", "2026-12-10T18:40:00Z"),
            ("Lindenhof Gartenhaus", "google_maps", "gmaps-demo-2", "Markus Weber", 30, "Essen und Ambiente am Wasser sind toll, aber am Freitagabend war die Wartezeit auf Getränke leider sehr langsam.", "de", "https://maps.google.com/?cid=lindenhof-2", "2026-12-09T21:15:00Z"),
            ("Kaminhaus Bistro", "tripadvisor", "ta-demo-1", "Claire Moreau", 50, "Amazing steak and cozy fireplace atmosphere! Fair prices and super warm staff.", "en", "https://www.tripadvisor.de/Restaurant_Review-kaminhaus", "2026-12-08T19:30:00Z"),
            ("Lindenhof Gartenhaus", "eventinc", "evinc-demo-1", "Sabine & Lukas", 50, "Perfekte Hochzeit im Lindenhof Saal — Organisation, Buffet und Bankett Service waren herausragend!", "de", "https://www.eventinc.de/lindenhof-gartenhaus", "2026-12-07T14:00:00Z"),
            ("Ecklokal Nord", "lieferando", "lief-demo-1", "Daniel K.", 20, "Lieferung hat ewig gedauert und die Suppe kam kalt an, Verpackung war leider ausgelaufen.", "de", "https://www.lieferando.de/ecklokal-nord", "2026-12-11T20:05:00Z"),
            ("Kaminhaus Bistro", "dining-portal", "dp-demo-1", "Dr. Katrin Richter", 50, "Smooth table reservation, delicious menu, excellent wine pairing and fast service.", "en", "https://dining.example.de/kaminhaus", "2026-12-11T13:20:00Z"),
        ];
        for (venue, plat, ext, author, rt, txt, lang, url, at) in reviews {
            let _ = self.upsert_sentiment_review(company_id, &IngestReviewInput {
                venue_name: venue.to_owned(), platform: plat.to_owned(), external_id: ext.to_owned(),
                author_name: author.to_owned(), rating_tenths: rt, review_text: txt.to_owned(),
                language: lang.to_owned(), preset: "hospitality".to_owned(), aspects_override: None,
                source_url: url.to_owned(), scraped_by: "statera-seed-agent".to_owned(), reviewed_at: at.to_owned(),
            });
        }
        let listings = [
            ("Lindenhof Gartenhaus", "maps_profile", "google_maps", "Lindenhof Gartenhaus — Google Business Profile", "https://maps.google.com/?cid=lindenhof", "synced", 48_200, 91_400, 3_420, 148, 47, 612, 0, true, ""),
            ("Lindenhof Gartenhaus", "event_portal", "eventinc", "Lindenhof Gartenhaus — Hochzeits- & Eventlocation (EventInc)", "https://www.eventinc.de/lindenhof-gartenhaus", "drift_detected", 14_900, 28_600, 890, 42, 49, 38, 0, false, "EventInc still lists winter closing 21:00 instead of 23:00 — update hours"),
            ("Lindenhof Gartenhaus", "event_portal", "hochzeitsportal24", "Lindenhof Gartenhaus — Hochzeitslocation Berlin (HP24)", "https://www.hochzeitsportal24.de/lindenhof", "synced", 9_400, 18_200, 510, 29, 48, 24, 0, true, ""),
            ("Lindenhof Gartenhaus", "social_profile", "instagram", "@lindenhof.gastro — Reels, Menus & Event Stories", "https://instagram.com/lindenhof.gastro", "synced", 62_500, 118_000, 2_140, 64, 0, 0, 8_420, true, ""),
            ("Lindenhof Gartenhaus", "event_posting", "facebook", "Silvester Gala & Winter-Menü Event Page", "https://facebook.com/events/lindenhof-gala", "synced", 19_800, 34_100, 970, 51, 46, 184, 3_910, true, ""),
            ("Kaminhaus Bistro", "review_portal", "tripadvisor", "Kaminhaus Bistro — TripAdvisor Listing", "https://www.tripadvisor.de/kaminhaus-bistro", "synced", 16_300, 29_500, 740, 18, 46, 295, 0, true, ""),
            ("Ecklokal Nord", "delivery_storefront", "lieferando", "Ecklokal Nord — Lieferando & Wolt Storefront", "https://www.lieferando.de/ecklokal-nord", "synced", 11_700, 24_800, 1_260, 310, 43, 418, 0, true, ""),
        ];
        for (venue, kind, plat, title, url, status, reach, impr, clicks, enq, rt, rc, fol, nap, drift) in listings {
            let _ = self.upsert_web_presence_listing(company_id, &UpsertListingInput {
                venue_name: venue.to_owned(), kind: kind.to_owned(), platform: plat.to_owned(),
                title: title.to_owned(), url: url.to_owned(), status: status.to_owned(),
                reach_30d: reach, impressions_30d: impr, clicks_30d: clicks, enquiries_30d: enq,
                rating_tenths: rt, review_count: rc, followers_count: fol, nap_hours_ok: nap,
                drift_note: drift.to_owned(), scraped_by: "statera-seed-agent".to_owned(),
                meta: serde_json::json!({}),
            });
        }
    }
}
