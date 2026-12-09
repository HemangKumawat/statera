//! Unified passkey registration, scoped bearer tokens, and Slice S3/S4 integration tests.

use chrono::Utc;
use rusqlite::{OptionalExtension, TransactionBehavior, params};
use statera_core::CompanyId;
use statera_pqc::sha3_256_hex;

use crate::db::{StateraDb, StoreError, to_i64, to_u64};

use super::PasskeyRecord;

impl StateraDb {
    pub fn register_passkey(
        &mut self,
        credential_id: &str,
        user_email: &str,
        role: &str,
        public_key_hex: &str,
    ) -> Result<PasskeyRecord, StoreError> {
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
            params![credential_id, user_email, role, public_key_hex, now],
        )?;
        let payload = format!("auth.passkey.register|cred={credential_id}|email={user_email}|role={role}");
        signer.append_tx(&tx, "auth.passkey.register", payload.as_bytes())?;
        tx.commit()?;
        Ok(PasskeyRecord {
            credential_id: credential_id.to_owned(),
            user_email: user_email.to_owned(),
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
        let hash = sha3_256_hex(raw_token.as_bytes());
        let now = Utc::now().to_rfc3339();
        self.conn_ref().execute(
            "INSERT OR REPLACE INTO auth_tokens (token_sha3_hex, user_email, role, company_id, revoked, created_at)
             VALUES (?1, ?2, ?3, ?4, 0, ?5)",
            params![hash, user_email, role, to_i64(company_id)?, now],
        )?;
        Ok(hash)
    }

    pub fn verify_bearer_token(
        &self,
        raw_token: &str,
    ) -> Result<Option<(String, String, CompanyId)>, StoreError> {
        let hash = sha3_256_hex(raw_token.as_bytes());
        let row: Option<(String, String, i64)> = self
            .conn_ref()
            .query_row(
                "SELECT user_email, role, company_id FROM auth_tokens WHERE token_sha3_hex = ?1 AND revoked = 0",
                params![hash],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()?;
        row.map(|(e, r, c)| Ok((e, r, to_u64(c)?))).transpose()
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
