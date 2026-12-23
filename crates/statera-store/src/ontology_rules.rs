//! Reference Note 06 Native Tenant-Scoped Learned Rules (`Problem -> Solution` Ontology):
//! Promotes reversible, `ML-DSA-65`-sealed tenant rules from 1-click reactive UI interactions
//! (`Approve & Learn Rule`), retains Pareto niches, and quarantines obsolete rules with explicit reasons.

use chrono::Utc;
use rusqlite::params;
use serde::{Deserialize, Serialize};
use statera_core::CompanyId;

use crate::db::{StateraDb, StoreError, to_i64, to_u64};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LearnedRuleRow {
    pub id: u64,
    pub company_id: CompanyId,
    pub rule_kind: String, // "bank_vendor_account" | "inbox_niche_reply" | "vat_niche"
    pub match_pattern: String,
    pub target_value: String,
    pub niche_note: String,
    pub assurance_band: String, // "auto" | "prompt"
    pub times_applied: u64,
    pub quarantined: bool,
    pub quarantine_reason: String,
    pub created_by: String,
    pub created_at: String,
}

impl StateraDb {
    /// Promote a new reversible tenant rule from a reactive owner decision and seal into the `ML-DSA-65` audit chain.
    #[expect(clippy::too_many_arguments, reason = "explicit learned rule metadata fields")]
    pub fn promote_learned_rule(
        &mut self,
        company_id: CompanyId,
        rule_kind: &str,
        match_pattern: &str,
        target_value: &str,
        niche_note: &str,
        assurance_band: &str,
        created_by: &str,
    ) -> Result<LearnedRuleRow, StoreError> {
        let pat = match_pattern.trim();
        let tgt = target_value.trim();
        if pat.is_empty() || tgt.is_empty() {
            return Err(StoreError::Integrity(
                "match_pattern and target_value are required".to_owned(),
            ));
        }
        let kind = rule_kind.trim();
        // Fail-safe: only explicit "auto" enables autonomous execution; unknown defaults to "prompt".
        let band = if assurance_band.trim().eq_ignore_ascii_case("auto") {
            "auto"
        } else {
            "prompt"
        };
        let now = Utc::now().to_rfc3339();
        let signer = self.audit_signer()?;
        let tx = self.conn_mut().transaction()?;
        tx.execute(
            "INSERT INTO tenant_learned_rules
             (company_id, rule_kind, match_pattern, target_value, niche_note, assurance_band,
              times_applied, quarantined, quarantine_reason, created_by, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, 0, 0, '', ?7, ?8)",
            params![
                to_i64(company_id)?,
                kind,
                pat,
                tgt,
                niche_note.trim(),
                band,
                created_by.trim(),
                now
            ],
        )?;
        let id = to_u64(tx.last_insert_rowid())?;
        let payload = serde_json::json!({
            "rule_id": id,
            "company_id": company_id,
            "kind": kind,
            "pattern": pat,
            "target": tgt,
            "band": band,
            "created_by": created_by.trim(),
        })
        .to_string();
        signer.append_tx(&tx, "ontology.rule_promoted", payload.as_bytes())?;
        tx.commit()?;
        Ok(LearnedRuleRow {
            id,
            company_id,
            rule_kind: kind.to_owned(),
            match_pattern: pat.to_owned(),
            target_value: tgt.to_owned(),
            niche_note: niche_note.trim().to_owned(),
            assurance_band: band.to_owned(),
            times_applied: 0,
            quarantined: false,
            quarantine_reason: String::new(),
            created_by: created_by.trim().to_owned(),
            created_at: now,
        })
    }

    /// Reversible quarantine of a dominated or obsolete learned rule (never silent deletion).
    pub fn quarantine_learned_rule(
        &mut self,
        company_id: CompanyId,
        rule_id: u64,
        reason: &str,
    ) -> Result<(), StoreError> {
        let clean_reason = if reason.trim().is_empty() {
            "Quarantined by owner"
        } else {
            reason.trim()
        };
        let signer = self.audit_signer()?;
        let tx = self.conn_mut().transaction()?;
        let changed = tx.execute(
            "UPDATE tenant_learned_rules SET quarantined = 1, quarantine_reason = ?1
             WHERE company_id = ?2 AND id = ?3",
            params![clean_reason, to_i64(company_id)?, to_i64(rule_id)?],
        )?;
        if changed == 0 {
            return Err(StoreError::NotFound(format!("learned rule #{rule_id}")));
        }
        let payload = serde_json::json!({
            "rule_id": rule_id,
            "company_id": company_id,
            "quarantined": true,
            "reason": clean_reason,
        })
        .to_string();
        signer.append_tx(&tx, "ontology.rule_quarantined", payload.as_bytes())?;
        tx.commit()?;
        Ok(())
    }

    /// Restore a previously quarantined rule back to active `prompt` band (reversible recovery).
    pub fn restore_learned_rule(
        &mut self,
        company_id: CompanyId,
        rule_id: u64,
    ) -> Result<(), StoreError> {
        let signer = self.audit_signer()?;
        let tx = self.conn_mut().transaction()?;
        let changed = tx.execute(
            "UPDATE tenant_learned_rules SET quarantined = 0, quarantine_reason = '', assurance_band = 'prompt'
             WHERE company_id = ?1 AND id = ?2",
            params![to_i64(company_id)?, to_i64(rule_id)?],
        )?;
        if changed == 0 {
            return Err(StoreError::NotFound(format!("learned rule #{rule_id}")));
        }
        let payload = serde_json::json!({
            "rule_id": rule_id,
            "company_id": company_id,
            "restored": true,
            "assurance_band": "prompt",
        })
        .to_string();
        signer.append_tx(&tx, "ontology.rule_restored", payload.as_bytes())?;
        tx.commit()?;
        Ok(())
    }

    /// Record real consumer outcome for a learned rule: increments `times_applied`, and on failure
    /// automatically demotes `auto` -> `prompt` so drifted rules never silently misroute.
    pub fn record_learned_rule_outcome(
        &mut self,
        company_id: CompanyId,
        rule_id: u64,
        succeeded: bool,
    ) -> Result<(), StoreError> {
        let tx = self.conn_mut().transaction()?;
        if succeeded {
            tx.execute(
                "UPDATE tenant_learned_rules SET times_applied = times_applied + 1
                 WHERE company_id = ?1 AND id = ?2",
                params![to_i64(company_id)?, to_i64(rule_id)?],
            )?;
        } else {
            tx.execute(
                "UPDATE tenant_learned_rules
                 SET times_applied = times_applied + 1, assurance_band = 'prompt'
                 WHERE company_id = ?1 AND id = ?2",
                params![to_i64(company_id)?, to_i64(rule_id)?],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    pub fn list_learned_rules(&self, company_id: CompanyId) -> Result<Vec<LearnedRuleRow>, StoreError> {
        let mut stmt = self.conn_ref().prepare(
            "SELECT id, rule_kind, match_pattern, target_value, niche_note, assurance_band,
                    times_applied, quarantined, quarantine_reason, created_by, created_at
             FROM tenant_learned_rules
             WHERE company_id = ?1
             ORDER BY quarantined ASC, id DESC LIMIT 100",
        )?;
        let rows = stmt.query_map(params![to_i64(company_id)?], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, String>(5)?,
                r.get::<_, i64>(6)?,
                r.get::<_, i64>(7)? != 0,
                r.get::<_, String>(8)?,
                r.get::<_, String>(9)?,
                r.get::<_, String>(10)?,
            ))
        })?;
        let mut out = Vec::new();
        for item in rows {
            let (id, kind, pat, tgt, niche, band, applied, q, qr, by, ca) = item?;
            out.push(LearnedRuleRow {
                id: to_u64(id)?,
                company_id,
                rule_kind: kind,
                match_pattern: pat,
                target_value: tgt,
                niche_note: niche,
                assurance_band: band,
                times_applied: to_u64(applied)?,
                quarantined: q,
                quarantine_reason: qr,
                created_by: by,
                created_at: ca,
            });
        }
        Ok(out)
    }

    /// Match ALL active (non-quarantined) tenant rules (no 100-row cutoff, Unicode-aware lowercase).
    pub fn match_active_learned_rules(
        &self,
        company_id: CompanyId,
        text: &str,
    ) -> Result<Vec<LearnedRuleRow>, StoreError> {
        let lower = text.to_lowercase();
        let mut stmt = self.conn_ref().prepare(
            "SELECT id, rule_kind, match_pattern, target_value, niche_note, assurance_band,
                    times_applied, quarantined, quarantine_reason, created_by, created_at
             FROM tenant_learned_rules
             WHERE company_id = ?1 AND quarantined = 0
             ORDER BY id DESC",
        )?;
        let rows = stmt.query_map(params![to_i64(company_id)?], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, String>(5)?,
                r.get::<_, i64>(6)?,
                r.get::<_, i64>(7)? != 0,
                r.get::<_, String>(8)?,
                r.get::<_, String>(9)?,
                r.get::<_, String>(10)?,
            ))
        })?;
        let mut out = Vec::new();
        for item in rows {
            let (id, kind, pat, tgt, niche, band, applied, q, qr, by, ca) = item?;
            if lower.contains(&pat.to_lowercase()) {
                out.push(LearnedRuleRow {
                    id: to_u64(id)?,
                    company_id,
                    rule_kind: kind,
                    match_pattern: pat,
                    target_value: tgt,
                    niche_note: niche,
                    assurance_band: band,
                    times_applied: to_u64(applied)?,
                    quarantined: q,
                    quarantine_reason: qr,
                    created_by: by,
                    created_at: ca,
                });
            }
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use crate::db::StateraDb;

    #[test]
    fn promote_match_and_quarantine_tenant_learned_rules() {
        let mut db = StateraDb::open_in_memory().expect("db");
        db.init_company("Rule GmbH", "DE", "skr03", "DE123456789").expect("init");
        let rule = db
            .promote_learned_rule(
                1,
                "bank_vendor_account",
                "Metro Cash Carry",
                "SKR03 3400 (Wareneingang 19% VSt)",
                "Wholesale kitchen food & beverage supply",
                "auto",
                "owner@statera.demo",
            )
            .expect("promote");
        let hits = db
            .match_active_learned_rules(1, "Metro Cash Carry Einkauf RE-4481")
            .expect("match");
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].id, rule.id);

        db.quarantine_learned_rule(1, rule.id, "Switched supplier to Transgourmet")
            .expect("quarantine");
        let after = db
            .match_active_learned_rules(1, "Metro Cash Carry Einkauf RE-4481")
            .expect("after");
        assert!(after.is_empty());
        assert!(db.verify_all().expect("verify").ok);
    }
}
