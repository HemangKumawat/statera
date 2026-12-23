//! Lean-4-mirrored Passkey-Only Login Policy, Single-Use QR Invite Validation,
//! W3C `WebAuthn` L3 Synced vs Hardware Sign-Count Verification, and Hospitality-Grade
//! Service Pacing, Waitlist Promotion & Smart Table-Combination Assignment.
//!
//! Mirrors `proof/PasskeyAndHospitality.lean` 1-to-1. `#![forbid(unsafe_code)]`.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LoginMethod {
    Password,
    Passkey,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LoginOutcome {
    Allow,
    DenyPasskeyOnly,
    DenyInactive,
    DenyNoPasskey,
    DenyInvalidAssertion,
}

impl LoginOutcome {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Allow => "allow",
            Self::DenyPasskeyOnly => "deny_passkey_only",
            Self::DenyInactive => "deny_inactive",
            Self::DenyNoPasskey => "deny_no_passkey",
            Self::DenyInvalidAssertion => "deny_invalid_assertion",
        }
    }
}

/// Mirrors `Statera.PasskeyAndHospitality.effectivePasskeyOnly`.
/// Open-Kitchen mode (`false`) while `master_passkeys == 0` outside `de_prod`;
/// auto-seals unconditionally to `true` the instant the first Master/Chef passkey is enrolled.
pub const fn effective_passkey_only(
    de_prod: bool,
    policy_passkey_only: bool,
    master_passkeys: usize,
) -> bool {
    if master_passkeys > 0 {
        true
    } else if de_prod {
        policy_passkey_only
    } else {
        false
    }
}

/// Mirrors `Statera.PasskeyAndHospitality.evalLoginPolicy`.
#[expect(
    clippy::fn_params_excessive_bools,
    reason = "mirrors Lean 4 Statera.PasskeyAndHospitality.evalLoginPolicy 1-to-1"
)]
pub const fn eval_login_policy(
    passkey_only: bool,
    user_active: bool,
    passkey_enrolled: bool,
    assertion_valid: bool,
    method: LoginMethod,
) -> LoginOutcome {
    match method {
        LoginMethod::Password => {
            if passkey_only {
                LoginOutcome::DenyPasskeyOnly
            } else if !user_active {
                LoginOutcome::DenyInactive
            } else if !assertion_valid {
                LoginOutcome::DenyInvalidAssertion
            } else {
                LoginOutcome::Allow
            }
        }
        LoginMethod::Passkey => {
            if !user_active {
                LoginOutcome::DenyInactive
            } else if !passkey_enrolled {
                LoginOutcome::DenyNoPasskey
            } else if !assertion_valid {
                LoginOutcome::DenyInvalidAssertion
            } else {
                LoginOutcome::Allow
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InviteOutcome {
    AllowEnroll,
    DenyConsumed,
    DenyExpired,
    DenyInactive,
}

impl InviteOutcome {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::AllowEnroll => "allow_enroll",
            Self::DenyConsumed => "deny_consumed",
            Self::DenyExpired => "deny_expired",
            Self::DenyInactive => "deny_inactive",
        }
    }
}

/// Mirrors `Statera.PasskeyAndHospitality.evalPasskeyInvite`.
pub const fn eval_passkey_invite(
    consumed: bool,
    user_active: bool,
    now_secs: u64,
    expires_secs: u64,
) -> InviteOutcome {
    if consumed {
        InviteOutcome::DenyConsumed
    } else if now_secs >= expires_secs {
        InviteOutcome::DenyExpired
    } else if !user_active {
        InviteOutcome::DenyInactive
    } else {
        InviteOutcome::AllowEnroll
    }
}

/// Mirrors `Statera.PasskeyAndHospitality.checkWebauthnLoginSignCount`.
pub const fn check_webauthn_login_sign_count(
    stored_count: u64,
    new_count: u64,
    allow_synced_zero: bool,
) -> bool {
    if allow_synced_zero && stored_count == 0 && new_count == 0 {
        true
    } else {
        new_count > stored_count
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ServiceSlotOutcome {
    Admitted,
    RejectedPartySize,
    RejectedPacingFull,
    RejectedNoTable,
    RejectedOverlap,
}

impl ServiceSlotOutcome {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Admitted => "admitted",
            Self::RejectedPartySize => "rejected_party_size",
            Self::RejectedPacingFull => "rejected_pacing_full",
            Self::RejectedNoTable => "rejected_no_table",
            Self::RejectedOverlap => "rejected_overlap",
        }
    }
}

/// Mirrors `Statera.PasskeyAndHospitality.admitServiceSlot`.
pub const fn admit_service_slot(
    party_size: u64,
    min_party: u64,
    max_party: u64,
    slot_booked_covers: u64,
    max_covers_per_slot: u64,
    table_fits: bool,
    no_overlap: bool,
) -> ServiceSlotOutcome {
    if party_size == 0 || party_size < min_party || party_size > max_party {
        ServiceSlotOutcome::RejectedPartySize
    } else if slot_booked_covers.saturating_add(party_size) > max_covers_per_slot {
        ServiceSlotOutcome::RejectedPacingFull
    } else if !table_fits {
        ServiceSlotOutcome::RejectedNoTable
    } else if !no_overlap {
        ServiceSlotOutcome::RejectedOverlap
    } else {
        ServiceSlotOutcome::Admitted
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WaitlistPromoteOutcome {
    Promote,
    DenyNotWaiting,
    DenyZeroParty,
    DenyExceedsSeats,
}

impl WaitlistPromoteOutcome {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Promote => "promote",
            Self::DenyNotWaiting => "deny_not_waiting",
            Self::DenyZeroParty => "deny_zero_party",
            Self::DenyExceedsSeats => "deny_exceeds_seats",
        }
    }
}

/// Mirrors `Statera.PasskeyAndHospitality.decideWaitlistPromotion`.
pub const fn decide_waitlist_promotion(
    waitlist_party_size: u64,
    freed_table_seats: u64,
    waitlist_still_waiting: bool,
) -> WaitlistPromoteOutcome {
    if !waitlist_still_waiting {
        WaitlistPromoteOutcome::DenyNotWaiting
    } else if waitlist_party_size == 0 {
        WaitlistPromoteOutcome::DenyZeroParty
    } else if waitlist_party_size > freed_table_seats {
        WaitlistPromoteOutcome::DenyExceedsSeats
    } else {
        WaitlistPromoteOutcome::Promote
    }
}

/// Minimal table descriptor for hospitality-style best-fit and same-floor table combination selection.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TableCandidate {
    pub id: u64,
    pub floor_name: String,
    pub label: String,
    pub seats: u64,
}

/// Pick the smallest single free table that seats `party_size` (never wasting an 8-top on 2 guests),
/// or if no single table fits, pick the tightest 2-table combination on the SAME floor!
pub fn select_tables_for_party(
    free_tables: &[TableCandidate],
    party_size: u64,
) -> Option<Vec<TableCandidate>> {
    if party_size == 0 {
        return None;
    }
    // 1. Best-fit single table (minimum seats >= party_size)
    let mut single: Vec<&TableCandidate> = free_tables
        .iter()
        .filter(|t| t.seats >= party_size)
        .collect();
    single.sort_by_key(|t| (t.seats, t.id));
    if let Some(best) = single.first() {
        return Some(vec![(*best).clone()]);
    }

    // 2. Best-fit 2-table combination on the same floor
    let mut best_pair: Option<(u64, &TableCandidate, &TableCandidate)> = None;
    for (i, a) in free_tables.iter().enumerate() {
        for b in free_tables.iter().skip(i + 1) {
            if a.floor_name != b.floor_name {
                continue;
            }
            let cap = a.seats.saturating_add(b.seats);
            if cap >= party_size {
                let replace = match best_pair {
                    None => true,
                    Some((best_cap, _, _)) => cap < best_cap,
                };
                if replace {
                    best_pair = Some((cap, a, b));
                }
            }
        }
    }
    best_pair.map(|(_, a, b)| vec![a.clone(), b.clone()])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn passkey_and_reservations_invariants() {
        assert_eq!(
            eval_login_policy(true, true, true, true, LoginMethod::Password),
            LoginOutcome::DenyPasskeyOnly
        );
        assert_eq!(
            eval_login_policy(true, true, true, true, LoginMethod::Passkey),
            LoginOutcome::Allow
        );
        // Progressive Passkey Auto-Seal invariants (mirrors Lean 4 theorems 1-4).
        assert!(!effective_passkey_only(false, true, 0));
        assert!(effective_passkey_only(false, false, 1));
        assert!(effective_passkey_only(true, false, 1));
        assert!(effective_passkey_only(true, true, 0));
        assert_eq!(
            eval_login_policy(effective_passkey_only(false, false, 1), true, true, true, LoginMethod::Password),
            LoginOutcome::DenyPasskeyOnly
        );
        assert_eq!(
            eval_passkey_invite(true, true, 100, 200),
            InviteOutcome::DenyConsumed
        );
        assert_eq!(
            eval_passkey_invite(false, true, 200, 200),
            InviteOutcome::DenyExpired
        );
        assert!(check_webauthn_login_sign_count(0, 0, true));
        assert!(!check_webauthn_login_sign_count(0, 0, false));
        assert!(!check_webauthn_login_sign_count(5, 5, true));
        assert!(!check_webauthn_login_sign_count(5, 4, true));
        assert!(check_webauthn_login_sign_count(5, 6, true));
        assert_eq!(
            admit_service_slot(6, 1, 12, 20, 24, true, true),
            ServiceSlotOutcome::RejectedPacingFull
        );
        assert_eq!(
            admit_service_slot(4, 1, 12, 20, 24, true, true),
            ServiceSlotOutcome::Admitted
        );
        assert_eq!(
            decide_waitlist_promotion(6, 4, true),
            WaitlistPromoteOutcome::DenyExceedsSeats
        );
        assert_eq!(
            decide_waitlist_promotion(4, 4, true),
            WaitlistPromoteOutcome::Promote
        );

        let tables = vec![
            TableCandidate { id: 1, floor_name: "Terrasse".into(), label: "T1".into(), seats: 4 },
            TableCandidate { id: 2, floor_name: "Terrasse".into(), label: "T2".into(), seats: 6 },
            TableCandidate { id: 3, floor_name: "Saal".into(), label: "S1".into(), seats: 2 },
        ];
        let p2 = select_tables_for_party(&tables, 2).expect("fit 2");
        assert_eq!(p2.len(), 1);
        assert_eq!(p2[0].id, 3);
        let p9 = select_tables_for_party(&tables, 9).expect("combine T1+T2");
        assert_eq!(p9.len(), 2);
        assert_eq!(p9[0].seats + p9[1].seats, 10);
    }
}
