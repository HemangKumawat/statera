//! Double-entry accounting kernel mirroring `proof/Ledger.lean` 1-to-1.

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::{AccountId, CompanyId, MinorUnits, PeriodId};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MoveState {
    Draft,
    Posted,
    Cancelled,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct JournalLine {
    pub company_id: CompanyId,
    pub account_id: AccountId,
    pub debit: MinorUnits,
    pub credit: MinorUnits,
    #[serde(default)]
    pub label: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct JournalMove {
    pub id: u64,
    pub company_id: CompanyId,
    pub period_id: PeriodId,
    pub state: MoveState,
    #[serde(default)]
    pub reference: String,
    pub lines: Vec<JournalLine>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Error, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PostError {
    #[error("move must be in draft state before posting")]
    NotDraft,
    #[error("journal move cannot have empty lines")]
    EmptyLines,
    #[error("fiscal period is locked")]
    PeriodLocked,
    #[error("cross-company journal line rejected")]
    CompanyMismatch,
    #[error("line cannot have both non-zero debit and non-zero credit")]
    InvalidLineSign,
    #[error("double-entry balance violated: sum(debits) != sum(credits)")]
    Unbalanced,
    #[error("arithmetic overflow while summing lines")]
    Overflow,
}

pub fn line_exclusive(l: &JournalLine) -> bool {
    l.debit == 0 || l.credit == 0
}

pub fn total_debit(lines: &[JournalLine]) -> Result<u128, PostError> {
    lines.iter().try_fold(0_u128, |acc, l| {
        acc.checked_add(u128::from(l.debit))
            .ok_or(PostError::Overflow)
    })
}

pub fn total_credit(lines: &[JournalLine]) -> Result<u128, PostError> {
    lines.iter().try_fold(0_u128, |acc, l| {
        acc.checked_add(u128::from(l.credit))
            .ok_or(PostError::Overflow)
    })
}

pub fn is_balanced(lines: &[JournalLine]) -> Result<bool, PostError> {
    Ok(total_debit(lines)? == total_credit(lines)?)
}

pub fn all_same_company(cid: CompanyId, lines: &[JournalLine]) -> bool {
    lines.iter().all(|l| l.company_id == cid)
}

pub fn all_lines_exclusive(lines: &[JournalLine]) -> bool {
    lines.iter().all(line_exclusive)
}

/// Pure posting transition mirroring `Statera.Ledger.postMove` in `proof/Ledger.lean`.
pub fn post_move(locked_periods: &[PeriodId], m: &JournalMove) -> Result<JournalMove, PostError> {
    if m.state != MoveState::Draft {
        return Err(PostError::NotDraft);
    }
    if m.lines.is_empty() {
        return Err(PostError::EmptyLines);
    }
    if locked_periods.contains(&m.period_id) {
        return Err(PostError::PeriodLocked);
    }
    if !all_same_company(m.company_id, &m.lines) {
        return Err(PostError::CompanyMismatch);
    }
    if !all_lines_exclusive(&m.lines) {
        return Err(PostError::InvalidLineSign);
    }
    if !is_balanced(&m.lines)? {
        return Err(PostError::Unbalanced);
    }
    let mut posted = m.clone();
    posted.state = MoveState::Posted;
    Ok(posted)
}

/// Mirrors `Statera.Ledger.canMutateOrDelete` — strictly false once posted (`GoBD` immutability).
pub fn can_mutate_or_delete(m: &JournalMove) -> bool {
    m.state == MoveState::Draft
}

/// Mirrors `Statera.Ledger.reverseLines` — symmetric debit/credit swap preserving balance.
pub fn reverse_lines(lines: &[JournalLine]) -> Vec<JournalLine> {
    lines
        .iter()
        .map(|l| JournalLine {
            company_id: l.company_id,
            account_id: l.account_id,
            debit: l.credit,
            credit: l.debit,
            label: format!("REV: {}", l.label),
        })
        .collect()
}

/// Build a balanced draft reversal move from an existing posted move.
pub fn build_reversal_draft(new_id: u64, original: &JournalMove) -> Result<JournalMove, PostError> {
    if original.state != MoveState::Posted {
        return Err(PostError::NotDraft);
    }
    Ok(JournalMove {
        id: new_id,
        company_id: original.company_id,
        period_id: original.period_id,
        state: MoveState::Draft,
        reference: format!("REVERSAL OF #{} ({})", original.id, original.reference),
        lines: reverse_lines(&original.lines),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_balanced_move() -> JournalMove {
        JournalMove {
            id: 1,
            company_id: 1,
            period_id: 202_612,
            state: MoveState::Draft,
            reference: "INV-2026-0001".to_owned(),
            lines: vec![
                JournalLine {
                    company_id: 1,
                    account_id: 1200,
                    debit: 11_900,
                    credit: 0,
                    label: "Bank".to_owned(),
                },
                JournalLine {
                    company_id: 1,
                    account_id: 8400,
                    debit: 0,
                    credit: 10_000,
                    label: "Revenue 19%".to_owned(),
                },
                JournalLine {
                    company_id: 1,
                    account_id: 1776,
                    debit: 0,
                    credit: 1_900,
                    label: "USt 19%".to_owned(),
                },
            ],
        }
    }

    #[test]
    fn balanced_move_posts_and_locks() {
        let m = sample_balanced_move();
        let posted = post_move(&[], &m).expect("balanced move must post");
        assert_eq!(posted.state, MoveState::Posted);
        assert!(!can_mutate_or_delete(&posted));
    }

    #[test]
    fn unbalanced_move_is_rejected() {
        let mut m = sample_balanced_move();
        m.lines[0].debit = 11_899;
        assert_eq!(post_move(&[], &m), Err(PostError::Unbalanced));
    }

    #[test]
    fn cross_company_and_locked_period_rejected() {
        let mut m = sample_balanced_move();
        m.lines[1].company_id = 2;
        assert_eq!(post_move(&[], &m), Err(PostError::CompanyMismatch));

        let m2 = sample_balanced_move();
        assert_eq!(post_move(&[202_612], &m2), Err(PostError::PeriodLocked));
    }

    #[test]
    fn reversal_preserves_balance_and_posts() {
        let posted = post_move(&[], &sample_balanced_move()).expect("posts");
        let rev_draft = build_reversal_draft(2, &posted).expect("reversal draft");
        assert!(is_balanced(&rev_draft.lines).expect("sum ok"));
        let rev_posted = post_move(&[], &rev_draft).expect("reversal posts");
        assert_eq!(rev_posted.state, MoveState::Posted);
    }
}
