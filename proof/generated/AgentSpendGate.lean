/- AUTO-GENERATED from `specifications/agent_spend_gate.toml` by `scripts/lanyon_synth.py`.
   DO NOT EDIT BY HAND — verified byte-for-byte in `proof/check.sh` and CI.
   AgentGate Post-Quantum Delegation, Spend-Ceiling & Human Co-Sign Safety Kernel. -/

namespace Statera.Verified.AgentSpendGate

structure Parameters where
  max_auto_commit_minor : Nat
  allow_live_commit : Bool
  deriving Repr, DecidableEq

structure State where
  revoked : Bool
  company_allowed : Bool
  model_allowed : Bool
  mutates_locked_record : Bool
  simulate_only : Bool
  amount_minor : Nat
  human_cosigned : Bool
  deriving Repr, DecidableEq

def paramsValid (_p : Parameters) : Bool :=
  true

def stateValid (_u : State) : Bool :=
  true

def needsHumanCosign (p : Parameters) (u : State) : Bool :=
  (decide (u.amount_minor > p.max_auto_commit_minor) && (!(u.human_cosigned)))

def canCommitLive (p : Parameters) (u : State) : Bool :=
  ((!(u.revoked)) && u.company_allowed && u.model_allowed && (!(u.mutates_locked_record)) && (!(u.simulate_only)) && p.allow_live_commit && (decide (u.amount_minor <= p.max_auto_commit_minor) || u.human_cosigned))

theorem revoked_agent_never_commits (p : Parameters) (u : State) (hr : u.revoked = true) :
    canCommitLive p u = false := by
  simp [canCommitLive, hr]

#print axioms revoked_agent_never_commits

theorem locked_mutation_never_commits (p : Parameters) (u : State) (hl : u.mutates_locked_record = true) :
    canCommitLive p u = false := by
  simp [canCommitLive, hl]

#print axioms locked_mutation_never_commits

theorem simulate_mode_never_commits (p : Parameters) (u : State) (hs : u.simulate_only = true) :
    canCommitLive p u = false := by
  simp [canCommitLive, hs]

#print axioms simulate_mode_never_commits

theorem over_ceiling_without_cosign_denied (p : Parameters) (u : State) (hgt : u.amount_minor > p.max_auto_commit_minor) (hnc : u.human_cosigned = false) :
    canCommitLive p u = false := by
  simp [canCommitLive, hnc]
  intro _ _ _ _ _ _
  omega

#print axioms over_ceiling_without_cosign_denied

end Statera.Verified.AgentSpendGate
