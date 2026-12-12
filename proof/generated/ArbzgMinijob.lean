/- AUTO-GENERATED from `specifications/arbzg_minijob.toml` by `scripts/lanyon_synth.py`.
   DO NOT EDIT BY HAND — verified byte-for-byte in `proof/check.sh` and CI.
   German Sec. 3/4/5 ArbZG Break/Max-Shift, Sec. 17 MiLoG & Sec. 8 SGB IV Cross-Entity Minijob Kernel. -/

namespace Statera.Verified.ArbzgMinijob

structure Parameters where
  minijob_cap_minor : Nat
  hospitality_rest_exception : Bool
  deriving Repr, DecidableEq

structure State where
  net_work_mins : Nat
  break_mins : Nat
  rest_mins : Nat
  days_lag : Nat
  total_monthly_minor : Nat
  deriving Repr, DecidableEq

def paramsValid (p : Parameters) : Bool :=
  decide (p.minijob_cap_minor > 0)

def stateValid (_u : State) : Bool :=
  true

def requiredBreakMins (_p : Parameters) (u : State) : Nat :=
  (if decide (u.net_work_mins > 540) then 45 else (if decide (u.net_work_mins > 360) then 30 else 0))

def minRestMins (p : Parameters) (_u : State) : Nat :=
  (if p.hospitality_rest_exception then 600 else 660)

def shiftCompliant (p : Parameters) (u : State) : Bool :=
  (decide (u.net_work_mins <= 600) && (decide (u.break_mins >= (if decide (u.net_work_mins > 540) then 45 else (if decide (u.net_work_mins > 360) then 30 else 0))) && (decide (u.rest_mins >= (if p.hospitality_rest_exception then 600 else 660)) && decide (u.days_lag <= 7))))

def minijobBreached (p : Parameters) (u : State) : Bool :=
  decide (u.total_monthly_minor > p.minijob_cap_minor)

theorem over_9h_requires_45m_break (p : Parameters) (u : State) (h : u.net_work_mins > 540) :
    requiredBreakMins p u = 45 := by
  simp [requiredBreakMins]
  omega

#print axioms over_9h_requires_45m_break

theorem over_10h_never_compliant (p : Parameters) (u : State) (h : u.net_work_mins > 600) :
    shiftCompliant p u = false := by
  simp [shiftCompliant]
  omega

#print axioms over_10h_never_compliant

theorem milog_over_7d_never_compliant (p : Parameters) (u : State) (h : u.days_lag > 7) :
    shiftCompliant p u = false := by
  simp [shiftCompliant]
  intro _ _ _
  omega

#print axioms milog_over_7d_never_compliant

theorem cross_entity_over_cap_always_breaches (p : Parameters) (u : State) (h : u.total_monthly_minor > p.minijob_cap_minor) :
    minijobBreached p u = true := by
  simp [minijobBreached]
  exact h

#print axioms cross_entity_over_cap_always_breaches

end Statera.Verified.ArbzgMinijob
