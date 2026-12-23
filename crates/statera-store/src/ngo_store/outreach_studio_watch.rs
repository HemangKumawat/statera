//! Chapters, outreach CRM, umlaut dedupe, Ad Grants pacing, content-hash media approvals,
//! `FTS5` quote verifier, clinical `AEO` routing, media watch, legal reviews, field devices, and board reports.

#![forbid(unsafe_code)]

use chrono::{DateTime, Utc};
use rusqlite::{OptionalExtension as _, Row, TransactionBehavior, params};
use statera_core::CompanyId;
use statera_core::ngo::{
    AeoPublishOutcome, ApprovalPublishOutcome, FieldDeviceHealth, LineageReportOutcome,
    QuoteVerifyStatus, WatchAlertKind, WatchAlertOutcome, allow_quote_publish, classify_quote_against_corpus,
    compute_ad_grants_pacing, detect_clinical_mental_health_trigger, eval_aeo_publish,
    eval_content_hash_approval, eval_field_device_health, eval_lineage_report, eval_watch_alert,
    normalize_german_name,
};
use statera_core::support_desk::build_safe_fts5_query;
use statera_pqc::sha256_hex;

use super::{
    AddVerifiedQuoteInput, ApproveMediaInput, BoardReportRequest, CreateAeoArticleInput,
    CreateLegalReviewInput, CreateOutreachOrgInput, DedupeCheckResult, HeartbeatFieldDeviceInput,
    LineageMetric, NgoAdGrantRow, NgoAeoArticleRow, NgoBoardReport, NgoChapterRow,
    NgoFieldDeviceRow, NgoLegalReviewRow, NgoMediaApprovalRow, NgoOutreachOrgRow,
    NgoVerifiedQuoteRow, NgoWatchItemRow, RecordWatchItemInput, SubmitMediaApprovalInput,
    UpsertAdGrantCampaignInput, UpsertChapterInput, VerifyQuoteResult, col_bool, col_u64,
    list_rows, now_rfc3339, req_non_empty,
};
use crate::db::{StateraDb, StoreError, to_i64, to_u64};

/// Minimum corroborating votes required before an urgent media watch alert may fire.
const URGENT_VOTE_QUORUM: u64 = 2;

const fn aeo_outcome_str(o: AeoPublishOutcome) -> &'static str {
    match o {
        AeoPublishOutcome::Publish => "publish",
        AeoPublishOutcome::HoldHumanReview => "hold_human_review",
        AeoPublishOutcome::HoldMissingHelpline => "hold_missing_helpline",
    }
}

fn parse_aeo_outcome(raw: &str) -> AeoPublishOutcome {
    match raw {
        "publish" => AeoPublishOutcome::Publish,
        "hold_missing_helpline" => AeoPublishOutcome::HoldMissingHelpline,
        _ => AeoPublishOutcome::HoldHumanReview,
    }
}

const fn watch_outcome_str(o: WatchAlertOutcome) -> &'static str {
    match o {
        WatchAlertOutcome::Send => "send",
        WatchAlertOutcome::SuppressDailyCap => "suppress_daily_cap",
        WatchAlertOutcome::SuppressCooldown => "suppress_cooldown",
        WatchAlertOutcome::SuppressNotUrgent => "suppress_not_urgent",
    }
}

fn parse_watch_outcome(raw: &str) -> WatchAlertOutcome {
    match raw {
        "send" => WatchAlertOutcome::Send,
        "suppress_daily_cap" => WatchAlertOutcome::SuppressDailyCap,
        "suppress_cooldown" => WatchAlertOutcome::SuppressCooldown,
        _ => WatchAlertOutcome::SuppressNotUrgent,
    }
}

const fn device_health_str(h: FieldDeviceHealth) -> &'static str {
    match h { FieldDeviceHealth::Healthy => "healthy", FieldDeviceHealth::OutageAlert => "outage_alert" }
}

fn parse_device_health(raw: &str) -> FieldDeviceHealth {
    if raw == "outage_alert" { FieldDeviceHealth::OutageAlert } else { FieldDeviceHealth::Healthy }
}

fn map_chapter(r: &Row<'_>) -> rusqlite::Result<NgoChapterRow> {
    Ok(NgoChapterRow {
        id: col_u64(r, 0)?, company_id: col_u64(r, 1)?, name: r.get(2)?, city: r.get(3)?,
        chapter_kind: r.get(4)?, lead_name: r.get(5)?, lead_email: r.get(6)?,
        active_volunteers: col_u64(r, 7)?, last_touched_at: r.get(8)?, created_at: r.get(9)?,
    })
}

fn map_ad_grant(r: &Row<'_>) -> rusqlite::Result<NgoAdGrantRow> {
    let (budget, spent, dom, dim, age) = (col_u64(r, 4)?, col_u64(r, 5)?, col_u64(r, 6)?, col_u64(r, 7)?, col_u64(r, 8)?);
    Ok(NgoAdGrantRow {
        id: col_u64(r, 0)?, company_id: col_u64(r, 1)?, name: r.get(2)?, tier: r.get(3)?,
        monthly_budget_cents: budget, spent_cents: spent, day_of_month: dom, days_in_month: dim,
        campaign_age_days: age, dsgvo_consent_ok: col_bool(r, 9)?,
        pacing: compute_ad_grants_pacing(budget, spent, dom, dim, age), created_at: r.get(10)?,
    })
}

fn map_media_approval(r: &Row<'_>) -> rusqlite::Result<NgoMediaApprovalRow> {
    Ok(NgoMediaApprovalRow {
        id: col_u64(r, 0)?, company_id: col_u64(r, 1)?, channel: r.get(2)?, title: r.get(3)?,
        payload_text: r.get(4)?, content_hash: r.get(5)?, approved_hash: r.get(6)?,
        human_approved: col_bool(r, 7)?, approved_by: r.get(8)?, quoted_cost_cents: col_u64(r, 9)?,
        budget_cap_cents: col_u64(r, 10)?, language: r.get(11)?, status: r.get(12)?, created_at: r.get(13)?,
    })
}

fn map_aeo_article(r: &Row<'_>) -> rusqlite::Result<NgoAeoArticleRow> {
    let raw: String = r.get(9)?;
    Ok(NgoAeoArticleRow {
        id: col_u64(r, 0)?, company_id: col_u64(r, 1)?, slug: r.get(2)?, title: r.get(3)?,
        language: r.get(4)?, body_markdown: r.get(5)?, touches_clinical: col_bool(r, 6)?,
        human_reviewed: col_bool(r, 7)?, has_helpline_box: col_bool(r, 8)?,
        publish_outcome: parse_aeo_outcome(&raw), created_at: r.get(10)?,
    })
}

fn map_field_device(r: &Row<'_>) -> rusqlite::Result<NgoFieldDeviceRow> {
    let raw: String = r.get(7)?;
    Ok(NgoFieldDeviceRow {
        id: col_u64(r, 0)?, company_id: col_u64(r, 1)?, device_name: r.get(2)?, device_kind: r.get(3)?,
        location: r.get(4)?, last_heartbeat_epoch_secs: col_u64(r, 5)?, stale_threshold_secs: col_u64(r, 6)?,
        health: parse_device_health(&raw), updated_at: r.get(8)?,
    })
}

fn map_quote_hit(r: &Row<'_>) -> rusqlite::Result<(String, String)> {
    let (author, title, sref, text): (String, String, String, String) = (r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?);
    let src = if sref.trim().is_empty() { format!("{author} — {title}") } else { format!("{author} — {title} ({sref})") };
    Ok((src, text))
}

fn metric(key: &str, label: &str, value: u64, table: &str, query: &str) -> LineageMetric {
    LineageMetric { key: key.to_owned(), label: label.to_owned(), value, source_table: table.to_owned(), source_query: query.to_owned() }
}

impl StateraDb {
    pub fn ngo_upsert_chapter(&mut self, cid: CompanyId, input: &UpsertChapterInput) -> Result<NgoChapterRow, StoreError> {
        let name = req_non_empty(&input.name, "chapter name is required")?;
        let city = req_non_empty(&input.city, "chapter city is required")?;
        let company_i64 = to_i64(cid)?;
        self.conn_mut().execute(
            "INSERT INTO ngo_chapters (company_id, name, city, chapter_kind, lead_name, lead_email, active_volunteers, last_touched_at, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
             ON CONFLICT(company_id, name, city) DO UPDATE SET
               chapter_kind = excluded.chapter_kind, lead_name = excluded.lead_name, lead_email = excluded.lead_email,
               active_volunteers = excluded.active_volunteers, last_touched_at = excluded.last_touched_at",
            params![company_i64, name, city, input.chapter_kind.trim(), input.lead_name.trim(), input.lead_email.trim(), to_i64(input.active_volunteers)?, input.last_touched_at.trim(), now_rfc3339()],
        )?;
        self.conn_ref().query_row("SELECT id, company_id, name, city, chapter_kind, lead_name, lead_email, active_volunteers, last_touched_at, created_at FROM ngo_chapters WHERE company_id = ?1 AND name = ?2 AND city = ?3", params![company_i64, name, city], map_chapter).map_err(StoreError::from)
    }

    pub fn ngo_list_chapters(&self, cid: CompanyId) -> Result<Vec<NgoChapterRow>, StoreError> {
        list_rows(self.conn_ref(), "SELECT id, company_id, name, city, chapter_kind, lead_name, lead_email, active_volunteers, last_touched_at, created_at FROM ngo_chapters WHERE company_id = ?1 ORDER BY city ASC, name ASC", cid, map_chapter)
    }

    pub fn ngo_create_outreach_org(&mut self, cid: CompanyId, input: &CreateOutreachOrgInput) -> Result<NgoOutreachOrgRow, StoreError> {
        let name = req_non_empty(&input.name, "outreach org name must not be empty")?;
        let contact_name = input.contact_name.trim();
        let (normalized_contact, now) = (normalize_german_name(contact_name), now_rfc3339());
        self.conn_mut().execute(
            "INSERT INTO ngo_outreach_orgs (company_id, name, category, city, contact_name, normalized_contact, contact_email, dsgvo_opt_in, stage, notes, created_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
            params![to_i64(cid)?, name, input.category.trim(), input.city.trim(), contact_name, normalized_contact, input.contact_email.trim(), i64::from(input.dsgvo_opt_in), input.stage.trim(), input.notes.trim(), now],
        )?;
        Ok(NgoOutreachOrgRow {
            id: to_u64(self.conn_ref().last_insert_rowid())?, company_id: cid, name: name.to_owned(),
            category: input.category.trim().to_owned(), city: input.city.trim().to_owned(),
            contact_name: contact_name.to_owned(), contact_email: input.contact_email.trim().to_owned(),
            dsgvo_opt_in: input.dsgvo_opt_in, stage: input.stage.trim().to_owned(),
            notes: input.notes.trim().to_owned(), normalized_contact, created_at: now,
        })
    }

    pub fn ngo_list_outreach_orgs(&self, cid: CompanyId) -> Result<Vec<NgoOutreachOrgRow>, StoreError> {
        list_rows(self.conn_ref(), "SELECT id, company_id, name, category, city, contact_name, contact_email, dsgvo_opt_in, stage, notes, normalized_contact, created_at FROM ngo_outreach_orgs WHERE company_id = ?1 ORDER BY id DESC", cid, |r| {
            Ok(NgoOutreachOrgRow {
                id: col_u64(r, 0)?, company_id: col_u64(r, 1)?, name: r.get(2)?, category: r.get(3)?,
                city: r.get(4)?, contact_name: r.get(5)?, contact_email: r.get(6)?, dsgvo_opt_in: col_bool(r, 7)?,
                stage: r.get(8)?, notes: r.get(9)?, normalized_contact: r.get(10)?, created_at: r.get(11)?,
            })
        })
    }

    /// Umlaut-aware German contact deduplication check across members, outreach orgs, chapter leads, and donors.
    pub fn ngo_check_contact_dedupe(&self, cid: CompanyId, candidate_name: &str) -> Result<DedupeCheckResult, StoreError> {
        let key = normalize_german_name(candidate_name);
        let mut existing_matches = Vec::new();
        if key.is_empty() {
            return Ok(DedupeCheckResult { normalized_key: key, existing_matches });
        }
        let company_i64 = to_i64(cid)?;
        let has_funds = self.is_module_enabled(cid, "ngo-funds-grants").unwrap_or(false);
        if has_funds {
            let mut ms = self.conn_ref().prepare("SELECT full_name, email FROM ngo_members WHERE company_id = ?1 AND normalized_name = ?2")?;
            for r in ms.query_map(params![company_i64, key], |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)))? {
                let (full, email) = r?;
                existing_matches.push(if email.is_empty() { format!("member:{full}") } else { format!("member:{full} ({email})") });
            }
        }
        let mut os = self.conn_ref().prepare("SELECT contact_name, name FROM ngo_outreach_orgs WHERE company_id = ?1 AND normalized_contact = ?2")?;
        for r in os.query_map(params![company_i64, key], |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)))? {
            let (contact, org) = r?;
            existing_matches.push(format!("outreach:{contact} @ {org}"));
        }
        let mut cs = self.conn_ref().prepare("SELECT lead_name, name FROM ngo_chapters WHERE company_id = ?1 AND lead_name != ''")?;
        for r in cs.query_map(params![company_i64], |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)))? {
            let (lead, ch) = r?;
            if normalize_german_name(&lead) == key { existing_matches.push(format!("chapter_lead:{lead} ({ch})")); }
        }
        if has_funds {
            let mut ds = self.conn_ref().prepare("SELECT DISTINCT donor_name FROM ngo_donations WHERE company_id = ?1")?;
            for r in ds.query_map(params![company_i64], |row| row.get::<_, String>(0))? {
                let donor = r?;
                if normalize_german_name(&donor) == key { existing_matches.push(format!("donor:{donor}")); }
            }
        }
        Ok(DedupeCheckResult { normalized_key: key, existing_matches })
    }

    pub fn ngo_upsert_ad_grant(&mut self, cid: CompanyId, input: &UpsertAdGrantCampaignInput) -> Result<NgoAdGrantRow, StoreError> {
        let name = req_non_empty(&input.name, "Ad Grant campaign name must not be empty")?;
        let company_i64 = to_i64(cid)?;
        self.conn_mut().execute(
            "INSERT INTO ngo_ad_grants (company_id, name, tier, monthly_budget_cents, spent_cents, day_of_month, days_in_month, campaign_age_days, dsgvo_consent_ok, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
             ON CONFLICT(company_id, name) DO UPDATE SET
               tier = excluded.tier, monthly_budget_cents = excluded.monthly_budget_cents, spent_cents = excluded.spent_cents,
               day_of_month = excluded.day_of_month, days_in_month = excluded.days_in_month,
               campaign_age_days = excluded.campaign_age_days, dsgvo_consent_ok = excluded.dsgvo_consent_ok",
            params![company_i64, name, input.tier.trim(), to_i64(input.monthly_budget_cents)?, to_i64(input.spent_cents)?, to_i64(input.day_of_month)?, to_i64(input.days_in_month)?, to_i64(input.campaign_age_days)?, i64::from(input.dsgvo_consent_ok), now_rfc3339()],
        )?;
        let row = self.conn_ref().query_row("SELECT id, company_id, name, tier, monthly_budget_cents, spent_cents, day_of_month, days_in_month, campaign_age_days, dsgvo_consent_ok, created_at FROM ngo_ad_grants WHERE company_id = ?1 AND name = ?2", params![company_i64, name], map_ad_grant)?;
        let util_pct = row.spent_cents.saturating_mul(100).checked_div(row.monthly_budget_cents).unwrap_or(0);
        let _ = self.fire_omarchy_workflows_for_event(cid, "ngo.ad_grants.pacing_checked", &serde_json::json!({ "campaign": row.name, "campaign_name": row.name, "spent_cents": row.spent_cents, "budget_cents": row.monthly_budget_cents, "pacing_status": row.pacing.pacing_status, "utilization_pct": util_pct }));
        Ok(row)
    }

    pub fn ngo_list_ad_grants(&self, cid: CompanyId) -> Result<Vec<NgoAdGrantRow>, StoreError> {
        list_rows(self.conn_ref(), "SELECT id, company_id, name, tier, monthly_budget_cents, spent_cents, day_of_month, days_in_month, campaign_age_days, dsgvo_consent_ok, created_at FROM ngo_ad_grants WHERE company_id = ?1 ORDER BY id DESC", cid, map_ad_grant)
    }

    pub fn ngo_submit_media_approval(&mut self, cid: CompanyId, input: &SubmitMediaApprovalInput) -> Result<NgoMediaApprovalRow, StoreError> {
        let channel = req_non_empty(&input.channel, "media approval channel is required")?;
        let title = req_non_empty(&input.title, "media approval title is required")?;
        req_non_empty(&input.payload_text, "media approval payload_text is required")?;
        let (content_hash, now) = (sha256_hex(input.payload_text.as_bytes()), now_rfc3339());
        self.conn_mut().execute(
            "INSERT INTO ngo_media_approvals (company_id, channel, title, payload_text, content_hash, approved_hash, human_approved, approved_by, quoted_cost_cents, budget_cap_cents, language, status, created_at) VALUES (?1, ?2, ?3, ?4, ?5, '', 0, '', ?6, ?7, ?8, 'pending', ?9)",
            params![to_i64(cid)?, channel, title, input.payload_text, content_hash, to_i64(input.quoted_cost_cents)?, to_i64(input.budget_cap_cents)?, input.language.trim(), now],
        )?;
        Ok(NgoMediaApprovalRow {
            id: to_u64(self.conn_ref().last_insert_rowid())?, company_id: cid, channel: channel.to_owned(),
            title: title.to_owned(), payload_text: input.payload_text.clone(), content_hash,
            approved_hash: String::new(), human_approved: false, approved_by: String::new(),
            quoted_cost_cents: input.quoted_cost_cents, budget_cap_cents: input.budget_cap_cents,
            language: input.language.trim().to_owned(), status: "pending".to_owned(), created_at: now,
        })
    }

    pub fn ngo_approve_media(&mut self, cid: CompanyId, id: u64, input: &ApproveMediaInput) -> Result<NgoMediaApprovalRow, StoreError> {
        let approver = req_non_empty(&input.approved_by, "approved_by must not be empty")?;
        let (company_i64, row_i64) = (to_i64(cid)?, to_i64(id)?);
        let cur: Option<String> = self.conn_ref().query_row("SELECT content_hash FROM ngo_media_approvals WHERE id = ?1 AND company_id = ?2", params![row_i64, company_i64], |r| r.get(0)).optional()?;
        let Some(content_hash) = cur else { return Err(StoreError::NotFound(format!("NGO media approval #{id}"))); };
        if content_hash != input.expected_hash.trim() {
            return Err(StoreError::Integrity("content hash mismatch: payload changed before human approval".to_owned()));
        }
        self.conn_mut().execute("UPDATE ngo_media_approvals SET human_approved = 1, approved_hash = ?1, approved_by = ?2, status = 'approved' WHERE id = ?3 AND company_id = ?4", params![content_hash, approver, row_i64, company_i64])?;
        self.conn_ref().query_row("SELECT id, company_id, channel, title, payload_text, content_hash, approved_hash, human_approved, approved_by, quoted_cost_cents, budget_cap_cents, language, status, created_at FROM ngo_media_approvals WHERE id = ?1 AND company_id = ?2", params![row_i64, company_i64], map_media_approval).map_err(StoreError::from)
    }

    /// Publish media only after verifying human approval, `SHA-256` content-hash lock, and budget cap.
    pub fn ngo_publish_media(&mut self, cid: CompanyId, id: u64, current_payload: &str) -> Result<NgoMediaApprovalRow, StoreError> {
        let (company_i64, row_i64) = (to_i64(cid)?, to_i64(id)?);
        let row: Option<NgoMediaApprovalRow> = self.conn_ref().query_row(
            "SELECT id, company_id, channel, title, payload_text, content_hash, approved_hash, human_approved, approved_by, quoted_cost_cents, budget_cap_cents, language, status, created_at FROM ngo_media_approvals WHERE id = ?1 AND company_id = ?2",
            params![row_i64, company_i64], map_media_approval,
        ).optional()?;
        let Some(mut item) = row else { return Err(StoreError::NotFound(format!("NGO media approval #{id}"))); };
        let current_hash = sha256_hex(current_payload.as_bytes());
        match eval_content_hash_approval(item.human_approved, &item.approved_hash, &current_hash, item.quoted_cost_cents, item.budget_cap_cents) {
            ApprovalPublishOutcome::Publish => {}
            ApprovalPublishOutcome::DenyUnapproved => return Err(StoreError::Integrity("media publish blocked: human approval is required".to_owned())),
            ApprovalPublishOutcome::DenyHashMismatch => return Err(StoreError::Integrity("media publish blocked: payload SHA-256 hash mismatch against approved_hash".to_owned())),
            ApprovalPublishOutcome::DenyOverBudget => return Err(StoreError::Integrity(format!("media publish blocked: quoted cost {} exceeds budget cap {}", item.quoted_cost_cents, item.budget_cap_cents))),
        }
        self.conn_mut().execute("UPDATE ngo_media_approvals SET status = 'published' WHERE id = ?1 AND company_id = ?2", params![row_i64, company_i64])?;
        "published".clone_into(&mut item.status);
        Ok(item)
    }

    pub fn ngo_list_media_approvals(&self, cid: CompanyId) -> Result<Vec<NgoMediaApprovalRow>, StoreError> {
        list_rows(self.conn_ref(), "SELECT id, company_id, channel, title, payload_text, content_hash, approved_hash, human_approved, approved_by, quoted_cost_cents, budget_cap_cents, language, status, created_at FROM ngo_media_approvals WHERE company_id = ?1 ORDER BY id DESC", cid, map_media_approval)
    }

    pub fn ngo_add_verified_quote(&mut self, cid: CompanyId, input: &AddVerifiedQuoteInput) -> Result<NgoVerifiedQuoteRow, StoreError> {
        let author = req_non_empty(&input.author, "verified quote author is required")?;
        let title = req_non_empty(&input.source_title, "verified quote source_title is required")?;
        let text = req_non_empty(&input.quote_text, "verified quote quote_text is required")?;
        let now = now_rfc3339();
        let tx = self.conn_mut().transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute("INSERT INTO ngo_verified_quotes (company_id, author, source_title, source_ref, quote_text, language, created_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)", params![to_i64(cid)?, author, title, input.source_ref.trim(), text, input.language.trim(), now])?;
        let row_id = tx.last_insert_rowid();
        tx.execute("INSERT INTO ngo_quotes_fts(rowid, author, source_title, quote_text) VALUES (?1, ?2, ?3, ?4)", params![row_id, author, title, text])?;
        tx.commit()?;
        Ok(NgoVerifiedQuoteRow {
            id: to_u64(row_id)?, company_id: cid, author: author.to_owned(), source_title: title.to_owned(),
            source_ref: input.source_ref.trim().to_owned(), quote_text: text.to_owned(),
            language: input.language.trim().to_owned(), created_at: now,
        })
    }

    /// Deterministically verify a candidate quote against the company's `FTS5` corpus (`0/1/2`).
    pub fn ngo_verify_quote(&self, cid: CompanyId, candidate: &str) -> Result<VerifyQuoteResult, StoreError> {
        let company_i64 = to_i64(cid)?;
        let fts_query = build_safe_fts5_query(candidate);
        let mut hits: Vec<(String, String)> = Vec::new();
        if !fts_query.is_empty() {
            let mut st = self.conn_ref().prepare("SELECT q.author, q.source_title, q.source_ref, q.quote_text FROM ngo_quotes_fts f JOIN ngo_verified_quotes q ON q.id = f.rowid WHERE q.company_id = ?1 AND ngo_quotes_fts MATCH ?2 ORDER BY bm25(ngo_quotes_fts) LIMIT 50")?;
            for item in st.query_map(params![company_i64, fts_query], map_quote_hit)? { hits.push(item?); }
        }
        if hits.is_empty() {
            let mut fb = self.conn_ref().prepare("SELECT author, source_title, source_ref, quote_text FROM ngo_verified_quotes WHERE company_id = ?1 ORDER BY id DESC LIMIT 200")?;
            for item in fb.query_map(params![company_i64], map_quote_hit)? { hits.push(item?); }
        }
        let corpus: Vec<String> = hits.iter().map(|(_, text)| text.clone()).collect();
        let status = classify_quote_against_corpus(candidate, &corpus);
        let matched_sources = if status == QuoteVerifyStatus::UnverifiedRemove { Vec::new() } else {
            hits.into_iter().filter(|(_, text)| classify_quote_against_corpus(candidate, std::slice::from_ref(text)) == status).map(|(src, _)| src).collect()
        };
        Ok(VerifyQuoteResult { status, exit_code: status.exit_code(), publish_allowed: allow_quote_publish(status), matched_sources })
    }

    pub fn ngo_list_verified_quotes(&self, cid: CompanyId) -> Result<Vec<NgoVerifiedQuoteRow>, StoreError> {
        list_rows(self.conn_ref(), "SELECT id, company_id, author, source_title, source_ref, quote_text, language, created_at FROM ngo_verified_quotes WHERE company_id = ?1 ORDER BY id DESC", cid, |r| {
            Ok(NgoVerifiedQuoteRow {
                id: col_u64(r, 0)?, company_id: col_u64(r, 1)?, author: r.get(2)?, source_title: r.get(3)?,
                source_ref: r.get(4)?, quote_text: r.get(5)?, language: r.get(6)?, created_at: r.get(7)?,
            })
        })
    }

    pub fn ngo_create_aeo_article(&mut self, cid: CompanyId, input: &CreateAeoArticleInput) -> Result<NgoAeoArticleRow, StoreError> {
        let slug = req_non_empty(&input.slug, "AEO article slug is required")?;
        let title = req_non_empty(&input.title, "AEO article title is required")?;
        let clinical = detect_clinical_mental_health_trigger(title) || detect_clinical_mental_health_trigger(&input.body_markdown);
        let outcome = eval_aeo_publish(clinical, input.human_reviewed, input.has_helpline_box);
        let company_i64 = to_i64(cid)?;
        self.conn_mut().execute(
            "INSERT INTO ngo_aeo_articles (company_id, slug, title, language, body_markdown, touches_clinical, human_reviewed, has_helpline_box, publish_outcome, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
             ON CONFLICT(company_id, slug) DO UPDATE SET
               title = excluded.title, language = excluded.language, body_markdown = excluded.body_markdown,
               touches_clinical = excluded.touches_clinical, human_reviewed = excluded.human_reviewed,
               has_helpline_box = excluded.has_helpline_box, publish_outcome = excluded.publish_outcome",
            params![company_i64, slug, title, input.language.trim(), input.body_markdown, i64::from(clinical), i64::from(input.human_reviewed), i64::from(input.has_helpline_box), aeo_outcome_str(outcome), now_rfc3339()],
        )?;
        self.conn_ref().query_row("SELECT id, company_id, slug, title, language, body_markdown, touches_clinical, human_reviewed, has_helpline_box, publish_outcome, created_at FROM ngo_aeo_articles WHERE company_id = ?1 AND slug = ?2", params![company_i64, slug], map_aeo_article).map_err(StoreError::from)
    }

    pub fn ngo_list_aeo_articles(&self, cid: CompanyId) -> Result<Vec<NgoAeoArticleRow>, StoreError> {
        list_rows(self.conn_ref(), "SELECT id, company_id, slug, title, language, body_markdown, touches_clinical, human_reviewed, has_helpline_box, publish_outcome, created_at FROM ngo_aeo_articles WHERE company_id = ?1 ORDER BY id DESC", cid, map_aeo_article)
    }

    pub fn ngo_record_watch_item(&mut self, cid: CompanyId, input: &RecordWatchItemInput) -> Result<NgoWatchItemRow, StoreError> {
        let source = req_non_empty(&input.source, "watch item source is required")?;
        let title = req_non_empty(&input.title, "watch item title is required")?;
        let now_dt = Utc::now();
        let today_prefix = now_dt.format("%Y-%m-%d").to_string();
        let company_i64 = to_i64(cid)?;
        let kind_str = match input.alert_kind {
            WatchAlertKind::DailyBrief => "daily_brief",
            WatchAlertKind::UrgentAlert => "urgent_alert",
        };
        let sent_today_raw: i64 = self.conn_ref().query_row(
            "SELECT COUNT(*) FROM ngo_watch_items
             WHERE company_id = ?1 AND alert_kind = 'daily_brief' AND alert_outcome = 'send' AND substr(created_at, 1, 10) = ?2",
            params![company_i64, today_prefix],
            |r| r.get(0),
        )?;
        let last_sent_at: Option<String> = self.conn_ref().query_row(
            "SELECT created_at FROM ngo_watch_items
             WHERE company_id = ?1 AND alert_kind = 'urgent_alert' AND alert_outcome = 'send'
             ORDER BY id DESC LIMIT 1",
            params![company_i64],
            |r| r.get(0),
        ).optional()?;
        let server_elapsed_min: u64 = match last_sent_at {
            Some(ts) => DateTime::parse_from_rfc3339(&ts)
                .map_or(0, |dt| u64::try_from((now_dt - dt.with_timezone(&Utc)).num_minutes().max(0)).unwrap_or(0)),
            None => u64::MAX,
        };
        let daily_sent = u64::try_from(sent_today_raw).unwrap_or(0);
        let alert_outcome = eval_watch_alert(input.alert_kind, daily_sent, server_elapsed_min, input.urgent_votes >= URGENT_VOTE_QUORUM);
        let now = now_dt.to_rfc3339();
        self.conn_mut().execute(
            "INSERT INTO ngo_watch_items (company_id, source, title, url, sentiment_side, urgent_votes, alert_kind, alert_outcome, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            params![company_i64, source, title, input.url.trim(), input.sentiment_side.trim(), to_i64(input.urgent_votes)?, kind_str, watch_outcome_str(alert_outcome), now],
        )?;
        let id = to_u64(self.conn_ref().last_insert_rowid())?;
        let _ = self.fire_omarchy_workflows_for_event(
            cid,
            "ngo.watch.item_recorded",
            &serde_json::json!({ "item_id": id, "source": source, "source_name": source, "title": title, "headline": title, "sentiment": input.sentiment_side.trim(), "alert_kind": kind_str, "alert_outcome": watch_outcome_str(alert_outcome), "urgent_votes": input.urgent_votes }),
        );
        Ok(NgoWatchItemRow {
            id, company_id: cid, source: source.to_owned(),
            title: title.to_owned(), url: input.url.trim().to_owned(), sentiment_side: input.sentiment_side.trim().to_owned(),
            urgent_votes: input.urgent_votes, alert_outcome, created_at: now,
        })
    }

    pub fn ngo_list_watch_items(&self, cid: CompanyId) -> Result<Vec<NgoWatchItemRow>, StoreError> {
        list_rows(self.conn_ref(), "SELECT id, company_id, source, title, url, sentiment_side, urgent_votes, alert_outcome, created_at FROM ngo_watch_items WHERE company_id = ?1 ORDER BY id DESC", cid, |r| {
            let raw: String = r.get(7)?;
            Ok(NgoWatchItemRow {
                id: col_u64(r, 0)?, company_id: col_u64(r, 1)?, source: r.get(2)?, title: r.get(3)?, url: r.get(4)?,
                sentiment_side: r.get(5)?, urgent_votes: col_u64(r, 6)?, alert_outcome: parse_watch_outcome(&raw), created_at: r.get(8)?,
            })
        })
    }

    pub fn ngo_create_legal_review(&mut self, cid: CompanyId, input: &CreateLegalReviewInput) -> Result<NgoLegalReviewRow, StoreError> {
        let title = req_non_empty(&input.title, "legal review title must not be empty")?;
        let now = now_rfc3339();
        self.conn_mut().execute(
            "INSERT INTO ngo_legal_reviews (company_id, title, jurisdiction, risk_findings, compliance_status, specialist_notes, created_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![to_i64(cid)?, title, input.jurisdiction.trim(), input.risk_findings.trim(), input.compliance_status.trim(), input.specialist_notes.trim(), now],
        )?;
        Ok(NgoLegalReviewRow {
            id: to_u64(self.conn_ref().last_insert_rowid())?, company_id: cid, title: title.to_owned(),
            jurisdiction: input.jurisdiction.trim().to_owned(), risk_findings: input.risk_findings.trim().to_owned(),
            compliance_status: input.compliance_status.trim().to_owned(), specialist_notes: input.specialist_notes.trim().to_owned(),
            created_at: now,
        })
    }

    pub fn ngo_list_legal_reviews(&self, cid: CompanyId) -> Result<Vec<NgoLegalReviewRow>, StoreError> {
        list_rows(self.conn_ref(), "SELECT id, company_id, title, jurisdiction, risk_findings, compliance_status, specialist_notes, created_at FROM ngo_legal_reviews WHERE company_id = ?1 ORDER BY id DESC", cid, |r| {
            Ok(NgoLegalReviewRow {
                id: col_u64(r, 0)?, company_id: col_u64(r, 1)?, title: r.get(2)?, jurisdiction: r.get(3)?,
                risk_findings: r.get(4)?, compliance_status: r.get(5)?, specialist_notes: r.get(6)?, created_at: r.get(7)?,
            })
        })
    }

    pub fn ngo_heartbeat_field_device(&mut self, cid: CompanyId, input: &HeartbeatFieldDeviceInput) -> Result<NgoFieldDeviceRow, StoreError> {
        let name = req_non_empty(&input.device_name, "field device_name must not be empty")?;
        let server_now_epoch = u64::try_from(Utc::now().timestamp().max(0)).unwrap_or(0);
        // Clamp client-supplied heartbeat epoch to <= server_now_epoch so future timestamps cannot spoof Healthy.
        let effective_hb = input.last_heartbeat_epoch_secs.min(server_now_epoch);
        let health = eval_field_device_health(effective_hb, server_now_epoch, input.stale_threshold_secs);
        let company_i64 = to_i64(cid)?;
        self.conn_mut().execute(
            "INSERT INTO ngo_field_devices (company_id, device_name, device_kind, location, last_heartbeat_epoch_secs, stale_threshold_secs, health, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
             ON CONFLICT(company_id, device_name) DO UPDATE SET
               device_kind = excluded.device_kind, location = excluded.location,
               last_heartbeat_epoch_secs = excluded.last_heartbeat_epoch_secs,
               stale_threshold_secs = excluded.stale_threshold_secs, health = excluded.health, updated_at = excluded.updated_at",
            params![company_i64, name, input.device_kind.trim(), input.location.trim(), to_i64(effective_hb)?, to_i64(input.stale_threshold_secs)?, device_health_str(health), now_rfc3339()],
        )?;
        let row = self.conn_ref().query_row("SELECT id, company_id, device_name, device_kind, location, last_heartbeat_epoch_secs, stale_threshold_secs, health, updated_at FROM ngo_field_devices WHERE company_id = ?1 AND device_name = ?2", params![company_i64, name], map_field_device)?;
        if device_health_str(health) != "healthy" {
            let _ = self.fire_omarchy_workflows_for_event(
                cid,
                "ngo.field_device.outage",
                &serde_json::json!({ "device_name": row.device_name, "location": row.location, "health": device_health_str(health) }),
            );
        }
        Ok(row)
    }

    pub fn ngo_list_field_devices(&self, cid: CompanyId) -> Result<Vec<NgoFieldDeviceRow>, StoreError> {
        let server_now_epoch = u64::try_from(Utc::now().timestamp().max(0)).unwrap_or(0);
        let mut rows = list_rows(self.conn_ref(), "SELECT id, company_id, device_name, device_kind, location, last_heartbeat_epoch_secs, stale_threshold_secs, health, updated_at FROM ngo_field_devices WHERE company_id = ?1 ORDER BY device_name ASC", cid, map_field_device)?;
        for row in &mut rows {
            row.health = eval_field_device_health(row.last_heartbeat_epoch_secs, server_now_epoch, row.stale_threshold_secs);
        }
        Ok(rows)
    }

    /// Generate a lineage-pinned board/funder report; refuses rendering if any ungrounded metric is present.
    pub fn ngo_generate_board_report(&self, cid: CompanyId, req: &BoardReportRequest) -> Result<NgoBoardReport, StoreError> {
        let ov = self.ngo_overview(cid)?;
        let grounded = vec![
            metric("donations_total_cents", "Total donations (cents)", ov.donations_total_cents, "ngo_donations", "SELECT COALESCE(SUM(amount_cents), 0) FROM ngo_donations WHERE company_id = ?1"),
            metric("donations_count", "Tax-eligible donations", ov.donations_count, "ngo_donations", "SELECT COUNT(*) FROM ngo_donations WHERE company_id = ?1"),
            metric("grants_budget_cents", "Grants total budget (cents)", ov.grants_budget_cents, "ngo_grants", "SELECT COALESCE(SUM(budget_cents), 0) FROM ngo_grants WHERE company_id = ?1"),
            metric("grants_spent_cents", "Grants spent (cents)", ov.grants_spent_cents, "ngo_grants", "SELECT COALESCE(SUM(spent_cents), 0) FROM ngo_grants WHERE company_id = ?1"),
            metric("active_members", "Active members", ov.active_members, "ngo_members", "SELECT COUNT(*) FROM ngo_members WHERE company_id = ?1 AND active != 0"),
            metric("courses_count", "Courses registered", ov.courses_count, "ngo_courses", "SELECT COUNT(*) FROM ngo_courses WHERE company_id = ?1"),
            metric("zpp_packets_issued", "ZPP packets issued", ov.zpp_packets_issued, "ngo_zpp_packets", "SELECT COUNT(*) FROM ngo_zpp_packets WHERE company_id = ?1"),
            metric("partner_checkins_count", "Partner check-ins", ov.partner_checkins_count, "ngo_partner_checkins", "SELECT COUNT(*) FROM ngo_partner_checkins WHERE company_id = ?1"),
            metric("chapters_count", "Active chapters", ov.chapters_count, "ngo_chapters", "SELECT COUNT(*) FROM ngo_chapters WHERE company_id = ?1"),
            metric("verified_quotes_count", "Verified corpus quotes", ov.verified_quotes_count, "ngo_verified_quotes", "SELECT COUNT(*) FROM ngo_verified_quotes WHERE company_id = ?1"),
        ];
        let total_metrics = u64::try_from(grounded.len()).unwrap_or(0).saturating_add(req.extra_ungrounded_metrics);
        let outcome = eval_lineage_report(total_metrics, req.extra_ungrounded_metrics);
        let metrics = if outcome == LineageReportOutcome::Render { grounded } else { Vec::new() };
        Ok(NgoBoardReport { period_label: req.period_label.trim().to_owned(), outcome, total_metrics, ungrounded_metrics: req.extra_ungrounded_metrics, metrics })
    }
}
