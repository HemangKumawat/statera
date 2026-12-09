/-!
# Statera.MinijobCrossEntityAlert — Parameterized Cross-Entity Minijob Threshold Proofs

Proves cross-entity German `Minijob` (`Geringfügigkeitsgrenze`, § 8 SGB IV) aggregation:
- The statutory monthly ceiling `capMinor` is strictly PARAMETERIZED (e.g. `55_600` cents for 2025,
  `60_300` cents for 2026+) rather than hardcoded.
- A worker employed across multiple group entities is evaluated on the SUM of wages across ALL
  employer entities in that calendar month (`L11`), catching split-entity breaches that single-entity
  checks miss (`each entity <= cap`, yet `sum > cap`).
-/

namespace Statera.MinijobCrossEntityAlert

structure EntityWage where
  companyId : Nat
  grossMinor : Nat
  deriving DecidableEq, Repr

inductive MinijobVerdict where
  | withinCap (remainingMinor : Nat)
  | nearCapWarning (remainingMinor : Nat)
  | breachCrossEntityCap (excessMinor : Nat)
  deriving DecidableEq, Repr

def totalGrossAcrossEntities (wages : List EntityWage) : Nat :=
  wages.foldl (fun acc w => acc + w.grossMinor) 0

def evaluateMinijobCap (capMinor warnMarginMinor : Nat) (wages : List EntityWage) : MinijobVerdict :=
  let total := totalGrossAcrossEntities wages
  if total > capMinor then
    .breachCrossEntityCap (total - capMinor)
  else if total + warnMarginMinor >= capMinor then
    .nearCapWarning (capMinor - total)
  else
    .withinCap (capMinor - total)

theorem total_two_entities (c1 c2 w1 w2 : Nat) :
    totalGrossAcrossEntities [{ companyId := c1, grossMinor := w1 }, { companyId := c2, grossMinor := w2 }]
      = w1 + w2 := by
  simp [totalGrossAcrossEntities]

theorem split_entity_breach_caught (cap warn w1 w2 : Nat)
    (_he1 : w1 ≤ cap)
    (_he2 : w2 ≤ cap)
    (hsum : w1 + w2 > cap) :
    evaluateMinijobCap cap warn
      [{ companyId := 1, grossMinor := w1 }, { companyId := 2, grossMinor := w2 }]
      = .breachCrossEntityCap (w1 + w2 - cap) := by
  unfold evaluateMinijobCap
  rw [total_two_entities]
  simp [hsum]

theorem breach_iff_total_exceeds_cap (cap warn : Nat) (wages : List EntityWage) :
    (∃ ex, evaluateMinijobCap cap warn wages = .breachCrossEntityCap ex) ↔
      totalGrossAcrossEntities wages > cap := by
  unfold evaluateMinijobCap
  by_cases h : totalGrossAcrossEntities wages > cap
  · simp [h]
  · simp only [h, ↓reduceIte]
    by_cases hw : totalGrossAcrossEntities wages + warn ≥ cap
    · simp [hw]
    · simp [hw]

theorem within_cap_leaves_exact_headroom (cap warn : Nat) (wages : List EntityWage) (rem : Nat)
    (h : evaluateMinijobCap cap warn wages = .withinCap rem) :
    totalGrossAcrossEntities wages + rem = cap := by
  unfold evaluateMinijobCap at h
  dsimp only at h
  split at h
  · contradiction
  · split at h
    · contradiction
    · injection h with hrem
      omega

#print axioms total_two_entities
#print axioms split_entity_breach_caught
#print axioms breach_iff_total_exceeds_cap
#print axioms within_cap_leaves_exact_headroom

end Statera.MinijobCrossEntityAlert
