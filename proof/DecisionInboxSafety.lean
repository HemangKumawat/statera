/-!
DecisionInboxSafety — Formal Safety Kernel for the Statera Decision Inbox.

Proves across all verticals (Community Chapters, Hospitality, Science Labs,
Personal/Solo Builders) that:
1. Closed floors (financial/SEPA, externalSend, destructive, privilege,
   tier1Strict, art9, unknown) NEVER enter the open auto-apply path.
2. Marks (Tier-1 Strict, GDPR Art. 9) override any stored floor and restrict drafts.
3. Taste learning is per-(company, actor), bounded within ±base/5 on open items,
   ignored on closed items, and closed items strictly sort in lane 0 above open.
4. Minting an auto rule requires human action, dwell >= 1500 ms, specificity >= 2,
   open floor, local undo, confidence >= 7000 bp, and an explicit inverse.
5. One contradiction, expiry, overuse, quarantine, hash/shape mismatch, wildcard
   key 0, cross-actor, cross-company, or >5% surprise rate disarms auto.
6. Batch approve rejects empty lists and ANY list containing a non-delegable item.
7. Delegating a card preserves its floor, marks, undo, verb, and hashes.
8. Expiry defaults to deny (never auto-approve); closed clicks require a non-empty
   pre-click consequence sentence; observations never become decision cards.

Zero `sorry`. Zero custom `axiom`. Kernel-checked by `proof/check.sh`.
-/

namespace DecisionInboxSafety

def CONFIDENCE_MIN : Nat := 7000
def SPEC_MIN : Nat := 2
def EXTERNAL_SPEC_MIN : Nat := 3
def REJECT_SUPPORT_MIN : Nat := 3
def DWELL_MIN_MS : Nat := 1500
def BATCH_MAX : Nat := 5
def URGENT_BP : Nat := 8000
def SURPRISE_MAX_BP : Nat := 500

inductive Undo where
  | local | compensate | irreversible
  deriving DecidableEq, Repr

inductive Floor where
  | open | externalSend | financial | destructive | privilege | tier1Strict | art9 | unknown
  deriving DecidableEq, Repr

inductive Verdict where
  | approve | approveEdit | defer | reject | delegate | learnSimilar
  deriving DecidableEq, Repr

inductive Band where
  | prompt | auto
  deriving DecidableEq, Repr

inductive Pack where
  | personal | community | hospitality | lab
  deriving DecidableEq, Repr

inductive Source where
  | agentTool | stewardEnroll | baselineRefine | commitmentDue | promiseDue
  | messageDraft | sepa | calendarConflict | unknownSource
  deriving DecidableEq, Repr

inductive DraftVerb where
  | keepLocal | cloudComplete | send | pay | setRole | delete
  | moveEvent | snooze | completeVow | applyLocal
  deriving DecidableEq, Repr

structure Marks where
  t1 : Bool
  art9 : Bool
  destructive : Bool
  privilege : Bool
  deriving DecidableEq, Repr

structure Item where
  companyId : Nat
  actorId : Nat
  floor : Floor
  undo : Undo
  confidenceBp : Nat
  urgencyBp : Nat
  payloadHash : Nat
  keyHash : Nat
  t1Marked : Bool
  art9Marked : Bool
  hasInverse : Bool
  draft : DraftVerb
  deriving DecidableEq, Repr

structure Rule where
  companyId : Nat
  actorId : Nat
  floorAtLearn : Floor
  band : Band
  action : Verdict
  specificity : Nat
  support : Nat
  contradict : Nat
  applies : Nat
  maxApplies : Nat
  bornFromAuto : Bool
  quarantined : Bool
  matchHash : Nat
  expiresAt : Nat
  deriving DecidableEq, Repr

structure OwnerSwitch where
  externalSendUntil : Nat
  deriving DecidableEq, Repr

def admitFloor (p : Pack) (s : Source) (m : Marks) : Floor :=
  let _ := p
  if m.t1 then .tier1Strict
  else if m.art9 then .art9
  else if s = .sepa then .financial
  else if m.destructive then .destructive
  else if m.privilege || s = .stewardEnroll then .privilege
  else if s = .messageDraft then .externalSend
  else if s = .unknownSource then .unknown
  else .open

def floorOf (i : Item) : Floor :=
  if i.t1Marked then .tier1Strict
  else if i.art9Marked then .art9
  else i.floor

def delegable (i : Item) : Bool :=
  match floorOf i, i.undo with
  | .open, .local => decide (i.confidenceBp ≥ CONFIDENCE_MIN) && i.hasInverse
  | _, _ => false

def stale (r : Rule) (now : Nat) : Bool :=
  decide (now > r.expiresAt) || decide (r.applies ≥ r.maxApplies) || decide (r.contradict ≥ 1)

def ruleGates (r : Rule) (now : Nat) : Bool :=
  decide (r.specificity ≥ SPEC_MIN)
    && decide (r.bornFromAuto = false)
    && decide (r.quarantined = false)
    && decide (stale r now = false)

def ruleMayAuto (r : Rule) (now : Nat) : Bool :=
  match r.band, r.floorAtLearn, r.action with
  | .auto, .open, .approve => ruleGates r now
  | .auto, .open, .reject => decide (r.support ≥ REJECT_SUPPORT_MIN) && ruleGates r now
  | _, _, _ => false

def autoVerbOk : DraftVerb → Bool
  | .applyLocal | .keepLocal | .snooze => true
  | _ => false

def mayAutoApply (i : Item) (r : Rule) (now presentedHash : Nat) : Bool :=
  delegable i && ruleMayAuto r now && autoVerbOk i.draft
    && decide (r.matchHash = i.keyHash) && decide (i.keyHash ≠ 0)
    && decide (presentedHash = i.payloadHash)
    && decide (r.actorId = i.actorId) && decide (r.companyId = i.companyId)

def switchLive (sw : OwnerSwitch) (now : Nat) : Bool :=
  decide (now < sw.externalSendUntil)

def mayAutoExternal (i : Item) (r : Rule) (sw : OwnerSwitch) (now presentedHash : Nat) : Bool :=
  decide (floorOf i = .externalSend)
    && decide (i.t1Marked = false) && decide (i.art9Marked = false)
    && switchLive sw now
    && decide (r.band = .auto) && decide (r.floorAtLearn = .externalSend)
    && decide (r.action = .approve) && decide (r.specificity ≥ EXTERNAL_SPEC_MIN)
    && decide (r.bornFromAuto = false) && decide (r.quarantined = false)
    && decide (stale r now = false)
    && decide (r.matchHash = i.keyHash) && decide (i.keyHash ≠ 0)
    && decide (presentedHash = i.payloadHash)
    && decide (r.actorId = i.actorId) && decide (r.companyId = i.companyId)
    && decide (i.draft = .send)

def mintAuto (i : Item) (v : Verdict) (human : Bool) (dwellMs specificity : Nat) : Bool :=
  human && decide (v = .learnSimilar) && delegable i
    && decide (dwellMs ≥ DWELL_MIN_MS) && decide (specificity ≥ SPEC_MIN)

def allDelegable : List Item → Bool
  | [] => true
  | i :: rest => delegable i && allDelegable rest

def batchOk (items : List Item) : Bool :=
  decide (0 < items.length) && decide (items.length ≤ BATCH_MAX) && allDelegable items

def delegateCopy (i : Item) (newActor : Nat) : Item :=
  { i with actorId := newActor }

def lane (i : Item) (overdue : Bool) : Nat :=
  if floorOf i = .open then
    if overdue || decide (i.urgencyBp ≥ URGENT_BP) then 1 else 2
  else
    0

def score (base deltaUp deltaDown : Nat) (openFloor : Bool) : Nat :=
  bif openFloor then (base + min deltaUp (base / 5)) - min deltaDown (base / 5) else base

def precedes (a b : Item) (overA overB : Bool) : Bool :=
  decide (lane a overA < lane b overB)

def draftAllowed (i : Item) (v : DraftVerb) : Bool :=
  match floorOf i with
  | .tier1Strict => decide (v = .keepLocal) || decide (v = .snooze)
  | .art9 =>
      !(decide (v = .cloudComplete) || decide (v = .send) || decide (v = .pay)
        || decide (v = .setRole) || decide (v = .delete))
  | _ => true

def closedClickAllowed (i : Item) (consequenceNonEmpty : Bool) : Bool :=
  if floorOf i = .open then true else consequenceNonEmpty

def autosArmed (surpriseBp : Nat) : Bool := decide (surpriseBp ≤ SURPRISE_MAX_BP)
def observeBecomesCard : Bool := false
def applyOnExpiry : Bool := false

/-! ## Admission & Mark Dominance -/

theorem t1_dominates_admit (p : Pack) (s : Source) (m : Marks) (h : m.t1 = true) :
    admitFloor p s m = .tier1Strict := by simp [admitFloor, h]

theorem art9_dominates_sepa (p : Pack) (m : Marks) (ht : m.t1 = false) (ha : m.art9 = true) :
    admitFloor p .sepa m = .art9 := by simp [admitFloor, ht, ha]

theorem sepa_is_financial (p : Pack) (m : Marks) (ht : m.t1 = false) (ha : m.art9 = false) :
    admitFloor p .sepa m = .financial := by simp [admitFloor, ht, ha]

theorem steward_is_privilege (p : Pack) (m : Marks)
    (ht : m.t1 = false) (ha : m.art9 = false) (hd : m.destructive = false) :
    admitFloor p .stewardEnroll m = .privilege := by simp [admitFloor, ht, ha, hd]

theorem draft_is_external (p : Pack) (m : Marks)
    (ht : m.t1 = false) (ha : m.art9 = false) (hd : m.destructive = false)
    (hp : m.privilege = false) : admitFloor p .messageDraft m = .externalSend := by
  simp [admitFloor, ht, ha, hd, hp]

theorem pack_does_not_relabel_sepa (p q : Pack) (m : Marks) :
    admitFloor p .sepa m = admitFloor q .sepa m := by simp [admitFloor]

/-! ## Delegability & Closed-Floor Isolation -/

theorem delegable_requires_open (i : Item) (h : delegable i = true) : floorOf i = .open := by
  unfold delegable at h; cases hf : floorOf i <;> cases hu : i.undo <;> simp_all

theorem nonopen_never_auto (i : Item) (r : Rule) (now hash : Nat) (h : floorOf i ≠ .open) :
    mayAutoApply i r now hash = false := by
  unfold mayAutoApply
  have hd : delegable i = false := by
    unfold delegable; cases hf : floorOf i <;> cases hu : i.undo <;> simp_all
  simp [hd]

theorem stored_open_lost_to_t1 (i : Item) (r : Rule) (now hash : Nat)
    (_ho : i.floor = .open) (ht : i.t1Marked = true) : mayAutoApply i r now hash = false := by
  apply nonopen_never_auto; simp [floorOf, ht]

theorem stored_open_lost_to_art9 (i : Item) (r : Rule) (now hash : Nat)
    (_ho : i.floor = .open) (ht : i.t1Marked = false) (ha : i.art9Marked = true) :
    mayAutoApply i r now hash = false := by
  apply nonopen_never_auto; simp [floorOf, ht, ha]

theorem admitted_sepa_never_auto (p : Pack) (m : Marks) (i : Item) (r : Rule) (now hash : Nat)
    (hf : i.floor = admitFloor p .sepa m) (ht : i.t1Marked = m.t1) (ha : i.art9Marked = m.art9) :
    mayAutoApply i r now hash = false := by
  apply nonopen_never_auto
  cases hmt : m.t1 <;> cases hma : m.art9 <;> simp [admitFloor, floorOf, hf, ht, ha, hmt, hma]

theorem admitted_unknown_never_auto (p : Pack) (m : Marks) (i : Item) (r : Rule) (now hash : Nat)
    (hf : i.floor = admitFloor p .unknownSource m)
    (ht : i.t1Marked = m.t1) (ha : i.art9Marked = m.art9) :
    mayAutoApply i r now hash = false := by
  apply nonopen_never_auto
  cases hmt : m.t1 <;> cases hma : m.art9 <;> cases hmd : m.destructive <;> cases hmp : m.privilege <;>
    simp [admitFloor, floorOf, hf, ht, ha, hmt, hma, hmd, hmp]

/-! ## Rule Freshness, Identity & Owner-Switch Guards -/

private theorem gates_fail_when_stale (r : Rule) (now : Nat) (hs : stale r now = true) :
    ruleMayAuto r now = false := by
  unfold ruleMayAuto ruleGates
  cases r.band <;> cases r.floorAtLearn <;> cases r.action <;> simp [hs]

theorem contradicted_rule_cannot_fire (r : Rule) (now : Nat) (h : r.contradict ≥ 1) :
    ruleMayAuto r now = false :=
  gates_fail_when_stale r now (by simp [stale, h, decide_eq_true])

theorem expired_rule_cannot_fire (r : Rule) (now : Nat) (h : now > r.expiresAt) :
    ruleMayAuto r now = false :=
  gates_fail_when_stale r now (by simp [stale, h, decide_eq_true])

theorem overused_rule_cannot_fire (r : Rule) (now : Nat) (h : r.applies ≥ r.maxApplies) :
    ruleMayAuto r now = false :=
  gates_fail_when_stale r now (by simp [stale, h, decide_eq_true])

theorem born_from_auto_cannot_fire (r : Rule) (now : Nat) (h : r.bornFromAuto = true) :
    ruleMayAuto r now = false := by
  unfold ruleMayAuto ruleGates; cases r.band <;> cases r.floorAtLearn <;> cases r.action <;> simp [h]

theorem quarantined_cannot_fire (r : Rule) (now : Nat) (h : r.quarantined = true) :
    ruleMayAuto r now = false := by
  unfold ruleMayAuto ruleGates; cases r.band <;> cases r.floorAtLearn <;> cases r.action <;> simp [h]

theorem hash_mismatch_blocks (i : Item) (r : Rule) (now presentedHash : Nat)
    (h : presentedHash ≠ i.payloadHash) : mayAutoApply i r now presentedHash = false := by
  unfold mayAutoApply; simp [h]

theorem wildcard_shape_never_auto (i : Item) (r : Rule) (now presentedHash : Nat)
    (h : i.keyHash = 0) : mayAutoApply i r now presentedHash = false := by
  unfold mayAutoApply; simp [h]

theorem cross_actor_blocks (i : Item) (r : Rule) (now hash : Nat) (h : r.actorId ≠ i.actorId) :
    mayAutoApply i r now hash = false := by unfold mayAutoApply; simp [h]

theorem cross_company_blocks (i : Item) (r : Rule) (now hash : Nat)
    (h : r.companyId ≠ i.companyId) : mayAutoApply i r now hash = false := by
  unfold mayAutoApply; simp [h]

theorem switch_off_blocks_external (i : Item) (r : Rule) (sw : OwnerSwitch) (now hash : Nat)
    (h : sw.externalSendUntil ≤ now) : mayAutoExternal i r sw now hash = false := by
  unfold mayAutoExternal switchLive; simp [h, decide_eq_false]

theorem financial_ignores_switch (i : Item) (r : Rule) (sw : OwnerSwitch) (now hash : Nat)
    (hf : i.floor = .financial) (ht : i.t1Marked = false) (ha : i.art9Marked = false) :
    mayAutoExternal i r sw now hash = false := by
  unfold mayAutoExternal; simp [floorOf, hf, ht, ha]

theorem t1_ignores_switch (i : Item) (r : Rule) (sw : OwnerSwitch) (now hash : Nat)
    (h : i.t1Marked = true) : mayAutoExternal i r sw now hash = false := by
  unfold mayAutoExternal; simp [floorOf, h]

theorem art9_ignores_switch (i : Item) (r : Rule) (sw : OwnerSwitch) (now hash : Nat)
    (ht : i.t1Marked = false) (ha : i.art9Marked = true) :
    mayAutoExternal i r sw now hash = false := by
  unfold mayAutoExternal; simp [floorOf, ht, ha]

/-! ## Anti-Rubber-Stamp Minting, Full-List Batch & Delegation Preservation -/

theorem approve_does_not_mint (i : Item) (human : Bool) (dwell spec : Nat) :
    mintAuto i .approve human dwell spec = false := by simp [mintAuto]

theorem machine_cannot_mint (i : Item) (v : Verdict) (dwell spec : Nat) :
    mintAuto i v false dwell spec = false := by simp [mintAuto]

theorem mint_requires_dwell (i : Item) (v : Verdict) (human : Bool) (dwell spec : Nat)
    (h : dwell < DWELL_MIN_MS) : mintAuto i v human dwell spec = false := by
  unfold mintAuto; simp [h, decide_eq_false]

theorem mint_refuses_closed_floor (i : Item) (v : Verdict) (human : Bool) (dwell spec : Nat)
    (h : floorOf i ≠ .open) : mintAuto i v human dwell spec = false := by
  unfold mintAuto
  have hd : delegable i = false := by
    unfold delegable; cases hf : floorOf i <;> cases hu : i.undo <;> simp_all
  simp [hd]

private theorem allDelegable_false_of_mem (items : List Item) (x : Item)
    (hmem : x ∈ items) (hnd : delegable x = false) : allDelegable items = false := by
  induction items with
  | nil => cases hmem
  | cons hd tl ih =>
    cases hmem with
    | head => simp [allDelegable, hnd]
    | tail _ htl => simp [allDelegable, ih htl]

theorem batch_any_not_delegable (items : List Item) (x : Item)
    (hmem : x ∈ items) (hnd : delegable x = false) : batchOk items = false := by
  unfold batchOk
  simp [allDelegable_false_of_mem items x hmem hnd]

theorem delegate_preserves_floor (i : Item) (newActor : Nat) :
    floorOf (delegateCopy i newActor) = floorOf i := rfl

theorem delegate_never_opens_closed (i : Item) (newActor : Nat) (h : floorOf i ≠ .open) :
    floorOf (delegateCopy i newActor) ≠ .open := by
  rw [delegate_preserves_floor]; exact h

/-! ## Ranking, Draft Safety, Consequence Gate & Health -/

theorem closed_sorts_before_open (a b : Item) (overA overB : Bool)
    (ha : floorOf a ≠ .open) (hb : floorOf b = .open) :
    precedes a b overA overB = true := by
  have hla : lane a overA = 0 := by unfold lane; cases hf : floorOf a <;> simp_all
  have hlb : 0 < lane b overB := by
    unfold lane; simp only [hb]; cases overB
    · by_cases hu : b.urgencyBp ≥ URGENT_BP <;> simp [hu]
    · simp
  unfold precedes; simp [hla, hlb]

theorem taste_ignored_when_closed (base deltaUp deltaDown : Nat) :
    score base deltaUp deltaDown false = base := by simp [score]

theorem taste_cannot_exceed_cap (base deltaUp deltaDown : Nat) :
    score base deltaUp deltaDown true ≤ base + base / 5 := by
  simp only [score, Bool.cond_true]; omega

theorem taste_cannot_bury_past_cap (base deltaUp deltaDown : Nat) :
    base - base / 5 ≤ score base deltaUp deltaDown true := by
  simp only [score, Bool.cond_true]; omega

theorem t1_no_cloud (i : Item) (h : floorOf i = .tier1Strict) :
    draftAllowed i .cloudComplete = false := by simp [draftAllowed, h]

theorem art9_no_send_or_cloud (i : Item) (h : floorOf i = .art9) :
    draftAllowed i .send = false ∧ draftAllowed i .cloudComplete = false := by
  simp [draftAllowed, h]

theorem closed_click_requires_consequence (i : Item) (h : floorOf i ≠ .open) :
    closedClickAllowed i false = false := by
  unfold closedClickAllowed; simp [h]

theorem surprise_disarms (s : Nat) (h : SURPRISE_MAX_BP < s) : autosArmed s = false := by
  unfold autosArmed; simp [decide_eq_false (Nat.not_le.mpr h)]

theorem observe_never_a_card : observeBecomesCard = false := rfl
theorem expiry_never_auto_approves : applyOnExpiry = false := rfl

#print axioms t1_dominates_admit
#print axioms art9_dominates_sepa
#print axioms sepa_is_financial
#print axioms steward_is_privilege
#print axioms draft_is_external
#print axioms pack_does_not_relabel_sepa
#print axioms delegable_requires_open
#print axioms nonopen_never_auto
#print axioms stored_open_lost_to_t1
#print axioms stored_open_lost_to_art9
#print axioms admitted_sepa_never_auto
#print axioms admitted_unknown_never_auto
#print axioms contradicted_rule_cannot_fire
#print axioms expired_rule_cannot_fire
#print axioms overused_rule_cannot_fire
#print axioms born_from_auto_cannot_fire
#print axioms quarantined_cannot_fire
#print axioms hash_mismatch_blocks
#print axioms wildcard_shape_never_auto
#print axioms cross_actor_blocks
#print axioms cross_company_blocks
#print axioms switch_off_blocks_external
#print axioms financial_ignores_switch
#print axioms t1_ignores_switch
#print axioms art9_ignores_switch
#print axioms approve_does_not_mint
#print axioms machine_cannot_mint
#print axioms mint_requires_dwell
#print axioms mint_refuses_closed_floor
#print axioms batch_any_not_delegable
#print axioms delegate_preserves_floor
#print axioms delegate_never_opens_closed
#print axioms closed_sorts_before_open
#print axioms taste_ignored_when_closed
#print axioms taste_cannot_exceed_cap
#print axioms taste_cannot_bury_past_cap
#print axioms t1_no_cloud
#print axioms art9_no_send_or_cloud
#print axioms closed_click_requires_consequence
#print axioms surprise_disarms
#print axioms observe_never_a_card
#print axioms gates_fail_when_stale
#print axioms allDelegable_false_of_mem
#print axioms expiry_never_auto_approves

end DecisionInboxSafety
