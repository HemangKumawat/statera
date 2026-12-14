//! Agent-First delegation gate mirroring `proof/AgentGate.lean` 1-to-1.

use serde::{Deserialize, Serialize};

use crate::{CompanyId, MinorUnits};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ActionKind {
    Read,
    Draft,
    Post,
    MutateExisting,
    DeleteExisting,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RecordStatus {
    Draft,
    Posted,
    Finalized,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentCapability {
    pub agent_id: String,
    pub revoked: bool,
    pub allowed_companies: Vec<CompanyId>,
    pub allowed_models: Vec<String>,
    pub max_auto_commit_minor: MinorUnits,
    pub allow_live_commit: bool,
    #[serde(default)]
    pub effective_role: Option<crate::banking::Role>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentAction {
    pub company_id: CompanyId,
    pub model: String,
    pub kind: ActionKind,
    pub target_status: RecordStatus,
    pub amount_minor: MinorUnits,
    pub simulate_only: bool,
    pub human_cosigned: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Decision {
    AllowSimulate,
    AllowCommit,
    DenyRevoked,
    DenyCompany,
    DenyModel,
    DenyPostedImmutable,
    DenyNeedsHumanCosign,
    DenyCommitDisabled,
}

pub fn is_mutation_of_locked(a: &AgentAction) -> bool {
    matches!(a.kind, ActionKind::MutateExisting | ActionKind::DeleteExisting)
        && matches!(a.target_status, RecordStatus::Posted | RecordStatus::Finalized)
}

/// Mirrors `Statera.AgentGate.evaluateAgentAction` & delegates spend/commit invariants to
/// Lanyon-synthesized `verified_kernels::agent_spend_gate`.
pub fn evaluate_agent_action(cap: &AgentCapability, a: &AgentAction) -> Decision {
    let company_allowed = cap.allowed_companies.contains(&a.company_id);
    let model_allowed = cap.allowed_models.iter().any(|m| m == &a.model);
    let locked_mut = is_mutation_of_locked(a);
    let p = crate::verified_kernels::agent_spend_gate::Parameters {
        max_auto_commit_minor: cap.max_auto_commit_minor,
        allow_live_commit: cap.allow_live_commit,
    };
    let u = crate::verified_kernels::agent_spend_gate::State {
        revoked: cap.revoked,
        company_allowed,
        model_allowed,
        mutates_locked_record: locked_mut,
        simulate_only: a.simulate_only,
        amount_minor: a.amount_minor,
        human_cosigned: a.human_cosigned,
    };
    if cap.revoked {
        return Decision::DenyRevoked;
    }
    if !company_allowed {
        return Decision::DenyCompany;
    }
    if !model_allowed {
        return Decision::DenyModel;
    }
    if locked_mut {
        return Decision::DenyPostedImmutable;
    }
    if a.simulate_only {
        return Decision::AllowSimulate;
    }
    if !cap.allow_live_commit {
        return Decision::DenyCommitDisabled;
    }
    if crate::verified_kernels::agent_spend_gate::needs_human_cosign(&p, &u) {
        return Decision::DenyNeedsHumanCosign;
    }
    debug_assert!(crate::verified_kernels::agent_spend_gate::can_commit_live(&p, &u));
    Decision::AllowCommit
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cap() -> AgentCapability {
        AgentCapability {
            agent_id: "agt-bookkeeper".to_owned(),
            revoked: false,
            allowed_companies: vec![1],
            allowed_models: vec!["ledger.move".to_owned(), "stock.move".to_owned()],
            max_auto_commit_minor: 50_000,
            allow_live_commit: true,
            effective_role: None,
        }
    }

    #[test]
    fn enforces_ceiling_cosign_simulate_and_immutability() {
        let c = cap();
        let over = AgentAction {
            company_id: 1,
            model: "ledger.move".to_owned(),
            kind: ActionKind::Post,
            target_status: RecordStatus::Draft,
            amount_minor: 75_000,
            simulate_only: false,
            human_cosigned: false,
        };
        assert_eq!(
            evaluate_agent_action(&c, &over),
            Decision::DenyNeedsHumanCosign
        );

        let sim = AgentAction {
            simulate_only: true,
            ..over.clone()
        };
        assert_eq!(evaluate_agent_action(&c, &sim), Decision::AllowSimulate);

        let cosigned = AgentAction {
            human_cosigned: true,
            ..over
        };
        assert_eq!(evaluate_agent_action(&c, &cosigned), Decision::AllowCommit);

        let tamper = AgentAction {
            company_id: 1,
            model: "ledger.move".to_owned(),
            kind: ActionKind::DeleteExisting,
            target_status: RecordStatus::Posted,
            amount_minor: 0,
            simulate_only: false,
            human_cosigned: true,
        };
        assert_eq!(
            evaluate_agent_action(&c, &tamper),
            Decision::DenyPostedImmutable
        );
    }
}
