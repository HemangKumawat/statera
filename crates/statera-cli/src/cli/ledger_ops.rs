//! CLI handlers for `ledger`, `stock`, `locks`, `asset`, `fifo`, and `approvals`.

use std::fs;
use std::path::Path;

use serde_json::json;
use statera_core::idempotency::InvoiceLine;
use statera_core::ledger::{JournalLine, JournalMove, MoveState};
use statera_core::reconcile::LockDates;
use statera_store::db::StateraDb;
use statera_store::german::{
    DeInvoiceSpec, SepaCreditTransfer, parse_camt053_entries, render_datev_extf_csv,
    render_sepa_pain001_xml,
};
use statera_store::slice2::current_period_id;

use crate::cli::args::{
    ApprovalAction, AssetAction, FifoAction, LedgerAction, LockAction, StockAction,
};

pub fn handle_ledger(
    db_path: &Path,
    action: LedgerAction,
) -> Result<(), Box<dyn std::error::Error>> {
    let mut db = StateraDb::open(db_path)?;
    match action {
        LedgerAction::Post {
            key,
            period,
            reference,
            debit_account,
            credit_account,
            amount_minor,
        } => {
            let draft = JournalMove {
                id: 0,
                company_id: 1,
                period_id: period,
                state: MoveState::Draft,
                reference,
                lines: vec![
                    JournalLine {
                        company_id: 1,
                        account_id: debit_account,
                        debit: amount_minor,
                        credit: 0,
                        label: "Debit".to_owned(),
                    },
                    JournalLine {
                        company_id: 1,
                        account_id: credit_account,
                        debit: 0,
                        credit: amount_minor,
                        label: "Credit".to_owned(),
                    },
                ],
            };
            let res = db.post_journal_move(&key, &draft)?;
            println!("{}", serde_json::to_string_pretty(&res)?);
        }
        LedgerAction::InvoiceDe {
            key,
            number,
            buyer,
            buyer_vat,
            description,
            net_minor,
            rate_bps,
            xml_out,
        } => {
            let comp = db.get_company(1)?;
            let seller_vat = comp.vat_id.trim();
            if seller_vat.is_empty() {
                return Err("company VAT ID must be configured before posting a German XRechnung invoice".into());
            }
            let spec = DeInvoiceSpec {
                invoice_number: number.clone(),
                issue_date: chrono::Utc::now().format("%Y-%m-%d").to_string(),
                seller_name: comp.name,
                seller_vat_id: seller_vat.to_owned(),
                buyer_name: buyer,
                buyer_vat_id: buyer_vat,
                buyer_reference: number,
                lines: vec![InvoiceLine {
                    description,
                    net_minor,
                    rate_bps,
                }],
            };
            let (res, xml) = db.post_de_invoice(&key, 1, current_period_id(), &spec)?;
            if let Some(p) = xml_out {
                fs::write(&p, &xml)?;
            }
            println!("{}", serde_json::to_string_pretty(&res)?);
        }
        LedgerAction::Reverse { key, move_id } => {
            println!("{}", serde_json::to_string_pretty(&db.reverse_journal_move(&key, move_id)?)?);
        }
        LedgerAction::LockPeriod { period } => {
            db.lock_period(1, period)?;
            println!("{}", json!({ "ok": true, "locked_period": period }));
        }
        LedgerAction::TrialBalance { json: as_json } => {
            let rows = db.trial_balance(1)?;
            if as_json {
                println!("{}", serde_json::to_string_pretty(&rows)?);
            } else {
                for r in rows {
                    println!(
                        "{:>4}  {:<36}  D={}.{:02}  C={}.{:02}",
                        r.code,
                        r.name,
                        r.debit_minor / 100,
                        r.debit_minor % 100,
                        r.credit_minor / 100,
                        r.credit_minor % 100
                    );
                }
            }
        }
        LedgerAction::DatevExport { out } => {
            let name = db.company_name(1)?;
            let moves = db.list_journal_moves(1)?;
            let csv_data = render_datev_extf_csv(&name, &moves);
            fs::write(&out, &csv_data)?;
            println!("{}", json!({ "ok": true, "out": out, "bytes": csv_data.len() }));
        }
        LedgerAction::Camt053Import { file, period } => {
            let xml = fs::read_to_string(&file)?;
            let entries = parse_camt053_entries(&xml)?;
            let (committed, duplicates) = db.import_camt053_entries(1, period, &entries)?;
            println!(
                "{}",
                json!({ "ok": true, "parsed": entries.len(), "committed": committed, "duplicates": duplicates })
            );
        }
        LedgerAction::Ustva { period } => {
            println!("{}", serde_json::to_string_pretty(&db.compute_ustva(1, period)?)?);
        }
        LedgerAction::SepaPain001 {
            msg_id,
            debtor_iban,
            creditor,
            creditor_iban,
            amount_minor,
            remittance,
            out,
        } => {
            let debtor_name = db.company_name(1)?;
            let xml = render_sepa_pain001_xml(&SepaCreditTransfer {
                msg_id,
                execution_date: chrono::Utc::now().format("%Y-%m-%d").to_string(),
                debtor_name,
                debtor_iban,
                creditor_name: creditor,
                creditor_iban,
                amount_minor,
                remittance_info: remittance,
            });
            fs::write(&out, &xml)?;
            println!("{}", json!({ "ok": true, "out": out, "bytes": xml.len() }));
        }
        LedgerAction::GobdExport { out_dir } => {
            println!("{}", serde_json::to_string_pretty(&db.export_gobd_dir(1, &out_dir)?)?);
        }
    }
    Ok(())
}

pub fn handle_stock(
    db_path: &Path,
    action: StockAction,
) -> Result<(), Box<dyn std::error::Error>> {
    let mut db = StateraDb::open(db_path)?;
    match action {
        StockAction::Seed {
            product,
            location,
            qty,
        } => {
            db.seed_stock_quant(1, product, location, qty)?;
            println!("{}", json!({ "ok": true, "product": product, "location": location, "qty": qty }));
        }
        StockAction::Move {
            key,
            product,
            src,
            dest,
            qty,
        } => {
            let res = db.execute_stock_move(&key, 1, product, src, dest, qty)?;
            println!("{}", serde_json::to_string_pretty(&res)?);
        }
        StockAction::OnHand { json: as_json } => {
            let rows = db.list_stock_quants(1)?;
            if as_json {
                println!("{}", serde_json::to_string_pretty(&rows)?);
            } else {
                for (p, l, q) in rows {
                    println!("product={p}  location={l}  qty={q}");
                }
            }
        }
    }
    Ok(())
}

pub fn handle_locks(db_path: &Path, action: LockAction) -> Result<(), Box<dyn std::error::Error>> {
    let mut db = StateraDb::open(db_path)?;
    match action {
        LockAction::Show => println!("{}", serde_json::to_string_pretty(&db.get_lock_dates(1)?)?),
        LockAction::Set {
            fiscalyear,
            tax,
            sale,
            purchase,
            hard,
        } => {
            let saved = db.set_lock_dates(
                1,
                LockDates {
                    fiscalyear_lock: fiscalyear,
                    tax_lock: tax,
                    sale_lock: sale,
                    purchase_lock: purchase,
                    hard_lock: hard,
                },
            )?;
            println!("{}", serde_json::to_string_pretty(&saved)?);
        }
    }
    Ok(())
}

pub fn handle_asset(
    db_path: &Path,
    action: AssetAction,
) -> Result<(), Box<dyn std::error::Error>> {
    let mut db = StateraDb::open(db_path)?;
    match action {
        AssetAction::Create {
            name,
            acquisition_minor,
            salvage_minor,
            periods,
        } => {
            let row = db.create_fixed_asset(1, &name, acquisition_minor, salvage_minor, periods)?;
            println!("{}", serde_json::to_string_pretty(&row)?);
        }
        AssetAction::Depreciate { id, period } => {
            println!(
                "{}",
                serde_json::to_string_pretty(&db.post_asset_depreciation_step(id, period)?)?
            );
        }
    }
    Ok(())
}

pub fn handle_fifo(db_path: &Path, action: FifoAction) -> Result<(), Box<dyn std::error::Error>> {
    let mut db = StateraDb::open(db_path)?;
    match action {
        FifoAction::Receive {
            key,
            product,
            qty,
            val_minor,
            period,
        } => {
            let (sum, outcome) = db.receive_fifo_layer(&key, 1, product, qty, val_minor, period)?;
            println!("{}", serde_json::to_string_pretty(&json!({ "outcome": outcome, "summary": sum }))?);
        }
        FifoAction::Issue {
            key,
            product,
            qty,
            period,
        } => {
            println!(
                "{}",
                serde_json::to_string_pretty(&db.issue_fifo_layer(&key, 1, product, qty, period)?)?
            );
        }
        FifoAction::Summary { product } => {
            println!(
                "{}",
                serde_json::to_string_pretty(&db.fifo_valuation_summary(1, product)?)?
            );
        }
    }
    Ok(())
}

pub fn handle_approvals(
    db_path: &Path,
    action: ApprovalAction,
) -> Result<(), Box<dyn std::error::Error>> {
    let mut db = StateraDb::open(db_path)?;
    match action {
        ApprovalAction::List => println!("{}", serde_json::to_string_pretty(&db.list_proposals()?)?),
        ApprovalAction::Approve { id } => {
            println!("{}", serde_json::to_string_pretty(&db.approve_proposal(id)?)?);
        }
    }
    Ok(())
}
