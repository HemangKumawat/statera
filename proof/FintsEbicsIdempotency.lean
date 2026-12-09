/-!
# Statera.FintsEbicsIdempotency — Multi-Rail Bank Statement Admission & Replay Proofs

Proves bank feed safety across FinTS 3.0/HBCI, EBICS 3.0, PSD2, and CAMT.053/MT940:
1. Only `BOOK` (booked/settled) statement lines are admitted; `PDNG` (pending) and `INFO`
   entries are strictly skipped so unsettled holds never enter GL.
2. Replaying any previously seen statement reference is an idempotent no-op (`0` duplicates).
-/

namespace Statera.FintsEbicsIdempotency

inductive StatementStatus where
  | booked
  | pending
  | info
  deriving DecidableEq, Repr

structure BankFeedState where
  seenRefs : List String
  importedCount : Nat
  totalBookedMinor : Nat
  deriving DecidableEq, Repr

structure BankLine where
  entryRef : String
  status : StatementStatus
  amountMinor : Nat
  deriving DecidableEq, Repr

inductive BankAdmitOutcome where
  | admitted
  | skippedNotBooked
  | duplicateNoop
  | rejectedZeroAmount
  deriving DecidableEq, Repr

def admitBankLine (st : BankFeedState) (line : BankLine) : BankFeedState × BankAdmitOutcome :=
  if line.status != .booked then
    (st, .skippedNotBooked)
  else if line.amountMinor == 0 then
    (st, .rejectedZeroAmount)
  else if st.seenRefs.contains line.entryRef then
    (st, .duplicateNoop)
  else
    ({ seenRefs := line.entryRef :: st.seenRefs,
       importedCount := st.importedCount + 1,
       totalBookedMinor := st.totalBookedMinor + line.amountMinor },
      .admitted)

theorem pending_line_never_booked (st : BankFeedState) (ref : String) (amt : Nat) :
    admitBankLine st { entryRef := ref, status := .pending, amountMinor := amt }
      = (st, .skippedNotBooked) := by
  rfl

theorem info_line_never_booked (st : BankFeedState) (ref : String) (amt : Nat) :
    admitBankLine st { entryRef := ref, status := .info, amountMinor := amt }
      = (st, .skippedNotBooked) := by
  rfl

theorem replay_booked_line_is_noop (st : BankFeedState) (line : BankLine)
    (hb : line.status = .booked)
    (hpos : line.amountMinor > 0)
    (hseen : st.seenRefs.contains line.entryRef = true) :
    admitBankLine st line = (st, .duplicateNoop) := by
  unfold admitBankLine
  have hnz : (line.amountMinor == 0) = false := by
    cases h : line.amountMinor with
    | zero => omega
    | succ _ => rfl
  rw [hb, hnz, hseen]
  rfl

theorem admitted_line_replayed_immediately_is_noop (st : BankFeedState) (line : BankLine)
    (hb : line.status = .booked)
    (hpos : line.amountMinor > 0)
    (hnew : st.seenRefs.contains line.entryRef = false) :
    let (st1, o1) := admitBankLine st line
    o1 = .admitted ∧ (admitBankLine st1 line).2 = .duplicateNoop := by
  unfold admitBankLine
  have hnz : (line.amountMinor == 0) = false := by
    cases h : line.amountMinor with
    | zero => omega
    | succ _ => rfl
  rw [hb, hnz, hnew]
  simp

#print axioms pending_line_never_booked
#print axioms info_line_never_booked
#print axioms replay_booked_line_is_noop
#print axioms admitted_line_replayed_immediately_is_noop

end Statera.FintsEbicsIdempotency
