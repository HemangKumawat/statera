//! Unified passkey registration, scoped bearer tokens, and Slice S3/S4 integration tests.

use chrono::Utc;
use rusqlite::{OptionalExtension, TransactionBehavior, params};
use statera_core::CompanyId;
use statera_pqc::sha3_256_hex;

use crate::db::{StateraDb, StoreError, to_i64, to_u64};

use super::PasskeyRecord;

/// `(user_email, effective_role, company_id, allowed_venues)` returned by live bearer token verification.
pub type VerifiedBearerToken = (String, String, CompanyId, Vec<String>);

impl StateraDb {
    pub fn register_passkey(
        &mut self,
        credential_id: &str,
        user_email: &str,
        role: &str,
        public_key_hex: &str,
    ) -> Result<PasskeyRecord, StoreError> {
        let email_norm = user_email.trim().to_ascii_lowercase();
        let signer = self.audit_signer()?;
        let now = Utc::now().to_rfc3339();
        let tx = self
            .conn_mut()
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute(
            "INSERT INTO passkey_credentials (company_id, credential_id, user_email, label, role, public_key_hex, sign_count, created_at)
             VALUES (1, ?1, ?2, ?2, ?3, ?4, 0, ?5)
             ON CONFLICT(credential_id) DO UPDATE SET
               user_email = excluded.user_email,
               role = excluded.role,
               public_key_hex = excluded.public_key_hex",
            params![credential_id, email_norm, role, public_key_hex, now],
        )?;
        let payload = format!("auth.passkey.register|cred={credential_id}|email={email_norm}|role={role}");
        signer.append_tx(&tx, "auth.passkey.register", payload.as_bytes())?;
        tx.commit()?;
        Ok(PasskeyRecord {
            credential_id: credential_id.to_owned(),
            user_email: email_norm,
            role: role.to_owned(),
            public_key_hex: public_key_hex.to_owned(),
            sign_count: 0,
        })
    }

    pub fn mint_bearer_token(
        &mut self,
        user_email: &str,
        role: &str,
        company_id: CompanyId,
        raw_token: &str,
    ) -> Result<String, StoreError> {
        let email_norm = user_email.trim().to_ascii_lowercase();
        let hash = sha3_256_hex(raw_token.as_bytes());
        let now = Utc::now().to_rfc3339();
        self.conn_ref().execute(
            "INSERT OR REPLACE INTO auth_tokens (token_sha3_hex, user_email, role, company_id, revoked, created_at)
             VALUES (?1, ?2, ?3, ?4, 0, ?5)",
            params![hash, email_norm, role, to_i64(company_id)?, now],
        )?;
        Ok(hash)
    }

    pub fn verify_bearer_token(
        &self,
        raw_token: &str,
    ) -> Result<Option<(String, String, CompanyId)>, StoreError> {
        Ok(self
            .verify_bearer_token_scoped(raw_token)?
            .map(|(e, r, c, _)| (e, r, c)))
    }

    /// Verify bearer token against live `app_users.active`, live role, company/venue scope, and fail-closed temp leases.
    pub fn verify_bearer_token_scoped(
        &self,
        raw_token: &str,
    ) -> Result<Option<VerifiedBearerToken>, StoreError> {
        type TokenLookupRow = (String, String, i64, Option<i32>, Option<String>, Option<String>, Option<String>);
        let hash = sha3_256_hex(raw_token.as_bytes());
        let row: Option<TokenLookupRow> = self
            .conn_ref()
            .query_row(
                "SELECT t.user_email, t.role, t.company_id, u.active, u.role, u.allowed_venues_json, u.allowed_companies_json
                 FROM auth_tokens t
                 LEFT JOIN app_users u ON LOWER(u.email) = LOWER(t.user_email)
                 WHERE t.token_sha3_hex = ?1 AND t.revoked = 0",
                params![hash],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?)),
            )
            .optional()?;
        let Some((email, tok_role, cid_i, u_active, u_role, u_venues_json, u_comps_json)) = row else {
            return Ok(None);
        };
        if u_active == Some(0) {
            return Ok(None);
        }
        let company_id = to_u64(cid_i)?;
        if let Some(comps_raw) = u_comps_json.as_deref() {
            let Ok(allowed_comps) = serde_json::from_str::<Vec<CompanyId>>(comps_raw) else {
                return Ok(None);
            };
            if !allowed_comps.contains(&company_id) {
                return Ok(None);
            }
        }
        // Always enforce temp lease checks against the live user's underlying role (even for readonly tokens).
        // Fail-closed if a persisted app_users.role row is corrupt/unparseable.
        let live_parsed = match u_role.as_deref() {
            Some(db_role_s) => match statera_core::banking::Role::parse(db_role_s) {
                Some(r) => Some(r),
                None => return Ok(None),
            },
            None => statera_core::banking::Role::parse(&tok_role),
        };
        if let Some(parsed) = live_parsed
            && self.check_staff_lease_active(company_id, &email, parsed)?
                != statera_core::staff_diagnostics::LeaseDecision::Allow
        {
            return Ok(None);
        }
        // Capability-set least-privilege check (NEVER linear rank — preserves GoBD Z1 & incomparable Cedar walls):
        let eff_role = if tok_role.eq_ignore_ascii_case("readonly") {
            match live_parsed {
                Some(statera_core::banking::Role::Betriebspruefer) => "betriebspruefer".to_owned(),
                Some(statera_core::banking::Role::TaxAdvisor) => "tax_advisor".to_owned(),
                Some(statera_core::banking::Role::AiAgent) => "ai_agent".to_owned(),
                Some(lr)
                    if statera_core::banking::eval_role_policy(
                        lr,
                        statera_core::banking::Action::ReadLedger,
                        false,
                    ) != statera_core::banking::PolicyDecision::Allow =>
                {
                    // Fail-closed: non-ledger floor/maintenance roles NEVER turn a "readonly" token
                    // into a mutating staff role (RingPos/ManageMaintenance/OperateLabSafety).
                    return Ok(None);
                }
                _ => "readonly".to_owned(),
            }
        } else {
            use statera_core::banking::{Action, PolicyDecision, Role, eval_role_policy};
            const ALL_ACTIONS: [Action; 17] = [
                Action::ReadLedger, Action::MutateLedger, Action::ApproveSepaBatch,
                Action::ExportPii, Action::EditCrm, Action::ChangeLockDate, Action::RotateKeys,
                Action::RingPos, Action::TakeOrder, Action::VoidPosItem, Action::ViewKds,
                Action::ManageMenu86, Action::BookTable, Action::FacilityTask,
                Action::ManageMaintenance, Action::OperateLabSafety, Action::RunDiagnostics,
            ];
            let can_downscope = |sub: Role, sup: Role| -> bool {
                if sub == sup { return true; }
                // External fiscal auditors NEVER exit their Z1 / read-only auditor role,
                // and non-management roles NEVER cross-scope across handler-enforced role walls
                // (prevents AiAgent <-> HostDesk, LabTechnician <-> Technician, WaiterPos <-> HostDesk/KitchenKds).
                match sup {
                    Role::Owner => {}
                    Role::Manager if !matches!(sub, Role::Owner | Role::Betriebspruefer | Role::TaxAdvisor) => {}
                    _ => return false,
                }
                ALL_ACTIONS.iter().all(|&a| {
                    let child_ok = eval_role_policy(sub, a, true) == PolicyDecision::Allow;
                    let parent_ok = eval_role_policy(sup, a, true) == PolicyDecision::Allow;
                    !child_ok || parent_ok
                })
            };
            let Some(tr) = Role::parse(&tok_role) else {
                return Ok(None);
            };
            match live_parsed {
                Some(lr) if tr == lr => lr.as_str().to_owned(),
                Some(lr) if can_downscope(tr, lr) => tr.as_str().to_owned(),
                Some(lr) if can_downscope(lr, tr) => lr.as_str().to_owned(),
                Some(_) => return Ok(None), // Incomparable or cross-domain roles rejected fail-closed.
                None => tr.as_str().to_owned(),
            }
        };
        let venues: Vec<String> = match u_venues_json.as_deref() {
            Some(s) => {
                let Ok(v) = serde_json::from_str::<Vec<String>>(s) else {
                    return Ok(None);
                };
                v
            }
            None => Vec::new(),
        };
        Ok(Some((email, eff_role, company_id, venues)))
    }

    /// Return `true` when `raw_token` is an active bearer token explicitly minted with `role = 'readonly'`.
    pub fn is_readonly_bearer_token(&self, raw_token: &str) -> Result<bool, StoreError> {
        let hash = sha3_256_hex(raw_token.as_bytes());
        let role: Option<String> = self
            .conn_ref()
            .query_row(
                "SELECT role FROM auth_tokens WHERE token_sha3_hex = ?1 AND revoked = 0",
                params![hash],
                |r| r.get(0),
            )
            .optional()?;
        Ok(role.is_some_and(|r| r.eq_ignore_ascii_case("readonly")))
    }
}

#[cfg(test)]
mod tests {
    use statera_core::commerce::OrderOutcome;
    use statera_core::pos::{PaymentMethod, PosOutcome, PosReceiptInput, TseProviderKind, TseStamp, expected_drawer_cash};

    use crate::db::StateraDb;
    use crate::slice34::{NewProduct, NewSalesOrder};

    #[test]
    fn full_order_to_cash_pos_tse_dsfinvk_and_passkey_flow() {
        let mut db = StateraDb::open_in_memory().expect("open");
        db.init_company("Pilot Venue GmbH", "DE", "hospitality", "DE123456789")
            .expect("init");

        let prod = db
            .create_product(&NewProduct {
                company_id: 1,
                sku: "BNQ-01",
                barcode_gs1: "4006381333931",
                name: "Banquet Package",
                unit_price_minor: 25_000,
                vat_rate_bps: 1900,
                standard_cost_minor: 10_000,
            })
            .expect("product");
        db.seed_stock_quant(1, prod.id, 1, 20).expect("seed");

        db.update_company_profile(1, "Pilot Gastro GmbH", "GmbH", "DE123456789", "DE89370400440532013000", "Berlin").expect("profile");
        db.update_company_letterhead(1, "Seestr. 1", "13507", "+49301111", "billing@pilot.de", "HRB 1", "Max Mustermann", "AG Charlottenburg").expect("letterhead");
        let buyer_c = db.upsert_crm_contact(1, "Guest GmbH", "ap@guest.de", "+49302222", "direct", None).expect("buyer");
        db.upsert_contact_meta(&crate::slice9::ContactMetaRow { contact_id: buyer_c.id, lead_score: 0, segment: String::new(), company_name: String::new(), preferred_venue: String::new(), notes: String::new(), custom_fields_json: r#"{"street":"Uferstr. 2","city":"Berlin","postal_code":"10115"}"#.to_owned() }).expect("buyer meta");
        let order = db
            .create_sales_order(&NewSalesOrder {
                company_id: 1,
                reference: "SO-2026-001",
                buyer_name: "Guest GmbH",
                buyer_vat: "DE999999999",
                product_id: prod.id,
                qty: 4,
                unit_net_minor: 25_000,
                vat_rate_bps: 1900,
            })
            .expect("order");
        assert_eq!(order.gross_total_minor, 119_000);
        assert_eq!(
            db.invoice_sales_order(order.id, 202_612).expect("call").outcome,
            OrderOutcome::RejectedNotConfirmed
        );
        assert!(db.confirm_sales_order_for_company(2, order.id).is_err());
        assert_eq!(
            db.confirm_sales_order_for_company(1, order.id).expect("confirm").outcome,
            OrderOutcome::Transitioned
        );
        assert_eq!(
            db.deliver_sales_order(order.id, 1, 2).expect("deliver").outcome,
            OrderOutcome::Transitioned
        );
        assert_eq!(
            db.deliver_sales_order(order.id, 1, 2).expect("re-deliver").outcome,
            OrderOutcome::AlreadyDoneNoop
        );
        let inv1 = db.invoice_sales_order(order.id, 202_612).expect("invoice");
        assert_eq!(inv1.outcome, OrderOutcome::Transitioned);
        assert!(inv1.xrechnung_xml.expect("xml").contains("1190.00"));
        assert_eq!(
            db.invoice_sales_order(order.id, 202_612).expect("re-invoice").outcome,
            OrderOutcome::AlreadyDoneNoop
        );

        let sess = db.open_pos_session(1, 20_000).expect("open pos");
        let missing_tse = PosReceiptInput {
            amount_minor: 1_190,
            method: PaymentMethod::Cash,
            is_german_fiscal: true,
            tse: None,
        };
        assert_eq!(
            db.record_pos_sale(sess.id, "pos:r0", 1900, &missing_tse).expect("call").1,
            PosOutcome::RejectedMissingBsiTse
        );
        let ok_tse = PosReceiptInput {
            amount_minor: 11_900,
            method: PaymentMethod::Cash,
            is_german_fiscal: true,
            tse: Some(TseStamp {
                provider: TseProviderKind::FiskalyCloudV2,
                tse_serial: "BSI-K-TR-0404-2026".to_owned(),
                transaction_number: 1,
                signature_counter: 1,
                signature_value: "MEUCIQValidBsiSig==".to_owned(),
                certified_bsi: true,
            }),
        };
        let (s1, o1) = db.record_pos_sale(sess.id, "pos:r1", 1900, &ok_tse).expect("sale");
        assert_eq!(o1, PosOutcome::Recorded);
        assert_eq!(expected_drawer_cash(&s1), 31_900);

        let closed1 = db.close_pos_session(sess.id, 202_612).expect("close");
        assert_eq!(closed1.outcome, PosOutcome::ClosedAndBooked);
        assert_eq!(closed1.expected_drawer_cash_minor, 31_900);
        let closed2 = db.close_pos_session(sess.id, 202_612).expect("re-close");
        assert_eq!(closed2.outcome, PosOutcome::AlreadyClosedNoop);

        db.register_passkey("cred-1", "owner@statera.local", "owner", "abcd1234").expect("pk");
        db.mint_bearer_token("owner@statera.local", "owner", 1, "st_tok_demo").expect("tok");
        assert!(db.verify_bearer_token("st_tok_demo").expect("ver").is_some());

        let rep = db.verify_all().expect("verify");
        assert!(rep.ok, "issues: {:?}", rep.issues);
        assert_eq!(rep.posted_moves_checked, 2);
        assert_eq!(rep.total_debit_minor, rep.total_credit_minor);
    }
}
