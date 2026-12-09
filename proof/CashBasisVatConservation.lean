/-!
# Statera.CashBasisVatConservation — German Ist-Versteuerung (§ 20 UStG) vs Soll-Versteuerung

Proves VAT conservation under Cash-Basis (`Ist`) accounting:
- On invoice posting: output VAT is parked in deferred account (`1766`/`1761`) rather than payable (`1776`/`1771`).
- On each cash receipt: proportional VAT is released from deferred to payable, and on full
  settlement the exact residual deferred VAT is released so `released + remaining == totalVat`
  at every step and `remaining == 0` upon full settlement.
-/

namespace Statera.CashBasisVatConservation

inductive VatRegime where
  | sollAccrual
  | istCashBasis
  deriving DecidableEq, Repr

structure CashBasisInvoice where
  grossMinor : Nat
  totalVatMinor : Nat
  paidSoFarMinor : Nat
  releasedVatMinor : Nat
  deriving DecidableEq, Repr

def deferredRemaining (inv : CashBasisInvoice) : Nat :=
  inv.totalVatMinor - inv.releasedVatMinor

def releaseVatOnPayment (inv : CashBasisInvoice) (paymentMinor : Nat) : CashBasisInvoice × Nat :=
  if paymentMinor == 0 || inv.grossMinor == 0 || inv.paidSoFarMinor >= inv.grossMinor then
    (inv, 0)
  else
    let newPaid := min (inv.paidSoFarMinor + paymentMinor) inv.grossMinor
    let targetReleased :=
      if newPaid >= inv.grossMinor then
        inv.totalVatMinor
      else
        min inv.totalVatMinor ((newPaid * inv.totalVatMinor) / inv.grossMinor)
    let delta := targetReleased - inv.releasedVatMinor
    ({ inv with paidSoFarMinor := newPaid, releasedVatMinor := inv.releasedVatMinor + delta }, delta)

def invoicePostAccount (regime : VatRegime) (rateBps : Nat) : Nat :=
  match regime with
  | .sollAccrual => if rateBps == 700 then 1771 else 1776
  | .istCashBasis => if rateBps == 700 then 1761 else 1766

theorem ist_parks_vat_in_deferred_1766 :
    invoicePostAccount .istCashBasis 1900 = 1766 := by
  rfl

theorem soll_posts_vat_to_payable_1776 :
    invoicePostAccount .sollAccrual 1900 = 1776 := by
  rfl

theorem release_conserves_total_vat (inv : CashBasisInvoice) (pay : Nat)
    (hbound : inv.releasedVatMinor ≤ inv.totalVatMinor) :
    let (next, _) := releaseVatOnPayment inv pay
    next.releasedVatMinor + deferredRemaining next = inv.totalVatMinor := by
  unfold releaseVatOnPayment deferredRemaining
  by_cases hstop : (pay == 0 || inv.grossMinor == 0 || inv.paidSoFarMinor >= inv.grossMinor) = true
  · simp [hstop]
    omega
  · simp only [hstop, Bool.false_eq_true, ↓reduceIte]
    by_cases hfull : min (inv.paidSoFarMinor + pay) inv.grossMinor ≥ inv.grossMinor
    · simp only [hfull, ↓reduceIte]
      omega
    · simp only [hfull, ↓reduceIte]
      have hmin : min inv.totalVatMinor (min (inv.paidSoFarMinor + pay) inv.grossMinor * inv.totalVatMinor / inv.grossMinor) ≤ inv.totalVatMinor :=
        Nat.min_le_left _ _
      omega

theorem full_payment_releases_all_deferred_vat (inv : CashBasisInvoice) (pay : Nat)
    (hgross : inv.grossMinor > 0)
    (hpay : pay > 0)
    (hopen : inv.paidSoFarMinor < inv.grossMinor)
    (hcover : inv.paidSoFarMinor + pay ≥ inv.grossMinor)
    (hbound : inv.releasedVatMinor ≤ inv.totalVatMinor) :
    let (next, _) := releaseVatOnPayment inv pay
    deferredRemaining next = 0 ∧ next.releasedVatMinor = inv.totalVatMinor := by
  unfold releaseVatOnPayment deferredRemaining
  have h1 : (pay == 0) = false := by
    cases pay with
    | zero => omega
    | succ _ => rfl
  have h2 : (inv.grossMinor == 0) = false := by
    cases h : inv.grossMinor with
    | zero => omega
    | succ _ => rfl
  have h3 : decide (inv.paidSoFarMinor ≥ inv.grossMinor) = false := by
    simp [Nat.not_le.mpr hopen]
  have hstop : (pay == 0 || inv.grossMinor == 0 || decide (inv.paidSoFarMinor ≥ inv.grossMinor)) = false := by
    simp [h1, h2, h3]
  simp only [hstop, Bool.false_eq_true, ↓reduceIte]
  have hmin : min (inv.paidSoFarMinor + pay) inv.grossMinor = inv.grossMinor := Nat.min_eq_right hcover
  simp only [hmin, ge_iff_le, Nat.le_refl, ↓reduceIte]
  omega

theorem zero_payment_is_noop (inv : CashBasisInvoice) :
    releaseVatOnPayment inv 0 = (inv, 0) := by
  rfl

#print axioms ist_parks_vat_in_deferred_1766
#print axioms soll_posts_vat_to_payable_1776
#print axioms release_conserves_total_vat
#print axioms full_payment_releases_all_deferred_vat
#print axioms zero_payment_is_noop

end Statera.CashBasisVatConservation
