/- AUTO-GENERATED from `specifications/en16931_vat.toml` by `scripts/lanyon_synth.py`.
   DO NOT EDIT BY HAND — verified byte-for-byte in `proof/check.sh` and CI.
   EN 16931 Document-Level Half-Up VAT Conservation (shared by XRechnung, Ledger & UStVA). -/

namespace Statera.Verified.En16931Vat

structure Parameters where
  rate_bps : Nat
  deriving Repr, DecidableEq

structure State where
  net_minor : Nat
  deriving Repr, DecidableEq

def paramsValid (p : Parameters) : Bool :=
  decide (p.rate_bps <= 10000)

def stateValid (_u : State) : Bool :=
  true

def bucketVat (p : Parameters) (u : State) : Nat :=
  (((u.net_minor * p.rate_bps) + 5000) / 10000)

def grossWithVat (p : Parameters) (u : State) : Nat :=
  (u.net_minor + (((u.net_minor * p.rate_bps) + 5000) / 10000))

theorem zero_rate_zero_vat (u : State) :
    bucketVat { rate_bps := 0 } u = 0 := by
  simp [bucketVat]

#print axioms zero_rate_zero_vat

theorem zero_net_zero_vat (p : Parameters) :
    bucketVat p { net_minor := 0 } = 0 := by
  simp [bucketVat]

#print axioms zero_net_zero_vat

theorem gross_ge_net (p : Parameters) (u : State) :
    grossWithVat p u >= u.net_minor := by
  simp [grossWithVat]

#print axioms gross_ge_net

theorem vat_19_exact_100_eur  :
    bucketVat { rate_bps := 1900 } { net_minor := 10000 } = 1900 := by
  decide

#print axioms vat_19_exact_100_eur

theorem vat_7_exact_10_eur  :
    bucketVat { rate_bps := 700 } { net_minor := 1000 } = 70 := by
  decide

#print axioms vat_7_exact_10_eur

end Statera.Verified.En16931Vat
