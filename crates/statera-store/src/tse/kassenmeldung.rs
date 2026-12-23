//! German `§ 146a Abs. 4 AO` `Kassenmeldepflicht` (ELSTER *Bruttomethode* Register Reporting).
//!
//! Mandatory since `2025-07-01` within 30 days of acquiring, activating, swapping a TSE,
//! or decommissioning any electronic POS system (`Kasse`). Under the *Bruttomethode*,
//! every notification for a `Betriebsstätte` reports ALL active registers together.

use std::fmt::Write as _;

use chrono::{DateTime, Utc};
use rusqlite::{OptionalExtension as _, params};
use serde::{Deserialize, Serialize};
use statera_core::CompanyId;
use statera_core::statutory_rules::{KassenmeldungStatus, eval_kassenmeldung};

use crate::db::{StateraDb, StoreError, to_i64, to_u64};
use crate::german::xml_escape;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct KassenmeldungRegisterEntry {
    pub register_id: u64,
    pub label: String,
    pub client_id: String,
    pub adapter_kind: String,
    pub tse_serial: String,
    pub tse_cert_id: String,
    pub active: bool,
    pub created_at: String,
    pub reported_at: Option<String>,
    pub elster_ticket: Option<String>,
    pub days_since_event: u64,
    pub deadline_status: KassenmeldungStatus,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct KassenmeldungReport {
    pub company_id: CompanyId,
    pub company_name: String,
    pub steuernummer: String,
    pub method: String, // "bruttomethode_146a_abs4_ao"
    pub deadline_days: u64,
    pub total_registers: usize,
    pub reported_count: usize,
    pub pending_count: usize,
    pub overdue_count: usize,
    pub registers: Vec<KassenmeldungRegisterEntry>,
}

fn days_elapsed_since(rfc3339: &str) -> u64 {
    DateTime::parse_from_rfc3339(rfc3339.trim()).map_or(0, |dt| {
        let secs = Utc::now().timestamp().saturating_sub(dt.timestamp());
        u64::try_from(secs.max(0)).unwrap_or(0) / 86_400
    })
}

/// Resolve verified BSI certification ID strictly from `config_json` metadata (never fabricate expired or placeholder IDs).
pub(crate) fn resolve_tse_cert_id(_adapter_kind: &str, config_json: &str) -> String {
    if let Ok(v) = serde_json::from_str::<serde_json::Value>(config_json) {
        for key in ["bsi_cert_id", "certification_id", "tse_cert_id"] {
            if let Some(s) = v.get(key).and_then(serde_json::Value::as_str).map(str::trim).filter(|s| !s.is_empty() && !crate::vault_pq::is_redacted_sentinel(s)) {
                return s.to_owned();
            }
        }
    }
    String::new()
}

impl StateraDb {
    /// Build a live `§ 146a Abs. 4 AO` *Bruttomethode* report across every POS register for a company.
    pub fn build_kassenmeldung_report(
        &self,
        company_id: CompanyId,
    ) -> Result<KassenmeldungReport, StoreError> {
        let (rp, _) = self.active_statutory_rulepack(company_id)?;
        let (company_name, steuernummer): (String, String) = self
            .conn_ref()
            .query_row(
                "SELECT name, COALESCE(steuernummer, '') FROM companies WHERE id = ?1",
                params![to_i64(company_id)?],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?
            .ok_or_else(|| StoreError::NotFound(format!("company #{company_id}")))?;

        let mut stmt = self.conn_ref().prepare(
            "SELECT r.id, r.register_code, r.client_id, r.adapter_kind, r.tss_id, r.active, r.created_at,
                    (SELECT f.reported_at FROM kassenmeldung_filings f WHERE f.company_id = r.company_id AND f.register_id = r.id AND f.reported_at >= r.created_at ORDER BY f.id DESC LIMIT 1),
                    (SELECT f.elster_ticket FROM kassenmeldung_filings f WHERE f.company_id = r.company_id AND f.register_id = r.id AND f.reported_at >= r.created_at ORDER BY f.id DESC LIMIT 1),
                    r.registered_elster,
                    COALESCE(r.config_json, '{}')
             FROM fiscal_registers r
             WHERE r.company_id = ?1
             ORDER BY r.id ASC",
        )?;
        let rows = stmt.query_map(params![to_i64(company_id)?], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, i64>(5)?,
                r.get::<_, String>(6)?,
                r.get::<_, Option<String>>(7)?,
                r.get::<_, Option<String>>(8)?,
                r.get::<_, i64>(9)?,
                r.get::<_, String>(10)?,
            ))
        })?;
        let mut registers = Vec::new();
        for item in rows {
            let (id, label, client_id, adapter_kind, tse_serial, active, created_at, reported_at, elster_ticket, _reg_flag, cfg_json) =
                item?;
            let days = days_elapsed_since(&created_at);
            let is_reported = reported_at.as_deref().is_some_and(|ra| !ra.trim().is_empty() && ra.trim() >= created_at.as_str());
            let today_ymd = crate::slice9::pos_floor::berlin_today_and_hhmm().0;
            let status = if today_ymd.as_str() < rp.kassenmeldung_active_from.as_str() && !is_reported {
                KassenmeldungStatus::PendingWithinWindow
            } else {
                eval_kassenmeldung(&rp, is_reported, days)
            };
            let tse_cert_id = resolve_tse_cert_id(&adapter_kind, &cfg_json);
            registers.push(KassenmeldungRegisterEntry {
                register_id: to_u64(id)?,
                label,
                client_id,
                adapter_kind,
                tse_serial,
                tse_cert_id,
                active: active != 0,
                created_at,
                reported_at,
                elster_ticket,
                days_since_event: days,
                deadline_status: status,
            });
        }
        let reported_count = registers
            .iter()
            .filter(|r| r.deadline_status == KassenmeldungStatus::Reported)
            .count();
        let pending_count = registers
            .iter()
            .filter(|r| r.deadline_status == KassenmeldungStatus::PendingWithinWindow)
            .count();
        let overdue_count = registers
            .iter()
            .filter(|r| r.deadline_status == KassenmeldungStatus::OverdueAlert)
            .count();
        Ok(KassenmeldungReport {
            company_id,
            company_name,
            steuernummer,
            method: "bruttomethode_146a_abs4_ao".to_owned(),
            deadline_days: rp.kassenmeldung_deadline_days,
            total_registers: registers.len(),
            reported_count,
            pending_count,
            overdue_count,
            registers,
        })
    }

    /// Record a completed ELSTER `§ 146a Abs. 4 AO` register notification with its transfer ticket.
    pub fn mark_kassenmeldung_reported(
        &mut self,
        company_id: CompanyId,
        register_id: u64,
        elster_ticket: &str,
        venue_name: &str,
    ) -> Result<u64, StoreError> {
        let now = Utc::now().to_rfc3339();
        let clean_ticket = elster_ticket.trim();
        if clean_ticket.is_empty() {
            return Err(StoreError::Integrity("elster_ticket is required".to_owned()));
        }
        self.run_atomic_tx("mark_kassenmeldung_reported", |db| {
            let owns_reg: i64 = db.conn_ref().query_row(
                "SELECT COUNT(*) FROM fiscal_registers WHERE id = ?1 AND company_id = ?2",
                params![to_i64(register_id)?, to_i64(company_id)?],
                |r| r.get(0),
            )?;
            if owns_reg == 0 {
                return Err(StoreError::NotFound(format!(
                    "fiscal register #{register_id} not found for company #{company_id}"
                )));
            }
            let signer = db.audit_signer()?;
            let tx = db.conn_mut().savepoint()?;
            tx.execute(
                "INSERT INTO kassenmeldung_filings (company_id, register_id, venue_name, elster_ticket, reported_at)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
                params![to_i64(company_id)?, to_i64(register_id)?, venue_name.trim(), clean_ticket, now],
            )?;
            let id = to_u64(tx.last_insert_rowid())?;
            tx.execute(
                "UPDATE fiscal_registers SET registered_elster = 1 WHERE company_id = ?1 AND id = ?2",
                params![to_i64(company_id)?, to_i64(register_id)?],
            )?;
            let audit = format!("company={company_id}|kassenmeldung.146a|reg={register_id}|ticket={clean_ticket}");
            signer.append_tx(&tx, "kassenmeldung.146a", audit.as_bytes())?;
            tx.commit()?;
            Ok(id)
        })
    }
}

/// Validate and render a `§ 146a Abs. 4 AO` *Bruttomethode* preview XML; fails closed in production when any
/// register is sandbox or missing a verified BSI `bsi_cert_id` / `tse_serial` or 13-digit Steuernummer.
pub fn render_kassenmeldung_brutto_xml_checked(
    rep: &KassenmeldungReport,
    betriebsstaette: &str,
    hersteller_id: &str,
    test_mode: bool,
) -> Result<String, StoreError> {
    let eff_hid = crate::german::tax_exports::resolve_elster_hersteller_id_opt(
        Some(hersteller_id).filter(|s| !s.trim().is_empty()),
        test_mode,
    )?;
    let mut clean_rep = rep.clone();
    if !test_mode || !rep.steuernummer.trim().is_empty() {
        clean_rep.steuernummer = crate::german::datev_gobd_elster::validate_elster_steuernummer(&rep.steuernummer, test_mode)?;
    }
    if !test_mode {
        for r in &rep.registers {
            let certified_adapter = matches!(r.adapter_kind.as_str(), "fiskaly_cloud_v2" | "swissbit_usb_local");
            let bad_serial = r.tse_serial.trim().is_empty() || r.tse_serial.to_ascii_uppercase().contains("SANDBOX") || crate::vault_pq::is_redacted_sentinel(&r.tse_serial);
            let bad_cert = r.tse_cert_id.trim().is_empty() || r.tse_cert_id.to_ascii_uppercase().contains("SANDBOX") || crate::vault_pq::is_redacted_sentinel(&r.tse_cert_id);
            if !certified_adapter || bad_serial || bad_cert {
                return Err(StoreError::Conflict(format!(
                    "Register '{}' requires certified BSI adapter (fiskaly_cloud_v2/swissbit_usb_local) and verified tse_serial/bsi_cert_id for production § 146a Kassenmeldung",
                    r.label
                )));
            }
        }
    }
    Ok(render_kassenmeldung_brutto_xml_inner(&clean_rep, betriebsstaette, &eff_hid, test_mode))
}

/// Render an ELSTER `§ 146a Abs. 4 AO` *Bruttomethode* preview XML notification containing all registers.
pub fn render_kassenmeldung_brutto_xml(rep: &KassenmeldungReport, betriebsstaette: &str, hersteller_id: &str) -> String {
    render_kassenmeldung_brutto_xml_inner(rep, betriebsstaette, hersteller_id, true)
}

fn render_kassenmeldung_brutto_xml_inner(rep: &KassenmeldungReport, betriebsstaette: &str, hersteller_id: &str, test_mode: bool) -> String {
    let mut regs_xml = String::new();
    let today = crate::slice9::pos_floor::berlin_today_and_hhmm().0;
    for r in &rep.registers {
        let acq_raw = crate::slice9::pos_floor::rfc3339_to_berlin_date(&r.created_at);
        let acq = if acq_raw.is_empty() { today.as_str() } else { acq_raw.as_str() };
        let status_tag = if r.active { "AKTIV" } else { "AUSSER_BETRIEB" };
        let safe_serial = if crate::vault_pq::is_redacted_sentinel(&r.tse_serial) { "" } else { r.tse_serial.as_str() };
        let safe_cert = if crate::vault_pq::is_redacted_sentinel(&r.tse_cert_id) { "" } else { r.tse_cert_id.as_str() };
        let _ = writeln!(
            regs_xml,
            "      <ElektronischesAufzeichnungssystem>\n\
             \x20       <ClientId>{}</ClientId>\n\
             \x20       <Bezeichnung>{}</Bezeichnung>\n\
             \x20       <Status>{status_tag}</Status>\n\
             \x20       <TseSeriennummer>{}</TseSeriennummer>\n\
             \x20       <TseZertifizierungsId>{}</TseZertifizierungsId>\n\
             \x20       <Anschaffungsdatum>{}</Anschaffungsdatum>\n\
             \x20     </ElektronischesAufzeichnungssystem>",
            xml_escape(&r.client_id),
            xml_escape(&r.label),
            xml_escape(safe_serial),
            xml_escape(safe_cert),
            xml_escape(acq),
        );
    }
    let tm = if test_mode { "<Testmerker>700000004</Testmerker>" } else { "" };
    let bufa: String = rep.steuernummer.chars().filter(char::is_ascii_digit).take(4).collect();
    let empfaenger = if test_mode { "9198" } else if bufa.len() == 4 { bufa.as_str() } else { "9198" };
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
<!-- Statera § 146a Abs. 4 AO preview summary; submit via Mein ELSTER / ERiC ElsterMitteilung -->\n\
<Elster xmlns=\"http://www.elster.de/elsterxml/schema/v11\">\n\
  <TransferHeader version=\"11\"><Verfahren>ElsterMitteilung</Verfahren><DatenArt>Kassenmeldung</DatenArt><Vorgang>send-Auth</Vorgang>{tm}<HerstellerID>{}</HerstellerID></TransferHeader>\n\
  <DatenTeil><Nutzdatenblock><NutzdatenHeader version=\"11\"><NutzdatenTicket>KASSE-BRUTTO-{}</NutzdatenTicket><Empfaenger id=\"F\">{empfaenger}</Empfaenger></NutzdatenHeader><Nutzdaten>\n\
    <Kassenmeldung146a methode=\"Bruttomethode\" preview=\"true\">\n\
      <Steuernummer>{}</Steuernummer>\n\
      <Steuerpflichtiger>{}</Steuerpflichtiger>\n\
      <Betriebsstaette>{}</Betriebsstaette>\n\
{regs_xml}\
    </Kassenmeldung146a>\n\
  </Nutzdaten></Nutzdatenblock></DatenTeil>\n\
</Elster>\n",
        xml_escape(hersteller_id.trim()),
        rep.company_id,
        xml_escape(&rep.steuernummer),
        xml_escape(&rep.company_name),
        xml_escape(if betriebsstaette.trim().is_empty() { &rep.company_name } else { betriebsstaette.trim() }),
    )
}
