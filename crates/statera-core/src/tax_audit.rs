//! Pure-Rust German Tax Auditing (`Betriebsprüfung § 193 AO`, `Kassen-Nachschau § 146b AO`,
//! `GoBD Z1/Z3`) Engine mirroring `proof/TaxAuditCompliance.lean` 1-to-1.
//!
//! - `#![forbid(unsafe_code)]`, float-free `u128` fixed-point math (`χ²` scaled ×1000).
//! - Pre-audit simulator outputs are **owner work product** — never bundled into Z3 exports.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use crate::CompanyId;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AuditFindingSeverity {
    Pass,
    Info,
    Warn,
    Critical,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BenfordStatus {
    InsufficientSample,
    LowDynamicRange,
    Ok,
    Warning,
    Elevated,
}

impl BenfordStatus {
    /// Mirrors `Statera.TaxAuditCompliance.benfordSeverity` — NEVER returns `Critical`.
    pub const fn severity(self) -> AuditFindingSeverity {
        match self {
            Self::InsufficientSample | Self::LowDynamicRange => AuditFindingSeverity::Info,
            Self::Ok => AuditFindingSeverity::Pass,
            Self::Warning | Self::Elevated => AuditFindingSeverity::Warn,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuditCheckCard {
    pub id: String,
    pub title: String,
    pub statutory_ref: String,
    pub severity: AuditFindingSeverity,
    pub metric_label: String,
    pub summary: String,
    pub evidence: Vec<String>,
    pub remediation: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BenfordReport {
    pub status: BenfordStatus,
    pub severity: AuditFindingSeverity,
    pub sample_size: usize,
    pub min_minor: u64,
    pub max_minor: u64,
    /// `χ² × 1000` (e.g. `15_507` = 15.507 at 95% / 8 df; `20_090` = 20.090 at 99%).
    pub chi2_milli: u64,
    /// Observed counts for leading digits 1..=9.
    pub observed_counts: [u64; 9],
    /// Expected probabilities in basis points × 10 (total = `100_000` = 100.000%).
    pub expected_ppm_tenths: [u64; 9],
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LastDigitReport {
    pub status: BenfordStatus,
    pub severity: AuditFindingSeverity,
    pub sample_size: usize,
    /// `χ² × 1000` (9 df: 95% = `16_919`, 99% = `21_666`).
    pub chi2_milli: u64,
    /// Observed counts for trailing euro-unit digits 0..=9.
    pub observed_counts: [u64; 10],
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuditorGrant {
    pub company_id: CompanyId,
    /// Inclusive `YYYYMMDD` start date.
    pub from_date: u32,
    /// Inclusive `YYYYMMDD` end date.
    pub to_date: u32,
    pub anordnung_ref: String,
    pub expires_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScopedLedgerRow {
    pub company_id: CompanyId,
    pub doc_date: u32,
    pub move_id: u64,
}

/// Running-balance `Kassenminusprüfung` — mirrors `Statera.TaxAuditCompliance.firstNegativeIndex`.
/// Returns `Some((index, label, resulting_balance_minor))` for the first negative cash prefix.
pub fn kassenminus_check(
    opening_minor: i64,
    deltas: &[(String, i64)],
) -> Option<(usize, String, i64)> {
    if opening_minor < 0 {
        return Some((0, "Opening cash balance".to_owned(), opening_minor));
    }
    let mut bal = opening_minor;
    for (idx, (label, delta)) in deltas.iter().enumerate() {
        bal = bal.saturating_add(*delta);
        if bal < 0 {
            return Some((idx, label.clone(), bal));
        }
    }
    None
}

/// Sequential `Lückenprüfung` — mirrors `Statera.TaxAuditCompliance.findGaps`.
/// Returns `(missing_ranges_inclusive, duplicate_ids)` from a list of positive sequence numbers.
pub fn sequence_gaps_check(ids: &[u64]) -> (Vec<(u64, u64)>, Vec<u64>) {
    if ids.len() < 2 {
        return (Vec::new(), Vec::new());
    }
    let mut sorted = ids.to_vec();
    sorted.sort_unstable();
    let mut gaps = Vec::new();
    let mut dups = BTreeSet::new();
    for pair in sorted.windows(2) {
        let a = pair[0];
        let b = pair[1];
        if a == b {
            dups.insert(a);
        } else if a.saturating_add(1) < b {
            gaps.push((a.saturating_add(1), b.saturating_sub(1)));
        }
    }
    (gaps, dups.into_iter().collect())
}

/// Benford leading-digit probabilities scaled by `1_000_000_000` (exact `log10(1 + 1/d)`).
const BENFORD_P_1E9: [u128; 9] = [
    301_029_996, // 1: 30.103%
    176_091_259, // 2: 17.609%
    124_938_737, // 3: 12.494%
    96_910_013,  // 4:  9.691%
    79_181_246,  // 5:  7.918%
    66_946_790,  // 6:  6.695%
    57_991_947,  // 7:  5.799%
    51_152_522,  // 8:  5.115%
    45_757_491,  // 9:  4.576%
];

const BENFORD_DISPLAY: [u64; 9] = [
    30_103, 17_609, 12_494, 9_691, 7_918, 6_695, 5_799, 5_115, 4_576,
];

fn leading_digit(mut n: u64) -> Option<usize> {
    if n == 0 {
        return None;
    }
    while n >= 10 {
        n /= 10;
    }
    usize::try_from(n).ok().filter(|&d| (1..=9).contains(&d))
}

/// Float-free Benford first-digit χ² check (`u128` fixed-point) mirroring `benfordEvaluate`.
pub fn benford_first_digit_check(amounts_minor: &[u64]) -> BenfordReport {
    let mut counts = [0_u64; 9];
    let mut min_v = u64::MAX;
    let mut max_v = 0_u64;
    let mut n: usize = 0;

    for &amt in amounts_minor {
        if amt == 0 {
            continue;
        }
        if let Some(d) = leading_digit(amt) {
            counts[d - 1] = counts[d - 1].saturating_add(1);
            min_v = min_v.min(amt);
            max_v = max_v.max(amt);
            n = n.saturating_add(1);
        }
    }
    if n == 0 {
        min_v = 0;
    }

    if n < 30 {
        let status = BenfordStatus::InsufficientSample;
        return BenfordReport {
            status,
            severity: status.severity(),
            sample_size: n,
            min_minor: min_v,
            max_minor: max_v,
            chi2_milli: 0,
            observed_counts: counts,
            expected_ppm_tenths: BENFORD_DISPLAY,
        };
    }

    if min_v == 0 || max_v < min_v.saturating_mul(100) {
        let status = BenfordStatus::LowDynamicRange;
        return BenfordReport {
            status,
            severity: status.severity(),
            sample_size: n,
            min_minor: min_v,
            max_minor: max_v,
            chi2_milli: 0,
            observed_counts: counts,
            expected_ppm_tenths: BENFORD_DISPLAY,
        };
    }

    // χ² = Σ (O_i - E_i)^2 / E_i, computed in u128 scaled by 1e9 then converted to milli (×1000)
    let n_u128 = u128::try_from(n).unwrap_or(u128::MAX);
    let mut chi2_milli_acc: u128 = 0;
    for (idx, &obs) in counts.iter().enumerate() {
        let obs_s = u128::from(obs).saturating_mul(1_000_000_000);
        let exp_s = n_u128.saturating_mul(BENFORD_P_1E9[idx]);
        if exp_s == 0 {
            continue;
        }
        let diff = obs_s.abs_diff(exp_s);
        // diff is scaled by 1e9 -> d_scaled = diff / 1e3 is scaled by 1e6
        // d_scaled^2 / exp_s = (|O - E|^2 * 1e12) / (E * 1e9) = (|O - E|^2 / E) * 1e3 (exact milli-chi2)
        let d_scaled = diff / 1_000;
        let term = d_scaled.saturating_mul(d_scaled) / exp_s;
        chi2_milli_acc = chi2_milli_acc.saturating_add(term);
    }
    let chi2_milli = u64::try_from(chi2_milli_acc).unwrap_or(u64::MAX);
    let status = if chi2_milli >= 20_090 {
        BenfordStatus::Elevated
    } else if chi2_milli >= 15_507 {
        BenfordStatus::Warning
    } else {
        BenfordStatus::Ok
    };

    BenfordReport {
        status,
        severity: status.severity(),
        sample_size: n,
        min_minor: min_v,
        max_minor: max_v,
        chi2_milli,
        observed_counts: counts,
        expected_ppm_tenths: BENFORD_DISPLAY,
    }
}

/// Float-free last-digit uniformity χ² test on daily cash takings (9 df: 95% = 16.919, 99% = 21.666).
/// Commonly run by German `Betriebsprüfer` on fixed-price restaurants & bakeries.
pub fn last_digit_uniform_check(daily_cash_minor: &[u64]) -> LastDigitReport {
    let mut counts = [0_u64; 10];
    let mut n: usize = 0;
    for &amt in daily_cash_minor {
        if amt == 0 {
            continue;
        }
        // Whole-euro last digit (e.g. 147.80 -> 7)
        let euro_last = usize::try_from((amt / 100) % 10).unwrap_or(0);
        counts[euro_last] = counts[euro_last].saturating_add(1);
        n = n.saturating_add(1);
    }
    if n < 30 {
        let status = BenfordStatus::InsufficientSample;
        return LastDigitReport {
            status,
            severity: status.severity(),
            sample_size: n,
            chi2_milli: 0,
            observed_counts: counts,
        };
    }
    // Expected count per digit = n / 10 -> in ×10 units: obs*10 vs n
    let n_u = u128::try_from(n).unwrap_or(u128::MAX);
    let mut chi2_milli_acc: u128 = 0;
    for &obs in &counts {
        let diff_x10 = u128::from(obs).saturating_mul(10).abs_diff(n_u);
        // (diff_x10^2 * 100) / n  -> since ((O - n/10)^2 / (n/10)) * 1000 = ((10O - n)^2 * 100) / n
        let term = diff_x10.saturating_mul(diff_x10).saturating_mul(100) / n_u;
        chi2_milli_acc = chi2_milli_acc.saturating_add(term);
    }
    let chi2_milli = u64::try_from(chi2_milli_acc).unwrap_or(u64::MAX);
    let status = if chi2_milli >= 21_666 {
        BenfordStatus::Elevated
    } else if chi2_milli >= 16_919 {
        BenfordStatus::Warning
    } else {
        BenfordStatus::Ok
    };
    LastDigitReport {
        status,
        severity: status.severity(),
        sample_size: n,
        chi2_milli,
        observed_counts: counts,
    }
}

/// Closing-hour Storno spike detector — mirrors `isClosingStornoSpike`.
pub fn closing_spike_check(
    stornos_close: u64,
    stornos_total: u64,
    bons_close: u64,
    bons_total: u64,
) -> bool {
    stornos_total >= 10
        && stornos_close > 0
        && bons_total > 0
        && u128::from(stornos_close).saturating_mul(u128::from(bons_total))
            >= 3_u128
                .saturating_mul(u128::from(bons_close))
                .saturating_mul(u128::from(stornos_total))
}

/// Statutory German hospitality food VAT rate in basis points (`§ 12 Abs. 2 Nr. 15 UStG`).
/// Mirrors `Statera.TaxAuditCompliance.gastroFoodVatBps` 1-to-1.
pub const fn gastro_food_vat_bps(year: u32, dine_in: bool) -> u64 {
    if year >= 2026 {
        700
    } else if year == 2024 || year == 2025 {
        if dine_in { 1900 } else { 700 }
    } else if year >= 2021 && year <= 2023 {
        700
    } else if dine_in {
        1900
    } else {
        700
    }
}

/// Beverages in German gastronomy are always taxed at 19% (`1900` bps).
pub const fn gastro_drink_vat_bps() -> u64 {
    1900
}

const SAMMELBEGRIFF_PATTERNS: &[&str] = &[
    "speisen divers",
    "getränke divers",
    "getraenke divers",
    "diverses",
    "sonstiges",
    "offener artikel",
    "küche divers",
    "kueche divers",
    "pauschale divers",
];

/// Detect GoBD-prohibited generic POS item names (`Einzelaufzeichnungspflicht § 146 Abs. 1 AO`).
pub fn is_sammelbegriff_label(label: &str) -> bool {
    let lower = label.trim().to_ascii_lowercase();
    SAMMELBEGRIFF_PATTERNS.iter().any(|p| lower.contains(p))
}

/// Filter ledger rows strictly to an `AuditorGrant` scope (mirrors `auditorView` in Lean).
pub fn filter_auditor_scope(
    grant: &AuditorGrant,
    rows: &[ScopedLedgerRow],
) -> Vec<ScopedLedgerRow> {
    rows.iter()
        .filter(|r| {
            r.company_id == grant.company_id
                && grant.from_date <= r.doc_date
                && r.doc_date <= grant.to_date
        })
        .cloned()
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kassenminus_and_sequence_gaps_mirror_lean_proofs() {
        assert!(kassenminus_check(10_000, &[("Sale".into(), 5_000), ("Deposit".into(), 2_000)]).is_none());
        let hit = kassenminus_check(
            5_000,
            &[("Sale".into(), 2_000), ("Payout".into(), -9_000), ("Sale2".into(), 4_000)],
        )
        .expect("must detect Kassenminus");
        assert_eq!(hit.0, 1);
        assert_eq!(hit.2, -2_000);

        let (gaps, dups) = sequence_gaps_check(&[1, 2, 3, 5, 6, 6, 9]);
        assert_eq!(gaps, vec![(4, 4), (7, 8)]);
        assert_eq!(dups, vec![6]);
    }

    #[test]
    fn benford_gates_and_gastro_vat_2026_rules_hold() {
        // Small sample (<30) -> InsufficientSample, never Critical
        let small = benford_first_digit_check(&[100, 200, 300, 50_000]);
        assert_eq!(small.status, BenfordStatus::InsufficientSample);
        assert_ne!(small.severity, AuditFindingSeverity::Critical);

        // Low dynamic range (<100x) -> LowDynamicRange
        let narrow = vec![1_200_u64; 40];
        let rep_narrow = benford_first_digit_check(&narrow);
        assert_eq!(rep_narrow.status, BenfordStatus::LowDynamicRange);

        // Adversarial uniform-9 dataset over wide dynamic range -> Elevated, STILL Warn (never Critical!)
        let mut skewed = vec![900_u64; 20];
        skewed.extend(vec![95_000_u64; 20]);
        let rep_skew = benford_first_digit_check(&skewed);
        assert_eq!(rep_skew.status, BenfordStatus::Elevated);
        assert_eq!(rep_skew.severity, AuditFindingSeverity::Warn);
        // For N=40 all starting with digit 9 (p=0.045757), exact chi2 = 40/0.045757 - 40 ≈ 834.18 -> ~834_180 milli
        assert!(
            (830_000..=838_000).contains(&rep_skew.chi2_milli),
            "unexpected chi2_milli={}",
            rep_skew.chi2_milli
        );

        // Near-ideal Benford sample (N=100 matching expected counts [30,18,12,10,8,7,6,5,4]) -> chi2 < 1.0 (< 1000 milli)
        let mut ideal = Vec::new();
        for (d, cnt) in [(1, 30), (2, 18), (3, 12), (4, 10), (5, 8), (6, 7), (7, 6), (8, 5), (9, 4)] {
            for i in 0..cnt {
                let scale = if i == 0 { 100 } else { 10_000 };
                ideal.push(d * scale);
            }
        }
        let rep_ideal = benford_first_digit_check(&ideal);
        assert_eq!(rep_ideal.status, BenfordStatus::Ok);
        assert!(rep_ideal.chi2_milli < 1_000, "ideal chi2_milli={}", rep_ideal.chi2_milli);

        // Statutory gastro VAT rules
        assert_eq!(gastro_food_vat_bps(2026, true), 700);
        assert_eq!(gastro_food_vat_bps(2026, false), 700);
        assert_eq!(gastro_food_vat_bps(2025, true), 1900);
        assert_eq!(gastro_food_vat_bps(2025, false), 700);
        assert_eq!(gastro_drink_vat_bps(), 1900);

        assert!(is_sammelbegriff_label("Speisen divers 19%"));
        assert!(!is_sammelbegriff_label("Wiener Schnitzel mit Bratkartoffeln"));
    }

    #[test]
    fn z1_auditor_scope_strictly_isolates_company_and_dates() {
        let grant = AuditorGrant {
            company_id: 2,
            from_date: 2025_0101,
            to_date: 2025_1231,
            anordnung_ref: "BP-2026-0042".to_owned(),
            expires_at: "2026-12-31".to_owned(),
        };
        let rows = vec![
            ScopedLedgerRow { company_id: 1, doc_date: 2025_0601, move_id: 1 },
            ScopedLedgerRow { company_id: 2, doc_date: 2024_1231, move_id: 2 },
            ScopedLedgerRow { company_id: 2, doc_date: 2025_0601, move_id: 3 },
            ScopedLedgerRow { company_id: 2, doc_date: 2026_0101, move_id: 4 },
        ];
        let scoped = filter_auditor_scope(&grant, &rows);
        assert_eq!(scoped.len(), 1);
        assert_eq!(scoped[0].move_id, 3);
    }
}
