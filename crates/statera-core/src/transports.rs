//! Pure Lean-4-mirrored decision kernel for Phase 1 Live Transports, Signed Payment Webhooks
//! (Stripe / Mollie), Durable Outbox Dispatch, and Persistent Workflow DAG execution.
//!
//! Mirrors `proof/TransportsAndPayments.lean` 1-to-1.

use serde::{Deserialize, Serialize};

use crate::MinorUnits;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PaymentProvider {
    Stripe,
    Mollie,
}

impl PaymentProvider {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Stripe => "stripe",
            Self::Mollie => "mollie",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PaymentEventKind {
    Capture,
    Refund,
    Dispute,
}

impl PaymentEventKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Capture => "capture",
            Self::Refund => "refund",
            Self::Dispute => "dispute",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PaymentWebhookDecision {
    Posted,
    DuplicateNoop,
    RejectedSignature,
    RejectedInvalidAmount,
}

impl PaymentWebhookDecision {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Posted => "posted",
            Self::DuplicateNoop => "duplicate_noop",
            Self::RejectedSignature => "rejected_signature",
            Self::RejectedInvalidAmount => "rejected_invalid_amount",
        }
    }
}

/// Evaluate a payment webhook against signature validity, seen event set, and amount bounds.
/// Mirrors `Statera.TransportsAndPayments.applyPaymentWebhook`.
pub fn evaluate_payment_webhook(
    signature_valid: bool,
    already_seen: bool,
    kind: PaymentEventKind,
    gross_minor: MinorUnits,
    fee_minor: MinorUnits,
) -> PaymentWebhookDecision {
    if !signature_valid {
        PaymentWebhookDecision::RejectedSignature
    } else if already_seen {
        PaymentWebhookDecision::DuplicateNoop
    } else if gross_minor == 0 || (kind == PaymentEventKind::Capture && fee_minor > gross_minor) {
        PaymentWebhookDecision::RejectedInvalidAmount
    } else {
        PaymentWebhookDecision::Posted
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OutboxDecision {
    DispatchNow,
    CancelledAnswered,
    BlockedDnd,
    DeadLetter,
}

impl OutboxDecision {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::DispatchNow => "dispatch_now",
            Self::CancelledAnswered => "cancelled_answered",
            Self::BlockedDnd => "blocked_dnd",
            Self::DeadLetter => "dead_letter",
        }
    }
}

/// Decide whether a queued outbox job should dispatch now, retire as answered, block on DND, or dead-letter.
/// Mirrors `Statera.TransportsAndPayments.decideOutboxDispatch`.
pub const fn decide_outbox_dispatch(
    thread_answered: bool,
    contact_dnd: bool,
    attempts: u32,
    max_attempts: u32,
) -> OutboxDecision {
    if thread_answered {
        OutboxDecision::CancelledAnswered
    } else if contact_dnd {
        OutboxDecision::BlockedDnd
    } else if attempts >= max_attempts {
        OutboxDecision::DeadLetter
    } else {
        OutboxDecision::DispatchNow
    }
}

/// Bounded exponential retry backoff (`min(base_secs * 2^min(attempts, 10), cap_secs)`).
/// Mirrors `Statera.TransportsAndPayments.computeBackoffSecs`.
pub const fn compute_backoff_secs(base_secs: u64, attempts: u32, cap_secs: u64) -> u64 {
    let shift = if attempts > 10 { 10 } else { attempts };
    let mult = 1_u64 << shift;
    let raw = base_secs.saturating_mul(mult);
    if raw < cap_secs { raw } else { cap_secs }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DagStepDecision {
    ExecuteNode,
    HaltedStepLimit,
    CancelledDnd,
    CancelledAnswered,
}

impl DagStepDecision {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::ExecuteNode => "execute_node",
            Self::HaltedStepLimit => "halted_step_limit",
            Self::CancelledDnd => "cancelled_dnd",
            Self::CancelledAnswered => "cancelled_answered",
        }
    }
}

/// Evaluate whether a persistent workflow DAG enrollment may execute its next node.
/// Mirrors `Statera.TransportsAndPayments.decideDagStep`.
pub const fn decide_dag_step(
    contact_dnd: bool,
    thread_answered: bool,
    step_count: u32,
    max_steps: u32,
) -> DagStepDecision {
    if contact_dnd {
        DagStepDecision::CancelledDnd
    } else if thread_answered {
        DagStepDecision::CancelledAnswered
    } else if step_count >= max_steps {
        DagStepDecision::HaltedStepLimit
    } else {
        DagStepDecision::ExecuteNode
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn payment_webhook_and_outbox_invariants_match_lean() {
        assert_eq!(
            evaluate_payment_webhook(false, false, PaymentEventKind::Capture, 10_000, 290),
            PaymentWebhookDecision::RejectedSignature
        );
        assert_eq!(
            evaluate_payment_webhook(true, true, PaymentEventKind::Capture, 10_000, 290),
            PaymentWebhookDecision::DuplicateNoop
        );
        assert_eq!(
            evaluate_payment_webhook(true, false, PaymentEventKind::Capture, 10_000, 12_000),
            PaymentWebhookDecision::RejectedInvalidAmount
        );
        assert_eq!(
            evaluate_payment_webhook(true, false, PaymentEventKind::Capture, 10_000, 290),
            PaymentWebhookDecision::Posted
        );
        assert_eq!(decide_outbox_dispatch(true, false, 0, 5), OutboxDecision::CancelledAnswered);
        assert_eq!(decide_outbox_dispatch(false, true, 0, 5), OutboxDecision::BlockedDnd);
        assert_eq!(decide_outbox_dispatch(false, false, 5, 5), OutboxDecision::DeadLetter);
        assert_eq!(decide_outbox_dispatch(false, false, 2, 5), OutboxDecision::DispatchNow);
        assert!(compute_backoff_secs(15, 99, 3600) <= 3600);
        assert_eq!(decide_dag_step(true, false, 0, 64), DagStepDecision::CancelledDnd);
        assert_eq!(decide_dag_step(false, true, 0, 64), DagStepDecision::CancelledAnswered);
        assert_eq!(decide_dag_step(false, false, 64, 64), DagStepDecision::HaltedStepLimit);
        assert_eq!(decide_dag_step(false, false, 3, 64), DagStepDecision::ExecuteNode);
    }
}
