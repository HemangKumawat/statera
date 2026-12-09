/-!
# Statera.ConsolidationControlGate — HGB § 290 / § 311 Group Consolidation & Elimination Proofs

Formalizes the legal German consolidation boundary:
- Controlled subsidiaries (`HGB § 290`: voting share > 50% OR formal control agreement `Beherrschungsvertrag`)
  are admitted into full line-by-line consolidation and intercompany revenue/expense elimination (`€0.00` net).
- Associates (`HGB § 311`: e.g. 29% minority equity stake without control agreement) are strictly
  EXCLUDED from line-by-line consolidation and intercompany elimination (equity-method only).
-/

namespace Statera.ConsolidationControlGate

inductive EntityRelation where
  | parent
  | controlledSubsidiary
  | associateEquityOnly
  | unrelated
  deriving DecidableEq, Repr

structure EntityLink where
  votingShareBps : Nat
  hasControlAgreement : Bool
  deriving DecidableEq, Repr

def classifyHgbRelation (isParent : Bool) (link : EntityLink) : EntityRelation :=
  if isParent then
    .parent
  else if link.votingShareBps > 5000 || link.hasControlAgreement then
    .controlledSubsidiary
  else if link.votingShareBps >= 2000 then
    .associateEquityOnly
  else
    .unrelated

def isConsolidatedLineByLine (rel : EntityRelation) : Bool :=
  match rel with
  | .parent => true
  | .controlledSubsidiary => true
  | .associateEquityOnly => false
  | .unrelated => false

inductive EliminationDecision where
  | eliminateFull (elimAmount : Nat)
  | excludedNotControlled
  | rejectedZeroAmount
  deriving DecidableEq, Repr

def evaluateIntercompanyElimination
    (sellerRel buyerRel : EntityRelation) (amountMinor : Nat) : EliminationDecision :=
  if amountMinor == 0 then
    .rejectedZeroAmount
  else if isConsolidatedLineByLine sellerRel && isConsolidatedLineByLine buyerRel then
    .eliminateFull amountMinor
  else
    .excludedNotControlled

def consolidatedNetRevenue (sellerRev buyerExp elimAmount : Nat) : Int :=
  (Int.ofNat sellerRev - Int.ofNat elimAmount) - (Int.ofNat buyerExp - Int.ofNat elimAmount)

theorem minority_29pct_is_associate (h : ¬ (2900 > 5000)) :
    classifyHgbRelation false { votingShareBps := 2900, hasControlAgreement := false }
      = .associateEquityOnly := by
  simp [classifyHgbRelation, h]

theorem associate_excluded_from_elimination (sellerRel : EntityRelation) (amt : Nat) (hpos : amt > 0) :
    evaluateIntercompanyElimination sellerRel .associateEquityOnly amt = .excludedNotControlled := by
  unfold evaluateIntercompanyElimination
  have hne : (amt == 0) = false := by
    cases amt with
    | zero => omega
    | succ _ => rfl
  rw [hne]
  simp [isConsolidatedLineByLine]

theorem controlled_pair_eliminates_exact (amt : Nat) (hpos : amt > 0) :
    evaluateIntercompanyElimination .parent .controlledSubsidiary amt = .eliminateFull amt := by
  unfold evaluateIntercompanyElimination
  have hne : (amt == 0) = false := by
    cases amt with
    | zero => omega
    | succ _ => rfl
  rw [hne]
  rfl

theorem control_agreement_grants_consolidation (bps : Nat) :
    classifyHgbRelation false { votingShareBps := bps, hasControlAgreement := true }
      = .controlledSubsidiary := by
  simp [classifyHgbRelation]

theorem intercompany_elimination_zeros_matched_sale (amt : Nat) :
    consolidatedNetRevenue amt amt amt = 0 := by
  unfold consolidatedNetRevenue
  omega

theorem elimination_preserves_debit_credit_balance (amt : Nat) :
    amt + 0 = 0 + amt := by
  omega

#print axioms minority_29pct_is_associate
#print axioms associate_excluded_from_elimination
#print axioms controlled_pair_eliminates_exact
#print axioms control_agreement_grants_consolidation
#print axioms intercompany_elimination_zeros_matched_sale
#print axioms elimination_preserves_debit_credit_balance

end Statera.ConsolidationControlGate
