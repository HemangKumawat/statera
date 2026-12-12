/- AUTO-GENERATED from `specifications/hgb_consolidation.toml` by `scripts/lanyon_synth.py`.
   DO NOT EDIT BY HAND — verified byte-for-byte in `proof/check.sh` and CI.
   German HGB Sec. 290 / Sec. 311 Multi-Entity Consolidation Control Gate (excludes minority associates). -/

namespace Statera.Verified.HgbConsolidation

structure Parameters where
  majority_bps : Nat
  associate_min_bps : Nat
  deriving Repr, DecidableEq

structure State where
  is_parent : Bool
  voting_share_bps : Nat
  has_control_agreement : Bool
  counterparty_controlled : Bool
  amount_minor : Nat
  deriving Repr, DecidableEq

def paramsValid (p : Parameters) : Bool :=
  decide (p.majority_bps = 5000) && decide (p.associate_min_bps = 2000)

def stateValid (u : State) : Bool :=
  decide (u.voting_share_bps <= 10000)

def isControlledSubsidiary (p : Parameters) (u : State) : Bool :=
  ((!(u.is_parent)) && (decide (u.voting_share_bps > p.majority_bps) || u.has_control_agreement))

def isAssociate (p : Parameters) (u : State) : Bool :=
  ((!(u.is_parent)) && decide (u.voting_share_bps <= p.majority_bps) && (!(u.has_control_agreement)) && decide (u.voting_share_bps >= p.associate_min_bps))

def isLineByLineConsolidated (p : Parameters) (u : State) : Bool :=
  (u.is_parent || (decide (u.voting_share_bps > p.majority_bps) || u.has_control_agreement))

def canEliminateIntercompany (p : Parameters) (u : State) : Bool :=
  (decide (u.amount_minor > 0) && ((u.is_parent || (decide (u.voting_share_bps > p.majority_bps) || u.has_control_agreement)) && u.counterparty_controlled))

theorem minority_29pct_never_consolidated (cp : Bool) (amt : Nat) :
    isLineByLineConsolidated { majority_bps := 5000, associate_min_bps := 2000 } { is_parent := false, voting_share_bps := 2900, has_control_agreement := false, counterparty_controlled := cp, amount_minor := amt } = false := by
  simp [isLineByLineConsolidated]

#print axioms minority_29pct_never_consolidated

theorem minority_29pct_is_associate (cp : Bool) (amt : Nat) :
    isAssociate { majority_bps := 5000, associate_min_bps := 2000 } { is_parent := false, voting_share_bps := 2900, has_control_agreement := false, counterparty_controlled := cp, amount_minor := amt } = true := by
  simp [isAssociate]

#print axioms minority_29pct_is_associate

theorem zero_amount_never_eliminated (p : Parameters) (u : State) (hz : u.amount_minor = 0) :
    canEliminateIntercompany p u = false := by
  simp [canEliminateIntercompany, hz]

#print axioms zero_amount_never_eliminated

theorem uncontrolled_counterparty_never_eliminated (p : Parameters) (u : State) (hc : u.counterparty_controlled = false) :
    canEliminateIntercompany p u = false := by
  simp [canEliminateIntercompany, hc]

#print axioms uncontrolled_counterparty_never_eliminated

end Statera.Verified.HgbConsolidation
