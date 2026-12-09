//! Lossless idempotent `GoHighLevel` v2 JSON importer (pipelines, workflows, contacts + DND, opportunities).

use rusqlite::{OptionalExtension, params};
use statera_core::CompanyId;
use statera_core::growth::{DndStatus, merge_dnd};

use crate::db::{StateraDb, StoreError, to_i64};

use super::{GhlExportBundle, GhlImportReport, NewOpportunity};

fn parse_ghl_dnd_status(s: &str) -> DndStatus {
    match s.trim().to_ascii_lowercase().as_str() {
        "permanent" | "permanent_dnd" | "permanent-dnd" => DndStatus::Permanent,
        "active" | "true" => DndStatus::Active,
        _ => DndStatus::Inactive,
    }
}

fn major_to_minor(major: f64) -> u64 {
    if !major.is_finite() || major <= 0.0 {
        return 0;
    }
    let formatted = format!("{major:.2}");
    formatted.replace('.', "").parse::<u64>().unwrap_or(0)
}

impl StateraDb {
    pub fn import_ghl_bundle(
        &mut self,
        company_id: CompanyId,
        bundle: &GhlExportBundle,
    ) -> Result<GhlImportReport, StoreError> {
        let mut contacts_imported = 0_u64;
        let mut opportunities_imported = 0_u64;
        let mut workflows_imported = 0_u64;
        let mut duplicates_skipped = 0_u64;
        let mut vendor_to_local = std::collections::HashMap::new();

        let mut pipeline_names = std::collections::HashMap::new();
        let mut stage_names = std::collections::HashMap::new();
        for pl in &bundle.pipelines {
            if !pl.id.is_empty() && !pl.name.is_empty() {
                pipeline_names.insert(pl.id.as_str(), pl.name.as_str());
            }
            for st in &pl.stages {
                if !st.id.is_empty() && !st.name.is_empty() {
                    stage_names.insert(st.id.as_str(), st.name.as_str());
                }
            }
        }

        for wf in &bundle.workflows {
            let wf_name = wf.name.trim();
            if wf_name.is_empty() {
                continue;
            }
            let exists: Option<i64> = self
                .conn_ref()
                .query_row(
                    "SELECT id FROM workflow_rules WHERE company_id = ?1 AND name = ?2 LIMIT 1",
                    params![to_i64(company_id)?, wf_name],
                    |r| r.get(0),
                )
                .optional()?;
            if exists.is_some() {
                duplicates_skipped += 1;
                continue;
            }
            let trigger = format!("ghl_import:{}", wf.status.trim());
            let _ = self.create_crm_workflow(company_id, wf_name, &trigger, false, true, 5)?;
            workflows_imported += 1;
        }

        for c in &bundle.contacts {
            let vid = (!c.id.is_empty()).then_some(c.id.as_str());
            let display_name = c.resolved_name();
            let row = self.upsert_crm_contact(
                company_id,
                &display_name,
                &c.email,
                &c.phone,
                &c.source,
                vid,
            )?;

            let mut email_dnd = row.email_dnd;
            let mut sms_dnd = row.sms_dnd;
            let mut whatsapp_dnd = row.whatsapp_dnd;
            for (ch_key, cfg) in &c.dnd_settings {
                let st = parse_ghl_dnd_status(&cfg.status);
                match ch_key.to_ascii_lowercase().as_str() {
                    "email" => email_dnd = merge_dnd(email_dnd, st),
                    "sms" | "call" => sms_dnd = merge_dnd(sms_dnd, st),
                    "whatsapp" => whatsapp_dnd = merge_dnd(whatsapp_dnd, st),
                    _ => {}
                }
            }
            if c.dnd
                || email_dnd != row.email_dnd
                || sms_dnd != row.sms_dnd
                || whatsapp_dnd != row.whatsapp_dnd
            {
                let _ = self.set_contact_dnd(
                    row.id,
                    row.global_dnd || c.dnd,
                    email_dnd,
                    sms_dnd,
                    whatsapp_dnd,
                )?;
            }

            if !c.tags.is_empty() {
                let mut merged_tags: std::collections::BTreeSet<String> =
                    row.tags.into_iter().collect();
                for t in &c.tags {
                    let trimmed = t.trim();
                    if !trimmed.is_empty() {
                        merged_tags.insert(trimmed.to_owned());
                    }
                }
                let tags_vec: Vec<String> = merged_tags.into_iter().collect();
                let tags_json = serde_json::to_string(&tags_vec)?;
                self.conn_ref().execute(
                    "UPDATE crm_contacts SET tags_json = ?1 WHERE id = ?2",
                    params![tags_json, to_i64(row.id)?],
                )?;
            }

            if !c.id.is_empty() {
                vendor_to_local.insert(c.id.clone(), row.id);
            }
            contacts_imported += 1;
        }
        for o in &bundle.opportunities {
            let Some(&cid) = vendor_to_local.get(&o.contact_vendor_id) else {
                continue;
            };
            let vid = (!o.id.is_empty()).then_some(o.id.as_str());
            if let Some(v) = vid {
                let exists: Option<i64> = self
                    .conn_ref()
                    .query_row(
                        "SELECT id FROM crm_opportunities WHERE company_id = ?1 AND vendor_id = ?2 LIMIT 1",
                        params![to_i64(company_id)?, v],
                        |r| r.get(0),
                    )
                    .optional()?;
                if exists.is_some() {
                    duplicates_skipped += 1;
                    continue;
                }
            }
            let pipeline_name = pipeline_names
                .get(o.pipeline.as_str())
                .copied()
                .unwrap_or(o.pipeline.as_str());
            let stage_name = stage_names
                .get(o.stage.as_str())
                .copied()
                .unwrap_or(o.stage.as_str());
            let amount_minor = if o.monetary_value_minor > 0 {
                o.monetary_value_minor
            } else {
                o.monetary_value.map_or(0, major_to_minor)
            };
            let _ = self.create_crm_opportunity(&NewOpportunity {
                company_id,
                contact_id: cid,
                pipeline_name,
                stage_name,
                title: &o.title,
                monetary_value_minor: amount_minor,
                vendor_id: vid,
            })?;
            opportunities_imported += 1;
        }
        Ok(GhlImportReport {
            contacts_imported,
            opportunities_imported,
            workflows_imported,
            duplicates_skipped,
        })
    }
}

#[cfg(test)]
mod tests {
    use statera_core::growth::{
        Channel, ConsentBasis, DndStatus, EnrollStepOutcome, SendDecision, SendPurpose,
        SnapshotOutcome, hospitality_snapshot_preset,
    };

    use crate::db::StateraDb;
    use crate::slice6::{
        GhlExportBundle, GhlExportContact, GhlExportOpportunity, NewOpportunity, WorkflowStepInput,
    };

    #[test]
    fn full_slice6_ghl_crm_dnd_workflows_snapshots_and_conversion() {
        let mut db = StateraDb::open_in_memory().expect("open");
        db.init_company("Pilot Venue GmbH", "DE", "hospitality", "DE123456789")
            .expect("init");

        let mut snap = hospitality_snapshot_preset();
        assert_eq!(
            db.apply_vertical_snapshot(1, &snap, 0, false).expect("snap1").outcome,
            SnapshotOutcome::Applied
        );
        snap.version = 2;
        assert_eq!(
            db.apply_vertical_snapshot(1, &snap, 1, false).expect("snap2").outcome,
            SnapshotOutcome::Applied
        );
        assert_eq!(
            db.apply_vertical_snapshot(1, &snap, 1, false).expect("stale").outcome,
            SnapshotOutcome::RejectedStaleVersion
        );

        let c1 = db
            .upsert_crm_contact(1, "Hochzeit Mustermann", "muster@example.de", "+4915100000001", "utm_google", None)
            .expect("c1");
        let c2 = db
            .upsert_crm_contact(1, "Mustermann Alt", "alt@example.de", "+4915100000002", "utm_ig", None)
            .expect("c2");
        db.set_contact_dnd(c2.id, false, DndStatus::Permanent, DndStatus::Inactive, DndStatus::Inactive)
            .expect("perm dnd");
        let merged = db.merge_crm_contacts(c1.id, c2.id).expect("merge");
        assert_eq!(merged.email_dnd, DndStatus::Permanent);

        let wf = db
            .create_crm_workflow(1, "Inquiry Nurture", "form_submitted", false, true, 2)
            .expect("wf");
        let r_blocked = db
            .run_crm_workflow_step(&WorkflowStepInput {
                workflow_id: wf.id,
                contact_id: c1.id,
                effect_key: "eff:1",
                channel: Channel::Email,
                purpose: SendPurpose::Promo,
                in_quiet_window: false,
                carrier_cost_minor: Some(0),
            })
            .expect("run1");
        assert_eq!(r_blocked.send_decision, SendDecision::DenyBlockedDndOrConsent);

        db.record_crm_consent(c1.id, Channel::Whatsapp, ConsentBasis::Consent, true, "double-opt-in")
            .expect("consent");
        let r_ok = db
            .run_crm_workflow_step(&WorkflowStepInput {
                workflow_id: wf.id,
                contact_id: c1.id,
                effect_key: "eff:2",
                channel: Channel::Whatsapp,
                purpose: SendPurpose::Promo,
                in_quiet_window: false,
                carrier_cost_minor: Some(5),
            })
            .expect("run2");
        assert_eq!(r_ok.send_decision, SendDecision::AllowSend);
        assert_eq!(r_ok.step_outcome, EnrollStepOutcome::Fired);

        let r_stop = db
            .run_crm_workflow_step(&WorkflowStepInput {
                workflow_id: wf.id,
                contact_id: c1.id,
                effect_key: "eff:3",
                channel: Channel::Whatsapp,
                purpose: SendPurpose::Promo,
                in_quiet_window: false,
                carrier_cost_minor: Some(5),
            })
            .expect("run3");
        assert_eq!(r_stop.step_outcome, EnrollStepOutcome::StoppedBudget);

        let opp = db
            .create_crm_opportunity(&NewOpportunity {
                company_id: 1,
                contact_id: c1.id,
                pipeline_name: "Events & Banquets",
                stage_name: "Angebot",
                title: "Wedding 80 Guests",
                monetary_value_minor: 800_000,
                vendor_id: None,
            })
            .expect("opp");
        // Cross-company IDOR must be rejected!
        assert!(db.convert_opportunity_to_order_for_company(2, opp.id, 1, 1, 1900).is_err());
        let ord = db
            .convert_opportunity_to_order_for_company(1, opp.id, 1, 1, 1900)
            .expect("convert");
        assert_eq!(ord.reference, format!("DEAL-{}", opp.id));
        assert_eq!(ord.gross_total_minor, 952_000);

        let rev1 = db.request_review_for_source(c1.id, Channel::Whatsapp, "INV-DEAL-1").expect("rev1");
        assert!(rev1.created);
        assert!(!db.request_review_for_source(c1.id, Channel::Whatsapp, "INV-DEAL-1").expect("rev2").created);

        let bundle = GhlExportBundle {
            pipelines: Vec::new(),
            workflows: Vec::new(),
            contacts: vec![GhlExportContact {
                id: "ghl_c_1".to_owned(),
                name: "Test Guest".to_owned(),
                email: "guest@example.de".to_owned(),
                phone: "+4915100000099".to_owned(),
                dnd: false,
                tags: vec!["vip".to_owned()],
                source: "ghl".to_owned(),
                ..GhlExportContact::default()
            }],
            opportunities: vec![GhlExportOpportunity {
                id: "ghl_o_1".to_owned(),
                contact_vendor_id: "ghl_c_1".to_owned(),
                pipeline: "Events".to_owned(),
                stage: "Anfrage".to_owned(),
                title: "Corp Dinner".to_owned(),
                monetary_value_minor: 250_000,
                monetary_value: None,
            }],
        };
        assert_eq!(db.import_ghl_bundle(1, &bundle).expect("imp1").opportunities_imported, 1);
        assert_eq!(db.import_ghl_bundle(1, &bundle).expect("imp2").duplicates_skipped, 1);

        let rep = db.verify_all().expect("verify");
        assert!(rep.ok, "issues: {:?}", rep.issues);
    }
}
