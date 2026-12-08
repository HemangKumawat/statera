/-!
# Statera.AttributionAndCapi — Formal Verification of First-Party Attribution,
# DSGVO-Gated Server-Side Conversions (Meta CAPI / Google Offline / GA4),
# 6-Channel Omnichannel DND, and Post-Quantum Signed Outbox Envelopes.

All theorems are kernel-checked by Lean 4 with zero `sorryAx` and zero warnings.
-/

namespace Statera.AttributionAndCapi

inductive AdDestination where
  | metaCapi
  | googleOffline
  | ga4Measurement
  | customAudience
  deriving DecidableEq, Repr

inductive CapiDecision where
  | admitted
  | denyNoConsent
  | denyGlobalDnd
  | denyUnHashedPii
  | denyUnverifiedRevenue
  | denyUnsignedPqc
  | duplicateNoop
  deriving DecidableEq, Repr

inductive SixChannel where
  | email
  | sms
  | call
  | whatsapp
  | fb
  | gmb
  deriving DecidableEq, Repr

inductive ChannelDnd where
  | inactive
  | active
  | permanent
  deriving DecidableEq, Repr

structure TouchState where
  firstTouch : Option Nat
  lastTouch : Option Nat
  deriving DecidableEq, Repr

/-- First-touch is write-once immutable; last-touch always records the newest touch. -/
def applyTouch (st : TouchState) (touchId : Nat) : TouchState :=
  match st.firstTouch with
  | none => { firstTouch := some touchId, lastTouch := some touchId }
  | some ft => { firstTouch := some ft, lastTouch := some touchId }

structure CapiInput where
  hasTrackingConsent : Bool
  globalDnd : Bool
  piiHashed : Bool
  eventIdSeen : Bool
  requiresPostedRevenue : Bool
  sourcePosted : Bool
  revenueMinor : Nat
  pqcSigned : Bool
  deriving DecidableEq, Repr

/-- Exact decision function for admitting any server-side conversion or audience export. -/
def evaluateCapiDispatch (inp : CapiInput) : CapiDecision :=
  if inp.eventIdSeen then .duplicateNoop
  else if inp.globalDnd then .denyGlobalDnd
  else if !inp.hasTrackingConsent then .denyNoConsent
  else if !inp.piiHashed then .denyUnHashedPii
  else if inp.requiresPostedRevenue && (!inp.sourcePosted || inp.revenueMinor == 0) then
    .denyUnverifiedRevenue
  else if !inp.pqcSigned then .denyUnsignedPqc
  else .admitted

/-- Exact 6-channel outbound inbox reply gate (Email, SMS, Call, WhatsApp, FB, GMB). -/
def canSendInboxReply (globalDnd : Bool) (chDnd : ChannelDnd) : Bool :=
  !globalDnd && chDnd == .inactive

/-- Safe integer Cash ROAS in basis points (10000 = 1.00x ROAS; 0 when spend == 0). -/
def computeRoasBps (postedRevenueMinor adSpendMinor : Nat) : Nat :=
  if adSpendMinor == 0 then 0
  else (postedRevenueMinor * 10000) / adSpendMinor

-- ============================================================================
-- 12 Kernel-Checked Theorems (Zero sorryAx)
-- ============================================================================

theorem first_touch_immutable (ft : Nat) (cur : Option Nat) (nextTouch : Nat) :
    (applyTouch { firstTouch := some ft, lastTouch := cur } nextTouch).firstTouch = some ft := by
  rfl

theorem first_touch_captures_initial (cur : Option Nat) (initialTouch : Nat) :
    applyTouch { firstTouch := none, lastTouch := cur } initialTouch =
      { firstTouch := some initialTouch, lastTouch := some initialTouch } := by
  rfl

theorem last_touch_always_updates (st : TouchState) (nextTouch : Nat) :
    (applyTouch st nextTouch).lastTouch = some nextTouch := by
  cases h : st.firstTouch <;> simp [applyTouch, h]

theorem capi_denied_if_already_sent (inp : CapiInput) (h : inp.eventIdSeen = true) :
    evaluateCapiDispatch inp = .duplicateNoop := by
  simp [evaluateCapiDispatch, h]

theorem capi_denied_under_global_dnd (inp : CapiInput)
    (hUnseen : inp.eventIdSeen = false) (hDnd : inp.globalDnd = true) :
    evaluateCapiDispatch inp = .denyGlobalDnd := by
  simp [evaluateCapiDispatch, hUnseen, hDnd]

theorem capi_denied_without_consent (inp : CapiInput)
    (hUnseen : inp.eventIdSeen = false) (hDnd : inp.globalDnd = false)
    (hConsent : inp.hasTrackingConsent = false) :
    evaluateCapiDispatch inp = .denyNoConsent := by
  simp [evaluateCapiDispatch, hUnseen, hDnd, hConsent]

theorem capi_denied_if_raw_pii (inp : CapiInput)
    (hUnseen : inp.eventIdSeen = false) (hDnd : inp.globalDnd = false)
    (hConsent : inp.hasTrackingConsent = true) (hRaw : inp.piiHashed = false) :
    evaluateCapiDispatch inp = .denyUnHashedPii := by
  simp [evaluateCapiDispatch, hUnseen, hDnd, hConsent, hRaw]

theorem capi_denied_without_posted_revenue (inp : CapiInput)
    (hUnseen : inp.eventIdSeen = false) (hDnd : inp.globalDnd = false)
    (hConsent : inp.hasTrackingConsent = true) (hHashed : inp.piiHashed = true)
    (hReq : inp.requiresPostedRevenue = true)
    (hBad : inp.sourcePosted = false ∨ inp.revenueMinor = 0) :
    evaluateCapiDispatch inp = .denyUnverifiedRevenue := by
  cases hBad with
  | inl hp => simp [evaluateCapiDispatch, hUnseen, hDnd, hConsent, hHashed, hReq, hp]
  | inr hr => simp [evaluateCapiDispatch, hUnseen, hDnd, hConsent, hHashed, hReq, hr]

theorem capi_requires_pqc_signed_outbox (inp : CapiInput)
    (hNotSigned : inp.pqcSigned = false) :
    evaluateCapiDispatch inp ≠ .admitted := by
  unfold evaluateCapiDispatch
  split <;> try decide
  split <;> try decide
  split <;> try decide
  split <;> try decide
  split <;> try decide
  simp [hNotSigned]

theorem capi_admitted_implies_all_six_guards (inp : CapiInput)
    (hAdm : evaluateCapiDispatch inp = .admitted) :
    inp.eventIdSeen = false ∧
    inp.globalDnd = false ∧
    inp.hasTrackingConsent = true ∧
    inp.piiHashed = true ∧
    inp.pqcSigned = true ∧
    (inp.requiresPostedRevenue = false ∨ (inp.sourcePosted = true ∧ inp.revenueMinor > 0)) := by
  unfold evaluateCapiDispatch at hAdm
  cases h1 : inp.eventIdSeen <;> simp [h1] at hAdm
  cases h2 : inp.globalDnd <;> simp [h2] at hAdm
  cases h3 : inp.hasTrackingConsent <;> simp [h3] at hAdm
  cases h4 : inp.piiHashed <;> simp [h4] at hAdm
  cases h5 : inp.requiresPostedRevenue <;> simp [h5] at hAdm
  · cases h6 : inp.pqcSigned <;> simp [h6] at hAdm
    exact ⟨rfl, rfl, rfl, rfl, rfl, Or.inl rfl⟩
  · cases h7 : inp.sourcePosted <;> simp [h7] at hAdm
    by_cases h8 : inp.revenueMinor = 0
    · simp [h8] at hAdm
    · simp [h8] at hAdm
      cases h6 : inp.pqcSigned <;> simp [h6] at hAdm
      exact ⟨rfl, rfl, rfl, rfl, rfl, Or.inr ⟨rfl, Nat.pos_of_ne_zero h8⟩⟩

theorem six_channel_dnd_blocks_inbox_reply (globalDnd : Bool) (chDnd : ChannelDnd) :
    (globalDnd = true ∨ chDnd ≠ .inactive) → canSendInboxReply globalDnd chDnd = false := by
  intro h
  cases h with
  | inl hg => simp [canSendInboxReply, hg]
  | inr hc =>
      cases chDnd with
      | inactive => contradiction
      | active => simp [canSendInboxReply]
      | permanent => simp [canSendInboxReply]

theorem cash_roas_zero_spend_safe_and_monotonic (rev1 rev2 spend : Nat)
    (hLe : rev1 ≤ rev2) :
    computeRoasBps rev1 0 = 0 ∧
    computeRoasBps rev1 spend ≤ computeRoasBps rev2 spend := by
  constructor
  · simp [computeRoasBps]
  · by_cases hs : spend = 0
    · simp [computeRoasBps, hs]
    · simp [computeRoasBps, hs]
      exact Nat.div_le_div_right (Nat.mul_le_mul_right 10000 hLe)

#print axioms first_touch_immutable
#print axioms first_touch_captures_initial
#print axioms last_touch_always_updates
#print axioms capi_denied_if_already_sent
#print axioms capi_denied_under_global_dnd
#print axioms capi_denied_without_consent
#print axioms capi_denied_if_raw_pii
#print axioms capi_denied_without_posted_revenue
#print axioms capi_requires_pqc_signed_outbox
#print axioms capi_admitted_implies_all_six_guards
#print axioms six_channel_dnd_blocks_inbox_reply
#print axioms cash_roas_zero_spend_safe_and_monotonic

end Statera.AttributionAndCapi
