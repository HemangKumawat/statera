/- AUTO-GENERATED from `specifications/voucher_liability.toml` by `scripts/lanyon_synth.py`.
   DO NOT EDIT BY HAND — verified byte-for-byte in `proof/check.sh` and CI.
   Hospitality Gift Voucher Deferred-Liability Conservation (SKR03 1718 Mehrzweckgutschein). -/

namespace Statera.Verified.VoucherLiability

structure Parameters where
  amount_minor : Nat
  deriving Repr, DecidableEq

structure State where
  balance_minor : Nat
  deriving Repr, DecidableEq

def paramsValid (_p : Parameters) : Bool :=
  true

def stateValid (_u : State) : Bool :=
  true

def canIssue (p : Parameters) (_u : State) : Bool :=
  decide (p.amount_minor > 0)

def canRedeem (p : Parameters) (u : State) : Bool :=
  (decide (p.amount_minor > 0) && decide (p.amount_minor <= u.balance_minor))

def redeemBalance (p : Parameters) (u : State) : Nat :=
  (if (decide (p.amount_minor > 0) && decide (p.amount_minor <= u.balance_minor)) then (u.balance_minor - p.amount_minor) else u.balance_minor)

theorem zero_issue_rejected (u : State) :
    canIssue { amount_minor := 0 } u = false := by
  simp [canIssue]

#print axioms zero_issue_rejected

theorem over_redeem_rejected (p : Parameters) (u : State) (h : p.amount_minor > u.balance_minor) :
    canRedeem p u = false := by
  simp [canRedeem]
  omega

#print axioms over_redeem_rejected

theorem redeem_conserves_liability (p : Parameters) (u : State) (h : canRedeem p u = true) :
    redeemBalance p u + p.amount_minor = u.balance_minor := by
  simp only [canRedeem, Bool.and_eq_true, decide_eq_true_eq] at h
  simp only [redeemBalance, Bool.and_eq_true, decide_eq_true_eq]
  split
  · omega
  · omega

#print axioms redeem_conserves_liability

theorem rejected_redeem_preserves_balance (p : Parameters) (u : State) (h : canRedeem p u = false) :
    redeemBalance p u = u.balance_minor := by
  simp [redeemBalance, canRedeem] at h ⊢
  intro h1 h2
  have := h h1
  omega

#print axioms rejected_redeem_preserves_balance

end Statera.Verified.VoucherLiability
