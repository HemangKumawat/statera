//! Deterministic, zero-PII multi-venue hospitality workspace seeder (`statera seed-demo`).

mod demo_ops;
mod demo_phase17;
mod demo_phase18;
mod demo_phase19;
mod demo_phase20_ota;

use std::path::Path;

use statera_core::attribution::{AdDestination, SixChannel};
use statera_core::growth::{Channel, ConsentBasis, DndStatus, hospitality_snapshot_preset};
use statera_core::hospitality::DiningMode;
use statera_core::pos::{PaymentMethod, PosReceiptInput, TseProviderKind, TseStamp};

use crate::db::{StateraDb, StoreError};
use crate::slice2::current_period_id;
use crate::slice34::{NewProduct, NewSalesOrder};
use crate::slice6::NewOpportunity;
use crate::slice7::CapiDispatchRequest;
use crate::slice8::{DocIngestRequest, NewMenuItem, SepaBatchRequest};
use crate::slice9::{ContactMetaRow, NewBanquetBooking, NewTableReservation, PosCheckItem};

type ContactSpec<'a> = (&'a str, &'a str, &'a str, &'a str, bool, u64, &'a str, &'a str, &'a str);
type BookingSpec<'a> = (&'a str, &'a str, &'a str, usize, &'a str, u64, &'a str, &'a str, &'a str);
type TableSpec<'a> = (&'a str, &'a str, u64, &'a str, u64, u64, u64, &'a str);

impl StateraDb {
    /// Populate a rich, zero-PII multi-venue hospitality workspace across all Statera modules.
    pub fn seed_hospitality_demo(&mut self, vault_root: &Path) -> Result<String, StoreError> {
        if self.is_latched_de_prod()? {
            return Err(StoreError::Forbidden(
                "Hospitality demo seeding is forbidden in latched German KassenSichV de_prod".to_owned(),
            ));
        }
        let period_id = current_period_id();
        let _ = self.init_company("Lindenhof Gastro Group GmbH", "DE", "hospitality", "DE299112233");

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

        // 1. Multi-Venue Event Halls & Restaurants
        let rooms: &[(&str, &str, u64, u64, &str)] = &[
            ("Lindenhof Gartenhaus", "Großer Saal + Galerie", 750, 1000, "1400 m² · €1,500 weekday / €1,750 weekend"),
            ("Lindenhof Gartenhaus", "Kleiner Saal", 250, 300, "350 m² · €800 weekday / €1,000 weekend"),
            ("Lindenhof Gartenhaus", "Seesaal", 160, 200, "230 m² · €800 weekday / €1,000 weekend"),
            ("Lindenhof Gartenhaus", "Konferenzraum", 90, 120, "135 m² · €900 weekday / €1,200 weekend"),
            ("Lindenhof Gartenhaus", "Seecafé", 60, 70, "70 m² · €600 weekday / €800 weekend"),
            ("Lindenhof Gartenhaus", "Uferbar", 0, 80, "Waterfront bar & cocktail reception"),
            ("Lindenhof Gartenhaus", "Gartenhalle", 0, 200, "Garden pavilion"),
            ("Lindenhof Gartenhaus", "Clublounge", 30, 40, "Private lounge"),
            ("Lindenhof Gartenhaus", "Hochzeitszimmer", 35, 50, "Intimate wedding suite"),
            ("Kaminhaus Bistro", "Kaminzimmer", 55, 75, "Historic fireplace dining room"),
            ("Kaminhaus Bistro", "Wintergarten", 42, 60, "Sunlit garden terrace"),
            ("Ecklokal Nord", "Gastraum", 65, 90, "Neighborhood bistro & bar"),
            ("Ecklokal Nord", "Terrasse", 40, 55, "Summer street terrace"),
        ];
        for (venue, room, seated, standing, notes) in rooms {
            let _ = self.add_venue_space(1, venue, room, *seated, *standing, notes);
        }

        // 2. German Hospitality Menu (19% Dine-In / 7% Takeaway automatic VAT)
        // 2026 German § 12 Abs. 2 Nr. 15 UStG: Food = 7% (Takeaway tier), Beverages = 19% (DineIn tier)
        let menu_spec: &[(&str, &str, &str, u64, DiningMode, &str)] = &[
            ("Lindenhof Gartenhaus", "Bankett", "Hochzeitsbuffet Deluxe p.P.", 8900, DiningMode::Takeaway, "A,C,G"),
            ("Lindenhof Gartenhaus", "Bankett", "Sektempfang & Fingerfood p.P.", 2400, DiningMode::DineIn, "O"),
            ("Lindenhof Gartenhaus", "Getränke", "Getränkepauschale 6h p.P.", 5400, DiningMode::DineIn, "O"),
            ("Kaminhaus Bistro", "Hauptgerichte", "Wiener Schnitzel vom Kalb", 2850, DiningMode::Takeaway, "A,C,G"),
            ("Kaminhaus Bistro", "Hauptgerichte", "Zanderfilet gebraten", 2690, DiningMode::Takeaway, "D,G"),
            ("Kaminhaus Bistro", "Vorspeisen", "Burrata & geschmorte Tomaten", 1450, DiningMode::Takeaway, "G"),
            ("Kaminhaus Bistro", "Dessert", "Kaiserschmarrn mit Zwetschgen", 1250, DiningMode::Takeaway, "A,C,G"),
            ("Kaminhaus Bistro", "Getränke", "Riesling Grauburgunder 0.75l", 3400, DiningMode::DineIn, "O"),
            ("Ecklokal Nord", "Hauptgerichte", "Hausgemachter Smash Burger & Fries", 1790, DiningMode::Takeaway, "A,C,G"),
            ("Ecklokal Nord", "Hauptgerichte", "Trüffel-Tagliatelle", 1950, DiningMode::Takeaway, "A,C,G"),
            ("Ecklokal Nord", "Getränke", "Pilsner vom Fass 0.4l", 490, DiningMode::DineIn, "A"),
            ("Ecklokal Nord", "Getränke", "Espresso Martini", 1150, DiningMode::DineIn, ""),
            ("Ecklokal Nord", "Takeaway", "Lunchbox Schnitzel (7% Außer-Haus)", 1490, DiningMode::Takeaway, "A,C"),
            ("Lindenhof Gartenhaus", "Takeaway", "Kuchenbox Hausgemacht (7% MwSt)", 1190, DiningMode::Takeaway, "A,C,G"),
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

        // 3. Synthetic Demo Contacts + Smart List Scores + DSGVO/DND
        let contact_specs: &[ContactSpec<'_>] = &[
            ("Anna & Lukas Becker (Demo)", "becker.demo@example.de", "+4915100001001", "meta_hochzeit_2027", false, 94, "Hochzeit", "", "Lindenhof Gartenhaus"),
            ("Nordstern Robotics GmbH (Demo)", "events.nordstern@example.de", "+493000002002", "google_ads_tagung", false, 88, "Firmenfeier", "Nordstern Robotics GmbH", "Lindenhof Gartenhaus"),
            ("Dr. Katrin Richter (Demo)", "k.richter@example.de", "+4917000003003", "website-banquet-form", false, 81, "Geburtstag", "", "Ecklokal Nord"),
            ("Spree MedTech AG (Demo)", "hr.spreemed@example.de", "+493000004004", "linkedin_b2b", false, 76, "Firmenfeier", "Spree MedTech AG", "Kaminhaus Bistro"),
            ("Markus & Elena Vogt (Demo)", "vogt.hochzeit@example.de", "+4915200005005", "instagram_reel", false, 91, "Hochzeit", "", "Lindenhof Gartenhaus"),
            ("Havel Consult Partners (Demo)", "office.havel@example.de", "+493000006006", "referral", false, 68, "Tagung", "Havel Consult", "Lindenhof Gartenhaus"),
            ("Thomas Hoffmann (Demo)", "t.hoffmann@example.de", "+4916000007007", "gbp_maps", false, 62, "Stammgast", "", "Kaminhaus Bistro"),
            ("Sabine Krause — DND Test (Demo)", "s.krause@example.de", "+4917100008008", "meta_lead", true, 40, "Opt-Out Demo", "", "Ecklokal Nord"),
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
                custom_fields_json: r#"{"street":"Seestraße 14","city":"Berlin","postal_code":"13507"}"#.to_owned(),
            });
            cids.push(c.id);
        }

        // 4. 10 Pipeline Deals Across 6 Hospitality Stages
        let opp_specs: &[(usize, &str, &str, u64)] = &[
            (0, "Gewonnen", "Hochzeit Becker · Großer Saal + Galerie (110p)", 1_480_000),
            (1, "Option", "Nordstern Robotics Jahresauftakt (85p)", 920_000),
            (4, "Option", "Hochzeit Vogt · Seesaal (140p)", 1_650_000),
            (3, "Angebot", "Spree MedTech Weihnachtsessen Kaminzimmer (50p)", 540_000),
            (5, "Angebot", "Havel Consult Q1 Konferenz (70p)", 680_000),
            (2, "Besichtigung", "50. Geburtstag Dr. Richter · Ecklokal Nord (45p)", 390_000),
            (4, "Besichtigung", "Sektempfang Gartenhalle Sommer 2027 (90p)", 450_000),
            (6, "Qualifiziert", "Familienjubiläum Hoffmann · Wintergarten (35p)", 280_000),
            (1, "Anfrage", "Sommerfest Tech-Team Sonnenterrasse (180p)", 1_850_000),
            (7, "Anfrage", "Privatfeier Clublounge Anfrage (25p)", 160_000),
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

        if let Some(&first_opp) = opp_ids.first()
            && let Ok(ord) = self.convert_opportunity_to_order(first_opp, 1, 1, 1900)
        {
            let _ = self.update_crm_opportunity_stage(1, first_opp, "Gewonnen", Some("won"));
            let _ = self.confirm_sales_order(ord.id);
            let _ = self.invoice_sales_order(ord.id, period_id);
        }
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
            let _ = self.invoice_sales_order(ord2.id, period_id);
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

        // 5. 7 Banquet Room Bookings (incl. Back-to-Back Adjacency)
        let bookings: &[BookingSpec<'_>] = &[
            ("Lindenhof Gartenhaus", "Großer Saal + Galerie", "Hochzeit Becker", 0, "Hochzeit", 110, "2026-12-12T13:00", "2026-12-12T23:30", "bestaetigt"),
            ("Lindenhof Gartenhaus", "Seesaal", "Nordstern Jahresauftakt", 1, "Firmenfeier", 85, "2026-12-10T09:00", "2026-12-10T17:00", "option"),
            ("Lindenhof Gartenhaus", "Seesaal", "Abendempfang Havel Consult", 5, "Tagung", 65, "2026-12-10T17:00", "2026-12-10T22:00", "bestaetigt"),
            ("Lindenhof Gartenhaus", "Kleiner Saal", "Hochzeit Vogt Besichtigung", 4, "Hochzeit", 140, "2026-12-14T15:00", "2026-12-14T21:00", "option"),
            ("Lindenhof Gartenhaus", "Konferenzraum", "Vorstandstagung MedTech", 3, "Tagung", 48, "2026-12-09T08:30", "2026-12-09T16:30", "bestaetigt"),
            ("Kaminhaus Bistro", "Kaminzimmer", "Weihnachtsmenü Spree MedTech", 3, "Firmenfeier", 50, "2026-12-11T18:00", "2026-12-11T23:00", "bestaetigt"),
            ("Ecklokal Nord", "Gastraum", "50. Geburtstag Dr. Richter", 2, "Geburtstag", 45, "2026-12-13T17:00", "2026-12-13T23:00", "anfrage"),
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
                    option_expires_at: if *state == "option" {
                        from.get(..10).unwrap_or("").to_owned()
                    } else {
                        String::new()
                    },
                    notes: String::new(),
                },
            );
        }

        // 6. Omnichannel Inbox, Google Reviews & Snippets
        let msgs: &[(usize, SixChannel, &str, &str)] = &[
            (0, SixChannel::Whatsapp, "inbound", "Hallo liebes Lindenhof-Team! Können wir für unsere Hochzeit noch den veganen Vorspeisengang ergänzen?"),
            (0, SixChannel::Whatsapp, "outbound", "Sehr gerne! Wir haben das vegane Menü direkt im Bankett-Ablauf vermerkt und senden heute das aktualisierte PDF."),
            (1, SixChannel::Email, "inbound", "Betreff: Firmenfeier 85 Personen — Bitte senden Sie uns die Rechnung mit SEPA-QR für die Anzahlung."),
            (4, SixChannel::Fb, "inbound", "Meta Lead Ad (Hochzeiten 2027): Interesse am Seesaal für 140 Gäste, Wunschtermin Juni 2027."),
            (2, SixChannel::Sms, "inbound", "Kurze Frage zum 50. Geburtstag im Ecklokal Nord: Können wir um 16:30 Uhr zum Dekorieren rein?"),
            (6, SixChannel::Gmb, "inbound", "[5/5 ★] Fantastisches Wiener Schnitzel im Kaminhaus Bistro und herrlicher Blick auf den See — Service erstklassig!"),
            (3, SixChannel::Gmb, "inbound", "[5/5 ★] Perfekte Organisation unserer Weihnachtsfeier im Kaminzimmer. Gerne wieder im nächsten Jahr!"),
            (7, SixChannel::Email, "inbound", "Bitte nehmen Sie mich aus zukünftigen Werbe-Mailings heraus (DND Test)."),
        ];
        for (cidx, ch, dir, body) in msgs {
            let cid = cids.get(*cidx).copied().unwrap_or(1);
            let _ = self.ingest_inbox_message(1, cid, *ch, dir, body, "demo-seed");
        }
        let snippets = [
            ("Besichtigungstermin", "WhatsApp", "Vielen Dank für Ihre Anfrage! Wann passt Ihnen eine kurze Führung durch unser Gartenhaus diese Woche?"),
            ("Anzahlung SEPA QR", "Email", "Anbei erhalten Sie Ihre Rechnung inkl. 0%-Gebühren SEPA GiroCode zum schnellen Scannen in Ihrer Banking-App."),
            ("5-Sterne Google Danke", "GMB", "Herzlichen Dank für Ihre wunderbare Bewertung! Wir freuen uns schon darauf, Sie bald wieder bei uns zu begrüßen."),
            ("Vertrag E-Sign", "Email", "Ihren Bankettvertrag können Sie ganz bequem online über den beigefügten Signatur-Link unterschreiben."),
        ];
        for (title, ch, body) in snippets {
            let _ = self.upsert_inbox_snippet(1, title, ch, body);
        }

        // 7. Visual Restaurant POS Floor Plan Tables + Open Checks + Honest Sandbox POS Session
        let table_specs: &[TableSpec<'_>] = &[
            ("Lindenhof Gartenhaus", "Sonnenterrasse", 1, "Tisch 1", 4, 18, 26, "round"),
            ("Lindenhof Gartenhaus", "Sonnenterrasse", 2, "Tisch 2", 4, 44, 26, "round"),
            ("Lindenhof Gartenhaus", "Sonnenterrasse", 3, "Tisch 3", 6, 74, 26, "rect"),
            ("Lindenhof Gartenhaus", "Sonnenterrasse", 4, "Lindenhof 4", 8, 28, 68, "rect"),
            ("Lindenhof Gartenhaus", "Sonnenterrasse", 5, "Lindenhof 5", 6, 68, 68, "rect"),
            ("Kaminhaus Bistro", "Kaminzimmer", 1, "Kamin 1", 4, 22, 30, "rect"),
            ("Kaminhaus Bistro", "Kaminzimmer", 2, "Kamin 2", 4, 52, 30, "rect"),
            ("Kaminhaus Bistro", "Kaminzimmer", 3, "Fenster 3", 6, 80, 34, "round"),
            ("Kaminhaus Bistro", "Kaminzimmer", 4, "Stammtisch", 8, 46, 72, "rect"),
            ("Ecklokal Nord", "Bar & Gastraum", 1, "Bar 1", 2, 20, 32, "round"),
            ("Ecklokal Nord", "Bar & Gastraum", 2, "Lounge 2", 6, 52, 36, "rect"),
            ("Ecklokal Nord", "Bar & Gastraum", 3, "Ecke 3", 4, 78, 68, "round"),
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
                "Lindenhof",
                &[
                    PosCheckItem { menu_item_id: m_schnitzel.id, name: m_schnitzel.name.clone(), qty: 1, unit_minor: m_schnitzel.price_minor, vat_bps: m_schnitzel.vat_bps, course: "Main".to_owned(), seat_no: Some(1) },
                    PosCheckItem { menu_item_id: m_schnitzel.id, name: m_schnitzel.name.clone(), qty: 1, unit_minor: m_schnitzel.price_minor, vat_bps: m_schnitzel.vat_bps, course: "Main".to_owned(), seat_no: Some(2) },
                    PosCheckItem { menu_item_id: m_wein.id, name: m_wein.name.clone(), qty: 1, unit_minor: m_wein.price_minor, vat_bps: m_wein.vat_bps, course: "Drinks".to_owned(), seat_no: None },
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
                    PosCheckItem { menu_item_id: m_zander.id, name: m_zander.name.clone(), qty: 1, unit_minor: m_zander.price_minor, vat_bps: m_zander.vat_bps, course: "Main".to_owned(), seat_no: Some(1) },
                    PosCheckItem { menu_item_id: m_zander.id, name: m_zander.name.clone(), qty: 1, unit_minor: m_zander.price_minor, vat_bps: m_zander.vat_bps, course: "Main".to_owned(), seat_no: Some(2) },
                    PosCheckItem { menu_item_id: m_burrata.id, name: m_burrata.name.clone(), qty: 1, unit_minor: m_burrata.price_minor, vat_bps: m_burrata.vat_bps, course: "Starter".to_owned(), seat_no: None },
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
                    PosCheckItem { menu_item_id: m_burger.id, name: m_burger.name.clone(), qty: 1, unit_minor: m_burger.price_minor, vat_bps: m_burger.vat_bps, course: "Main".to_owned(), seat_no: Some(1) },
                    PosCheckItem { menu_item_id: m_burger.id, name: m_burger.name.clone(), qty: 1, unit_minor: m_burger.price_minor, vat_bps: m_burger.vat_bps, course: "Main".to_owned(), seat_no: Some(2) },
                    PosCheckItem { menu_item_id: m_pils.id, name: m_pils.name.clone(), qty: 1, unit_minor: m_pils.price_minor, vat_bps: m_pils.vat_bps, course: "Drinks".to_owned(), seat_no: Some(1) },
                    PosCheckItem { menu_item_id: m_pils.id, name: m_pils.name.clone(), qty: 1, unit_minor: m_pils.price_minor, vat_bps: m_pils.vat_bps, course: "Drinks".to_owned(), seat_no: Some(2) },
                    PosCheckItem { menu_item_id: m_pils.id, name: m_pils.name.clone(), qty: 1, unit_minor: m_pils.price_minor, vat_bps: m_pils.vat_bps, course: "Drinks".to_owned(), seat_no: Some(3) },
                ],
            );
        }
        // Seed one live upcoming table booking for today so Floor Plan shows Seated + Booked + Empty side by side.
        if let Some(&t_booked) = table_ids.get(10) {
            let today = chrono::Utc::now().format("%Y-%m-%d").to_string();
            let _ = self.book_pos_table(
                1,
                &NewTableReservation {
                    table_id: t_booked,
                    guest_name: "Elena Weber (Demo)".to_owned(),
                    guest_email: "elena.weber@demo.local".to_owned(),
                    guest_phone: "+49 30 5550192".to_owned(),
                    party_size: 4,
                    res_date: today,
                    start_time: "18:00".to_owned(),
                    end_time: "20:00".to_owned(),
                    notes: "Geburtstagstisch am Fenster".to_owned(),
                },
            );
        }
        if let Ok(sess1) = self.open_pos_session(1, 30_000) {
            let _ = self.record_pos_sale(
                sess1.id,
                "seed-pos-1",
                1900,
                &PosReceiptInput {
                    amount_minor: 48_500,
                    method: PaymentMethod::Card,
                    is_german_fiscal: false,
                    tse: Some(TseStamp {
                        provider: TseProviderKind::SandboxUnverified,
                        tse_serial: "SANDBOX-DEMO-01".to_owned(),
                        transaction_number: 1001,
                        signature_counter: 1001,
                        signature_value: "SANDBOX-SIG-DEMO-1001".to_owned(),
                        certified_bsi: false,
                    }),
                },
            );
            let _ = self.close_pos_session(sess1.id, period_id);
        }
        let _ = self.open_pos_session(1, 25_000);
        let _ = self.issue_gift_voucher(1, period_id, "LINDENHOF-150", "Familie Weber (Demo)", 15_000);
        let _ = self.issue_gift_voucher(1, period_id, "KAMINHAUS-75", "Dr. Katrin Richter (Demo)", 7500);

        // 8. CAMT.053 Bank Transactions + SEPA pain.001 + 9 GoBD Documents
        let camt_xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<Document xmlns="urn:iso:std:iso:20022:tech:xsd:camt.053.001.08">
  <BkToCstmrStmt><Stmt>
    <Ntry><Sts>BOOK</Sts><Amt Ccy="EUR">17612.00</Amt><CdtDbtInd>CRDT</CdtDbtInd><BookgDt><Dt>2026-12-06</Dt></BookgDt><AcctSvcrRef>TX-BECKER-01</AcctSvcrRef><NtryDtls><TxDtls><RmtInf><Ustrd>Anzahlung Hochzeit Becker INV-DEAL-1</Ustrd></RmtInf></TxDtls></NtryDtls></Ntry>
    <Ntry><Sts>BOOK</Sts><Amt Ccy="EUR">3808.00</Amt><CdtDbtInd>CRDT</CdtDbtInd><BookgDt><Dt>2026-12-07</Dt></BookgDt><AcctSvcrRef>TX-NORDSTERN-02</AcctSvcrRef><NtryDtls><TxDtls><RmtInf><Ustrd>Anzahlung Nordstern Robotics Jahresauftakt</Ustrd></RmtInf></TxDtls></NtryDtls></Ntry>
    <Ntry><Sts>BOOK</Sts><Amt Ccy="EUR">1420.50</Amt><CdtDbtInd>DBIT</CdtDbtInd><BookgDt><Dt>2026-12-07</Dt></BookgDt><AcctSvcrRef>TX-METRO-03</AcctSvcrRef><NtryDtls><TxDtls><RmtInf><Ustrd>Metro Cash Carry Einkauf RE-4481 Lindenhof</Ustrd></RmtInf></TxDtls></NtryDtls></Ntry>
    <Ntry><Sts>BOOK</Sts><Amt Ccy="EUR">2201.50</Amt><CdtDbtInd>CRDT</CdtDbtInd><BookgDt><Dt>2026-12-08</Dt></BookgDt><AcctSvcrRef>TX-SPREE-04</AcctSvcrRef><NtryDtls><TxDtls><RmtInf><Ustrd>Spree MedTech Anzahlung Weihnachtsessen</Ustrd></RmtInf></TxDtls></NtryDtls></Ntry>
  </Stmt></BkToCstmrStmt>
</Document>"#;
        let _ = self.import_camt053_bank_statement(1, period_id, "DE89370400440532013000", camt_xml);
        let _ = self.create_sepa_pain001_batch(
            1,
            period_id,
            &SepaBatchRequest {
                msg_id: "PAIN-2026-DEMO1".to_owned(),
                execution_date: "2026-12-09".to_owned(),
                debtor_name: "Lindenhof Gastro Group GmbH".to_owned(),
                debtor_iban: "DE89370400440532013000".to_owned(),
                creditor_name: "Metro Cash & Carry Berlin".to_owned(),
                creditor_iban: "DE44500105175407324931".to_owned(),
                amount_minor: 142_050,
                threshold_minor: 100_000,
                remittance_info: "RE-4481 Lebensmittel Lindenhof Gartenhaus".to_owned(),
                passkey_cosigned: true,
            },
        );

        // Pre-install Tier-1 German Bank Mini-Modules (Commerzbank + Berliner Sparkasse)
        for drv in statera_core::bank_drivers::builtin_german_bank_drivers() {
            if drv.slug == "de-commerzbank" || drv.slug == "de-sparkasse-berlin" {
                let _ = self.install_bank_driver(1, &drv, "bundled", &drv.github_path, b"", true);
                if drv.slug == "de-commerzbank" {
                    let _ = self.connect_bank_account_with_driver(
                        1, &drv, "Commerzbank Betriebskonto (Demo)", "DE89370400440532013000", Some("ebics_3"), None, "DEMO-CB", "CUST-01",
                    );
                }
            }
        }

        // Seed 2 starter Agent Reference Notes so owners & coding agents share a live fix/idea queue
        let _ = self.create_agent_note(
            1,
            "runbook",
            "banking",
            "Connect live Fiskaly TSE + Berliner Sparkasse pushTAN before go-live",
            "Before switching --fiscal-mode from dev_sandbox to de_prod, enter Fiskaly Cloud TSE v2 credentials in Services and test a €0.01 receipt.",
            "high",
            "owner@statera.demo",
        );
        let _ = self.create_agent_note(
            1,
            "idea",
            "pos",
            "Optional 10% group discount preset for tables > 10 guests",
            "Add a 1-tap group discount button in PosCheckPane for large banquet/birthday tables with GoBD audit trail.",
            "normal",
            "owner@statera.demo",
        );

        let docs: &[(&str, &str)] = &[
            ("scan_001.txt", "EINGANGSRECHNUNG Nr. RE-4481 vom 2026-12-05\nLieferant: Metro Cash & Carry Deutschland GmbH\nStandort: Lindenhof Gartenhaus\nBruttobetrag: 1.420,50 EUR inkl. 7% / 19% MwSt."),
            ("ausgangsrechnung_nordstern.txt", "AUSGANGSRECHNUNG Nr. RE-2026-1042 vom 2026-12-06\nKunde: Nordstern Robotics GmbH\nLindenhof Gastro Group GmbH stellt in Rechnung für Lindenhof Gartenhaus\nEndbetrag: 3.808,00 EUR"),
            ("sparkasse_dez.xml", "CAMT.053 Kontoauszug Dezember 2026\nMusterbank Berlin DE89370400440532013000\nLindenhof Gastro Group GmbH Saldo: 48.210,00 EUR"),
            ("pachtvertrag_scan.txt", "PACHTVERTRAG / GEWERBEMIETVERTRAG vom 2026-11-15\nObjekt: Kaminhaus Bistro Kaminzimmer\nVermieter: Immobilien Nord GmbH\nLaufzeit: 10 Jahre"),
            ("elster_ustva_nov.txt", "FINANZAMT BERLIN — UStVA Umsatzsteuer-Voranmeldung 11/2026\nSteuernummer: 17/410/01234\nLindenhof Gastro Group GmbH Zahllast: 4.180,00 EUR"),
            ("personal_lohn_nov.txt", "LOHNABRECHNUNG & GEHALT PERSONAL November 2026\nMitarbeiter Service & Küche Ecklokal Nord\nLohn- und Gehaltsabrechnung Brutto: 18.950,00 EUR"),
            ("bankett_ablauf_becker.txt", "BANKETT-ABLAUFPLAN Hochzeit Becker 2026-12-12\nStandort: Lindenhof Gartenhaus Großer Saal + Galerie\n110 Gäste · Sektempfang 15:00 · Dinner 18:00 · Mitternachtssnack 23:00"),
            ("tse_zbon_20261207.txt", "KASSE Z-BON / TAGESABSCHLUSS BSI TSE KassenSichV 2026-12-07\nKaminhaus Bistro Kasse 1\nTagesumsatz Brutto: 2.840,00 EUR · TSE-Signatur OK"),
            ("hygiene_checkliste.txt", "HACCP Temperatur- und Hygieneliste Dezember 2026\nKühlhaus Lindenhof Gartenhaus & Ecklokal Nord\nAlle Messwerte im Sollbereich (2,4 °C)."),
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

        // 9..13: E-Sign, Workflows, Team, Inventory, Multi-Company HGB § 290/§ 311, Argon2id Demo Users
        self.seed_hospitality_demo_ops(vault_root, &cids, &opp_ids, &table_ids)?;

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
        let _ = self.conn_ref().execute(
            "UPDATE outbox_jobs SET status = 'sent', external_id = 'demo-seed', sent_at = created_at
             WHERE idempotency_key = 'capi:1:meta_capi:evt-becker-inv-1' AND status = 'pending'",
            [],
        );

        let _ = demo_phase19::seed_phase19_staff_and_diagnostics(self, 1);
        let _ = demo_phase20_ota::seed_phase20_ota(self, 1);

        let rep = self.verify_all()?;
        Ok(format!("SEED_DEMO_OK: verified={} moves={} audit_links={}", rep.ok, rep.posted_moves_checked, rep.audit_entries_verified))
    }
}
