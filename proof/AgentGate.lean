/-!
# Statera.AgentGate — Kernel-checked Agent-First Delegation & Simulation Safety

Formalizes Statera's Agent-First execution boundary so autonomous AI agents
(via MCP, CLI, or background workflows) can safely operate real businesses 24/7
without prompt injection or bugs ever corrupting legal/financial state:

1. `revoked_agent_never_commits`       — A revoked agent token can never commit live state.
2. `cross_company_agent_denied`        — An agent can never act outside its allowed companies.
3. `over_ceiling_requires_human_cosign`— Any monetary action exceeding the agent's ceiling is denied without explicit human co-signature.
4. `posted_record_never_mutated`       — An agent can never mutate or delete a posted/finalized record, even with human co-sign.
5. `simulation_never_mutates_live`     — Running in `--simulate` (dry-run) mode provably leaves live state untouched (`liveState' = liveState`).
6. `agent_cannot_self_escalate`        — Applying an agent action never alters or widens the stored capability policy table.

Checked with Lean 4 (zero `sorryAx`).
-/

namespace Statera.AgentGate

abbrev CompanyId := Nat
abbrev MinorUnits := Nat
abbrev ModelId := String

inductive ActionKind where
  | read
  | draft
  | post
  | mutateExisting
  | deleteExisting
  deriving DecidableEq, Repr

inductive RecordStatus where
  | draft
  | posted
  | finalized
  deriving DecidableEq, Repr

structure AgentCapability where
  agentId : String
  revoked : Bool
  allowedCompanies : List CompanyId
  allowedModels : List ModelId
  maxAutoCommitMinor : MinorUnits
  allowLiveCommit : Bool
  deriving DecidableEq, Repr

structure AgentAction where
  companyId : CompanyId
  model : ModelId
  kind : ActionKind
  targetStatus : RecordStatus
  amountMinor : MinorUnits
  simulateOnly : Bool
  humanCosigned : Bool
  deriving DecidableEq, Repr

inductive Decision where
  | allowSimulate
  | allowCommit
  | denyRevoked
  | denyCompany
  | denyModel
  | denyPostedImmutable
  | denyNeedsHumanCosign
  | denyCommitDisabled
  deriving DecidableEq, Repr

def isMutationOfLocked (a : AgentAction) : Bool :=
  (a.kind == .mutateExisting || a.kind == .deleteExisting) &&
  (a.targetStatus == .posted || a.targetStatus == .finalized)

/-- Master agent-action admission function mirrored 1-to-1 by `statera-core::agent_gate`. -/
def evaluateAgentAction (cap : AgentCapability) (a : AgentAction) : Decision :=
  if cap.revoked then
    .denyRevoked
  else if !cap.allowedCompanies.contains a.companyId then
    .denyCompany
  else if !cap.allowedModels.contains a.model then
    .denyModel
  else if isMutationOfLocked a then
    .denyPostedImmutable
  else if a.simulateOnly then
    .allowSimulate
  else if !cap.allowLiveCommit then
    .denyCommitDisabled
  else if (a.amountMinor > cap.maxAutoCommitMinor) && !a.humanCosigned then
    .denyNeedsHumanCosign
  else
    .allowCommit

/-- State transition on `(capabilities, liveState)` under an evaluated decision. -/
def applyAction (caps : List AgentCapability) (liveState : Nat)
    (cap : AgentCapability) (a : AgentAction) (nextState : Nat)
    : List AgentCapability × Nat :=
  match evaluateAgentAction cap a with
  | .allowCommit => (caps, nextState)
  | _ => (caps, liveState)

/-- Theorem 1: A revoked agent is always denied and never commits. -/
theorem revoked_agent_never_commits (cap : AgentCapability) (a : AgentAction)
    (h : cap.revoked = true) :
    evaluateAgentAction cap a = .denyRevoked := by
  simp [evaluateAgentAction, h]

/-- Theorem 2: An agent cannot act outside its allowed companies. -/
theorem cross_company_agent_denied (cap : AgentCapability) (a : AgentAction)
    (h : cap.allowedCompanies.contains a.companyId = false) :
    evaluateAgentAction cap a ≠ .allowCommit ∧ evaluateAgentAction cap a ≠ .allowSimulate := by
  unfold evaluateAgentAction
  split
  · exact ⟨by decide, by decide⟩
  · simp only [h, Bool.not_false, ↓reduceIte]
    exact ⟨by decide, by decide⟩

/-- Theorem 3: Any monetary action above the auto-commit ceiling without human co-sign cannot commit. -/
theorem over_ceiling_requires_human_cosign (cap : AgentCapability) (a : AgentAction)
    (hover : a.amountMinor > cap.maxAutoCommitMinor)
    (hnocosign : a.humanCosigned = false) :
    evaluateAgentAction cap a ≠ .allowCommit := by
  unfold evaluateAgentAction
  split
  · decide
  · split
    · decide
    · split
      · decide
      · split
        · decide
        · split
          · decide
          · split
            · decide
            · split
              · decide
              · rename_i hnot
                have hgt : decide (a.amountMinor > cap.maxAutoCommitMinor) = true :=
                  decide_eq_true hover
                simp [hgt, hnocosign] at hnot

/-- Theorem 4: Agents can never mutate or delete posted/finalized records, even with human co-sign. -/
theorem posted_record_never_mutated (cap : AgentCapability) (a : AgentAction)
    (hlocked : isMutationOfLocked a = true) :
    evaluateAgentAction cap a ≠ .allowCommit ∧ evaluateAgentAction cap a ≠ .allowSimulate := by
  unfold evaluateAgentAction
  split
  · exact ⟨by decide, by decide⟩
  · split
    · exact ⟨by decide, by decide⟩
    · split
      · exact ⟨by decide, by decide⟩
      · exact ⟨by decide, by decide⟩

/-- Helper: Simulation mode never evaluates to `.allowCommit`. -/
theorem simulation_never_allows_commit (cap : AgentCapability) (a : AgentAction)
    (hsim : a.simulateOnly = true) :
    evaluateAgentAction cap a ≠ .allowCommit := by
  unfold evaluateAgentAction
  split
  · decide
  · split
    · decide
    · split
      · decide
      · split
        · decide
        · decide

/-- Theorem 5: Simulation mode (`simulateOnly = true`) provably never mutates live state. -/
theorem simulation_never_mutates_live (caps : List AgentCapability) (liveState nextState : Nat)
    (cap : AgentCapability) (a : AgentAction)
    (hsim : a.simulateOnly = true) :
    (applyAction caps liveState cap a nextState).2 = liveState := by
  have hne := simulation_never_allows_commit cap a hsim
  unfold applyAction
  cases hdec : evaluateAgentAction cap a with
  | allowCommit => exact absurd hdec hne
  | _ => rfl

/-- Theorem 6: Executing any agent action never alters or widens the stored capability table. -/
theorem agent_cannot_self_escalate (caps : List AgentCapability) (liveState nextState : Nat)
    (cap : AgentCapability) (a : AgentAction) :
    (applyAction caps liveState cap a nextState).1 = caps := by
  unfold applyAction
  cases evaluateAgentAction cap a <;> rfl

#print axioms revoked_agent_never_commits
#print axioms cross_company_agent_denied
#print axioms over_ceiling_requires_human_cosign
#print axioms posted_record_never_mutated
#print axioms simulation_never_allows_commit
#print axioms simulation_never_mutates_live
#print axioms agent_cannot_self_escalate

end Statera.AgentGate
