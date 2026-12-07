/-!
  Statera.Growth — Formal Verification of Slice S6 GoHighLevel CRM, Workflows, Consent & Snapshots
  Derived from clean-room GoHighLevel public API v2/v3 & practitioner RE
  (docs/re/05-gohighlevel-crm-workflows-snapshots.md & 06-gohighlevel-complete-system-map-and-dhh-rethink.md):
    14 kernel-checked theorems closing runaway SMS/workflow loops, EU DSGVO/DND bypasses,
    contact-merge DND downgrades, review storms, destructive snapshot overwrites,
    and calendar overlap bypasses.

  Zero `sorry` / `sorryAx`. Kernel-verified in Lean 4.
-/

namespace Statera.Growth

inductive DndStatus where
  | inactive
  | active
  | permanent
  deriving Repr, DecidableEq

inductive ConsentBasis where
  | consent
  | contract
  | legitimateInterest
  deriving Repr, DecidableEq

inductive SendPurpose where
  | promo
  | transactional
  | review
  | missedCall
  deriving Repr, DecidableEq

inductive SendDecision where
  | allowSend
  | deferQuietWindow
  | holdNeedsCarrierPrice
  | denyBlockedDndOrConsent
  deriving Repr, DecidableEq

inductive WorkflowActionKind where
  | sendMessage
  | addTag
  | moveStage
  | draftQuote
  | createTask
  deriving Repr, DecidableEq

/-- 1. Workflow `goto` admission gate: any `goto` edge MUST carry a positive `maxVisits` budget. -/
def admitWorkflowEdge (isGoto : Bool) (maxVisits : Nat) : Bool :=
  if isGoto then maxVisits > 0 else true

/-- Theorem 1: A `goto` workflow edge with `maxVisits = 0` is strictly refused. -/
theorem goto_requires_budget :
    admitWorkflowEdge true 0 = false := by
  rfl

/-- 2. Step execution under a visit budget: once `visits ≥ maxVisits`, enrollment halts `stopped_budget`. -/
inductive EnrollStepOutcome where
  | fired
  | stoppedBudget
  | duplicateNoop
  deriving Repr, DecidableEq

def evalGotoStep (visits maxVisits : Nat) : Nat × EnrollStepOutcome :=
  if visits ≥ maxVisits then (visits, EnrollStepOutcome.stoppedBudget)
  else (visits + 1, EnrollStepOutcome.fired)

/-- Theorem 2: Visit budget strictly bounds workflow loop execution. -/
theorem visit_budget_bounds_enrollment (visits maxVisits : Nat) (h : visits ≥ maxVisits) :
    evalGotoStep visits maxVisits = (visits, EnrollStepOutcome.stoppedBudget) := by
  unfold evalGotoStep
  simp [h]

/-- 3. Idempotent workflow step effect keyed by `(company, enrollment, step, effect_key)`. -/
def applyStepEffect (seenKeys : List Nat) (effectKey : Nat) : List Nat × EnrollStepOutcome :=
  if effectKey ∈ seenKeys then (seenKeys, EnrollStepOutcome.duplicateNoop)
  else (effectKey :: seenKeys, EnrollStepOutcome.fired)

/-- Theorem 3: Evaluating the same workflow step effect twice produces at most one outbound row. -/
theorem step_effect_idempotent (seen : List Nat) (k : Nat) :
    let (seen1, _) := applyStepEffect seen k
    applyStepEffect seen1 k = (seen1, EnrollStepOutcome.duplicateNoop) := by
  unfold applyStepEffect
  by_cases hm : k ∈ seen <;> simp [hm]

/-- 4. Workflow re-entry guard: when `allowReentry = false`, second enrollment is rejected. -/
def enrollContact (allowReentry : Bool) (alreadyEnrolled : Bool) : Bool :=
  if !allowReentry && alreadyEnrolled then false else true

/-- Theorem 4: Disabling re-entry guarantees a contact enrolls at most once. -/
theorem reentry_off_is_once :
    enrollContact false true = false := by
  rfl

/-- 5. Outbound DND + EU DSGVO Consent + Quiet-Window + Carrier-Cost Gate. -/
def isBlockedByDndOrConsent (globalDnd : Bool) (chDnd : DndStatus)
    (purpose : SendPurpose) (hasExplicitConsent : Bool) : Bool :=
  globalDnd ||
  (chDnd == DndStatus.active) ||
  (chDnd == DndStatus.permanent) ||
  (purpose == SendPurpose.promo && !hasExplicitConsent)

def evaluateSendIntent (globalDnd : Bool) (chDnd : DndStatus) (purpose : SendPurpose)
    (hasExplicitConsent : Bool) (inQuietWindow : Bool) (hasKnownCarrierPrice : Bool) : SendDecision :=
  if isBlockedByDndOrConsent globalDnd chDnd purpose hasExplicitConsent then
    SendDecision.denyBlockedDndOrConsent
  else if !hasKnownCarrierPrice then
    SendDecision.holdNeedsCarrierPrice
  else if purpose == SendPurpose.promo && inQuietWindow then
    SendDecision.deferQuietWindow
  else
    SendDecision.allowSend

/-- Theorem 5: Global DND, active/permanent channel DND, or missing promo DSGVO consent ALWAYS blocks send. -/
theorem no_send_when_blocked (gd : Bool) (cd : DndStatus) (p : SendPurpose)
    (hc qw kp : Bool) (hblk : isBlockedByDndOrConsent gd cd p hc = true) :
    evaluateSendIntent gd cd p hc qw kp = SendDecision.denyBlockedDndOrConsent := by
  unfold evaluateSendIntent
  simp [hblk]

/-- 6. Agent cannot clear a permanent opt-out (even with human_cosigned!). -/
def agentUpdateDnd (current target : DndStatus) (_humanCosigned : Bool) : DndStatus :=
  match current with
  | DndStatus.permanent => DndStatus.permanent
  | _ => target

/-- Theorem 6: No AI agent action can clear a `permanent` channel opt-out. -/
theorem agent_cannot_clear_permanent_opt_out (target : DndStatus) (cosigned : Bool) :
    agentUpdateDnd DndStatus.permanent target cosigned = DndStatus.permanent := by
  rfl

/-- 7. Quiet-hours deferral produces at most one deferred send job per intent. -/
def scheduleQuietDeferral (alreadyDeferred : Bool) : Bool × Bool :=
  if alreadyDeferred then (true, false) else (true, true)

/-- Theorem 7: A quiet-window send defers once; re-evaluating does not queue a second job. -/
theorem quiet_window_defers_once :
    let (s1, created1) := scheduleQuietDeferral false
    let (s2, created2) := scheduleQuietDeferral s1
    created1 = true ∧ s2 = true ∧ created2 = false := by
  decide

/-- 8. Review-request anti-storm guard: at most one review request per `(contact, source_doc)`. -/
def insertReviewRequest (existingSources : List Nat) (sourceDoc : Nat) (allowedByDnd : Bool) :
    List Nat × Bool :=
  if !allowedByDnd then (existingSources, false)
  else if sourceDoc ∈ existingSources then (existingSources, false)
  else (sourceDoc :: existingSources, true)

/-- Theorem 8: Re-requesting a review for the same source document is rejected. -/
theorem one_review_request_per_source (srcs : List Nat) (doc : Nat) (hmem : doc ∈ srcs) (ok : Bool) :
    (insertReviewRequest srcs doc ok).2 = false := by
  unfold insertReviewRequest
  cases ok <;> simp [hmem]

/-- 9 & 10. Portable Agency Snapshots: never delete operational rows & reject stale overwrites. -/
structure VaultState where
  operationalRows : Nat
  assetVersion    : Nat
  deriving Repr, DecidableEq

inductive SnapshotOutcome where
  | applied
  | rejectedStaleVersion
  deriving Repr, DecidableEq

def applySnapshotAsset (v : VaultState) (expectedVersion newVersion : Nat) (explicitOverride : Bool) :
    VaultState × SnapshotOutcome :=
  if v.assetVersion > expectedVersion && !explicitOverride then
    (v, SnapshotOutcome.rejectedStaleVersion)
  else
    ({ operationalRows := v.operationalRows, assetVersion := newVersion }, SnapshotOutcome.applied)

/-- Theorem 9: Applying a Snapshot NEVER deletes operational rows (contacts, consent, ledger, reservations). -/
theorem snapshot_apply_never_deletes_operational_rows (v : VaultState) (ev nv : Nat) (ov : Bool) :
    (applySnapshotAsset v ev nv ov).1.operationalRows = v.operationalRows := by
  unfold applySnapshotAsset
  split <;> rfl

/-- Theorem 10: A stale Snapshot cannot overwrite a newer local asset without explicit override. -/
theorem snapshot_stale_version_rejected (v : VaultState) (ev nv : Nat) (hgt : v.assetVersion > ev) :
    applySnapshotAsset v ev nv false = (v, SnapshotOutcome.rejectedStaleVersion) := by
  unfold applySnapshotAsset
  simp [hgt]

/-- Theorem 11: Unknown carrier cost (`hasKnownCarrierPrice = false`) NEVER takes `allowSend`. -/
theorem unknown_carrier_cost_does_not_auto_send (gd : Bool) (cd : DndStatus)
    (p : SendPurpose) (hc qw : Bool) :
    evaluateSendIntent gd cd p hc qw false ≠ SendDecision.allowSend := by
  unfold evaluateSendIntent
  by_cases hblk : isBlockedByDndOrConsent gd cd p hc = true
  · simp [hblk]
  · simp [hblk]

/-- 12. Workflows can draft quotes, NEVER directly post to the double-entry ledger. -/
def workflowActionPostsLedger : WorkflowActionKind → Bool
  | WorkflowActionKind.sendMessage => false
  | WorkflowActionKind.addTag      => false
  | WorkflowActionKind.moveStage   => false
  | WorkflowActionKind.draftQuote  => false
  | WorkflowActionKind.createTask  => false

/-- Theorem 12: No admitted workflow action kind directly posts a ledger entry. -/
theorem workflow_cannot_post_ledger (a : WorkflowActionKind) :
    workflowActionPostsLedger a = false := by
  cases a <;> rfl

/-- 13. Contact merge lattice: strictest DND always wins (`permanent > active > inactive`). -/
def mergeDnd (a b : DndStatus) : DndStatus :=
  match a, b with
  | DndStatus.permanent, _ => DndStatus.permanent
  | _, DndStatus.permanent => DndStatus.permanent
  | DndStatus.active, _    => DndStatus.active
  | _, DndStatus.active    => DndStatus.active
  | DndStatus.inactive, DndStatus.inactive => DndStatus.inactive

/-- Theorem 13: Merging contacts never downgrades a `permanent` opt-out. -/
theorem merge_keeps_stricter_dnd (a b : DndStatus)
    (h : a = DndStatus.permanent ∨ b = DndStatus.permanent) :
    mergeDnd a b = DndStatus.permanent := by
  rcases h with rfl | rfl
  · rfl
  · cases a <;> rfl

/-- 14. Calendar booking has NO `ignoreFreeSlotValidation` bypass flag (strictly wraps half-open check). -/
def confirmCalendarSlot (overlapsExisting : Bool) : Bool :=
  !overlapsExisting

/-- Theorem 14: Overlapping calendar booking is unconditionally rejected (no bypass parameter exists). -/
theorem no_ignore_overlap_flag :
    confirmCalendarSlot true = false := by
  rfl

#print axioms goto_requires_budget
#print axioms visit_budget_bounds_enrollment
#print axioms step_effect_idempotent
#print axioms reentry_off_is_once
#print axioms no_send_when_blocked
#print axioms agent_cannot_clear_permanent_opt_out
#print axioms quiet_window_defers_once
#print axioms one_review_request_per_source
#print axioms snapshot_apply_never_deletes_operational_rows
#print axioms snapshot_stale_version_rejected
#print axioms unknown_carrier_cost_does_not_auto_send
#print axioms workflow_cannot_post_ledger
#print axioms merge_keeps_stricter_dnd
#print axioms no_ignore_overlap_flag

end Statera.Growth
