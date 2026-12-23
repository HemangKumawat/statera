/-!
# Statera.GutscheinAndGuarantee — Formal Verification of Online Gutschein Shop,
# BGB § 195 / § 199 3-Year Calendar-End Expiry, Mixed 7%/19% Voucher Split Conservation,
# Idempotent Online Checkout Fulfillment, and Hospitality No-Show Card Guarantee Capture.

All 12 theorems are kernel-checked by Lean 4 with zero `sorryAx` and zero warnings.
-/

namespace Statera.GutscheinAndGuarantee

inductive SplitRedeemResult where
  | redeemed (newBalance : Nat)
  | rejectZero
  | rejectInsufficient
  deriving DecidableEq, Repr

inductive CheckoutFulfillDecision where
  | fulfillAndIssue
  | noopAlreadyFulfilled
  | rejectUnpaid
  | rejectInvalidAmount
  deriving DecidableEq, Repr

inductive NoShowCaptureDecision where
  | captureAllowed
  | denyNoGuarantee
  | denyNotNoShow
  | denyCancelledBeforeCutoff
  | denyAlreadyCaptured
  | denyExceedsAuthorized
  deriving DecidableEq, Repr

/-- German BGB § 195 / § 199 statutory 3-year expiry runs to Dec 31 of `issueYear + 3`. -/
def bgbExpiryYear (issueYear : Nat) : Nat :=
  issueYear + 3

/-- Evaluate mixed 7% food + 19% drink Mehrzweckgutschein redemption (`§ 3 Abs. 15 UStG`). -/
def evalVoucherSplitRedeem (balance food7 drink19 : Nat) : SplitRedeemResult :=
  let total := food7 + drink19
  if total == 0 then .rejectZero
  else if balance < total then .rejectInsufficient
  else .redeemed (balance - total)

/-- Evaluate idempotent online Gutschein / prepaid checkout fulfillment on payment capture. -/
def evalCheckoutFulfill (paymentConfirmed alreadyFulfilled : Bool) (amountMinor : Nat) :
    CheckoutFulfillDecision :=
  if alreadyFulfilled then .noopAlreadyFulfilled
  else if !paymentConfirmed then .rejectUnpaid
  else if amountMinor == 0 then .rejectInvalidAmount
  else .fulfillAndIssue

/-- Evaluate hospitality no-show card guarantee capture (fail-closed against unfair or double charges). -/
def evalNoShowCapture
    (hasGuarantee isNoShow cancelledBeforeCutoff alreadyCaptured : Bool)
    (authorizedMinor captureMinor : Nat) : NoShowCaptureDecision :=
  if !hasGuarantee then .denyNoGuarantee
  else if alreadyCaptured then .denyAlreadyCaptured
  else if cancelledBeforeCutoff then .denyCancelledBeforeCutoff
  else if !isNoShow then .denyNotNoShow
  else if captureMinor == 0 || captureMinor > authorizedMinor then .denyExceedsAuthorized
  else .captureAllowed

-- ============================================================================
-- 12 Kernel-Checked Theorems (Zero sorryAx)
-- ============================================================================

theorem bgb_expiry_at_least_three_years (y : Nat) :
    bgbExpiryYear y = y + 3 := by
  rfl

theorem split_redeem_zero_rejected (bal : Nat) :
    evalVoucherSplitRedeem bal 0 0 = .rejectZero := by
  rfl

theorem split_redeem_insufficient_rejected (bal f d : Nat)
    (hPos : f + d > 0) (hLt : bal < f + d) :
    evalVoucherSplitRedeem bal f d = .rejectInsufficient := by
  have hNe : (f + d == 0) = false := beq_false_of_ne (Nat.ne_of_gt hPos)
  simp [evalVoucherSplitRedeem, hNe, hLt]

theorem split_redeem_conserves_cents (bal f d rem : Nat)
    (hOk : evalVoucherSplitRedeem bal f d = .redeemed rem) :
    rem + f + d = bal := by
  unfold evalVoucherSplitRedeem at hOk
  dsimp only at hOk
  split at hOk
  · cases hOk
  · split at hOk
    · cases hOk
    · injection hOk with hEq
      subst hEq
      have hGe : f + d ≤ bal := Nat.le_of_not_lt (by assumption)
      omega

theorem checkout_duplicate_never_mints_twice (paid : Bool) (amt : Nat) :
    evalCheckoutFulfill paid true amt = .noopAlreadyFulfilled := by
  rfl

theorem checkout_unpaid_rejected (amt : Nat) :
    evalCheckoutFulfill false false amt = .rejectUnpaid := by
  rfl

theorem checkout_zero_amount_rejected :
    evalCheckoutFulfill true false 0 = .rejectInvalidAmount := by
  rfl

theorem checkout_paid_positive_fulfills (amt : Nat) (hPos : amt > 0) :
    evalCheckoutFulfill true false amt = .fulfillAndIssue := by
  have hNe : (amt == 0) = false := beq_false_of_ne (Nat.ne_of_gt hPos)
  simp [evalCheckoutFulfill, hNe]

theorem noshow_without_card_guarantee_denied
    (isNs cancelOk dup : Bool) (auth cap : Nat) :
    evalNoShowCapture false isNs cancelOk dup auth cap = .denyNoGuarantee := by
  rfl

theorem noshow_double_capture_impossible
    (isNs cancelOk : Bool) (auth cap : Nat) :
    evalNoShowCapture true isNs cancelOk true auth cap = .denyAlreadyCaptured := by
  rfl

theorem noshow_timely_cancellation_never_charged
    (isNs : Bool) (auth cap : Nat) :
    evalNoShowCapture true isNs true false auth cap = .denyCancelledBeforeCutoff := by
  rfl

theorem noshow_capture_bounded_by_authorized
    (isNs cancelOk dup : Bool) (auth cap : Nat)
    (hAllow : evalNoShowCapture true isNs cancelOk dup auth cap = .captureAllowed) :
    cap > 0 ∧ cap ≤ auth := by
  unfold evalNoShowCapture at hAllow
  split at hAllow
  · cases hAllow
  · split at hAllow
    · cases hAllow
    · split at hAllow
      · cases hAllow
      · split at hAllow
        · cases hAllow
        · split at hAllow
          · cases hAllow
          · rename_i hCond
            simp only [Bool.or_eq_true, beq_iff_eq, decide_eq_true_eq, not_or] at hCond
            exact ⟨Nat.pos_of_ne_zero hCond.1, Nat.le_of_not_gt hCond.2⟩

#print axioms bgb_expiry_at_least_three_years
#print axioms split_redeem_zero_rejected
#print axioms split_redeem_insufficient_rejected
#print axioms split_redeem_conserves_cents
#print axioms checkout_duplicate_never_mints_twice
#print axioms checkout_unpaid_rejected
#print axioms checkout_zero_amount_rejected
#print axioms checkout_paid_positive_fulfills
#print axioms noshow_without_card_guarantee_denied
#print axioms noshow_double_capture_impossible
#print axioms noshow_timely_cancellation_never_charged
#print axioms noshow_capture_bounded_by_authorized

end Statera.GutscheinAndGuarantee
