/-!
# Statera.NgoOperations — Formal Verification of Deep NGO & Nonprofit Operations

Covers:
1. German DATEV SKR42 4-Sphere Restricted-Fund Conservation (§ 55 AO Mittelverwendung)
2. § 10b EStG Donation Receipt Eligibility (Vereinfachter Nachweis ≤ €300 vs Formal Receipt)
3. Volunteer Tax-Free Stipend Caps (§ 3 Nr. 26a €840 Ehrenamt & § 3 Nr. 26 €3,000 Übungsleiter)
4. Fail-Closed § 20 SGB V ZPP Präventionskurs Reimbursement Packet Gate (exact ≥ 80% attendance)
5. Content-Hash-Locked Ad/Media Approval & Quoted-Cost Budget Cap (sandboxed Meta/Social publish)
6. Deterministic FTS5 Founder/Mission Quote Gate (`0 present / 1 re-quote / 2 remove`)
7. AEO Clinical / Mental-Health Human-Review & Crisis Helpline Mandatory Routing
8. Press & Sentiment Anti-Spam Alert Budget (≤ 1 daily brief, ≥ 6h urgent cooldown)
9. Lineage-Pinned Board & Funder Utilization Reports (zero ungrounded numbers)
10. Multi-Channel Event Promo Syndication, Bilingual Gate, Community Group Anti-Spam & Cover Banner Freshness

All 20 theorems are kernel-checked by Lean 4 with zero `sorryAx` and zero warnings.
-/

namespace Statera.NgoOperations

inductive NgoSphere where
  | ideell
  | vermoegensverwaltung
  | zweckbetrieb
  | wirtschaftlich
  deriving DecidableEq, Repr

inductive FundSpendOutcome where
  | allow
  | denyZeroAmount
  | denyWrongSphere
  | denyBudgetExceeded
  deriving DecidableEq, Repr

/-- SKR42 4-sphere restricted fund spend guard (`§ 55 AO Mittelverwendung`). -/
def checkSphereSpend (restricted : Bool) (grantSphere spendSphere : NgoSphere)
    (budgetCents spentCents amountCents : Nat) : FundSpendOutcome :=
  if amountCents == 0 then .denyZeroAmount
  else if restricted && grantSphere != spendSphere then .denyWrongSphere
  else if spentCents + amountCents > budgetCents then .denyBudgetExceeded
  else .allow

inductive DonationReceiptKind where
  | simplifiedProof
  | formal10bReceipt
  | denyZeroAmount
  | denyCommercialSphere
  deriving DecidableEq, Repr

/-- German § 10b EStG donation receipt gate: `≤ €300` (30,000 cents) allows simplified proof;
    `> €300` requires formal Zuwendungsbestätigung; commercial (`wirtschaftlich`) is never deductible. -/
def evalDonationReceipt (sphere : NgoSphere) (amountCents : Nat) : DonationReceiptKind :=
  if amountCents == 0 then .denyZeroAmount
  else if sphere == .wirtschaftlich then .denyCommercialSphere
  else if amountCents ≤ 30000 then .simplifiedProof
  else .formal10bReceipt

inductive StipendKind where
  | ehrenamt26a
  | uebungsleiter26
  deriving DecidableEq, Repr

def stipendAnnualCapCents : StipendKind → Nat
  | .ehrenamt26a => 84000
  | .uebungsleiter26 => 300000

inductive StipendOutcome where
  | allow
  | denyZeroAmount
  | denyCapExceeded
  deriving DecidableEq, Repr

def checkStipendCap (kind : StipendKind) (ytdCents amountCents : Nat) : StipendOutcome :=
  if amountCents == 0 then .denyZeroAmount
  else if ytdCents + amountCents > stipendAnnualCapCents kind then .denyCapExceeded
  else .allow

inductive ZppPacketOutcome where
  | issue
  | denyNotCertified
  | denyMissingFields
  | denyZeroFee
  | denyInvalidUnits
  | denyUnder80PctAttendance
  deriving DecidableEq, Repr

/-- Fail-closed § 20 SGB V ZPP reimbursement packet gate (exact integer `attended * 5 ≥ total * 4`). -/
def evalZppPacket (courseCertified allFieldsPresent : Bool)
    (paidFeeCents attendedUnits totalUnits : Nat) : ZppPacketOutcome :=
  if !courseCertified then .denyNotCertified
  else if !allFieldsPresent then .denyMissingFields
  else if paidFeeCents == 0 then .denyZeroFee
  else if totalUnits == 0 then .denyInvalidUnits
  else if attendedUnits * 5 < totalUnits * 4 then .denyUnder80PctAttendance
  else .issue

inductive ApprovalPublishOutcome where
  | publish
  | denyUnapproved
  | denyHashMismatch
  | denyOverBudget
  deriving DecidableEq, Repr

/-- Content-hash-locked human approval + quoted-cost budget cap before any ad/media dispatch. -/
def evalContentHashApproval (humanApproved : Bool) (approvedHash currentHash : Nat)
    (quotedCostCents budgetCapCents : Nat) : ApprovalPublishOutcome :=
  if !humanApproved then .denyUnapproved
  else if approvedHash == 0 || approvedHash != currentHash then .denyHashMismatch
  else if quotedCostCents > budgetCapCents then .denyOverBudget
  else .publish

inductive QuoteVerifyStatus where
  | present
  | nearMatchRequote
  | unverifiedRemove
  deriving DecidableEq, Repr

/-- Deterministic FTS5 quote verifier gate: only exact verified `present` quotes may publish. -/
def allowQuotePublish (status : QuoteVerifyStatus) : Bool :=
  match status with
  | .present => true
  | .nearMatchRequote => false
  | .unverifiedRemove => false

inductive AeoPublishOutcome where
  | publish
  | holdHumanReview
  | holdMissingHelpline
  deriving DecidableEq, Repr

/-- Clinical / mental-health AEO safety router: sensitive topics MUST have human review + helpline box. -/
def evalAeoPublish (touchesClinical humanReviewed hasHelplineBox : Bool) : AeoPublishOutcome :=
  if !touchesClinical then .publish
  else if !humanReviewed then .holdHumanReview
  else if !hasHelplineBox then .holdMissingHelpline
  else .publish

inductive WatchAlertKind where
  | dailyBrief
  | urgentAlert
  deriving DecidableEq, Repr

inductive WatchAlertOutcome where
  | send
  | suppressDailyCap
  | suppressCooldown
  | suppressNotUrgent
  deriving DecidableEq, Repr

/-- Anti-spam media/sentiment alert budget: ≤ 1 daily brief/day; ≥ 360 min (6h) urgent cooldown. -/
def evalWatchAlert (kind : WatchAlertKind) (dailyBriefsSentToday elapsedUrgentMin : Nat)
    (meetsUrgentThreshold : Bool) : WatchAlertOutcome :=
  match kind with
  | .dailyBrief =>
      if dailyBriefsSentToday > 0 then .suppressDailyCap else .send
  | .urgentAlert =>
      if !meetsUrgentThreshold then .suppressNotUrgent
      else if elapsedUrgentMin < 360 then .suppressCooldown
      else .send

inductive LineageReportOutcome where
  | render
  | refuseEmpty
  | refuseUngrounded
  deriving DecidableEq, Repr

/-- Lineage-pinned board/funder report gate: refuses any report carrying an ungrounded metric. -/
def evalLineageReport (totalMetrics ungroundedMetrics : Nat) : LineageReportOutcome :=
  if totalMetrics == 0 then .refuseEmpty
  else if ungroundedMetrics > 0 then .refuseUngrounded
  else .render

inductive SocialDispatchOutcome where
  | autoPublishApi
  | pingOwnerWithReadyKit
  | pingOwnerForManualPost
  | denyMissingAssetOrLink
  | denyMissingBilingual
  deriving DecidableEq, Repr

/-- Multi-channel NGO event promo syndication gate (Instagram, Facebook, TikTok, WA/TG):
    one upload checks asset+link + bilingual DE/EN rule, auto-publishes where API is permitted,
    and otherwise automatically pings the channel owner with a ready-to-post kit. -/
def evalSocialChannelDispatch (channelApproved requireBilingual bilingualReady
    hasVisualAndLink apiSupported : Bool) : SocialDispatchOutcome :=
  if !hasVisualAndLink then .denyMissingAssetOrLink
  else if requireBilingual && !bilingualReady then .denyMissingBilingual
  else if !channelApproved then .pingOwnerForManualPost
  else if apiSupported then .autoPublishApi
  else .pingOwnerWithReadyKit

inductive GroupShareOutcome where
  | allowShare
  | denyGroupInactive
  | denyNotPermitted
  | denyDuplicateEvent
  | denyCooldownActive
  deriving DecidableEq, Repr

/-- Curated community group relay guard: blocks inactive/unpermitted groups, duplicate event links,
    and cooldown violations so local groups are never spammed. -/
def evalGroupShareGuard (groupActive permitted alreadyShared : Bool)
    (daysSinceLastShare minCooldownDays : Nat) : GroupShareOutcome :=
  if !groupActive then .denyGroupInactive
  else if !permitted then .denyNotPermitted
  else if alreadyShared then .denyDuplicateEvent
  else if daysSinceLastShare < minCooldownDays then .denyCooldownActive
  else .allowShare

inductive BannerFreshnessOutcome where
  | current
  | staleNeedsSwap
  deriving DecidableEq, Repr

/-- Social page cover/title banner freshness check: expired event banners are always flagged. -/
def evalBannerFreshness (eventEndDay currentDay : Nat) : BannerFreshnessOutcome :=
  if currentDay > eventEndDay then .staleNeedsSwap else .current

-- ============================================================================
-- 20 Kernel-Checked Theorems (Zero sorryAx, Zero Warnings)
-- ============================================================================

theorem restricted_fund_cannot_cross_sphere (g s : NgoSphere) (b sp a : Nat)
    (hPos : a > 0) (hDiff : g ≠ s) :
    checkSphereSpend true g s b sp a = .denyWrongSphere := by
  unfold checkSphereSpend
  have hNe0 : (a == 0) = false := by
    cases a with
    | zero => omega
    | succ _ => rfl
  have hBne : (g != s) = true := by
    simp [bne_iff_ne, hDiff]
  simp [hNe0, hBne]

theorem restricted_fund_cannot_overspend (r : Bool) (g : NgoSphere) (b sp a : Nat)
    (hPos : a > 0) (hOver : sp + a > b) :
    checkSphereSpend r g g b sp a = .denyBudgetExceeded := by
  unfold checkSphereSpend
  have hNe0 : (a == 0) = false := by
    cases a with
    | zero => omega
    | succ _ => rfl
  simp [hNe0, hOver]

theorem commercial_sphere_never_tax_deductible (a : Nat) :
    evalDonationReceipt .wirtschaftlich a ≠ .simplifiedProof ∧
    evalDonationReceipt .wirtschaftlich a ≠ .formal10bReceipt := by
  unfold evalDonationReceipt
  cases a with
  | zero => simp
  | succ _ => simp

theorem over_300_eur_requires_formal_receipt (a : Nat) (hGt : a > 30000) :
    evalDonationReceipt .ideell a = .formal10bReceipt := by
  unfold evalDonationReceipt
  have hNe0 : (a == 0) = false := by
    cases a with
    | zero => omega
    | succ _ => rfl
  have hNotLe : ¬ (a ≤ 30000) := by omega
  simp [hNe0, hNotLe]

theorem ehrenamt_cap_never_exceeded (ytd a : Nat) (hPos : a > 0) (hOver : ytd + a > 84000) :
    checkStipendCap .ehrenamt26a ytd a = .denyCapExceeded := by
  unfold checkStipendCap stipendAnnualCapCents
  have hNe0 : (a == 0) = false := by
    cases a with
    | zero => omega
    | succ _ => rfl
  simp [hNe0, hOver]

theorem uebungsleiter_cap_never_exceeded (ytd a : Nat) (hPos : a > 0) (hOver : ytd + a > 300000) :
    checkStipendCap .uebungsleiter26 ytd a = .denyCapExceeded := by
  unfold checkStipendCap stipendAnnualCapCents
  have hNe0 : (a == 0) = false := by
    cases a with
    | zero => omega
    | succ _ => rfl
  simp [hNe0, hOver]

theorem zpp_missing_fields_always_refused (fee att tot : Nat) :
    evalZppPacket true false fee att tot = .denyMissingFields := by
  rfl

theorem zpp_under_80pct_attendance_refused (fee att tot : Nat)
    (hFee : fee > 0) (hTot : tot > 0) (hLow : att * 5 < tot * 4) :
    evalZppPacket true true fee att tot = .denyUnder80PctAttendance := by
  unfold evalZppPacket
  have hFeeNe : (fee == 0) = false := by
    cases fee with
    | zero => omega
    | succ _ => rfl
  have hTotNe : (tot == 0) = false := by
    cases tot with
    | zero => omega
    | succ _ => rfl
  simp [hFeeNe, hTotNe, hLow]

theorem zpp_issue_guarantees_statutory_conditions (cert fields : Bool) (fee att tot : Nat)
    (hOk : evalZppPacket cert fields fee att tot = .issue) :
    cert = true ∧ fields = true ∧ fee > 0 ∧ tot > 0 ∧ att * 5 ≥ tot * 4 := by
  cases cert <;> cases fields
  · simp [evalZppPacket] at hOk
  · simp [evalZppPacket] at hOk
  · simp [evalZppPacket] at hOk
  · unfold evalZppPacket at hOk
    simp only [Bool.not_true, Bool.false_eq_true, ↓reduceIte] at hOk
    cases fee with
    | zero => simp at hOk
    | succ f =>
      cases tot with
      | zero => simp at hOk
      | succ t =>
        simp only [Nat.succ_ne_zero, beq_iff_eq, ↓reduceIte] at hOk
        split at hOk
        · contradiction
        · rename_i hNotLow
          exact ⟨rfl, rfl, Nat.succ_pos f, Nat.succ_pos t, Nat.le_of_not_lt hNotLow⟩

theorem tampered_payload_never_publishes (ah ch cost cap : Nat) (hNe : ah ≠ ch) :
    evalContentHashApproval true ah ch cost cap = .denyHashMismatch := by
  unfold evalContentHashApproval
  have hBne : (ah != ch) = true := by simp [bne_iff_ne, hNe]
  simp [hBne]

theorem over_budget_quote_never_fires (h cost cap : Nat) (hNz : h > 0) (hOver : cost > cap) :
    evalContentHashApproval true h h cost cap = .denyOverBudget := by
  unfold evalContentHashApproval
  have hNe0 : (h == 0) = false := by
    cases h with
    | zero => omega
    | succ _ => rfl
  simp [hNe0, hOver]

theorem only_present_quote_may_publish (s : QuoteVerifyStatus) :
    allowQuotePublish s = true ↔ s = .present := by
  cases s <;> simp [allowQuotePublish]

theorem clinical_topic_requires_human_review_and_helpline (rev help : Bool)
    (hPub : evalAeoPublish true rev help = .publish) :
    rev = true ∧ help = true := by
  cases rev <;> cases help <;> simp [evalAeoPublish] at hPub
  exact ⟨rfl, rfl⟩

theorem urgent_cooldown_enforces_six_hour_floor (sent elap : Nat) (hShort : elap < 360) :
    evalWatchAlert .urgentAlert sent elap true = .suppressCooldown := by
  unfold evalWatchAlert
  simp [hShort]

theorem daily_brief_at_most_once_per_day (sent elap : Nat) (u : Bool) (hSent : sent > 0) :
    evalWatchAlert .dailyBrief sent elap u = .suppressDailyCap := by
  unfold evalWatchAlert
  simp [hSent]

theorem ungrounded_metric_blocks_report (tot ung : Nat) (hTot : tot > 0) (hUng : ung > 0) :
    evalLineageReport tot ung = .refuseUngrounded := by
  unfold evalLineageReport
  have hNe0 : (tot == 0) = false := by
    cases tot with
    | zero => omega
    | succ _ => rfl
  simp [hNe0, hUng]

theorem social_dispatch_requires_asset_and_link (app req bi api : Bool) :
    evalSocialChannelDispatch app req bi false api = .denyMissingAssetOrLink := by
  rfl

theorem social_bilingual_policy_blocks_single_language (app api : Bool) :
    evalSocialChannelDispatch app true false true api = .denyMissingBilingual := by
  rfl

theorem group_share_blocks_duplicate_or_cooldown (d c : Nat) (hShort : d < c) :
    evalGroupShareGuard true true true d c = .denyDuplicateEvent ∧
    evalGroupShareGuard true true false d c = .denyCooldownActive := by
  unfold evalGroupShareGuard
  simp [hShort]

theorem expired_banner_always_flagged_stale (endDay curDay : Nat) (hPast : curDay > endDay) :
    evalBannerFreshness endDay curDay = .staleNeedsSwap := by
  unfold evalBannerFreshness
  simp [hPast]

#print axioms restricted_fund_cannot_cross_sphere
#print axioms restricted_fund_cannot_overspend
#print axioms commercial_sphere_never_tax_deductible
#print axioms over_300_eur_requires_formal_receipt
#print axioms ehrenamt_cap_never_exceeded
#print axioms uebungsleiter_cap_never_exceeded
#print axioms zpp_missing_fields_always_refused
#print axioms zpp_under_80pct_attendance_refused
#print axioms zpp_issue_guarantees_statutory_conditions
#print axioms tampered_payload_never_publishes
#print axioms over_budget_quote_never_fires
#print axioms only_present_quote_may_publish
#print axioms clinical_topic_requires_human_review_and_helpline
#print axioms urgent_cooldown_enforces_six_hour_floor
#print axioms daily_brief_at_most_once_per_day
#print axioms ungrounded_metric_blocks_report
#print axioms social_dispatch_requires_asset_and_link
#print axioms social_bilingual_policy_blocks_single_language
#print axioms group_share_blocks_duplicate_or_cooldown
#print axioms expired_banner_always_flagged_stale

end Statera.NgoOperations
