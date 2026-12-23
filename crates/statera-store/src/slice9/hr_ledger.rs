//! Team roster, shifts, attendance clock-in/out, detailed journal browser, and doc text helper.

use chrono::Utc;
use rusqlite::{OptionalExtension, params};
use statera_core::{CompanyId, MinorUnits};

use crate::db::{StateraDb, StoreError, to_i64, to_u64};
use crate::slice8::DocVaultRow;
use crate::slice9::{LedgerLineDetail, LedgerMoveDetail, StaffEmployeeRow, StaffShiftRow};

impl StateraDb {
    pub fn upsert_staff_employee(
        &mut self,
        company_id: CompanyId,
        name: &str,
        role: &str,
        venue_name: &str,
        email: &str,
        hourly_rate_minor: MinorUnits,
    ) -> Result<u64, StoreError> {
        let today = crate::slice9::pos_floor::berlin_today_and_hhmm().0;
        let (rp, _) = self.active_statutory_rulepack(company_id)?;
        let active = statera_core::statutory_rules::resolve_mindestlohn(&rp, &today);
        if hourly_rate_minor == 0
            || statera_core::statutory_rules::eval_mindestlohn(&rp, &today, hourly_rate_minor)
                == statera_core::statutory_rules::WageCheckDecision::RejectBelowMindestlohn
        {
            return Err(StoreError::Integrity(format!(
                "Hourly wage €{:.2} is below active statutory German Mindestlohn €{:.2}/h ({})",
                f64::from(u32::try_from(hourly_rate_minor).unwrap_or(u32::MAX)) / 100.0,
                f64::from(u32::try_from(active.hourly_minor).unwrap_or(u32::MAX)) / 100.0,
                active.source
            )));
        }
        self.conn_ref().execute(
            "INSERT INTO staff_employees (company_id, name, role, venue_name, email, hourly_rate_minor, active)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, 1)
             ON CONFLICT(company_id, name) DO UPDATE SET
               role = excluded.role, venue_name = excluded.venue_name, email = excluded.email, hourly_rate_minor = excluded.hourly_rate_minor",
            params![
                to_i64(company_id)?,
                name,
                role,
                venue_name,
                email,
                to_i64(hourly_rate_minor)?
            ],
        )?;
        let id: i64 = self.conn_ref().query_row(
            "SELECT id FROM staff_employees WHERE company_id = ?1 AND name = ?2",
            params![to_i64(company_id)?, name],
            |r| r.get(0),
        )?;
        to_u64(id)
    }

    pub fn list_staff_employees(
        &self,
        company_id: CompanyId,
    ) -> Result<Vec<StaffEmployeeRow>, StoreError> {
        let mut stmt = self.conn_ref().prepare(
            "SELECT e.id, e.name, e.role, e.venue_name, e.email, e.hourly_rate_minor, e.active,
                    (SELECT check_in FROM staff_attendance a WHERE a.company_id = e.company_id AND a.employee_id = e.id AND a.check_out IS NULL ORDER BY a.id DESC LIMIT 1) AS open_in,
                    (SELECT COALESCE(check_out, check_in) FROM staff_attendance a WHERE a.company_id = e.company_id AND a.employee_id = e.id ORDER BY a.id DESC LIMIT 1) AS last_at
             FROM staff_employees e
             WHERE e.company_id = ?1 ORDER BY e.venue_name ASC, e.name ASC",
        )?;
        let rows = stmt.query_map(params![to_i64(company_id)?], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, i64>(5)?,
                r.get::<_, i64>(6)?,
                r.get::<_, Option<String>>(7)?,
                r.get::<_, Option<String>>(8)?,
            ))
        })?;
        let mut out = Vec::new();
        for item in rows {
            let (id, name, role, venue_name, email, hourly_rate_minor, active, open_in, last_at) = item?;
            out.push(StaffEmployeeRow {
                id: to_u64(id)?,
                company_id,
                name,
                role,
                venue_name,
                email,
                hourly_rate_minor: to_u64(hourly_rate_minor)?,
                active: active != 0,
                checked_in: open_in.is_some(),
                last_clock_at: last_at,
            });
        }
        Ok(out)
    }

    pub fn get_staff_employee_venue(
        &self,
        company_id: CompanyId,
        employee_id: u64,
    ) -> Result<String, StoreError> {
        self.conn_ref()
            .query_row(
                "SELECT venue_name FROM staff_employees WHERE company_id = ?1 AND id = ?2",
                params![to_i64(company_id)?, to_i64(employee_id)?],
                |r| r.get(0),
            )
            .optional()?
            .ok_or_else(|| StoreError::NotFound(format!("staff employee #{employee_id}")))
    }

    pub fn clock_staff_attendance(
        &mut self,
        company_id: CompanyId,
        employee_id: u64,
    ) -> Result<bool, StoreError> {
        let _ = self.get_staff_employee_venue(company_id, employee_id)?;
        let now = Utc::now().to_rfc3339();
        let open_id: Option<i64> = self
            .conn_ref()
            .query_row(
                "SELECT id FROM staff_attendance WHERE company_id = ?1 AND employee_id = ?2 AND check_out IS NULL ORDER BY id DESC LIMIT 1",
                params![to_i64(company_id)?, to_i64(employee_id)?],
                |r| r.get(0),
            )
            .optional()?;
        if let Some(aid) = open_id {
            self.conn_ref().execute(
                "UPDATE staff_attendance SET check_out = ?1 WHERE id = ?2",
                params![now, aid],
            )?;
            Ok(false)
        } else {
            self.conn_ref().execute(
                "INSERT INTO staff_attendance (company_id, employee_id, check_in) VALUES (?1, ?2, ?3)",
                params![to_i64(company_id)?, to_i64(employee_id)?, now],
            )?;
            Ok(true)
        }
    }

    #[expect(clippy::too_many_arguments, reason = "explicit shift schedule fields")]
    pub fn create_staff_shift(
        &mut self,
        company_id: CompanyId,
        employee_id: Option<u64>,
        venue_name: &str,
        role: &str,
        shift_date: &str,
        start_time: &str,
        end_time: &str,
        notes: &str,
    ) -> Result<u64, StoreError> {
        if let Some(eid) = employee_id {
            let _ = self.get_staff_employee_venue(company_id, eid)?;
        }
        self.conn_ref().execute(
            "INSERT INTO staff_shifts (company_id, employee_id, venue_name, role, shift_date, start_time, end_time, notes, published)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 1)",
            params![
                to_i64(company_id)?,
                employee_id.map(to_i64).transpose()?,
                venue_name,
                role,
                shift_date,
                start_time,
                end_time,
                notes
            ],
        )?;
        to_u64(self.conn_ref().last_insert_rowid())
    }

    pub fn list_staff_shifts(&self, company_id: CompanyId) -> Result<Vec<StaffShiftRow>, StoreError> {
        let mut stmt = self.conn_ref().prepare(
            "SELECT s.id, s.employee_id, COALESCE(e.name, 'Open Shift'), s.venue_name, s.role,
                    s.shift_date, s.start_time, s.end_time, s.notes, s.published
             FROM staff_shifts s
             LEFT JOIN staff_employees e ON e.id = s.employee_id AND e.company_id = s.company_id
             WHERE s.company_id = ?1
             ORDER BY s.shift_date ASC, s.start_time ASC",
        )?;
        let rows = stmt.query_map(params![to_i64(company_id)?], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, Option<i64>>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, String>(5)?,
                r.get::<_, String>(6)?,
                r.get::<_, String>(7)?,
                r.get::<_, String>(8)?,
                r.get::<_, i64>(9)?,
            ))
        })?;
        let mut out = Vec::new();
        for item in rows {
            let (id, employee_id, employee_name, venue_name, role, shift_date, start_time, end_time, notes, published) = item?;
            out.push(StaffShiftRow {
                id: to_u64(id)?,
                company_id,
                employee_id: employee_id.map(to_u64).transpose()?,
                employee_name,
                venue_name,
                role,
                shift_date,
                start_time,
                end_time,
                notes,
                published: published != 0,
            });
        }
        Ok(out)
    }

    pub fn list_journal_moves_detailed(
        &self,
        company_id: CompanyId,
    ) -> Result<Vec<LedgerMoveDetail>, StoreError> {
        let mut stmt = self.conn_ref().prepare(
            "SELECT id, reference, state, created_at
             FROM journal_moves WHERE company_id = ?1 ORDER BY id DESC LIMIT 60",
        )?;
        let move_rows = stmt.query_map(params![to_i64(company_id)?], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
            ))
        })?;
        let mut out = Vec::new();
        for item in move_rows {
            let (mid, reference, state, created_at) = item?;
            let mut lstmt = self.conn_ref().prepare(
                "SELECT l.account_id, COALESCE(a.name_de, 'SKR03 ' || l.account_id), l.debit_minor, l.credit_minor
                 FROM journal_lines l
                 LEFT JOIN accounts a ON a.company_id = l.company_id AND a.code = l.account_id
                 WHERE l.move_id = ?1 ORDER BY l.id ASC",
            )?;
            let lrows = lstmt.query_map(params![mid], |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, i64>(2)?,
                    r.get::<_, i64>(3)?,
                ))
            })?;
            let mut lines = Vec::new();
            let mut td = 0_u64;
            let mut tc = 0_u64;
            for l in lrows {
                let (code, name, d, c) = l?;
                let du = to_u64(d)?;
                let cu = to_u64(c)?;
                td = td.saturating_add(du);
                tc = tc.saturating_add(cu);
                lines.push(LedgerLineDetail {
                    account_code: to_u64(code)?,
                    account_name: name,
                    debit_minor: du,
                    credit_minor: cu,
                });
            }
            out.push(LedgerMoveDetail {
                id: to_u64(mid)?,
                reference,
                state,
                total_debit_minor: td,
                total_credit_minor: tc,
                created_at,
                lines,
            });
        }
        Ok(out)
    }

    pub fn get_doc_with_text(
        &self,
        company_id: CompanyId,
        doc_id: u64,
    ) -> Result<Option<(DocVaultRow, String)>, StoreError> {
        let doc = self
            .list_doc_vault(company_id)?
            .into_iter()
            .find(|d| d.id == doc_id);
        let Some(doc) = doc else {
            return Ok(None);
        };
        let text: String = self
            .conn_ref()
            .query_row(
                "SELECT extracted_text FROM doc_vault WHERE company_id = ?1 AND id = ?2",
                params![to_i64(company_id)?, to_i64(doc_id)?],
                |r| r.get(0),
            )
            .unwrap_or_default();
        Ok(Some((doc, text)))
    }
}
