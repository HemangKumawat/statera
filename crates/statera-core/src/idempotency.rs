//! Exactly-once external command idempotency & EN 16931 document-level VAT conservation
//! mirroring `proof/Idempotency.lean` 1-to-1.

use serde::{Deserialize, Serialize};

use crate::MinorUnits;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InvoiceLine {
    pub description: String,
    pub net_minor: MinorUnits,
    /// Tax rate in basis points (1900 = 19.00%, 700 = 7.00%, 0 = 0.00%).
    pub rate_bps: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct DocumentTaxSummary {
    pub net_19: MinorUnits,
    pub vat_19: MinorUnits,
    pub net_7: MinorUnits,
    pub vat_7: MinorUnits,
    pub net_0: MinorUnits,
    pub gross_total: MinorUnits,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ApplyOutcome {
    Committed,
    DuplicateNoop,
    RejectedUnbalanced,
}

/// Calls the spec-synthesized verified kernel (`specifications/en16931_vat.toml` ->
/// `proof/generated/En16931Vat.lean` + `verified_kernels::en16931_vat::bucket_vat`).
pub fn bucket_vat(net: MinorUnits, rate_bps: u64) -> MinorUnits {
    crate::verified_kernels::en16931_vat::bucket_vat(
        &crate::verified_kernels::en16931_vat::Parameters { rate_bps },
        &crate::verified_kernels::en16931_vat::State { net_minor: net },
    )
}

/// Validated German EN 16931 tax summary rejecting any `rate_bps` outside `0 | 700 | 1900`.
pub fn try_summarize_de_invoice(lines: &[InvoiceLine]) -> Result<DocumentTaxSummary, String> {
    for l in lines {
        if !matches!(l.rate_bps, 0 | 700 | 1900) {
            return Err(format!(
                "unsupported German VAT rate {} bps on line '{}' (allowed: 0, 700, 1900)",
                l.rate_bps, l.description
            ));
        }
    }
    Ok(summarize_de_invoice(lines))
}

/// Mirrors `Statera.Idempotency.summarizeDeInvoice` — single source of truth shared by
/// EN 16931 `XRechnung` XML, double-entry Ledger postings, and monthly German `UStVA`.
pub fn summarize_de_invoice(lines: &[InvoiceLine]) -> DocumentTaxSummary {
    let mut net_19: MinorUnits = 0;
    let mut net_7: MinorUnits = 0;
    let mut net_0: MinorUnits = 0;
    for l in lines {
        match l.rate_bps {
            1900 => net_19 = net_19.saturating_add(l.net_minor),
            700 => net_7 = net_7.saturating_add(l.net_minor),
            0 => net_0 = net_0.saturating_add(l.net_minor),
            other => panic!("unsupported German VAT rate {other} bps; validate with try_summarize_de_invoice"),
        }
    }
    let vat_19 = bucket_vat(net_19, 1900);
    let vat_7 = bucket_vat(net_7, 700);
    let gross_total = net_19
        .saturating_add(vat_19)
        .saturating_add(net_7)
        .saturating_add(vat_7)
        .saturating_add(net_0);
    DocumentTaxSummary {
        net_19,
        vat_19,
        net_7,
        vat_7,
        net_0,
        gross_total,
    }
}

pub fn classify_external_command(already_seen: bool, balanced: bool) -> ApplyOutcome {
    if already_seen {
        ApplyOutcome::DuplicateNoop
    } else if !balanced {
        ApplyOutcome::RejectedUnbalanced
    } else {
        ApplyOutcome::Committed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn en16931_document_vat_matches_lean_oracle() {
        let lines = vec![
            InvoiceLine {
                description: "Catering 19%".to_owned(),
                net_minor: 10_000,
                rate_bps: 1900,
            },
            InvoiceLine {
                description: "Food 7%".to_owned(),
                net_minor: 1_000,
                rate_bps: 700,
            },
            InvoiceLine {
                description: "Deposit 0%".to_owned(),
                net_minor: 500,
                rate_bps: 0,
            },
        ];
        let s = summarize_de_invoice(&lines);
        assert_eq!((s.vat_19, s.vat_7, s.gross_total), (1_900, 70, 13_470));
    }
}
