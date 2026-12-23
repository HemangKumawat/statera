//! CLI handlers for `product`, `order`, `pos`, `auth`, `sub`, `reserve`, and `import`.

use std::fs;
use std::path::Path;

use serde_json::json;
use statera_core::operations::ProductKind;
use statera_core::pos::{PaymentMethod, PosReceiptInput, TseProviderKind, TseStamp};
use statera_store::db::StateraDb;
use statera_store::slice2::ErpExportBundle;
use statera_store::slice34::{NewProduct, NewSalesOrder};
use statera_store::slice6::CrmExportBundle;

use crate::cli::args::{
    AuthAction, ImportAction, OrderAction, PosAction, ProductAction, ReserveAction, SubAction,
};

pub fn handle_product(
    db_path: &Path,
    action: ProductAction,
) -> Result<(), Box<dyn std::error::Error>> {
    let mut db = StateraDb::open(db_path)?;
    match action {
        ProductAction::Add {
            sku,
            barcode,
            name,
            price_minor,
            vat_bps,
            cost_minor,
        } => {
            let row = db.create_product(&NewProduct {
                company_id: 1,
                sku: &sku,
                barcode_gs1: &barcode,
                name: &name,
                unit_price_minor: price_minor,
                vat_rate_bps: vat_bps,
                standard_cost_minor: cost_minor,
            })?;
            println!("{}", serde_json::to_string_pretty(&row)?);
        }
        ProductAction::List => {
            println!("{}", serde_json::to_string_pretty(&db.list_products(1)?)?);
        }
    }
    Ok(())
}

pub fn handle_order(
    db_path: &Path,
    action: OrderAction,
) -> Result<(), Box<dyn std::error::Error>> {
    let mut db = StateraDb::open(db_path)?;
    match action {
        OrderAction::Create {
            reference,
            buyer,
            buyer_vat,
            product_id,
            qty,
            unit_net_minor,
            vat_bps,
        } => {
            let row = db.create_sales_order(&NewSalesOrder {
                company_id: 1,
                reference: &reference,
                buyer_name: &buyer,
                buyer_vat: &buyer_vat,
                product_id,
                qty,
                unit_net_minor,
                vat_rate_bps: vat_bps,
            })?;
            println!("{}", serde_json::to_string_pretty(&row)?);
        }
        OrderAction::Confirm { id } => {
            println!("{}", serde_json::to_string_pretty(&db.confirm_sales_order(id)?)?);
        }
        OrderAction::Deliver { id, src, dest } => {
            println!(
                "{}",
                serde_json::to_string_pretty(&db.deliver_sales_order(id, src, dest)?)?
            );
        }
        OrderAction::Invoice {
            id,
            period,
            xml_out,
        } => {
            let mut res = db.invoice_sales_order(id, period)?;
            if let Some(p) = xml_out {
                let xml = res.xrechnung_xml.take().ok_or(
                    "XRechnung 3.0 BR-DE validation failed: configure company letterhead (city, postal code, phone, email, IBAN) and buyer CRM address/email before exporting XML",
                )?;
                fs::write(&p, xml)?;
            }
            println!("{}", serde_json::to_string_pretty(&res)?);
        }
        OrderAction::List => {
            println!("{}", serde_json::to_string_pretty(&db.list_sales_orders(1)?)?);
        }
    }
    Ok(())
}

pub fn handle_pos(db_path: &Path, action: PosAction) -> Result<(), Box<dyn std::error::Error>> {
    let mut db = StateraDb::open(db_path)?;
    match action {
        PosAction::Open { opening_cash_minor } => {
            println!(
                "{}",
                serde_json::to_string_pretty(&db.open_pos_session(1, opening_cash_minor)?)?
            );
        }
        PosAction::Sell {
            session_id,
            key,
            amount_minor,
            method,
            vat_bps,
            german_fiscal,
            tse_serial,
            tse_tx_number,
            tse_counter,
            tse_sig,
            tse_certified_bsi,
        } => {
            let pm = if method.eq_ignore_ascii_case("card") { PaymentMethod::Card } else { PaymentMethod::Cash };
            let latched_prod = db.is_latched_de_prod()? || statera_store::slice9::FiscalMode::from_env() == statera_store::slice9::FiscalMode::DeProd;
            let eff_german = german_fiscal || latched_prod;
            let tse = tse_serial.map(|serial| TseStamp {
                provider: if tse_certified_bsi { TseProviderKind::FiskalyCloudV2 } else { TseProviderKind::SandboxUnverified },
                tse_serial: serial,
                transaction_number: if tse_tx_number > 0 { tse_tx_number } else { tse_counter },
                signature_counter: tse_counter,
                signature_value: tse_sig,
                certified_bsi: tse_certified_bsi,
            });
            let (sess, outcome) = db.run_atomic_tx("cli_pos_sell", |txdb| {
                let sess_cid = txdb.pos_session_company_id(session_id)?;
                let eff_vat_bps = if txdb.check_kleinunternehmer_for_sale(sess_cid, amount_minor)? { 0 } else { vat_bps };
                let verified_tok = if latched_prod {
                    if !german_fiscal {
                        return Err(statera_store::db::StoreError::Forbidden(
                            "German de_prod mode: --german-fiscal false is forbidden".to_owned(),
                        ));
                    }
                    let Some(ref stmp) = tse else {
                        return Err(statera_store::db::StoreError::Forbidden(
                            "German de_prod mode: verified server-recorded BSI TSE stamp required".to_owned(),
                        ));
                    };
                    let exp_vat = match eff_vat_bps {
                        1900 => (amount_minor, 0, 0),
                        700 => (0, amount_minor, 0),
                        0 => (0, 0, amount_minor),
                        other => return Err(statera_store::db::StoreError::Integrity(format!("unsupported German VAT rate {other} bps"))),
                    };
                    Some(txdb.verify_and_consume_certified_tse_stamp(sess_cid, stmp, amount_minor, Some(exp_vat), None)?)
                } else {
                    None
                };
                let input = PosReceiptInput { amount_minor, method: pm, is_german_fiscal: eff_german, tse };
                txdb.record_pos_sale_verified(session_id, &key, eff_vat_bps, &input, verified_tok.as_ref())
            })?;
            println!(
                "{}",
                serde_json::to_string_pretty(&json!({ "outcome": outcome, "session": sess }))?
            );
        }
        PosAction::Close { session_id, period } => {
            println!(
                "{}",
                serde_json::to_string_pretty(&db.close_pos_session(session_id, period)?)?
            );
        }
        PosAction::Status => {
            println!("{}", serde_json::to_string_pretty(&db.list_pos_sessions(1)?)?);
        }
        PosAction::DsfinvkExport { out_dir, company } => {
            println!(
                "{}",
                serde_json::to_string_pretty(&db.export_dsfinvk_dir_for_company(company, &out_dir)?)?
            );
        }
    }
    Ok(())
}

pub fn handle_auth(db_path: &Path, action: AuthAction) -> Result<(), Box<dyn std::error::Error>> {
    let mut db = StateraDb::open(db_path)?;
    match action {
        AuthAction::Invite {
            email,
            name,
            role,
            company,
            ttl_hours,
            venue,
        } => {
            let parsed_role = statera_core::banking::Role::parse(&role)
                .ok_or_else(|| format!("unknown role '{role}'"))?;
            let venues: Vec<String> = venue
                .split(',')
                .map(|s| s.trim().to_owned())
                .filter(|s| !s.is_empty())
                .collect();
            let (raw_token, inv) = db.create_passkey_invite(
                company,
                &email,
                &name,
                parsed_role,
                &[company],
                &venues,
                "cli",
                ttl_hours,
            )?;
            println!(
                "{}",
                serde_json::to_string_pretty(&json!({
                    "ok": true,
                    "enroll_path": format!("/enroll/{raw_token}"),
                    "enroll_token": raw_token,
                    "invite": inv,
                }))?
            );
        }
        AuthAction::RegisterPasskey {
            credential_id,
            email,
            role,
            public_key_hex,
        } => {
            let rec = db.register_passkey(&credential_id, &email, &role, &public_key_hex)?;
            println!("{}", serde_json::to_string_pretty(&rec)?);
        }
        AuthAction::MintToken { email, role, token } => {
            let hash = db.mint_bearer_token(&email, &role, 1, &token)?;
            println!(
                "{}",
                json!({ "ok": true, "email": email, "role": role, "token_sha3_prefix": &hash[..16] })
            );
        }
    }
    Ok(())
}

pub fn handle_sub(db_path: &Path, action: SubAction) -> Result<(), Box<dyn std::error::Error>> {
    let mut db = StateraDb::open(db_path)?;
    match action {
        SubAction::Create {
            customer,
            plan,
            kind,
            recurring_minor,
            vat_bps,
        } => {
            let pk = if kind.eq_ignore_ascii_case("goods") {
                ProductKind::Goods
            } else {
                ProductKind::Service
            };
            let row = db.create_subscription(1, &customer, &plan, pk, recurring_minor, vat_bps)?;
            println!("{}", serde_json::to_string_pretty(&row)?);
        }
        SubAction::Bill { id, period } => {
            println!(
                "{}",
                serde_json::to_string_pretty(&db.bill_subscription_period(id, period)?)?
            );
        }
        SubAction::List => {
            println!("{}", serde_json::to_string_pretty(&db.list_subscriptions(1)?)?);
        }
    }
    Ok(())
}

pub fn handle_reserve(
    db_path: &Path,
    action: ReserveAction,
) -> Result<(), Box<dyn std::error::Error>> {
    let mut db = StateraDb::open(db_path)?;
    match action {
        ReserveAction::Book {
            asset_id,
            asset_name,
            customer,
            start_ms,
            end_ms,
        } => {
            let res = db.book_reservation(1, asset_id, &asset_name, &customer, start_ms, end_ms)?;
            println!("{}", serde_json::to_string_pretty(&res)?);
        }
        ReserveAction::List => {
            println!("{}", serde_json::to_string_pretty(&db.list_reservations(1)?)?);
        }
    }
    Ok(())
}

pub fn handle_import(
    db_path: &Path,
    action: ImportAction,
) -> Result<(), Box<dyn std::error::Error>> {
    let mut db = StateraDb::open(db_path)?;
    match action {
        ImportAction::Bundle { format, file } => {
            let raw = fs::read_to_string(&file)?;
            match format.trim().to_ascii_lowercase().as_str() {
                "crm" => {
                    let bundle: CrmExportBundle = serde_json::from_str(&raw)?;
                    println!("{}", serde_json::to_string_pretty(&db.import_crm_bundle(1, &bundle)?)?);
                }
                "erp" => {
                    let bundle: ErpExportBundle = serde_json::from_str(&raw)?;
                    println!("{}", serde_json::to_string_pretty(&db.import_erp_bundle(&bundle)?)?);
                }
                other => return Err(format!("unsupported import format '{other}' (expected 'erp' or 'crm')").into()),
            }
        }
    }
    Ok(())
}
