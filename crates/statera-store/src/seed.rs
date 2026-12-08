//! Deterministic, zero-PII 4-venue hospitality workspace seeder (`statera seed-demo`).
//!
//! Populates all 12 unified Odoo 19 Enterprise + `GoHighLevel` workspaces with realistic
//! synthetic German hospitality data (9 real published Tegeler hall names + Neumanns + Neffes,
//! 14 menu items at 19%/7% German VAT, 8 contacts with Smart List scores & DSGVO/DND flags,
//! 10 pipeline deals across all 6 stages, 7 banquet room bookings, 10 inbox threads & GBP reviews,
//! 12 visual POS tables with 3 open checks, 4 `camt.053` bank lines, 9 auto-sorted `GoBD` docs,
//! 3 German E-Sign templates + 2 requests, 4 visual workflow automations, trigger links, ad spend,
//! CAPI outbox, and 6 staff members + 12 weekly shifts).

use std::path::Path;

use statera_core::attribution::{AdDestination, SixChannel};
use statera_core::growth::{Channel, ConsentBasis, DndStatus, hospitality_snapshot_preset};
use statera_core::hospitality::DiningMode;
use statera_core::operations::ProductKind;
use statera_core::pos::{PaymentMethod, PosReceiptInput, TseProviderKind, TseStamp};

use crate::db::{StateraDb, StoreError};
use crate::slice34::{NewProduct, NewSalesOrder};
use crate::slice6::NewOpportunity;
use crate::slice7::CapiDispatchRequest;
use crate::slice8::{DocIngestRequest, NewMenuItem, SepaBatchRequest};
use crate::slice9::{ContactMetaRow, NewBanquetBooking, PosCheckItem};
use crate::slice10::{NewOrderLine, NewVendorBill};

type ContactSpec<'a> = (&'a str, &'a str, &'a str, &'a str, bool, u64, &'a str, &'a str, &'a str);
type BookingSpec<'a> = (&'a str, &'a str, &'a str, usize, &'a str, u64, &'a str, &'a str, &'a str);
type TableSpec<'a> = (&'a str, &'a str, u64, &'a str, u64, u64, u64, &'a str);

impl StateraDb {
    /// Populate a rich, zero-PII 4-venue hospitality workspace across every Statera v2 module.
    pub fn seed_hospitality_demo(&mut self, vault_root: &Path) -> Result<String, StoreError> {
        let _ = self.init_company("Sodhi Gastro Group GmbH", "DE", "hospitality", "DE299112233");
        self.ensure_slice9_tables()?;

        // 0. Core Product & Hospitality Vertical Snapshot
        let _ = self.create_product(&NewProduct {
            company_id: 1,
            sku: "EVT-BANQUET-01",
            barcode_gs1: "4006381333931",
            name: "Bankett-Pauschale Komplett",
            unit_price_minor: 8500,
            vat_rate_bps: 1900,
            standard_cost_minor: 3100,
        });
        let spec = hospitality_snapshot_preset();
        let _ = self.apply_vertical_snapshot(1, &spec, 0, true);

        // 1. All 9 Published Tegeler Seeterrassen Halls + Neumanns + Neffes + HQ
        let rooms: &[(&str, &str, u64, u64, &str)] = &[
            ("Tegeler Seeterrassen", "Palais + Galerie", 750, 1000, "1400 m² · €1,500 weekday / €1,750 weekend"),
            ("Tegeler Seeterrassen", "Kleiner Saal", 250, 300, "350 m² · €800 weekday / €1,000 weekend"),
            ("Tegeler Seeterrassen", "Humboldtsaal", 160, 200, "230 m² · €800 weekday / €1,000 weekend"),
            ("Tegeler Seeterrassen", "Konferenzraum", 90, 120, "135 m² · €900 weekday / €1,200 weekend"),
            ("Tegeler Seeterrassen", "Café", 60, 70, "70 m² · €600 weekday / €800 weekend"),
            ("Tegeler Seeterrassen", "Hafenbar", 0, 80, "Waterfront bar & cocktail reception"),
            ("Tegeler Seeterrassen", "Pavillon", 0, 200, "Garden pavilion"),
            ("Tegeler Seeterrassen", "Kegelbahn", 30, 40, "Private bowling lounge"),
            ("Tegeler Seeterrassen", "Hochzeitszimmer", 35, 50, "Intimate wedding suite"),
            ("Restaurant Neumanns", "Kaminzimmer", 55, 75, "Historic fireplace dining room"),
            ("Restaurant Neumanns", "Wintergarten", 42, 60, "Sunlit garden terrace"),
            ("Neffes", "Gastraum", 65, 90, "Neighborhood bistro & bar"),
            ("Neffes", "Terrasse", 40, 55, "Summer street terrace"),
        ];
        for (venue, room, seated, standing, notes) in rooms {
            let _ = self.add_venue_space(1, venue, room, *seated, *standing, notes);
        }

        // 2. German Hospitality Menu (19% Dine-In / 7% Takeaway automatic VAT)
        let menu_spec: &[(&str, &str, &str, u64, DiningMode, &str)] = &[
            ("Tegeler Seeterrassen", "Bankett", "Hochzeitsbuffet Deluxe p.P.", 8900, DiningMode::DineIn, "A,C,G"),
            ("Tegeler Seeterrassen", "Bankett", "Sektempfang & Fingerfood p.P.", 2400, DiningMode::DineIn, "O"),
            ("Tegeler Seeterrassen", "Getränke", "Getränkepauschale 6h p.P.", 5400, DiningMode::DineIn, "O"),
            ("Restaurant Neumanns", "Hauptgerichte", "Wiener Schnitzel vom Kalb", 2850, DiningMode::DineIn, "A,C,G"),
            ("Restaurant Neumanns", "Hauptgerichte", "Zanderfilet gebraten", 2690, DiningMode::DineIn, "D,G"),
            ("Restaurant Neumanns", "Vorspeisen", "Burrata & geschmorte Tomaten", 1450, DiningMode::DineIn, "G"),
            ("Restaurant Neumanns", "Dessert", "Kaiserschmarrn mit Zwetschgen", 1250, DiningMode::DineIn, "A,C,G"),
            ("Restaurant Neumanns", "Getränke", "Riesling Grauburgunder 0.75l", 3400, DiningMode::DineIn, "O"),
            ("Neffes", "Hauptgerichte", "Neffes Smash Burger & Fries", 1790, DiningMode::DineIn, "A,C,G"),
            ("Neffes", "Hauptgerichte", "Trüffel-Tagliatelle", 1950, DiningMode::DineIn, "A,C,G"),
            ("Neffes", "Getränke", "Berliner Pilsner 0.4l", 490, DiningMode::DineIn, "A"),
            ("Neffes", "Getränke", "Espresso Martini", 1150, DiningMode::DineIn, ""),
            ("Neffes", "Takeaway", "Lunchbox Schnitzel (7% Außer-Haus)", 1490, DiningMode::Takeaway, "A,C"),
            ("Tegeler Seeterrassen", "Takeaway", "Kuchenbox Hausgemacht (7% MwSt)", 1190, DiningMode::Takeaway, "A,C,G"),
        ];
        let mut menu_ids = Vec::new();
        for (venue, cat, name, price, mode, allergens) in menu_spec {
            if let Ok(m) = self.add_menu_item(
                1,
                &NewMenuItem {
                    venue_name: (*venue).to_owned(),
                    category: (*cat).to_owned(),
                    name: (*name).to_owned(),
                    price_minor: *price,
                    dining_mode: *mode,
                    allergens: (*allergens).to_owned(),
                },
            ) {
                menu_ids.push(m);
            }
        }

        // 3. Synthetic Berlin Contacts (Zero real PII) + Smart List Scores + DSGVO/DND
        let contact_specs: &[ContactSpec<'_>] = &[
            ("Anna & Lukas Becker (Demo)", "becker.demo@example.de", "+4915100001001", "meta_hochzeit_2027", false, 94, "Hochzeit", "", "Tegeler Seeterrassen"),
            ("Nordstern Robotics GmbH (Demo)", "events.nordstern@example.de", "+493000002002", "google_ads_tagung", false, 88, "Firmenfeier", "Nordstern Robotics GmbH", "Tegeler Seeterrassen"),
            ("Dr. Katrin Richter (Demo)", "k.richter@example.de", "+4917000003003", "website-banquet-form", false, 81, "Geburtstag", "", "Neffes"),
            ("Spree MedTech AG (Demo)", "hr.spreemed@example.de", "+493000004004", "linkedin_b2b", false, 76, "Firmenfeier", "Spree MedTech AG", "Restaurant Neumanns"),
            ("Markus & Elena Vogt (Demo)", "vogt.hochzeit@example.de", "+4915200005005", "instagram_reel", false, 91, "Hochzeit", "", "Tegeler Seeterrassen"),
            ("Havel Consult Partners (Demo)", "office.havel@example.de", "+493000006006", "referral", false, 68, "Tagung", "Havel Consult", "Tegeler Seeterrassen"),
            ("Thomas Hoffmann (Demo)", "t.hoffmann@example.de", "+4916000007007", "gbp_maps", false, 62, "Stammgast", "", "Restaurant Neumanns"),
            ("Sabine Krause — DND Test (Demo)", "s.krause@example.de", "+4917100008008", "meta_lead", true, 40, "Opt-Out Demo", "", "Neffes"),
        ];
        let mut cids = Vec::new();
        for (name, email, phone, utm, dnd, score, seg, comp, pref) in contact_specs {
            let c = self.upsert_crm_contact(1, name, email, phone, utm, None)?;
            if *dnd {
                let _ = self.set_contact_dnd(c.id, true, DndStatus::Permanent, DndStatus::Permanent, DndStatus::Permanent);
            } else {
                let _ = self.record_crm_consent(c.id, Channel::Email, ConsentBasis::Consent, true, "demo-opt-in");
                let _ = self.record_crm_consent(c.id, Channel::Whatsapp, ConsentBasis::Consent, true, "demo-opt-in");
            }
            let _ = self.upsert_contact_meta(&ContactMetaRow {
                contact_id: c.id,
                lead_score: *score,
                segment: (*seg).to_owned(),
                company_name: (*comp).to_owned(),
                preferred_venue: (*pref).to_owned(),
                notes: format!("Synthetic demo profile ({seg} · {pref})"),
                custom_fields_json: "{}".to_owned(),
            });
            cids.push(c.id);
        }

        // 4. 10 Pipeline Deals Across ALL 6 Real Sodhi Odoo Stages
        let opp_specs: &[(usize, &str, &str, u64)] = &[
            (0, "Gewonnen", "Hochzeit Becker · Palais + Galerie (110p)", 1_480_000),
            (1, "Option", "Nordstern Robotics Jahresauftakt (85p)", 920_000),
            (4, "Option", "Hochzeit Vogt · Humboldtsaal (140p)", 1_650_000),
            (3, "Angebot", "Spree MedTech Weihnachtsessen Kaminzimmer (50p)", 540_000),
            (5, "Angebot", "Havel Consult Q1 Konferenz (70p)", 680_000),
            (2, "Besichtigung", "50. Geburtstag Dr. Richter · Neffes (45p)", 390_000),
            (4, "Besichtigung", "Sektempfang Pavillon Sommer 2027 (90p)", 450_000),
            (6, "Qualifiziert", "Familienjubiläum Hoffmann · Wintergarten (35p)", 280_000),
            (1, "Anfrage", "Sommerfest Tech-Team Tegeler Terrasse (180p)", 1_850_000),
            (7, "Anfrage", "Privatfeier Kegelbahn Anfrage (25p)", 160_000),
        ];
        let mut opp_ids = Vec::new();
        for (cidx, stage, title, minor) in opp_specs {
            let cid = cids.get(*cidx).copied().unwrap_or(1);
            let opp = self.create_crm_opportunity(&NewOpportunity {
                company_id: 1,
                contact_id: cid,
                pipeline_name: "Events & Banquets",
                stage_name: stage,
                title,
                monetary_value_minor: *minor,
                vendor_id: None,
            })?;
            let _ = self.add_chatter(
                1,
                "deal",
                opp.id,
                "note",
                "Bankettleitung",
                &format!("Angebot und Raumkapazität für '{title}' geprüft."),
                "",
            );
            if *stage == "Option" || *stage == "Besichtigung" {
                let _ = self.add_chatter(
                    1,
                    "deal",
                    opp.id,
                    "activity",
                    "Team",
                    "Menü-Tasting & Anzahlung telefonisch abstimmen",
                    "2026-12-11",
                );
            }
            opp_ids.push(opp.id);
        }

        // Convert Deal #1 (Hochzeit Becker) to confirmed + invoiced EN 16931 order!
        if let Some(&first_opp) = opp_ids.first()
            && let Ok(ord) = self.convert_opportunity_to_order(first_opp, 1, 1, 1900)
        {
            let _ = self.update_crm_opportunity_stage(1, first_opp, "Gewonnen", Some("won"));
            let _ = self.confirm_sales_order(ord.id);
            let _ = self.invoice_sales_order(ord.id, 202_612);
        }
        // Additional invoices/orders for Bank Reconciliation & GiroCode showcase
        if let Ok(ord2) = self.create_sales_order(&NewSalesOrder {
            company_id: 1,
            reference: "RE-2026-1042",
            buyer_name: "Nordstern Robotics GmbH (Demo)",
            buyer_vat: "DE301998877",
            product_id: 1,
            qty: 1,
            unit_net_minor: 320_000,
            vat_rate_bps: 1900,
        }) {
            let _ = self.confirm_sales_order(ord2.id);
            let _ = self.invoice_sales_order(ord2.id, 202_612);
        }
        if let Ok(ord3) = self.create_sales_order(&NewSalesOrder {
            company_id: 1,
            reference: "RE-2026-1043",
            buyer_name: "Spree MedTech AG (Demo)",
            buyer_vat: "DE305443322",
            product_id: 1,
            qty: 1,
            unit_net_minor: 185_000,
            vat_rate_bps: 1900,
        }) {
            let _ = self.confirm_sales_order(ord3.id);
        }

        // 5. 7 Banquet Room Bookings across the 10-Day Gantt (incl. Back-to-Back Adjacency!)
        let bookings: &[BookingSpec<'_>] = &[
            ("Tegeler Seeterrassen", "Palais + Galerie", "Hochzeit Becker", 0, "Hochzeit", 110, "2026-12-12T13:00", "2026-12-12T23:30", "bestaetigt"),
            ("Tegeler Seeterrassen", "Humboldtsaal", "Nordstern Jahresauftakt", 1, "Firmenfeier", 85, "2026-12-10T09:00", "2026-12-10T17:00", "option"),
            ("Tegeler Seeterrassen", "Humboldtsaal", "Abendempfang Havel Consult", 5, "Tagung", 65, "2026-12-10T17:00", "2026-12-10T22:00", "bestaetigt"),
            ("Tegeler Seeterrassen", "Kleiner Saal", "Hochzeit Vogt Besichtigung", 4, "Hochzeit", 140, "2026-12-14T15:00", "2026-12-14T21:00", "option"),
            ("Tegeler Seeterrassen", "Konferenzraum", "Vorstandstagung MedTech", 3, "Tagung", 48, "2026-12-09T08:30", "2026-12-09T16:30", "bestaetigt"),
            ("Restaurant Neumanns", "Kaminzimmer", "Weihnachtsmenü Spree MedTech", 3, "Firmenfeier", 50, "2026-12-11T18:00", "2026-12-11T23:00", "bestaetigt"),
            ("Neffes", "Gastraum", "50. Geburtstag Dr. Richter", 2, "Geburtstag", 45, "2026-12-13T17:00", "2026-12-13T23:00", "anfrage"),
        ];
        for (venue, room, title, cidx, etype, guests, from, until, state) in bookings {
            let cid = cids.get(*cidx).copied();
            let _ = self.create_banquet_booking(
                1,
                &NewBanquetBooking {
                    venue_name: (*venue).to_owned(),
                    room_name: (*room).to_owned(),
                    title: (*title).to_owned(),
                    contact_id: cid,
                    opportunity_id: opp_ids.get(*cidx).copied(),
                    contact_name: contact_specs.get(*cidx).map_or("Guest", |x| x.0).to_owned(),
                    event_type: (*etype).to_owned(),
                    guests: *guests,
                    occ_from: (*from).to_owned(),
                    occ_until: (*until).to_owned(),
                    event_start: (*from).to_owned(),
                    event_end: (*until).to_owned(),
                    state: (*state).to_owned(),
                    notes: String::new(),
                },
            );
        }

        // 6. Omnichannel Inbox Messages, Google Reviews & GHL Snippets
        let msgs: &[(usize, SixChannel, &str, &str)] = &[
            (0, SixChannel::Whatsapp, "inbound", "Hallo liebes Seeterrassen-Team! Können wir für unsere Hochzeit im Palais noch den veganen Vorspeisengang ergänzen?"),
            (0, SixChannel::Whatsapp, "outbound", "Sehr gerne! Wir haben das vegane Menü direkt im Bankett-Ablauf vermerkt und senden heute das aktualisierte PDF."),
            (1, SixChannel::Email, "inbound", "Betreff: Firmenfeier 85 Personen — Bitte senden Sie uns die Rechnung mit SEPA-QR für die Anzahlung."),
            (4, SixChannel::Fb, "inbound", "Meta Lead Ad (Tegeler Hochzeiten 2027): Interesse an Humboldtsaal für 140 Gäste, Wunschtermin Juni 2027."),
            (2, SixChannel::Sms, "inbound", "Kurze Frage zum 50. Geburtstag im Neffes: Können wir um 16:30 Uhr zum Dekorieren rein?"),
            (6, SixChannel::Gmb, "inbound", "[5/5 ★] Fantastisches Wiener Schnitzel im Neumanns und traumhafter Blick auf den Tegeler See — Service erstklassig!"),
            (3, SixChannel::Gmb, "inbound", "[5/5 ★] Perfekte Organisation unserer Weihnachtsfeier im Kaminzimmer. Gerne wieder im nächsten Jahr!"),
            (7, SixChannel::Email, "inbound", "Bitte nehmen Sie mich aus zukünftigen Werbe-Mailings heraus (DND Test)."),
        ];
        for (cidx, ch, dir, body) in msgs {
            let cid = cids.get(*cidx).copied().unwrap_or(1);
            let _ = self.ingest_inbox_message(1, cid, *ch, dir, body, "demo-seed");
        }
        let snippets = [
            ("Besichtigungstermin", "WhatsApp", "Vielen Dank für Ihre Anfrage! Wann passt Ihnen eine kurze Führung durch die Tegeler Seeterrassen diese Woche?"),
            ("Anzahlung SEPA QR", "Email", "Anbei erhalten Sie Ihre Rechnung inkl. 0%-Gebühren SEPA GiroCode zum schnellen Scannen in Ihrer Banking-App."),
            ("5-Sterne Google Danke", "GMB", "Herzlichen Dank für Ihre wunderbare Bewertung! Wir freuen uns schon darauf, Sie bald wieder bei uns zu begrüßen."),
            ("Vertrag E-Sign", "Email", "Ihren Bankettvertrag können Sie ganz bequem online über den beigefügten Signatur-Link unterschreiben."),
        ];
        for (title, ch, body) in snippets {
            let _ = self.upsert_inbox_snippet(1, title, ch, body);
        }

        // 7. Visual Restaurant POS Floor Plan Tables + 3 Live Open Checks + BSI TSE Session + Vouchers
        let table_specs: &[TableSpec<'_>] = &[
            ("Tegeler Seeterrassen", "Seeterrasse", 1, "Tisch 1", 4, 18, 26, "round"),
            ("Tegeler Seeterrassen", "Seeterrasse", 2, "Tisch 2", 4, 44, 26, "round"),
            ("Tegeler Seeterrassen", "Seeterrasse", 3, "Tisch 3", 6, 74, 26, "rect"),
            ("Tegeler Seeterrassen", "Seeterrasse", 4, "Seeblick 4", 8, 28, 68, "rect"),
            ("Tegeler Seeterrassen", "Seeterrasse", 5, "Seeblick 5", 6, 68, 68, "rect"),
            ("Restaurant Neumanns", "Kaminzimmer", 1, "Kamin 1", 4, 22, 30, "rect"),
            ("Restaurant Neumanns", "Kaminzimmer", 2, "Kamin 2", 4, 52, 30, "rect"),
            ("Restaurant Neumanns", "Kaminzimmer", 3, "Fenster 3", 6, 80, 34, "round"),
            ("Restaurant Neumanns", "Kaminzimmer", 4, "Stammtisch", 8, 46, 72, "rect"),
            ("Neffes", "Bar & Gastraum", 1, "Bar 1", 2, 20, 32, "round"),
            ("Neffes", "Bar & Gastraum", 2, "Lounge 2", 6, 52, 36, "rect"),
            ("Neffes", "Bar & Gastraum", 3, "Ecke 3", 4, 78, 68, "round"),
        ];
        let mut table_ids = Vec::new();
        for (v, fl, num, lbl, seats, x, y, shape) in table_specs {
            if let Ok(tid) = self.upsert_pos_table(1, v, fl, *num, lbl, *seats, *x, *y, shape) {
                table_ids.push(tid);
            }
        }
        if let (Some(&t1), Some(m_schnitzel), Some(m_wein)) = (table_ids.first(), menu_ids.get(3), menu_ids.get(7)) {
            let _ = self.save_pos_table_check(
                1,
                t1,
                4,
                "Seeblick",
                &[
                    PosCheckItem { menu_item_id: m_schnitzel.id, name: m_schnitzel.name.clone(), qty: 2, unit_minor: m_schnitzel.price_minor, vat_bps: m_schnitzel.vat_bps, course: "Main".to_owned() },
                    PosCheckItem { menu_item_id: m_wein.id, name: m_wein.name.clone(), qty: 1, unit_minor: m_wein.price_minor, vat_bps: m_wein.vat_bps, course: "Drinks".to_owned() },
                ],
            );
        }
        if let (Some(&t6), Some(m_zander), Some(m_burrata)) = (table_ids.get(5), menu_ids.get(4), menu_ids.get(5)) {
            let _ = self.save_pos_table_check(
                1,
                t6,
                2,
                "Kamin",
                &[
                    PosCheckItem { menu_item_id: m_zander.id, name: m_zander.name.clone(), qty: 2, unit_minor: m_zander.price_minor, vat_bps: m_zander.vat_bps, course: "Main".to_owned() },
                    PosCheckItem { menu_item_id: m_burrata.id, name: m_burrata.name.clone(), qty: 1, unit_minor: m_burrata.price_minor, vat_bps: m_burrata.vat_bps, course: "Starter".to_owned() },
                ],
            );
        }
        if let (Some(&t10), Some(m_burger), Some(m_pils)) = (table_ids.get(9), menu_ids.get(8), menu_ids.get(10)) {
            let _ = self.save_pos_table_check(
                1,
                t10,
                3,
                "Bar",
                &[
                    PosCheckItem { menu_item_id: m_burger.id, name: m_burger.name.clone(), qty: 2, unit_minor: m_burger.price_minor, vat_bps: m_burger.vat_bps, course: "Main".to_owned() },
                    PosCheckItem { menu_item_id: m_pils.id, name: m_pils.name.clone(), qty: 3, unit_minor: m_pils.price_minor, vat_bps: m_pils.vat_bps, course: "Drinks".to_owned() },
                ],
            );
        }
        // Open + close 1 POS session for Z-report history, then leave 1 live session open
        if let Ok(sess1) = self.open_pos_session(1, 30_000) {
            let _ = self.record_pos_sale(
                sess1.id,
                "seed-pos-1",
                1900,
                &PosReceiptInput {
                    amount_minor: 48_500,
                    method: PaymentMethod::Card,
                    is_german_fiscal: true,
                    tse: Some(TseStamp {
                        provider: TseProviderKind::FiskalyCloudV2,
                        tse_serial: "BSI-TSE-TEGELER-01".to_owned(),
                        transaction_number: 1001,
                        signature_counter: 1001,
                        signature_value: "TSE-SIG-DEMO-1001".to_owned(),
                        certified_bsi: true,
                    }),
                },
            );
            let _ = self.close_pos_session(sess1.id, 202_612);
        }
        let _ = self.open_pos_session(1, 25_000);
        let _ = self.issue_gift_voucher(1, 202_612, "SODHI-SEE-150", "Familie Weber (Demo)", 15_000);
        let _ = self.issue_gift_voucher(1, 202_612, "NEUMANNS-75", "Dr. Katrin Richter (Demo)", 7500);

        // 8. CAMT.053 Bank Transactions (Auto-Matched + Unmatched for Split-Screen Reconciliation!)
        let camt_xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<Document xmlns="urn:iso:std:iso:20022:tech:xsd:camt.053.001.08">
  <BkToCstmrStmt><Stmt>
    <Ntry><Amt Ccy="EUR">17612.00</Amt><CdtDbtInd>CRDT</CdtDbtInd><BookgDt><Dt>2026-12-06</Dt></BookgDt><AcctSvcrRef>TX-BECKER-01</AcctSvcrRef><NtryDtls><TxDtls><RmtInf><Ustrd>Anzahlung Hochzeit Becker INV-DEAL-1</Ustrd></RmtInf></TxDtls></NtryDtls></Ntry>
    <Ntry><Amt Ccy="EUR">3808.00</Amt><CdtDbtInd>CRDT</CdtDbtInd><BookgDt><Dt>2026-12-07</Dt></BookgDt><AcctSvcrRef>TX-NORDSTERN-02</AcctSvcrRef><NtryDtls><TxDtls><RmtInf><Ustrd>Anzahlung Nordstern Robotics Jahresauftakt</Ustrd></RmtInf></TxDtls></NtryDtls></Ntry>
    <Ntry><Amt Ccy="EUR">1420.50</Amt><CdtDbtInd>DBIT</CdtDbtInd><BookgDt><Dt>2026-12-07</Dt></BookgDt><AcctSvcrRef>TX-METRO-03</AcctSvcrRef><NtryDtls><TxDtls><RmtInf><Ustrd>Metro Cash Carry Einkauf RE-4481 Tegeler</Ustrd></RmtInf></TxDtls></NtryDtls></Ntry>
    <Ntry><Amt Ccy="EUR">2201.50</Amt><CdtDbtInd>CRDT</CdtDbtInd><BookgDt><Dt>2026-12-08</Dt></BookgDt><AcctSvcrRef>TX-SPREE-04</AcctSvcrRef><NtryDtls><TxDtls><RmtInf><Ustrd>Spree MedTech Anzahlung Weihnachtsessen</Ustrd></RmtInf></TxDtls></NtryDtls></Ntry>
  </Stmt></BkToCstmrStmt>
</Document>"#;
        let _ = self.import_camt053_bank_statement(1, 202_612, "DE89370400440532013000", camt_xml);
        let _ = self.create_sepa_pain001_batch(
            1,
            202_612,
            &SepaBatchRequest {
                msg_id: "PAIN-2026-DEMO1".to_owned(),
                execution_date: "2026-12-09".to_owned(),
                debtor_name: "Sodhi Gastro Group GmbH".to_owned(),
                debtor_iban: "DE89370400440532013000".to_owned(),
                creditor_name: "Metro Cash & Carry Berlin".to_owned(),
                creditor_iban: "DE44500105175407324931".to_owned(),
                amount_minor: 142_050,
                threshold_minor: 100_000,
                remittance_info: "RE-4481 Lebensmittel Tegeler Seeterrassen".to_owned(),
                passkey_cosigned: true,
            },
        );

        // 9. 9 Messy Real-World Documents Auto-Sorted Across ALL 9 GoBD Folders (01..09)
        let docs: &[(&str, &str)] = &[
            ("scan_001.txt", "EINGANGSRECHNUNG Nr. RE-4481 vom 2026-12-05\nLieferant: Metro Cash & Carry Deutschland GmbH\nStandort: Tegeler Seeterrassen\nBruttobetrag: 1.420,50 EUR inkl. 7% / 19% MwSt."),
            ("ausgangsrechnung_nordstern.txt", "AUSGANGSRECHNUNG Nr. RE-2026-1042 vom 2026-12-06\nKunde: Nordstern Robotics GmbH\nSodhi Gastro Group GmbH stellt in Rechnung für Tegeler Seeterrassen\nEndbetrag: 3.808,00 EUR"),
            ("berliner_sparkasse_dez.xml", "CAMT.053 Kontoauszug Dezember 2026\nBerliner Sparkasse DE89370400440532013000\nSodhi Gastro Group GmbH Saldo: 48.210,00 EUR"),
            ("pachtvertrag_scan.txt", "PACHTVERTRAG / GEWERBEMIETVERTRAG vom 2026-11-15\nObjekt: Restaurant Neumanns Kaminzimmer\nVermieter: Immobilien Reinickendorf GmbH\nLaufzeit: 10 Jahre"),
            ("elster_ustva_nov.txt", "FINANZAMT REINICKENDORF — UStVA Umsatzsteuer-Voranmeldung 11/2026\nSteuernummer: 17/410/01234\nSodhi Gastro Group GmbH Zahllast: 4.180,00 EUR"),
            ("personal_lohn_nov.txt", "LOHNABRECHNUNG & GEHALT PERSONAL November 2026\nMitarbeiter Service & Küche Neffes\nLohn- und Gehaltsabrechnung Brutto: 18.950,00 EUR"),
            ("bankett_ablauf_becker.txt", "BANKETT-ABLAUFPLAN Hochzeit Becker 2026-12-12\nStandort: Tegeler Seeterrassen Palais + Galerie\n110 Gäste · Sektempfang 15:00 · Dinner 18:00 · Mitternachtssnack 23:00"),
            ("tse_zbon_20261207.txt", "KASSE Z-BON / TAGESABSCHLUSS BSI TSE KassenSichV 2026-12-07\nRestaurant Neumanns Kasse 1\nTagesumsatz Brutto: 2.840,00 EUR · TSE-Signatur OK"),
            ("hygiene_checkliste.txt", "HACCP Temperatur- und Hygieneliste Dezember 2026\nKühlhaus Tegeler Seeterrassen & Neffes\nAlle Messwerte im Sollbereich (2,4 °C)."),
        ];
        for (fname, content) in docs {
            let _ = self.ingest_and_autosort_document(
                1,
                Some(vault_root),
                &DocIngestRequest {
                    original_filename: (*fname).to_owned(),
                    raw_bytes: content.as_bytes().to_vec(),
                    text_override: Some((*content).to_owned()),
                    hint: None,
                    classifier_source: "builtin-gobd".to_owned(),
                },
            );
        }

        // 10. 3 German E-Sign Templates + 2 Signing Requests (1 Live Pending, 1 Signed & Archived)
        let t1 = self.upsert_sign_template(
            1,
            "Bankettvertrag Tegeler Seeterrassen",
            "Banquet",
            "BANKETTVERTRAG — TEGELER SEETERRASSEN\n\nZwischen Sodhi Gastro Group GmbH (Tegeler Seeterrassen, Wilkestraße 1, 13507 Berlin) und dem Veranstalter wird die verbindliche Raumbelegung samt Bewirtung vereinbart.\n\n1. Anzahlung: 30% bei Vertragsabschluss per SEPA GiroCode.\n2. Finale Gästezahl: verbindlich bis 7 Werktage vor Veranstaltungsbeginn.\n3. Stornierungsbedingungen gemäß Gastro-AGB.",
            r#"[{"label":"Unterschrift Veranstalter","required":true},{"label":"Datum","required":true}]"#,
        )?;
        let _ = self.upsert_sign_template(
            1,
            "Catering-AGB & Anzahlungsvereinbarung",
            "Catering",
            "CATERING-VEREINBARUNG — SODHI GASTRO GROUP GMBH\n\nLieferung, Aufbau, Servicepersonal und Geschirr gemäß vereinbartem Angebot.",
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
            let _ = self.complete_sign_request(&req2.token, "Anna & Lukas Becker (Demo)", "Anna & Lukas Becker", Some(vault_root));
        }

        // 11. 4 GHL Visual Workflow Automations + Trigger Links + Ad Spend + CAPI Outbox
        let wf_specs = [
            (
                "Banquet Enquiry Instant Concierge",
                "Replies via WhatsApp within 30s when a wedding/event enquiry lands, creates CRM deal & alerts manager.",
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
                "GoBD Lock + ML-DSA-65 Audit Signature",
                r#"[{"kind":"action","label":"Auto-Rename Canonical GoBD Path"},{"kind":"action","label":"Notify Buchhaltung"}]"#,
            ),
        ];
        for (name, desc, trig, cond, steps) in wf_specs {
            let _ = self.upsert_workflow_rule(1, name, desc, trig, cond, steps, true);
        }
        let _ = self.create_trigger_link(1, "hochzeit-2027", "Tegeler Seeterrassen Hochzeiten 2027", "https://tegeler-seeterrassen.de/hochzeit");
        let _ = self.create_trigger_link(1, "neumanns-tisch", "Neumanns Tischreservierung", "https://restaurant-neumanns.de");
        let _ = self.record_ad_spend(1, "meta_ads", "Tegeler Hochzeiten 2027", 95_000, "2026-12");
        let _ = self.record_ad_spend(1, "google_ads", "Tagung Berlin Reinickendorf", 62_000, "2026-12");
        let _ = self.queue_capi_conversion(&CapiDispatchRequest {
            company_id: 1,
            contact_id: cids.first().copied().unwrap_or(1),
            destination: AdDestination::MetaCapi,
            event_name: "Purchase".to_owned(),
            event_id: "evt-becker-inv-1".to_owned(),
            source_doc: "INV-DEAL-1".to_owned(),
            requires_posted_revenue: true,
            source_posted: true,
            revenue_minor: 1_761_200,
        });

        // 12. Team Roster, Weekly Shift Gantt & Live Attendance Clock
        let emps: &[(&str, &str, &str, &str, u64, bool)] = &[
            ("Laura Bergmann", "Bankettleitung", "Tegeler Seeterrassen", "laura@example.de", 2400, true),
            ("Daniel Schuster", "Küchenchef", "Tegeler Seeterrassen", "daniel@example.de", 2600, true),
            ("Mina Demir", "Serviceleitung", "Restaurant Neumanns", "mina@example.de", 2100, false),
            ("Jonas Richter", "Chef de Rang", "Restaurant Neumanns", "jonas@example.de", 1850, false),
            ("Sofia Lindner", "Bar & Schichtleitung", "Neffes", "sofia@example.de", 1950, false),
            ("Leon Wagner", "Service & Bankett", "Tegeler Seeterrassen", "leon@example.de", 1650, false),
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
            (0, "Tegeler Seeterrassen", "Bankettleitung", "2026-12-09", "08:00", "16:30"),
            (0, "Tegeler Seeterrassen", "Bankettleitung", "2026-12-10", "08:30", "18:00"),
            (0, "Tegeler Seeterrassen", "Bankettleitung", "2026-12-12", "12:00", "23:30"),
            (1, "Tegeler Seeterrassen", "Küche", "2026-12-10", "09:00", "21:00"),
            (1, "Tegeler Seeterrassen", "Küche", "2026-12-12", "11:00", "23:00"),
            (2, "Restaurant Neumanns", "Serviceleitung", "2026-12-11", "16:00", "23:30"),
            (2, "Restaurant Neumanns", "Serviceleitung", "2026-12-12", "16:00", "23:30"),
            (3, "Restaurant Neumanns", "Service", "2026-12-11", "17:00", "23:30"),
            (4, "Neffes", "Bar", "2026-12-11", "17:00", "01:00"),
            (4, "Neffes", "Bar", "2026-12-13", "16:00", "23:30"),
            (5, "Tegeler Seeterrassen", "Bankett", "2026-12-12", "13:00", "23:30"),
            (5, "Tegeler Seeterrassen", "Bankett", "2026-12-14", "14:00", "21:30"),
        ];
        for (eidx, venue, role, date, s, e) in shifts {
            let _ = self.create_staff_shift(1, eids.get(*eidx).copied(), venue, role, date, s, e, "");
        }

        // 13. Wave 1-3 Production Entities: Multi-Line Banquet Quote, Vendor Bills, KDS Tickets,
        // Inventory/FIFO, Subscriptions, Fixed Assets, Loyalty Wallet, Projects, Campaigns, Forms,
        // Multi-Company GmbHs & Role Users!
        self.ensure_slice10_tables()?;
        let _ = self.create_multiline_order(
            1,
            "QT-2026-8801",
            "Markus & Elena Vogt (Demo)",
            "",
            &[
                NewOrderLine { description: "Humboldtsaal Raummiete Wochenende".to_owned(), qty: 1, unit_net_minor: 100_000, vat_rate_bps: 1900, discount_bps: 0 },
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
                venue_name: "Tegeler Seeterrassen".to_owned(),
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
                venue_name: "Restaurant Neumanns".to_owned(),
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
            ("BEV-PILS-KEG30", "4006381333955", "Berliner Pilsner 30L Fass", 18_500, 7200, 14_i64),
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
        let _ = self.create_purchase_order(1, "PO-2026-301", "Getränke Hoffmann Berlin", "BEV-PILS-KEG30", "Berliner Pilsner 30L Fass", 10, 7200);
        let _ = self.create_purchase_order(1, "PO-2026-302", "Frischeparadies Berlin", "FOOD-KALB-KG", "Kalbsrücken Frisch (kg)", 15, 2450);
        let _ = self.create_fixed_asset(1, "Rational iCombi Pro 10-1/1 (Tegeler Küche)", 1_450_000, 50_000, 60);
        let _ = self.create_fixed_asset(1, "Seeterrasse Sonnenschirme & Bestuhlung", 680_000, 20_000, 48);
        let _ = self.create_subscription(1, "Havel Consult Partners (Demo)", "Monatliche Tagungs-Flatrate (4 Termine)", ProductKind::Service, 180_000, 1900);
        let _ = self.create_subscription(1, "Nordstern Robotics GmbH (Demo)", "Team-Lunch Abo Neumanns", ProductKind::Service, 125_000, 1900);
        for (idx, stamps, pts) in [(0_usize, 7_u64, 340_u64), (2, 4, 180), (6, 9, 520)] {
            if let Some(&cid) = cids.get(idx) {
                let _ = self.award_loyalty_points(1, cid, stamps, pts);
            }
        }
        for (proj, venue, title, desc, assignee, prio, due) in [
            ("Hochzeit Becker", "Tegeler Seeterrassen", "Sitzplan Palais + Galerie finalisieren", "110 Gäste inkl. Kindertisch & DJ-Pult", "Laura Bergmann", "high", "2026-12-10"),
            ("Hochzeit Becker", "Tegeler Seeterrassen", "Vegane Vorspeisen-Vorbereitung bestätigen", "Zutaten über Frischeparadies bestellen", "Daniel Schuster", "high", "2026-12-11"),
            ("Mitarbeiteranfragen", "Restaurant Neumanns", "Urlaubsantrag Weihnachten prüfen (Staff Request)", "Schichtübergabe mit Jonas abstimmen", "Mina Demir", "normal", "2026-12-12"),
            ("Mitarbeiteranfragen", "Neffes", "Neue Espressomühle Wartung anfragen", "Siebträger-Druck schwankt leicht", "Sofia Lindner", "normal", "2026-12-13"),
            ("Jahresabschluss 2026", "Tegeler Seeterrassen", "DATEV EXTF & GoBD Belege für Steuerberater prüfen", "Alle 9 Ordner vollständig signiert", "Laura Bergmann", "normal", "2026-12-20"),
        ] {
            let _ = self.create_project_task(1, proj, venue, title, desc, assignee, prio, due, None);
        }
        let _ = self.create_and_send_campaign(
            1,
            "Wintermenü & Weihnachtsfeiern 2026",
            "email",
            "All",
            "Exklusive Termine für Ihre Weihnachtsfeier am Tegeler See",
            "Sichern Sie sich jetzt die letzten freien Termine im Kaminzimmer oder Palais.",
        );
        let _ = self.upsert_custom_form(
            1,
            "banquet-enquiry",
            "Bankett- & Veranstaltungsanfrage",
            "Offizielle Anfrage für Hochzeiten, Firmenfeiern & Tagungen der Sodhi Gastro Group.",
            r#"[{"name":"name","label":"Name","type":"text","required":true},{"name":"email","label":"E-Mail","type":"email","required":true},{"name":"guests","label":"Gästezahl","type":"number","required":true}]"#,
        );
        let _ = self.upsert_custom_form(
            1,
            "staff-request",
            "Mitarbeiteranfrage / Staff Request",
            "Interne Dienstplan-, Urlaubs- und Materialanfragen für alle Betriebe.",
            r#"[{"name":"name","label":"Mitarbeiter/in","type":"text","required":true},{"name":"venue","label":"Betrieb","type":"text","required":true},{"name":"message","label":"Anliegen","type":"textarea","required":true}]"#,
        );
        for (name, lf, vat, iban) in [
            ("Sodhi Gastro Group GmbH", "Holding GmbH", "DE299112233", "DE89370400440532013000"),
            ("Tegeler Seeterrassen Betriebs GmbH", "GmbH", "DE299112244", "DE89370400440532013001"),
            ("Gastronomische Betriebe B. Sodhi GmbH (Neumanns)", "GmbH", "DE299112255", "DE89370400440532013002"),
            ("Neffes Gastro GmbH", "GmbH", "DE299112266", "DE89370400440532013003"),
        ] {
            let _ = self.upsert_company_entity(name, lf, vat, iban, "Berlin");
        }
        for (email, dn, role) in [
            ("owner@sodhi-gastro.demo", "Inhaber / Owner (Passkey)", "owner"),
            ("manager@sodhi-gastro.demo", "Laura Bergmann · Bankettleitung", "manager"),
            ("pos@sodhi-gastro.demo", "Jonas Richter · Service / POS", "waiter_pos"),
            ("steuerberater@kanzlei.demo", "Steuerberater (Read-Only GoBD)", "accountant_readonly"),
        ] {
            let _ = self.upsert_app_user(email, dn, role);
        }

        let rep = self.verify_all()?;
        Ok(format!(
            "SEED_DEMO_OK: verified={} moves={} audit_links={}",
            rep.ok, rep.posted_moves_checked, rep.audit_entries_verified
        ))
    }
}
