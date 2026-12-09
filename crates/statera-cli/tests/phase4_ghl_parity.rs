//! Phase 4 Automated Exit Gates (`GoHighLevel` `#1–#36` + `O8`):
//! 1. Adversarial GHL Migration Suite (`10.5` float -> exact minor EUR `0` floats, `0151...` -> E.164,
//!    mixed-case `Email`/`whatsApp` DND without wiping consents, `msclikid` preserved, un-keyed POST dedup).
//! 2. Full Workflow Registry (`58/58` triggers + `77/77` actions + DND immediate halt + `max_visits`
//!    bound + refusal of illegal ringless voicemail `§ 7 UWG`, Custom JS/Python, Marketplace, Eliza)
//!    & Comms E2E (Sipgate/Twilio Missed-Call Text-Back `one_reaction_per_call`, `CalDAV` 2-way sync
//!    blocking double-booking, `< 4 KB` `LiveChat` widget, Recruitment 6-mo DSGVO purge & BEG IV shredding).
//! 3. Multi-Tenant Agency Snapshot Wall (`ML-DSA-65`-signed snapshots, `0` Tenant A contacts/secrets
//!    leaked to Tenant B, stale-version rejection unless explicit override, prior config hash anchor,
//!    SQLite FTS5 AI KB tenant-scoped retrieval, Surveys, A/B Landing Pages, NAP/GEO-LLM auditor).

use std::collections::HashMap;

use serde_json::json;
use statera_core::ghl_parity::{
    ALL_58_TRIGGERS, ALL_77_ACTIONS, AgencySnapshotOutcome, DomainAst, REFUSED_1_TRIGGER,
    REFUSED_4_ACTIONS, RING3_6_ACTIONS, RING3_9_TRIGGERS, WorkflowActionVerdict,
};
use statera_core::growth::{Channel, ConsentBasis};
use statera_core::security::ConsolidationMode;
use statera_store::db::StateraDb;
use statera_store::growth_v4::AdversarialGhlContact;
use statera_store::growth_v4::comms_cal::{LIVECHAT_WIDGET_JS, SipCallWebhookInput};

#[test]
fn phase4_exit_gate_1_adversarial_ghl_migration_suite() {
    let mut db = StateraDb::open_in_memory().expect("open mem db");
    let (cid, _) = db.init_company("GHL Import Test GmbH", "DE", "de_skr03", "DE500000001").expect("init");

    // Pre-existing contact with explicit GDPR consent that MUST NOT be wiped by mixed-case DND import
    let existing = db
        .upsert_crm_contact(cid, "Lena Gast", "lena@seeblick.test", "+4915123456789", "web", None)
        .expect("pre contact");
    db.record_crm_consent(existing.id, Channel::Email, ConsentBasis::Consent, true, "form-1")
        .expect("consent");

    // Adversarial fixture: currency-less float 10.5, local German phone, mixed-case Email/whatsApp DND,
    // misspelled msclikid, AND duplicate un-keyed POST for the same contact!
    let mut dnd_map = HashMap::new();
    dnd_map.insert("Email".to_owned(), "inactive".to_owned());
    dnd_map.insert("whatsApp".to_owned(), "active".to_owned());

    let batch = vec![
        AdversarialGhlContact {
            name: "Lena Gast".to_owned(),
            email: "LENA@SEEBLICK.TEST".to_owned(),
            phone: "0151 2345-6789".to_owned(),
            msclikid: "msclk-99887766".to_owned(),
            gclid: String::new(),
            fbclid: String::new(),
            dnd_settings: dnd_map.clone(),
            opportunity_value: Some(json!(10.5)),
            currency: None,
        },
        // Duplicate un-keyed POST
        AdversarialGhlContact {
            name: "Lena Gast".to_owned(),
            email: "lena@seeblick.test".to_owned(),
            phone: "0049 151 23456789".to_owned(),
            msclikid: "msclk-99887766".to_owned(),
            gclid: String::new(),
            fbclid: String::new(),
            dnd_settings: dnd_map,
            opportunity_value: None,
            currency: None,
        },
    ];

    let rep = db.import_adversarial_ghl_batch(cid, &batch).expect("adversarial import");
    assert_eq!(rep.unique_contacts_after, 1, "0 duplicate contacts on un-keyed duplicate POST");
    assert_eq!(rep.phones_e164[0], "+4915123456789");
    assert_eq!(rep.phones_e164[1], "+4915123456789");
    assert_eq!(rep.opportunities_minor, vec![(1_050, "EUR".to_owned())], "10.5 float -> exact 1050 EUR cents");
    assert_eq!(rep.msclikids_preserved, 2);
    assert_eq!(rep.consents_preserved, 1, "existing GDPR consents must never be wiped");

    // Verify Smart List Domain AST evaluation + Lead Scoring
    let _ = db.adjust_lead_score(cid, existing.id, 35).expect("score");
    let matched = db
        .upsert_and_eval_smart_list(
            cid,
            "Hot Seeblick Leads",
            &DomainAst::And {
                items: vec![
                    DomainAst::Leaf { field: "lead_score".to_owned(), cmp: ">=".to_owned(), value: json!(80) },
                    DomainAst::Leaf { field: "email".to_owned(), cmp: "ilike".to_owned(), value: json!("seeblick") },
                ],
            },
        )
        .expect("smart list");
    assert_eq!(matched, vec![existing.id]);
    assert!(db.verify_all().expect("verify").ok);
}

#[test]
fn phase4_exit_gate_2_full_58_77_workflow_registry_and_comms_caldav() {
    let mut db = StateraDb::open_in_memory().expect("open mem db");
    let (cid, _) = db.init_company("Workflow & Comms GmbH", "DE", "de_skr03", "DE500000002").expect("init");
    let ok_contact = db
        .upsert_crm_contact(cid, "Max Normal", "max@demo.test", "+491701112233", "web", None)
        .expect("ok c");
    let dnd_contact = db
        .upsert_crm_contact(cid, "Dnd User", "dnd@demo.test", "+491709998877", "web", None)
        .expect("dnd c");
    let _ = db
        .set_contact_dnd(
            dnd_contact.id,
            true,
            statera_core::growth::DndStatus::Permanent,
            statera_core::growth::DndStatus::Permanent,
            statera_core::growth::DndStatus::Permanent,
        )
        .expect("set dnd");

    // Verify exact closed partition arithmetic: 58 + 9 + 1 = 68 triggers; 77 + 6 + 4 = 87 actions
    assert_eq!(ALL_58_TRIGGERS.len() + RING3_9_TRIGGERS.len() + REFUSED_1_TRIGGER.len(), 68);
    assert_eq!(ALL_77_ACTIONS.len() + RING3_6_ACTIONS.len() + REFUSED_4_ACTIONS.len(), 87);

    // Table-driven test exercising ALL 58/58 typed triggers and ALL 77/77 typed actions
    for (idx, &act) in ALL_77_ACTIONS.iter().enumerate() {
        let trig = ALL_58_TRIGGERS[idx % ALL_58_TRIGGERS.len()];
        let r_ok = db
            .dispatch_typed_workflow_action(cid, ok_contact.id, trig, act, 0, 5)
            .expect("ok dispatch");
        assert_eq!(r_ok.verdict, WorkflowActionVerdict::ExecutedTyped, "action {act}");

        let r_dnd = db
            .dispatch_typed_workflow_action(cid, dnd_contact.id, trig, act, 0, 5)
            .expect("dnd dispatch");
        assert_eq!(r_dnd.verdict, WorkflowActionVerdict::BlockedDndImmediateHalt, "DND halt on {act}");

        let r_loop = db
            .dispatch_typed_workflow_action(cid, ok_contact.id, trig, act, 5, 5)
            .expect("loop bound");
        assert_eq!(r_loop.verdict, WorkflowActionVerdict::StoppedLoopBudget, "loop bound on {act}");
    }
    // Verify remaining triggers all accepted and illegal/banned actions refused (incl. ringless voicemail § 7 UWG)
    for &trig in &ALL_58_TRIGGERS {
        let r = db
            .dispatch_typed_workflow_action(cid, ok_contact.id, trig, "send_email", 0, 3)
            .expect("trig valid");
        assert_eq!(r.verdict, WorkflowActionVerdict::ExecutedTyped);
    }
    for &banned in &REFUSED_4_ACTIONS {
        let r = db
            .dispatch_typed_workflow_action(cid, ok_contact.id, "contact_created", banned, 0, 3)
            .expect("refused verdict");
        assert_eq!(r.verdict, WorkflowActionVerdict::RefusedIllegalOrBanned, "banned {banned}");
    }

    // Sipgate/Twilio Missed-Call Text-Back: fires 1 reaction, 0 on replay (one_reaction_per_call)
    let _ = db.upsert_dni_pool(cid, "Google Ads Berlin", "google-cpc", "030 5551234", "+4930999888").expect("dni");
    let call_in = SipCallWebhookInput {
        provider: "sipgate".to_owned(),
        call_sid: "CALL-SIP-2026-001".to_owned(),
        from_number: "0151 9876543".to_owned(),
        to_number: "+49305551234".to_owned(),
        status: "missed".to_owned(),
        ivr_digit: "1".to_owned(),
        recording_url: String::new(),
    };
    let c1 = db.ingest_sip_call_event(cid, &call_in).expect("call 1");
    assert!(c1.textback_fired);
    assert!(!c1.duplicate_replay);
    assert_eq!(c1.ring_group, "banquet_events");
    let c2 = db.ingest_sip_call_event(cid, &call_in).expect("call replay");
    assert!(!c2.textback_fired, "0 text-backs on replay");
    assert!(c2.duplicate_replay);

    // 2-Way CalDAV / Round-Robin Calendar blocking double-booking
    let cal_id = db
        .upsert_caldav_calendar(cid, "banquet-tours", "Banquet Viewing", "round_robin", &["alice", "bob"], "https://cal.example/dav")
        .expect("cal");
    let b1 = db
        .book_or_sync_caldav_event(cid, cal_id, "UID-EXT-1", "Tour A", 1_000, 2_000, "a@test.de", "caldav_remote")
        .expect("b1");
    assert_eq!(b1.assigned_member, "alice");
    assert!(b1.ical_vcalendar.contains("Europe/Berlin"));
    assert!(
        db.book_or_sync_caldav_event(cid, cal_id, "UID-EXT-2", "Tour Overlap", 1_500, 2_500, "b@test.de", "local")
            .is_err(),
        "overlapping booking must be blocked"
    );
    let b2 = db
        .book_or_sync_caldav_event(cid, cal_id, "UID-EXT-3", "Tour Next", 2_000, 3_000, "c@test.de", "local")
        .expect("b2");
    assert_eq!(b2.assigned_member, "bob", "round-robin rotates to bob");

    // LiveChat widget strictly < 4 KB
    assert!(LIVECHAT_WIDGET_JS.len() < 4_096, "widget.js is {} bytes", LIVECHAT_WIDGET_JS.len());
    assert_eq!(db.record_chat_widget_message(cid, "vis-1", "Hallo!").expect("chat"), 1);

    // Recruitment 6-month DSGVO purge & BEG IV-safe Contact PII Crypto-Shredding
    let _ = db.add_recruitment_applicant(cid, "Old Applicant", "old@job.de", "Chef", 200).expect("old app");
    let _ = db.add_recruitment_applicant(cid, "Fresh Applicant", "new@job.de", "Waiter", 10).expect("new app");
    let purged = db.purge_expired_applicants(cid, "2026-12-09").expect("purge");
    assert_eq!(purged, 1);
    db.crypto_shred_contact_pii(cid, ok_contact.id).expect("shred pii");
    assert!(db.verify_all().expect("verify after shred").ok);
}

#[test]
fn phase4_exit_gate_3_multi_tenant_agency_snapshot_wall_and_ai_kb() {
    let mut db = StateraDb::open_in_memory().expect("open mem db");
    let (tenant_a, _) = db.init_company("Agency Template Tenant A", "DE", "de_skr03", "DE600000001").expect("tA");
    let tenant_b = db
        .upsert_company_entity("Client Tenant B GmbH", "GmbH", "DE600000002", "DE890009", "Munich", ConsolidationMode::StandalonePersonal, 10_000)
        .expect("tB")
        .id;

    // Seed private contacts & AI KB docs on Tenant A and Tenant B
    let _ = db.upsert_crm_contact(tenant_a, "TenantA Secret VIP", "vip@tenanta.de", "+491710000001", "a", None).expect("ca");
    let _ = db.upsert_crm_contact(tenant_b, "TenantB Own Client", "own@tenantb.de", "+491720000002", "b", None).expect("cb");
    let _ = db.index_ai_kb_doc(tenant_a, "https://tenanta.de/menu", "TenantA Private Pricing", "Secret VIP discount 40 percent").expect("kba");
    let _ = db.index_ai_kb_doc(tenant_b, "https://tenantb.de/faq", "TenantB Banquet FAQ", "Seesaal seats 280 guests with lake view").expect("kbb");

    // Register both subaccounts
    let _ = db.register_agency_subaccount(tenant_a, tenant_a, "tenant-a", "{\"pipelines\":[\"Wedding\",\"Corporate\"],\"workflows\":[\"missed_call\"]}").expect("regA");
    let hash_b_v1 = db.register_agency_subaccount(tenant_a, tenant_b, "tenant-b", "{\"pipelines\":[\"Starter\"]}").expect("regB");

    // Export ML-DSA-65 signed vertical snapshot from Tenant A (base=1 -> target=2)
    let snap_v2 = db.export_signed_agency_snapshot(tenant_a, 1, 2).expect("export v2");

    // Tampered payload containing Tenant A contacts MUST be rejected
    let mut bad_snap = snap_v2.clone();
    bad_snap.templates_json = "{\"contacts\":[{\"email\":\"vip@tenanta.de\"}]}".to_owned();
    let res_bad = db.apply_signed_agency_snapshot(tenant_b, &bad_snap, false).expect("bad snap");
    assert_eq!(res_bad.outcome, AgencySnapshotOutcome::RejectedUnsigned);

    // Apply genuine signed v2 onto Tenant B -> succeeds, anchors prior hash_b_v1!
    let res_v2 = db.apply_signed_agency_snapshot(tenant_b, &snap_v2, false).expect("apply v2");
    assert_eq!(res_v2.outcome, AgencySnapshotOutcome::Applied);
    assert_eq!(res_v2.new_version, 2);
    assert_eq!(res_v2.prior_config_hash, hash_b_v1);

    // Zero Tenant A contacts leaked into Tenant B!
    let b_contacts = db.list_crm_contacts(tenant_b).expect("b contacts");
    assert_eq!(b_contacts.len(), 1);
    assert_eq!(b_contacts[0].email_lower, "own@tenantb.de");

    // Stale-version overwrite (expected_base=1 while dest is now 2) rejected unless explicit override!
    let res_stale = db.apply_signed_agency_snapshot(tenant_b, &snap_v2, false).expect("stale");
    assert_eq!(res_stale.outcome, AgencySnapshotOutcome::RejectedStaleVersion);
    let res_ov = db.apply_signed_agency_snapshot(tenant_b, &snap_v2, true).expect("override");
    assert_eq!(res_ov.outcome, AgencySnapshotOutcome::Applied);

    // AI Employee SQLite FTS5 KB search is strictly tenant-walled
    let hits_b = db.search_ai_kb(tenant_b, "Seesaal", 5).expect("kb b");
    assert_eq!(hits_b.len(), 1);
    let leak_b = db.search_ai_kb(tenant_b, "Secret", 5).expect("kb leak check");
    assert!(leak_b.is_empty(), "0 Tenant A KB docs visible to Tenant B");

    // Surveys, A/B Landing Pages, NAP/GEO-LLM Auditor
    let sid = db.create_survey_quiz(tenant_b, "wedding-quiz", "Wedding Planner Quiz", "quiz", "[{\"q\":\"Guests?\"}]").expect("survey");
    assert!(db.submit_survey_response(tenant_b, sid, "bride@demo.de", "{\"Guests?\":\"120\"}", 95).expect("resp") > 0);
    db.upsert_ab_landing_page(tenant_b, "hochzeit-2027", "<h1>Variant A</h1>", "<h1>Variant B</h1>", "{\"bump\":\"Champagne\"}", "").expect("ab");
    let nap = StateraDb::audit_nap_geo_llm(
        "<script type=\"application/ld+json\">{}</script><p>Client Tenant B GmbH +49891234 Munich</p>",
        "Client Tenant B GmbH",
        "+49891234",
        "Munich",
    );
    assert!(nap.nap_consistent && nap.has_schema_org_jsonld && nap.issues.is_empty());
    assert!(db.verify_all().expect("verify").ok);
}
