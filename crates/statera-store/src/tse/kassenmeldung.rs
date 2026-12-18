//! German `§ 146a Abs. 4 AO` `Kassenmeldepflicht` (ELSTER *Bruttomethode* Register Reporting).
//!
//! Mandatory since `2025-07-01` within 30 days of acquiring, activating, swapping a TSE,
//! or decommissioning any electronic POS system (`Kasse`). Under the *Bruttomethode*,
//! every notification for a `Betriebsstätte` reports ALL active registers together.

use std::fmt::Write as _;

use chrono::{DateTime, Utc};
use rusqlite::params;
use serde::{Deserialize, Serialize};
use statera_core::CompanyId;
use statera_core::statutory_rules::{
    KassenmeldungStatus, embedded_de_rulepack, eval_kassenmeldung,
};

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

impl StateraDb {
    /// Build a live `§ 146a Abs. 4 AO` *Bruttomethode* report across every POS register for a company.
    pub fn build_kassenmeldung_report(
        &self,
        company_id: CompanyId,
    ) -> Result<KassenmeldungReport, StoreError> {
        let rp = embedded_de_rulepack();
        let (company_name, steuernummer): (String, String) = self
            .conn_ref()
            .query_row(
                "SELECT name, COALESCE(vat_id, '') FROM companies WHERE id = ?1",
                params![to_i64(company_id)?],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap_or_else(|_| ("Statera GmbH".to_owned(), String::new()));

        let mut stmt = self.conn_ref().prepare(
            "SELECT r.id, r.register_code, r.client_id, r.adapter_kind, r.tss_id, r.active, r.created_at,
                    (SELECT f.reported_at FROM kassenmeldung_filings f WHERE f.company_id = r.company_id AND f.register_id = r.id ORDER BY f.id DESC LIMIT 1),
                    (SELECT f.elster_ticket FROM kassenmeldung_filings f WHERE f.company_id = r.company_id AND f.register_id = r.id ORDER BY f.id DESC LIMIT 1),
                    r.registered_elster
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
            ))
        })?;
        let mut registers = Vec::new();
        for item in rows {
            let (id, label, client_id, adapter_kind, tse_serial, active, created_at, reported_at, elster_ticket, reg_flag) =
                item?;
            let days = days_elapsed_since(&created_at);
            let is_reported = reported_at.is_some() || reg_flag != 0;
            let status = eval_kassenmeldung(&rp, is_reported, days);
            let tse_cert_id = match adapter_kind.as_str() {
                "fiskaly_cloud_v2" => "BSI-K-TR-0403-2021".to_owned(),
                "swissbit_usb_local" => "BSI-K-TR-0362-2020".to_owned(),
                _ => "SANDBOX-UNVERIFIED".to_owned(),
            };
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
            let signer = db.audit_signer()?;
            let tx = db.conn_mut().savepoint()?;
            tx.execute(
                "INSERT INTO kassenmeldung_filings (company_id, register_id, venue_name, elster_ticket, reported_at)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
                params![to_i64(company_id)?, to_i64(register_id)?, venue_name.trim(), clean_ticket, now],
            )?;
            let id = to_u64(tx.last_insert_rowid())?;
            let audit = format!("kassenmeldung.146a|reg={register_id}|ticket={clean_ticket}");
            signer.append_tx(&tx, "kassenmeldung.146a", audit.as_bytes())?;
            tx.commit()?;
            Ok(id)
        })
    }
}

/// Render an ELSTER `§ 146a Abs. 4 AO` *Bruttomethode* XML notification containing all registers.
pub fn render_kassenmeldung_brutto_xml(rep: &KassenmeldungReport, betriebsstaette: &str) -> String {
    let mut regs_xml = String::new();
    for r in &rep.registers {
        let acq = r.created_at.get(..10).unwrap_or("2026-12-18");
        let status_tag = if r.active { "AKTIV" } else { "AUSSER_BETRIEB" };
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
            xml_escape(&r.tse_serial),
            xml_escape(&r.tse_cert_id),
            xml_escape(acq),
        );
    }
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
<Elster xmlns=\"http://www.elster.de/elsterxml/schema/v11\">\n\
  <TransferHeader version=\"11\"><Verfahren>ElsterMitteilung</Verfahren><DatenArt>Kassenmeldung</DatenArt><Vorgang>send-Auth</Vorgang></TransferHeader>\n\
  <DatenTeil><Nutzdatenblock><Nutzdaten>\n\
    <Kassenmeldung146a methode=\"Bruttomethode\">\n\
      <Steuernummer>{}</Steuernummer>\n\
      <Steuerpflichtiger>{}</Steuerpflichtiger>\n\
      <Betriebsstaette>{}</Betriebsstaette>\n\
{regs_xml}\
    </Kassenmeldung146a>\n\
  </Nutzdaten></Nutzdatenblock></DatenTeil>\n\
</Elster>\n",
        xml_escape(&rep.steuernummer),
        xml_escape(&rep.company_name),
        xml_escape(if betriebsstaette.trim().is_empty() { &rep.company_name } else { betriebsstaette.trim() }),
    )
}
