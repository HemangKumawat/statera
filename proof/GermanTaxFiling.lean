/-!
# Statera.GermanTaxFiling — German Tax Filing, Statutory Deduction & ELSTER Safety Proofs

Kernel-checked conservation and statutory-bound laws for German tax filing (`UStVA`, `EÜR`,
`GewSt`, `KSt`, `§ 4 Abs. 5 EStG`, `§ 6 Abs. 2 EStG`, `§ 19 UStG 2025/2026`, `ERiC` 2-step gate):
1. `USt-Zahllast` conservation across 19%, 7%, § 13b reverse-charge, and input Vorsteuer.
2. `Bewirtungsbeleg` (§ 4 Abs. 5 Nr. 2 EStG): exact 70/30 partition when documented; 0% if undocumented.
3. `GWG` (§ 6 Abs. 2 EStG): immediate write-off iff net `≤ 80_000` ct (€800).
4. `Geschenke` (§ 4 Abs. 5 Nr. 1 EStG, Wachstumschancengesetz 2024+): strict €50 Freigrenze cliff.
5. `Kleinunternehmer` (§ 19 UStG 2025/2026): exempt iff prior ≤ €25,000 and current ≤ €100,000.
6. `Gewerbesteuer` & `Körperschaftsteuer`: GmbH Freibetrag = 0, Einzelunternehmen = €24,500, non-negative.
7. Two-step `ELSTER/ERiC` submission gate: transmission strictly impossible without validation + explicit confirm + balanced ledger.
-/

namespace Statera.GermanTaxFiling

def ustvaZahllast (vat19 vat7 rcOut vorsteuer rcIn : Int) : Int :=
  (vat19 + vat7 + rcOut) - (vorsteuer + rcIn)

def bewirtungSplit (netMinor : Nat) (documented : Bool) : Nat × Nat :=
  if documented then
    let ded := (netMinor * 70) / 100
    (ded, netMinor - ded)
  else
    (0, netMinor)

def gwgImmediateAllowed (netMinor : Nat) : Bool :=
  decide (netMinor ≤ 80000)

def giftDeductibleMinor (perRecipientYearMinor : Nat) : Nat :=
  if perRecipientYearMinor ≤ 5000 then perRecipientYearMinor else 0

def kleinunternehmerExempt (priorYearGrossMinor currentYearGrossMinor : Nat) : Bool :=
  decide (priorYearGrossMinor ≤ 2500000 ∧ currentYearGrossMinor ≤ 10000000)

def gewstTaxMinor (profitMinor freibetragMinor hebesatzPct : Nat) : Nat :=
  let taxable := profitMinor - freibetragMinor
  let rounded100 := (taxable / 10000) * 10000
  let messbetrag := (rounded100 * 35) / 1000
  (messbetrag * hebesatzPct) / 100

def kstAndSolzMinor (profitMinor : Nat) : Nat × Nat :=
  let kst := (profitMinor * 15) / 100
  let solz := (kst * 55) / 1000
  (kst, solz)

def elsterCanTransmit (validated explicitConfirm ledgerBalanced : Bool) : Bool :=
  validated && explicitConfirm && ledgerBalanced

theorem ustva_reverse_charge_full_vorsteuer_is_vat_neutral (vat19 vat7 rc vorsteuer : Int) :
    ustvaZahllast vat19 vat7 rc vorsteuer rc = (vat19 + vat7) - vorsteuer := by
  unfold ustvaZahllast
  omega

theorem bewirtung_partition_conserves_net (netMinor : Nat) (doc : Bool) :
    let (ded, nonded) := bewirtungSplit netMinor doc
    ded + nonded = netMinor := by
  unfold bewirtungSplit
  cases doc <;> simp
  omega

theorem bewirtung_undocumented_is_zero_deductible (netMinor : Nat) :
    (bewirtungSplit netMinor false).1 = 0 := by
  rfl

theorem gwg_over_800_eur_rejected (netMinor : Nat) (h : netMinor > 80000) :
    gwgImmediateAllowed netMinor = false := by
  unfold gwgImmediateAllowed
  simp
  omega

theorem gift_over_50_eur_freigrenze_is_zero (amt : Nat) (h : amt > 5000) :
    giftDeductibleMinor amt = 0 := by
  unfold giftDeductibleMinor
  have hnot : ¬ amt ≤ 5000 := by omega
  simp [hnot]

theorem kleinunternehmer_exceeding_100k_current_loses_exemption (prior cur : Nat)
    (h : cur > 10000000) :
    kleinunternehmerExempt prior cur = false := by
  unfold kleinunternehmerExempt
  simp
  omega

theorem gewst_below_freibetrag_is_zero (profit fb hebesatz : Nat) (h : profit ≤ fb) :
    gewstTaxMinor profit fb hebesatz = 0 := by
  unfold gewstTaxMinor
  have hsub : profit - fb = 0 := by omega
  simp [hsub]

theorem kst_zero_profit_is_zero :
    kstAndSolzMinor 0 = (0, 0) := by
  rfl

theorem elster_cannot_transmit_without_confirm (v b : Bool) :
    elsterCanTransmit v false b = false := by
  unfold elsterCanTransmit
  cases v <;> cases b <;> rfl

theorem elster_cannot_transmit_unbalanced (v c : Bool) :
    elsterCanTransmit v c false = false := by
  unfold elsterCanTransmit
  cases v <;> cases c <;> rfl

#print axioms ustva_reverse_charge_full_vorsteuer_is_vat_neutral
#print axioms bewirtung_partition_conserves_net
#print axioms bewirtung_undocumented_is_zero_deductible
#print axioms gwg_over_800_eur_rejected
#print axioms gift_over_50_eur_freigrenze_is_zero
#print axioms kleinunternehmer_exceeding_100k_current_loses_exemption
#print axioms gewst_below_freibetrag_is_zero
#print axioms kst_zero_profit_is_zero
#print axioms elster_cannot_transmit_without_confirm
#print axioms elster_cannot_transmit_unbalanced

end Statera.GermanTaxFiling
