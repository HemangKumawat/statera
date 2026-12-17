/-!
# Statera.MeetingCrmSafety — Formal Safety Proofs for the Native Meeting CRM Plugin

Kernel-checked invariants guaranteeing:
1. Private meetings (`isPrivate = true`, e.g., therapy/family/personal) NEVER enter
   Ask-Your-Meetings, Daily Brief, Weekly Digest, Recap Emails, Warmest Intro Graph,
   or any MCP agent tool.
2. Toggling a meeting to private purges 100% of its chunks from the SQLite FTS5 index.
3. Call Recap Email dispatch NEVER sends for private meetings, NEVER overrides
   `globalDnd` or `emailDnd`, and defaults strictly to non-dispatchable `safeDraft`
   unless `clientSendingEnabled = true`, `reviewModeOn = false`, `sendNowRequested = true`,
   and `smtpLive = true`.
4. Two-way Promise Ledger (`i_owe` / `they_owe`) snooze waking never reopens `done`
   or `dropped` promises, wakes expired snoozes to `open`, and keeps future snoozes quiet.
5. Call scorecard ratings are strictly bounded in `[1, 10]`, and Warmest Intro Graph
   edges never include private meetings or self-loops.
-/

namespace Statera.MeetingCrmSafety

inductive Surface where
  | ask
  | dailyBrief
  | weeklyDigest
  | recapEmail
  | introGraph
  | mcpTool
  deriving DecidableEq, Repr

structure MeetingRecord where
  id : Nat
  companyId : Nat
  isPrivate : Bool
  archived : Bool
  deriving DecidableEq, Repr

structure TranscriptChunk where
  meetingId : Nat
  chunkIndex : Nat
  deriving DecidableEq, Repr

/-- Whether a meeting may appear on a given intelligence or agent surface. -/
def indexedForSurface (m : MeetingRecord) (s : Surface) : Bool :=
  if m.isPrivate then
    false
  else
    match s with
    | .ask => true
    | .mcpTool => true
    | .dailyBrief => !m.archived
    | .weeklyDigest => !m.archived
    | .recapEmail => !m.archived
    | .introGraph => !m.archived

def filterIndexable (ms : List MeetingRecord) (s : Surface) : List MeetingRecord :=
  ms.filter (fun m => indexedForSurface m s)

def purgePrivateChunks (chunks : List TranscriptChunk) (targetMeetingId : Nat) : List TranscriptChunk :=
  chunks.filter (fun c => c.meetingId != targetMeetingId)

inductive RecapDecision where
  | blockedPrivate
  | blockedDnd
  | blockedNoRecipient
  | safeDraft
  | queueLiveSend
  deriving DecidableEq, Repr

/-- Deterministic recap dispatch gate mirroring `statera_core::meeting_crm::decide_recap_dispatch`. -/
def decideRecapDispatch
    (isPrivate globalDnd emailDnd hasRecipient
     clientSendingEnabled reviewModeOn sendNowRequested smtpLive : Bool) : RecapDecision :=
  if isPrivate then
    .blockedPrivate
  else if globalDnd || emailDnd then
    .blockedDnd
  else if !hasRecipient then
    .blockedNoRecipient
  else if clientSendingEnabled && !reviewModeOn && sendNowRequested && smtpLive then
    .queueLiveSend
  else
    .safeDraft

inductive PromiseStatus where
  | open
  | snoozed
  | done
  | dropped
  deriving DecidableEq, Repr

/-- Deterministic snooze wake transition mirroring `statera_core::meeting_crm::wake_snoozed_status`. -/
def wakeSnoozed (st : PromiseStatus) (snoozeUntilDay todayDay : Nat) : PromiseStatus :=
  match st with
  | .snoozed => if snoozeUntilDay <= todayDay then .open else .snoozed
  | other => other

def isActionableToday (st : PromiseStatus) (snoozeUntilDay todayDay : Nat) : Bool :=
  wakeSnoozed st snoozeUntilDay todayDay == .open

/-- Clamp call scorecard overall rating strictly to `[1, 10]`. -/
def clampScorecard (raw : Nat) : Nat :=
  if raw < 1 then 1 else if raw > 10 then 10 else raw

/-- Eligibility guard for co-attendance edges in the Warmest Intro Graph. -/
def introEdgeEligible (meetingPrivate : Bool) (fromContactId toContactId : Nat) : Bool :=
  !meetingPrivate && (fromContactId != toContactId)

/-- Theorem 1: A private meeting is NEVER eligible for any intelligence, brief, recap, graph, or MCP surface. -/
theorem private_meeting_never_indexed
    (m : MeetingRecord) (s : Surface) (hp : m.isPrivate = true) :
    indexedForSurface m s = false := by
  simp [indexedForSurface, hp]

/-- Theorem 2: No private meeting ever survives filtering for any surface. -/
theorem private_meeting_excluded_from_all_surfaces
    (ms : List MeetingRecord) (s : Surface) (m : MeetingRecord)
    (hmem : m ∈ filterIndexable ms s) :
    m.isPrivate = false := by
  unfold filterIndexable at hmem
  rw [List.mem_filter] at hmem
  rcases hmem with ⟨_, hidx⟩
  cases hp : m.isPrivate
  · rfl
  · simp [indexedForSurface, hp] at hidx

/-- Theorem 3: Marking a meeting private purges 100% of its chunks from the FTS5 index. -/
theorem private_toggle_purges_fts_chunks
    (chunks : List TranscriptChunk) (targetMeetingId : Nat) (c : TranscriptChunk)
    (hmem : c ∈ purgePrivateChunks chunks targetMeetingId) :
    c.meetingId ≠ targetMeetingId := by
  unfold purgePrivateChunks at hmem
  rw [List.mem_filter] at hmem
  rcases hmem with ⟨_, hne⟩
  intro heq
  simp [heq] at hne

/-- Theorem 4: Recap dispatch NEVER drafts or sends for a private meeting. -/
theorem private_meeting_never_recapped
    (globalDnd emailDnd hasRecipient clientSendingEnabled reviewModeOn sendNowRequested smtpLive : Bool) :
    decideRecapDispatch true globalDnd emailDnd hasRecipient
      clientSendingEnabled reviewModeOn sendNowRequested smtpLive = .blockedPrivate := by
  rfl

/-- Theorem 5: Recap dispatch NEVER overrides global DND or email DND on non-private meetings. -/
theorem dnd_contact_never_recapped
    (globalDnd emailDnd hasRecipient clientSendingEnabled reviewModeOn sendNowRequested smtpLive : Bool)
    (hdnd : globalDnd = true ∨ emailDnd = true) :
    decideRecapDispatch false globalDnd emailDnd hasRecipient
      clientSendingEnabled reviewModeOn sendNowRequested smtpLive = .blockedDnd := by
  rcases hdnd with h | h <;> simp [decideRecapDispatch, h]

/-- Theorem 6: Review Mode ON or Client Sending OFF guarantees zero live email sends. -/
theorem review_or_sending_off_never_live_sends
    (isPrivate globalDnd emailDnd hasRecipient
     clientSendingEnabled reviewModeOn sendNowRequested smtpLive : Bool)
    (hsafe : clientSendingEnabled = false ∨ reviewModeOn = true ∨ sendNowRequested = false ∨ smtpLive = false) :
    decideRecapDispatch isPrivate globalDnd emailDnd hasRecipient
      clientSendingEnabled reviewModeOn sendNowRequested smtpLive ≠ .queueLiveSend := by
  cases isPrivate <;> cases globalDnd <;> cases emailDnd <;> cases hasRecipient <;>
    rcases hsafe with h | h | h | h <;>
    simp [decideRecapDispatch, h]

/-- Theorem 7: Live send requires ALL safety switches simultaneously enabled and zero blocks. -/
theorem live_send_requires_all_gates
    (isPrivate globalDnd emailDnd hasRecipient
     clientSendingEnabled reviewModeOn sendNowRequested smtpLive : Bool)
    (hlive : decideRecapDispatch isPrivate globalDnd emailDnd hasRecipient
      clientSendingEnabled reviewModeOn sendNowRequested smtpLive = .queueLiveSend) :
    isPrivate = false ∧ globalDnd = false ∧ emailDnd = false ∧ hasRecipient = true ∧
    clientSendingEnabled = true ∧ reviewModeOn = false ∧ sendNowRequested = true ∧ smtpLive = true := by
  cases isPrivate <;> cases globalDnd <;> cases emailDnd <;> cases hasRecipient <;>
    cases clientSendingEnabled <;> cases reviewModeOn <;> cases sendNowRequested <;>
    cases smtpLive <;> simp [decideRecapDispatch] at hlive ⊢

/-- Theorem 8: Completed or dropped promises are never reopened by snooze waking. -/
theorem terminal_promises_never_reopen
    (st : PromiseStatus) (snoozeDay todayDay : Nat)
    (hterm : st = .done ∨ st = .dropped) :
    wakeSnoozed st snoozeDay todayDay = st := by
  rcases hterm with rfl | rfl <;> rfl

/-- Theorem 9: Expired snoozes wake automatically to `open` and become actionable today. -/
theorem expired_snooze_wakes_to_open
    (snoozeDay todayDay : Nat) (hle : snoozeDay ≤ todayDay) :
    wakeSnoozed .snoozed snoozeDay todayDay = .open
      ∧ isActionableToday .snoozed snoozeDay todayDay = true := by
  simp [wakeSnoozed, isActionableToday, hle]

/-- Theorem 10: Future snoozes remain quiet until their wake day arrives. -/
theorem future_snooze_stays_quiet
    (snoozeDay todayDay : Nat) (hlt : todayDay < snoozeDay) :
    isActionableToday .snoozed snoozeDay todayDay = false := by
  have hnot : ¬ (snoozeDay ≤ todayDay) := Nat.not_le.mpr hlt
  simp [isActionableToday, wakeSnoozed, hnot]

/-- Theorem 11: Call scorecard rating is always strictly bounded inside `[1, 10]`. -/
theorem scorecard_always_in_1_to_10 (raw : Nat) :
    1 ≤ clampScorecard raw ∧ clampScorecard raw ≤ 10 := by
  unfold clampScorecard
  by_cases h1 : raw < 1
  · simp [h1]
  · by_cases h2 : raw > 10
    · simp [h1, h2]
    · simp [h1, h2]
      omega

/-- Theorem 12: Warmest Intro Graph edges strictly exclude private meetings and self-loops. -/
theorem intro_graph_excludes_private_and_self_loops
    (meetingPrivate : Bool) (a b : Nat)
    (helig : introEdgeEligible meetingPrivate a b = true) :
    meetingPrivate = false ∧ a ≠ b := by
  unfold introEdgeEligible at helig
  cases meetingPrivate
  · simp at helig
    exact ⟨rfl, helig⟩
  · simp at helig

#print axioms private_meeting_never_indexed
#print axioms private_meeting_excluded_from_all_surfaces
#print axioms private_toggle_purges_fts_chunks
#print axioms private_meeting_never_recapped
#print axioms dnd_contact_never_recapped
#print axioms review_or_sending_off_never_live_sends
#print axioms live_send_requires_all_gates
#print axioms terminal_promises_never_reopen
#print axioms expired_snooze_wakes_to_open
#print axioms future_snooze_stays_quiet
#print axioms scorecard_always_in_1_to_10
#print axioms intro_graph_excludes_private_and_self_loops

end Statera.MeetingCrmSafety
