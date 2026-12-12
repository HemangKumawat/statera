/- AUTO-GENERATED from `specifications/interval_booking.toml` by `scripts/lanyon_synth.py`.
   DO NOT EDIT BY HAND — verified byte-for-byte in `proof/check.sh` and CI.
   Half-Open [start, end) Cross-Entity Physical-Space, Banquet, Hotel & Rental Overlap Kernel. -/

namespace Statera.Verified.IntervalBooking

structure Parameters where
  same_company : Bool
  same_asset : Bool
  deriving Repr, DecidableEq

structure State where
  start_a : Nat
  end_a : Nat
  start_b : Nat
  end_b : Nat
  deriving Repr, DecidableEq

def paramsValid (_p : Parameters) : Bool :=
  true

def stateValid (u : State) : Bool :=
  decide (u.start_a < u.end_a) && decide (u.start_b < u.end_b)

def intervalValid (_p : Parameters) (u : State) : Bool :=
  decide (u.start_a < u.end_a)

def intervalsOverlap (p : Parameters) (u : State) : Bool :=
  (p.same_company && (p.same_asset && (decide (u.start_a < u.end_b) && decide (u.end_a > u.start_b))))

theorem adjacent_back_to_back_never_overlap (p : Parameters) (s m e : Nat) :
    intervalsOverlap p { start_a := s, end_a := m, start_b := m, end_b := e } = false := by
  simp [intervalsOverlap]

#print axioms adjacent_back_to_back_never_overlap

theorem different_asset_never_overlaps (c : Bool) (u : State) :
    intervalsOverlap { same_company := c, same_asset := false } u = false := by
  simp [intervalsOverlap]

#print axioms different_asset_never_overlaps

theorem overlap_is_symmetric (p : Parameters) (sa ea sb eb : Nat) :
    intervalsOverlap p { start_a := sa, end_a := ea, start_b := sb, end_b := eb } = intervalsOverlap p { start_a := sb, end_a := eb, start_b := sa, end_b := ea } := by
  cases h1 : p.same_company <;> cases h2 : p.same_asset <;> simp [intervalsOverlap, h1, h2]
  by_cases ha : sa < eb <;> by_cases hb : sb < ea <;> simp [ha, hb]

#print axioms overlap_is_symmetric

theorem valid_interval_overlaps_itself (s e : Nat) (h : s < e) :
    intervalsOverlap { same_company := true, same_asset := true } { start_a := s, end_a := e, start_b := s, end_b := e } = true := by
  simp [intervalsOverlap]
  exact h

#print axioms valid_interval_overlaps_itself

end Statera.Verified.IntervalBooking
