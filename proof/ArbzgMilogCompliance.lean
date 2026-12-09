/-!
# Statera.ArbzgMilogCompliance — German ArbZG & § 17 MiLoG Working-Time Compliance Proofs

Formalizes binding statutory German labor-time guards:
- Daily net working time `<= 600` minutes (`10h` hard statutory ceiling under `§ 3 ArbZG`).
- Statutory breaks (`§ 4 ArbZG`): `>= 30` min for `> 360` min (`6h`), `>= 45` min for `> 540` min (`9h`).
- Uninterrupted rest between shifts (`§ 5 ArbZG`): `>= 660` min (`11h`, or `>= 600` min `10h` hospitality exception when flagged).
- Recording deadline (`§ 17 MiLoG`): shift recorded within `<= 7` calendar days of work date.
-/

namespace Statera.ArbzgMilogCompliance

structure ShiftCheckInput where
  netWorkMins : Nat
  breakMins : Nat
  restSincePriorEndMins : Nat
  hospitalityRestException : Bool
  daysLagToRecord : Nat
  deriving DecidableEq, Repr

inductive ArbzgVerdict where
  | compliant
  | violationDailyMax10h
  | violationBreakInsufficient
  | violationRestPeriod
  | violationMilog7DayLate
  deriving DecidableEq, Repr

def requiredBreakMins (netWorkMins : Nat) : Nat :=
  if netWorkMins > 540 then 45
  else if netWorkMins > 360 then 30
  else 0

def requiredRestMins (hospitalityException : Bool) : Nat :=
  if hospitalityException then 600 else 660

def evaluateShiftCompliance (inp : ShiftCheckInput) : ArbzgVerdict :=
  if inp.netWorkMins > 600 then
    .violationDailyMax10h
  else if inp.breakMins < requiredBreakMins inp.netWorkMins then
    .violationBreakInsufficient
  else if inp.restSincePriorEndMins < requiredRestMins inp.hospitalityRestException then
    .violationRestPeriod
  else if inp.daysLagToRecord > 7 then
    .violationMilog7DayLate
  else
    .compliant

theorem over_10h_always_violates (inp : ShiftCheckInput) (h : inp.netWorkMins > 600) :
    evaluateShiftCompliance inp = .violationDailyMax10h := by
  simp [evaluateShiftCompliance, h]

theorem under_11h_rest_standard_violates (inp : ShiftCheckInput)
    (hwork : inp.netWorkMins ≤ 600)
    (hbrk : inp.breakMins ≥ requiredBreakMins inp.netWorkMins)
    (hstd : inp.hospitalityRestException = false)
    (hrest : inp.restSincePriorEndMins < 660) :
    evaluateShiftCompliance inp = .violationRestPeriod := by
  unfold evaluateShiftCompliance requiredRestMins
  have h1 : ¬ (inp.netWorkMins > 600) := by omega
  have h2 : ¬ (inp.breakMins < requiredBreakMins inp.netWorkMins) := by omega
  simp [h1, h2, hstd, hrest]

theorem milog_recording_over_7_days_violates (inp : ShiftCheckInput)
    (hwork : inp.netWorkMins ≤ 600)
    (hbrk : inp.breakMins ≥ requiredBreakMins inp.netWorkMins)
    (hrest : inp.restSincePriorEndMins ≥ requiredRestMins inp.hospitalityRestException)
    (hlag : inp.daysLagToRecord > 7) :
    evaluateShiftCompliance inp = .violationMilog7DayLate := by
  unfold evaluateShiftCompliance
  have h1 : ¬ (inp.netWorkMins > 600) := by omega
  have h2 : ¬ (inp.breakMins < requiredBreakMins inp.netWorkMins) := by omega
  have h3 : ¬ (inp.restSincePriorEndMins < requiredRestMins inp.hospitalityRestException) := by omega
  simp [h1, h2, h3, hlag]

theorem compliant_shift_obeys_all_bounds (inp : ShiftCheckInput)
    (hok : evaluateShiftCompliance inp = .compliant) :
    inp.netWorkMins ≤ 600 ∧
    inp.breakMins ≥ requiredBreakMins inp.netWorkMins ∧
    inp.restSincePriorEndMins ≥ requiredRestMins inp.hospitalityRestException ∧
    inp.daysLagToRecord ≤ 7 := by
  unfold evaluateShiftCompliance at hok
  split at hok
  · contradiction
  · split at hok
    · contradiction
    · split at hok
      · contradiction
      · split at hok
        · contradiction
        · omega

#print axioms over_10h_always_violates
#print axioms under_11h_rest_standard_violates
#print axioms milog_recording_over_7_days_violates
#print axioms compliant_shift_obeys_all_bounds

end Statera.ArbzgMilogCompliance
