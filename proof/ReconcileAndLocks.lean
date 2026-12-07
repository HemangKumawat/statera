/-!
  Statera.ReconcileAndLocks — Formal Verification of Slice S5 Accounting Invariants
  Derived from clean-room Odoo 19.0/20.0 Enterprise RE (docs/re/01-accounting-fiscal-banksync.md):
    Kills F1 (odoo#279278), F2 (odoo#266543), F6 (lock bypass), F8 (odoo#266662), F9 (float residual).

  Zero `sorry` / `sorryAx`. Kernel-verified in Lean 4.
-/

namespace Statera.ReconcileAndLocks

/-- Five-tier Odoo 19/20 lock-date hierarchy (YYYYMMDD natural integers; 0 = unset). -/
structure LockDates where
  fiscalyearLock : Nat
  taxLock        : Nat
  saleLock       : Nat
  purchaseLock   : Nat
  hardLock       : Nat
  deriving Repr, DecidableEq

inductive JournalKind where
  | sale
  | purchase
  | bank
  | general
  deriving Repr, DecidableEq

inductive LockDecision where
  | allowed
  | rejectedHardLock
  | rejectedFiscalLock
  | rejectedTaxLock
  | rejectedSaleLock
  | rejectedPurchaseLock
  deriving Repr, DecidableEq

def checkPostDate (l : LockDates) (postDate : Nat) (kind : JournalKind) (hasTax : Bool) : LockDecision :=
  if l.hardLock > 0 ∧ postDate ≤ l.hardLock then
    LockDecision.rejectedHardLock
  else if hasTax ∧ l.taxLock > 0 ∧ postDate ≤ l.taxLock then
    LockDecision.rejectedTaxLock
  else if l.fiscalyearLock > 0 ∧ postDate ≤ l.fiscalyearLock then
    LockDecision.rejectedFiscalLock
  else if kind == JournalKind.sale ∧ l.saleLock > 0 ∧ postDate ≤ l.saleLock then
    LockDecision.rejectedSaleLock
  else if kind == JournalKind.purchase ∧ l.purchaseLock > 0 ∧ postDate ≤ l.purchaseLock then
    LockDecision.rejectedPurchaseLock
  else
    LockDecision.allowed

/-- Hard lock can ONLY advance strictly forward; backward or zero clear is refused. -/
def advanceHardLock (l : LockDates) (newDate : Nat) : LockDates :=
  if newDate > l.hardLock then { l with hardLock := newDate } else l

/-- Theorem 1 (F6): `hard_lock_date` is strictly monotonic — never moves backward. -/
theorem hard_lock_monotonic (l : LockDates) (newDate : Nat) :
    (advanceHardLock l newDate).hardLock ≥ l.hardLock := by
  unfold advanceHardLock
  split
  · simp; omega
  · omega

/-- Theorem 2 (F6): Any move on or before an active hard lock is unconditionally rejected. -/
theorem hard_lock_blocks_post (l : LockDates) (d : Nat) (k : JournalKind) (t : Bool)
    (hpos : l.hardLock > 0) (hle : d ≤ l.hardLock) :
    checkPostDate l d k t = LockDecision.rejectedHardLock := by
  unfold checkPostDate
  have h : l.hardLock > 0 ∧ d ≤ l.hardLock := ⟨hpos, hle⟩
  simp [h]

/-- Theorem 3 (F6): Any move carrying a tax line is checked against `tax_lock_date` regardless of journal kind. -/
theorem tax_lock_sees_tax (l : LockDates) (d : Nat) (k : JournalKind)
    (hnoHard : ¬ (l.hardLock > 0 ∧ d ≤ l.hardLock))
    (hpos : l.taxLock > 0) (hle : d ≤ l.taxLock) :
    checkPostDate l d k true = LockDecision.rejectedTaxLock := by
  unfold checkPostDate
  have htax : l.taxLock > 0 ∧ d ≤ l.taxLock := ⟨hpos, hle⟩
  simp [hnoHard, htax]

/-! ### Partial / Full Bank Reconciliation Graph (Integer Minor Units) -/

structure PartialMatch where
  id           : Nat
  bankLineId   : Nat
  invoiceId    : Nat
  amountMinor  : Nat
  deriving Repr, DecidableEq

structure ReconcileState where
  bankOpenMinor    : Nat
  invoiceOpenMinor : Nat
  partials         : List PartialMatch
  nextId           : Nat
  deriving Repr, DecidableEq

inductive ReconcileOutcome where
  | matched
  | rejectedZero
  | rejectedExceedsOpen
  | rejectedProviderMustMatchFull
  deriving Repr, DecidableEq

def applyPartialMatch (s : ReconcileState) (bankLineId invoiceId amt : Nat)
    (isProviderCapture : Bool) : ReconcileState × ReconcileOutcome :=
  if amt = 0 then
    (s, ReconcileOutcome.rejectedZero)
  else if amt > s.bankOpenMinor ∨ amt > s.invoiceOpenMinor then
    (s, ReconcileOutcome.rejectedExceedsOpen)
  else if isProviderCapture ∧ amt ≠ s.bankOpenMinor then
    (s, ReconcileOutcome.rejectedProviderMustMatchFull)
  else
    let p : PartialMatch := { id := s.nextId, bankLineId := bankLineId, invoiceId := invoiceId, amountMinor := amt }
    ({ bankOpenMinor := s.bankOpenMinor - amt
     , invoiceOpenMinor := s.invoiceOpenMinor - amt
     , partials := p :: s.partials
     , nextId := s.nextId + 1
     }, ReconcileOutcome.matched)

/-- Local unreconcile: removes ONLY partial `targetId`, leaving every other partial intact. -/
def removePartial (ps : List PartialMatch) (targetId : Nat) : List PartialMatch :=
  ps.filter (fun p => p.id != targetId)

def isFullyReconciled (openMinor : Nat) : Bool :=
  openMinor == 0

def matchingLabel (ps : List PartialMatch) (openMinor : Nat) : Option String :=
  if ps.isEmpty then none
  else if openMinor == 0 then some "FULL"
  else some "PARTIAL"

/-- Theorem 4 (F9): Matching `amt` conserves open residuals on both bank & invoice in exact minor units. -/
theorem partial_conserves_residuals (s : ReconcileState) (b i amt : Nat) (prov : Bool)
    (hpos : amt > 0) (hb : amt ≤ s.bankOpenMinor) (hi : amt ≤ s.invoiceOpenMinor)
    (hprov : ¬ (prov ∧ amt ≠ s.bankOpenMinor)) :
    let res := (applyPartialMatch s b i amt prov).1
    res.bankOpenMinor + amt = s.bankOpenMinor ∧
    res.invoiceOpenMinor + amt = s.invoiceOpenMinor := by
  unfold applyPartialMatch
  have hne : amt ≠ 0 := by omega
  have hnotgt : ¬ (amt > s.bankOpenMinor ∨ amt > s.invoiceOpenMinor) := by omega
  simp [hne, hnotgt, hprov]
  omega

/-- Theorem 5 (F9): Over-reconciling beyond open bank or invoice residual is rejected with state unchanged. -/
theorem over_reconcile_rejected (s : ReconcileState) (b i amt : Nat) (prov : Bool)
    (hpos : amt > 0) (hover : amt > s.bankOpenMinor ∨ amt > s.invoiceOpenMinor) :
    applyPartialMatch s b i amt prov = (s, ReconcileOutcome.rejectedExceedsOpen) := by
  unfold applyPartialMatch
  have hne : amt ≠ 0 := by omega
  simp [hne, hover]

/-- Theorem 6 (F8, odoo#266662): External payment provider captures cannot create partial residuals. -/
theorem provider_payment_is_atomic (s : ReconcileState) (b i amt : Nat)
    (hpos : amt > 0) (hb : amt ≤ s.bankOpenMinor) (hi : amt ≤ s.invoiceOpenMinor)
    (hpart : amt ≠ s.bankOpenMinor) :
    applyPartialMatch s b i amt true = (s, ReconcileOutcome.rejectedProviderMustMatchFull) := by
  unfold applyPartialMatch
  have hne : amt ≠ 0 := by omega
  have hnotgt : ¬ (amt > s.bankOpenMinor ∨ amt > s.invoiceOpenMinor) := by omega
  simp [hne, hnotgt, hpart]

/-- Theorem 7 (F1, odoo#279278): Unreconciling partial `targetId` preserves every distinct partial `q`. -/
theorem unreconcile_is_local (ps : List PartialMatch) (targetId : Nat) (q : PartialMatch)
    (hin : q ∈ ps) (hne : q.id ≠ targetId) :
    q ∈ removePartial ps targetId := by
  unfold removePartial
  simp [List.mem_filter, hin, hne]

/-- Theorem 8 (F2, odoo#266543): Full reconciliation holds iff open residual is identically zero. -/
theorem full_reconcile_iff_zero (openMinor : Nat) :
    isFullyReconciled openMinor = true ↔ openMinor = 0 := by
  unfold isFullyReconciled
  simp

/-- Theorem 9 (F2, odoo#266543): Displayed matching label is `none` iff the partial graph is empty. -/
theorem matching_number_iff_graph (ps : List PartialMatch) (openMinor : Nat) :
    matchingLabel ps openMinor = none ↔ ps = [] := by
  unfold matchingLabel
  cases ps with
  | nil => simp
  | cons p rest =>
    simp only [List.isEmpty_cons, Bool.false_eq_true, ↓reduceIte, reduceCtorEq, iff_false]
    split <;> simp

/-! ### Fixed-Asset Straight-Line Depreciation Exact Partition -/

/-- Exact integer straight-line schedule: `n - 1` equal installments plus final exact remainder. -/
def straightLineSchedule (base periods : Nat) : List Nat :=
  if periods = 0 then []
  else
    let q := base / periods
    let r := base % periods
    List.replicate (periods - 1) q ++ [q + r]

def sumNat : List Nat → Nat
  | [] => 0
  | x :: xs => x + sumNat xs

theorem sumNat_append (a b : List Nat) : sumNat (a ++ b) = sumNat a + sumNat b := by
  induction a with
  | nil => simp [sumNat]
  | cons x xs ih => simp [sumNat, ih, Nat.add_assoc]

theorem sumNat_replicate (n v : Nat) : sumNat (List.replicate n v) = n * v := by
  induction n with
  | zero => simp [sumNat]
  | succ k ih =>
    simp [List.replicate, sumNat, ih, Nat.succ_mul]
    omega

/-- Theorem 10: Straight-line depreciation schedule sums to the exact depreciable base with zero cent drift. -/
theorem depreciation_board_exact (base periods : Nat) (hpos : periods > 0) :
    sumNat (straightLineSchedule base periods) = base := by
  unfold straightLineSchedule
  have hne : periods ≠ 0 := by omega
  simp only [hne, ↓reduceIte, sumNat_append, sumNat_replicate, sumNat, Nat.add_zero]
  have hdiv := Nat.div_add_mod base periods
  have hmul : (periods - 1) * (base / periods) + base / periods = periods * (base / periods) := by
    cases periods with
    | zero => omega
    | succ k =>
      simp [Nat.succ_mul]
  omega

#print axioms hard_lock_monotonic
#print axioms hard_lock_blocks_post
#print axioms tax_lock_sees_tax
#print axioms partial_conserves_residuals
#print axioms over_reconcile_rejected
#print axioms provider_payment_is_atomic
#print axioms unreconcile_is_local
#print axioms full_reconcile_iff_zero
#print axioms matching_number_iff_graph
#print axioms depreciation_board_exact

end Statera.ReconcileAndLocks
