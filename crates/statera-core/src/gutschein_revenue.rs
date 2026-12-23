//! Pure `#![forbid(unsafe_code)]` kernel for Online Gutschein Shop & Hospitality Revenue Bundle.
//!
//! Mirrors `proof/GutscheinAndGuarantee.lean` 1-to-1 (12 kernel-checked Lean 4 theorems):
//! - German `§ 195 / § 199 BGB` 3-year calendar-end voucher expiry (`YYYY-12-31`)
//! - Mixed 7% food / 19% drink *Mehrzweckgutschein* redemption conservation
//! - Idempotent online checkout fulfillment (prevents duplicate voucher minting on webhook replay)
//! - Fail-closed Hospitality No-Show card guarantee capture (timely cancellations & double-captures impossible)
//! - RFC 5545 `.ics` reservation calendar invite generator (`Europe/Berlin`).

#![forbid(unsafe_code)]

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SplitRedeemResult {
    Redeemed { new_balance: u64 },
    RejectZero,
    RejectInsufficient,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CheckoutFulfillDecision {
    FulfillAndIssue,
    NoopAlreadyFulfilled,
    RejectUnpaid,
    RejectInvalidAmount,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NoShowCaptureDecision {
    CaptureAllowed,
    DenyNoGuarantee,
    DenyNotNoShow,
    DenyCancelledBeforeCutoff,
    DenyAlreadyCaptured,
    DenyExceedsAuthorized,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VoucherProductKind {
    ValueMehrzweck,
    ExperienceMenu,
    SinglePurpose19,
    SinglePurpose7,
}

impl VoucherProductKind {
    #[must_use]
    pub fn parse(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "experience" | "experience_menu" | "erlebnis" | "menu" => Self::ExperienceMenu,
            "single_purpose" | "single_purpose_19" | "einzweck" | "einzweck_19" => Self::SinglePurpose19,
            "single_purpose_7" | "einzweck_7" => Self::SinglePurpose7,
            _ => Self::ValueMehrzweck,
        }
    }

    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::ValueMehrzweck => "value_mehrzweck",
            Self::ExperienceMenu => "experience_menu",
            Self::SinglePurpose19 => "single_purpose_19",
            Self::SinglePurpose7 => "single_purpose_7",
        }
    }
}

/// Compute German statutory `§ 195 / § 199 BGB` 3-year calendar-end expiry date (`(year + 3)-12-31`).
#[must_use]
pub fn bgb_three_year_expiry_iso(issue_iso_date: &str) -> String {
    let year: u32 = issue_iso_date
        .trim()
        .get(..4)
        .and_then(|y| y.parse::<u32>().ok())
        .unwrap_or(2026);
    format!("{:04}-12-31", year.saturating_add(3))
}

/// Mirrors `Statera.GutscheinAndGuarantee.evalVoucherSplitRedeem`.
#[must_use]
pub const fn eval_voucher_split_redeem(
    balance: u64,
    food_7_minor: u64,
    drink_19_minor: u64,
) -> SplitRedeemResult {
    let total = food_7_minor.saturating_add(drink_19_minor);
    if total == 0 {
        SplitRedeemResult::RejectZero
    } else if balance < total {
        SplitRedeemResult::RejectInsufficient
    } else {
        SplitRedeemResult::Redeemed {
            new_balance: balance - total,
        }
    }
}

/// Mirrors `Statera.GutscheinAndGuarantee.evalCheckoutFulfill`.
#[must_use]
pub const fn eval_checkout_fulfill(
    payment_confirmed: bool,
    already_fulfilled: bool,
    amount_minor: u64,
) -> CheckoutFulfillDecision {
    if already_fulfilled {
        CheckoutFulfillDecision::NoopAlreadyFulfilled
    } else if !payment_confirmed {
        CheckoutFulfillDecision::RejectUnpaid
    } else if amount_minor == 0 {
        CheckoutFulfillDecision::RejectInvalidAmount
    } else {
        CheckoutFulfillDecision::FulfillAndIssue
    }
}

/// Mirrors `Statera.GutscheinAndGuarantee.evalNoShowCapture`.
#[expect(
    clippy::fn_params_excessive_bools,
    reason = "1-to-1 mirror of Lean 4 evalNoShowCapture"
)]
#[must_use]
pub const fn eval_no_show_capture(
    has_guarantee: bool,
    is_no_show: bool,
    cancelled_before_cutoff: bool,
    already_captured: bool,
    authorized_minor: u64,
    capture_minor: u64,
) -> NoShowCaptureDecision {
    if !has_guarantee {
        NoShowCaptureDecision::DenyNoGuarantee
    } else if already_captured {
        NoShowCaptureDecision::DenyAlreadyCaptured
    } else if cancelled_before_cutoff {
        NoShowCaptureDecision::DenyCancelledBeforeCutoff
    } else if !is_no_show {
        NoShowCaptureDecision::DenyNotNoShow
    } else if capture_minor == 0 || capture_minor > authorized_minor {
        NoShowCaptureDecision::DenyExceedsAuthorized
    } else {
        NoShowCaptureDecision::CaptureAllowed
    }
}

fn ics_escape(s: &str) -> String {
    s.replace('\\', "\\\\")
        .replace(';', "\\;")
        .replace(',', "\\,")
        .replace(['\r', '\n'], " ")
}

fn hhmm_compact(hhmm: &str) -> String {
    let digits: String = hhmm.chars().filter(char::is_ascii_digit).take(4).collect();
    if digits.len() == 4 {
        format!("{digits}00")
    } else {
        "190000".to_owned()
    }
}

/// Input parameters for RFC 5545 dining reservation `.ics` generation (`Europe/Berlin`).
#[derive(Debug, Clone, Copy)]
pub struct DiningIcsSpec<'a> {
    pub uid: &'a str,
    pub company_name: &'a str,
    pub venue_name: &'a str,
    pub guest_name: &'a str,
    pub party_size: u64,
    pub res_date: &'a str,
    pub start_hhmm: &'a str,
    pub end_hhmm: &'a str,
    pub manage_url: &'a str,
}

/// Render an RFC 5545 `text/calendar` `.ics` dining reservation invite (`Europe/Berlin`).
#[must_use]
pub fn render_dining_reservation_ics(spec: &DiningIcsSpec<'_>) -> String {
    let d_compact: String = spec.res_date.chars().filter(char::is_ascii_digit).take(8).collect();
    let date_ok = if d_compact.len() == 8 { d_compact } else { "20261218".to_owned() };
    let dtstart = format!("{date_ok}T{}", hhmm_compact(spec.start_hhmm));
    let dtend = format!("{date_ok}T{}", hhmm_compact(spec.end_hhmm));
    let summary = ics_escape(&format!("Tischreservierung {} ({} Pers.)", spec.company_name, spec.party_size));
    let loc = ics_escape(&format!("{} - {}", spec.company_name, spec.venue_name));
    let desc = ics_escape(&format!(
        "Reservierung für {} ({} Gäste). Umbuchen oder stornieren: {}",
        spec.guest_name, spec.party_size, spec.manage_url
    ));
    format!(
        "BEGIN:VCALENDAR\r\n\
         VERSION:2.0\r\n\
         PRODID:-//Statera//Hospitality Reservations//DE\r\n\
         CALSCALE:GREGORIAN\r\n\
         METHOD:PUBLISH\r\n\
         BEGIN:VEVENT\r\n\
         UID:{}\r\n\
         DTSTAMP:{}Z\r\n\
         DTSTART;TZID=Europe/Berlin:{dtstart}\r\n\
         DTEND;TZID=Europe/Berlin:{dtend}\r\n\
         SUMMARY:{summary}\r\n\
         LOCATION:{loc}\r\n\
         DESCRIPTION:{desc}\r\n\
         END:VEVENT\r\n\
         END:VCALENDAR\r\n",
        ics_escape(spec.uid),
        dtstart
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gutschein_and_guarantee_mirror_lean_proofs() {
        assert_eq!(bgb_three_year_expiry_iso("2026-12-18"), "2029-12-31");
        assert_eq!(bgb_three_year_expiry_iso("2027-01-02"), "2030-12-31");
        assert_eq!(
            eval_voucher_split_redeem(10_000, 6_000, 4_000),
            SplitRedeemResult::Redeemed { new_balance: 0 }
        );
        assert_eq!(
            eval_voucher_split_redeem(5_000, 4_000, 2_000),
            SplitRedeemResult::RejectInsufficient
        );
        assert_eq!(
            eval_checkout_fulfill(true, true, 5_000),
            CheckoutFulfillDecision::NoopAlreadyFulfilled
        );
        assert_eq!(
            eval_no_show_capture(true, true, true, false, 5_000, 5_000),
            NoShowCaptureDecision::DenyCancelledBeforeCutoff
        );
        assert_eq!(
            eval_no_show_capture(true, true, false, false, 5_000, 5_000),
            NoShowCaptureDecision::CaptureAllowed
        );
        assert_eq!(
            eval_no_show_capture(true, true, false, false, 5_000, 6_000),
            NoShowCaptureDecision::DenyExceedsAuthorized
        );
        let ics = render_dining_reservation_ics(&DiningIcsSpec {
            uid: "res-42@statera",
            company_name: "Example Venue",
            venue_name: "North Hall",
            guest_name: "Anna",
            party_size: 4,
            res_date: "2027-02-14",
            start_hhmm: "19:00",
            end_hhmm: "21:00",
            manage_url: "/booking/tok123",
        });
        assert!(ics.contains("DTSTART;TZID=Europe/Berlin:20270214T190000"));
        assert!(ics.contains("BEGIN:VEVENT"));
    }
}
