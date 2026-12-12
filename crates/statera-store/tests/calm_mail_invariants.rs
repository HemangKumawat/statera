//! Integration tests for Statera Wave 2.2 Calm Mail:
//! - Non-destructive Probable Spam (never auto-blocked or dropped)
//! - Human-only retroactive Block -> Spam + all future incoming -> Spam
//! - 100% reversible Unblock & `GoBD` Paper Trail preservation
//! - Monotonic `mail_rev` across every state change for multi-machine sync

use std::fs;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use statera_core::attribution::SixChannel;
use statera_core::calm_mail::{CalmWorkflowFlag, MailBucket, SenderRule};
use statera_store::db::StateraDb;

struct TempDirGuard(PathBuf);

impl TempDirGuard {
    fn new(tag: &str) -> Self {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let p = std::env::temp_dir().join(format!(
            "statera-calm-test-{tag}-{}-{nanos}",
            std::process::id()
        ));
        fs::create_dir_all(&p).expect("create temp");
        Self(p)
    }
}

impl Drop for TempDirGuard {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn non_destructive_probable_spam_human_block_retroactive_and_future_routing() {
    let tmp = TempDirGuard::new("invariants");
    let db_path = tmp.0.join("calm.sqlite");
    let mut db = StateraDb::open(&db_path).expect("open db");
    let (cid, _key_id) = db
        .init_company("Calm Mail Test GmbH", "DE", "SKR03", "EUR")
        .expect("init company");

    let cold_contact = db
        .upsert_crm_contact(
            cid,
            "SEO Cold Agency",
            "pitch@agency.example",
            "",
            "email",
            None,
        )
        .expect("cold contact");
    let invoice_contact = db
        .upsert_crm_contact(
            cid,
            "Bio Lieferant GmbH",
            "rechnung@lieferant.example",
            "",
            "email",
            None,
        )
        .expect("invoice contact");
    let guest_contact = db
        .upsert_crm_contact(
            cid,
            "Anna Gast",
            "anna.gast@example.de",
            "",
            "email",
            None,
        )
        .expect("guest contact");

    // 1. Cold pitch from unscreened sender MUST go to ProbableSpam (NEVER Spam!).
    let m_pitch1 = db
        .ingest_inbox_message(
            cid,
            cold_contact.id,
            SixChannel::Email,
            "inbound",
            "Hi! Free SEO audit and backlink package — book a quick 15-min call!",
            "ext-1",
        )
        .expect("ingest pitch 1");
    let m_pitch2 = db
        .ingest_inbox_message(
            cid,
            cold_contact.id,
            SixChannel::Email,
            "inbound",
            "Follow up on our guest post & backlink proposal",
            "ext-2",
        )
        .expect("ingest pitch 2");

    // 2. Invoice routes to PaperTrail (GoBD preserved); guest inquiry routes to Screener.
    let m_inv = db
        .ingest_inbox_message(
            cid,
            invoice_contact.id,
            SixChannel::Email,
            "inbound",
            "Anbei Ihre Rechnung #2026-991 inkl. USt-ID.",
            "ext-3",
        )
        .expect("ingest invoice");
    let m_guest = db
        .ingest_inbox_message(
            cid,
            guest_contact.id,
            SixChannel::Email,
            "inbound",
            "Guten Tag, wir möchten am Samstag für 45 Personen reservieren.",
            "ext-4",
        )
        .expect("ingest guest");

    let s1 = db.calm_mail_summary(cid).expect("summary 1");
    assert_eq!(s1.counts.probable_spam, 2, "cold pitches stay in Probable Spam");
    assert_eq!(s1.counts.spam, 0, "auto classifier must NEVER put mail into Spam");
    assert_eq!(s1.counts.paper_trail, 1);
    assert_eq!(s1.counts.screener, 1);
    assert_eq!(s1.states.len(), 4);
    assert!(s1.states.iter().all(|r| r.gobd_preserved));
    let rev1 = s1.mail_rev;
    assert!(rev1 >= 4);

    // 3. Human explicitly screens Anna Gast into Imbox & sets Reply Later workflow.
    let screen_res = db
        .calm_mail_screen_sender(cid, "anna.gast@example.de", MailBucket::Imbox, "owner@venue.de")
        .expect("screen guest");
    assert_eq!(screen_res.rule, SenderRule::AllowImbox);
    assert_eq!(screen_res.moved_existing_count, 1);
    assert!(screen_res.mail_rev > rev1);

    let rev_wf = db
        .calm_mail_set_workflow(
            cid,
            m_guest.id,
            CalmWorkflowFlag::ReplyLater,
            "",
            "owner@venue.de",
        )
        .expect("set reply later");
    assert!(rev_wf > screen_res.mail_rev);

    // 4. Human explicitly BLOCKS pitch@agency.example -> BOTH existing messages move to Spam
    //    AND future incoming messages from that sender automatically land in Spam (zero drop!).
    let block_res = db
        .calm_mail_set_sender_block(
            cid,
            "pitch@agency.example",
            true,
            MailBucket::Imbox,
            "owner@venue.de",
        )
        .expect("human block");
    assert_eq!(block_res.rule, SenderRule::HumanBlockedSpam);
    assert_eq!(block_res.target_bucket, MailBucket::Spam);
    assert_eq!(block_res.moved_existing_count, 2);
    assert!(block_res.mail_rev > rev_wf);

    // New incoming message from the blocked sender (even without spam words!) goes straight to Spam.
    let m_pitch3 = db
        .ingest_inbox_message(
            cid,
            cold_contact.id,
            SixChannel::Email,
            "inbound",
            "Hello there, quick question about Tuesday",
            "ext-5",
        )
        .expect("ingest pitch 3");

    let s2 = db.calm_mail_summary(cid).expect("summary 2");
    assert_eq!(s2.counts.probable_spam, 0);
    assert_eq!(s2.counts.spam, 3, "2 existing + 1 new incoming all in searchable Spam");
    assert_eq!(s2.counts.imbox, 1);
    assert_eq!(s2.counts.reply_later, 1);
    assert_eq!(s2.states.len(), 5, "zero messages ever silently dropped");
    for id in [m_pitch1.id, m_pitch2.id, m_pitch3.id] {
        let row = s2.states.iter().find(|r| r.message_id == id).expect("row exists");
        assert_eq!(row.bucket, MailBucket::Spam);
        assert!(row.gobd_preserved);
    }

    // 5. Blocking is 100% reversible: Unblock moves all 3 back to Imbox cleanly!
    let unblock_res = db
        .calm_mail_set_sender_block(
            cid,
            "pitch@agency.example",
            false,
            MailBucket::Imbox,
            "owner@venue.de",
        )
        .expect("human unblock");
    assert_eq!(unblock_res.moved_existing_count, 3);
    let s3 = db.calm_mail_summary(cid).expect("summary 3");
    assert_eq!(s3.counts.spam, 0);
    assert_eq!(s3.counts.imbox, 4);
    assert!(s3.mail_rev > s2.mail_rev);
    let inv_row = s3.states.iter().find(|r| r.message_id == m_inv.id).expect("inv");
    assert_eq!(inv_row.bucket, MailBucket::PaperTrail);
}
