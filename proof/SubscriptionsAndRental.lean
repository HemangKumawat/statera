/-!
  Statera.SubscriptionsAndRental — Formal Verification of Slice S5 Operations Invariants
  Derived from clean-room Odoo 19.0/20.0 Enterprise RE (docs/re/03-studio-subs-payroll-ai.md):
    Subscriptions proration & collection locks, SEPA Direct Debit gate,
    Half-open physical asset/venue reservation disjointness, sticky SLA failure,
    and frozen payroll contract dates.

  Zero `sorry` / `sorryAx`. Kernel-verified in Lean 4.
-/

namespace Statera.SubscriptionsAndRental

/-! ### Subscriptions, Proration & Collection Locks -/

inductive ProductKind where
  | service
  | goods
  deriving Repr, DecidableEq

inductive LockState where
  | clear
  | unknown
  | failed
  deriving Repr, DecidableEq

/-- Integer proration: goods lines are NEVER prorated; service lines prorate `floor(full * remaining / period)`. -/
def prorateMinor (kind : ProductKind) (fullMinor remainingDays periodDays : Nat) : Nat :=
  match kind with
  | ProductKind.goods => fullMinor
  | ProductKind.service =>
    if periodDays = 0 then fullMinor
    else if remainingDays ≥ periodDays then fullMinor
    else (fullMinor * remainingDays) / periodDays

/-- Theorem 1: Prorated service amount never exceeds the full period price. -/
theorem proration_bounded (full remaining period : Nat) (hpos : period > 0) (hle : remaining ≤ period) :
    prorateMinor ProductKind.service full remaining period ≤ full := by
  unfold prorateMinor
  have hne : period ≠ 0 := by omega
  simp only [hne, ↓reduceIte]
  split
  · exact Nat.le_refl full
  · have h1 : full * remaining ≤ full * period := Nat.mul_le_mul_left full hle
    have h2 : (full * remaining) / period ≤ (full * period) / period := Nat.div_le_div_right h1
    rw [Nat.mul_div_cancel full hpos] at h2
    exact h2

/-- Theorem 2: Physical goods lines are never prorated. -/
theorem proration_goods_untouched (full remaining period : Nat) :
    prorateMinor ProductKind.goods full remaining period = full := by
  rfl

inductive BillOutcome where
  | billed
  | blockedUnknownLock
  | alreadyBilledNoop
  | rejectedInactive
  deriving Repr, DecidableEq

structure SubContract where
  active          : Bool
  lock            : LockState
  billedPeriods   : List Nat
  deriving Repr, DecidableEq

def billPeriod (c : SubContract) (period : Nat) : SubContract × BillOutcome :=
  if !c.active then
    (c, BillOutcome.rejectedInactive)
  else if c.lock == LockState.unknown then
    (c, BillOutcome.blockedUnknownLock)
  else if period ∈ c.billedPeriods then
    (c, BillOutcome.alreadyBilledNoop)
  else
    ({ c with billedPeriods := period :: c.billedPeriods }, BillOutcome.billed)

/-- Theorem 3: An `unknown` payment-collection lock makes the billing scheduler a strict no-op. -/
theorem collection_unknown_blocks_scheduler (c : SubContract) (period : Nat)
    (hact : c.active = true) (hunk : c.lock = LockState.unknown) :
    billPeriod c period = (c, BillOutcome.blockedUnknownLock) := by
  unfold billPeriod
  simp [hact, hunk]

/-- Theorem 4: Billing the same `(contract, period)` twice is strictly idempotent. -/
theorem period_invoice_idempotent (c : SubContract) (period : Nat)
    (hact : c.active = true) (hclear : c.lock ≠ LockState.unknown) :
    let (c1, _) := billPeriod c period
    billPeriod c1 period = (c1, BillOutcome.alreadyBilledNoop) := by
  unfold billPeriod
  have hnotunk : (c.lock == LockState.unknown) = false := by
    cases h : c.lock <;> simp_all
  by_cases hmem : period ∈ c.billedPeriods
  · simp [hact, hnotunk, hmem]
  · simp [hact, hnotunk, hmem]

/-- Theorem 5: SEPA `pain.008` Direct Debit requires an active mandate AND EUR currency. -/
def admitSepaDirectDebit (mandateActive isEur : Bool) : Bool :=
  mandateActive && isEur

theorem sepa_requires_mandate_and_eur (m e : Bool) :
    admitSepaDirectDebit m e = true ↔ (m = true ∧ e = true) := by
  unfold admitSepaDirectDebit
  cases m <;> cases e <;> simp

/-! ### Half-Open Physical Asset / Venue / Equipment Reservations `[startMs, endMs)` -/

structure Reservation where
  companyId : Nat
  assetId   : Nat
  startMs   : Nat
  endMs     : Nat
  deriving Repr, DecidableEq

def halfOpenOverlap (a b : Reservation) : Bool :=
  a.companyId == b.companyId &&
  a.assetId == b.assetId &&
  a.startMs < b.endMs &&
  a.endMs > b.startMs

inductive BookOutcome where
  | confirmed
  | rejectedInvalidRange
  | rejectedOverlap
  deriving Repr, DecidableEq

def confirmReservation (existing : List Reservation) (r : Reservation) : List Reservation × BookOutcome :=
  if r.endMs ≤ r.startMs then
    (existing, BookOutcome.rejectedInvalidRange)
  else if existing.any (fun e => halfOpenOverlap e r) then
    (existing, BookOutcome.rejectedOverlap)
  else
    (r :: existing, BookOutcome.confirmed)

/-- Theorem 6: Zero or reversed reservation intervals (`endMs ≤ startMs`) are rejected. -/
theorem invalid_interval_rejected (existing : List Reservation) (r : Reservation)
    (hbad : r.endMs ≤ r.startMs) :
    confirmReservation existing r = (existing, BookOutcome.rejectedInvalidRange) := by
  unfold confirmReservation
  simp [hbad]

/-- Theorem 7: Confirming a reservation overlapping an existing confirmed booking is strictly rejected. -/
theorem overlapping_reservation_rejected (existing : List Reservation) (e r : Reservation)
    (hval : r.startMs < r.endMs) (hin : e ∈ existing) (hov : halfOpenOverlap e r = true) :
    confirmReservation existing r = (existing, BookOutcome.rejectedOverlap) := by
  unfold confirmReservation
  have hnotbad : ¬ (r.endMs ≤ r.startMs) := by omega
  have hany : existing.any (fun x => halfOpenOverlap x r) = true := by
    rw [List.any_eq_true]
    exact ⟨e, hin, hov⟩
  simp [hnotbad, hany]

/-- Theorem 8: Back-to-back touching endpoints (`a.endMs = b.startMs`) do NOT overlap. -/
theorem endpoint_touch_allowed (a b : Reservation) (htouch : a.endMs = b.startMs) :
    halfOpenOverlap a b = false := by
  unfold halfOpenOverlap
  have hgt : decide (a.endMs > b.startMs) = false := by
    simp [htouch]
  simp [hgt]

/-! ### Sticky SLA Failure & Frozen Payroll Contract Dates -/

def updateSlaFailed (alreadyFailed breachedNow : Bool) : Bool :=
  alreadyFailed || breachedNow

/-- Theorem 9: Once an SLA is marked failed, subsequent stage updates never clear failure. -/
theorem sla_failure_is_sticky (breachedNow : Bool) :
    updateSlaFailed true breachedNow = true := by
  rfl

structure PayrollContract where
  startDate     : Nat
  endDate       : Nat
  hasPostedRun  : Bool
  deriving Repr, DecidableEq

def editPayrollContractDates (c : PayrollContract) (newStart newEnd : Nat) : PayrollContract :=
  if c.hasPostedRun then c else { c with startDate := newStart, endDate := newEnd }

/-- Theorem 10: Once a payroll run is posted, contract start and end dates are frozen. -/
theorem posted_payslip_freezes_contract_dates (c : PayrollContract) (ns ne : Nat)
    (hposted : c.hasPostedRun = true) :
    editPayrollContractDates c ns ne = c := by
  unfold editPayrollContractDates
  simp [hposted]

#print axioms proration_bounded
#print axioms proration_goods_untouched
#print axioms collection_unknown_blocks_scheduler
#print axioms period_invoice_idempotent
#print axioms sepa_requires_mandate_and_eur
#print axioms invalid_interval_rejected
#print axioms overlapping_reservation_rejected
#print axioms endpoint_touch_allowed
#print axioms sla_failure_is_sticky
#print axioms posted_payslip_freezes_contract_dates

end Statera.SubscriptionsAndRental
