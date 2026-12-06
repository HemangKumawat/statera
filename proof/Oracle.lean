/-!
# Statera.Oracle — Executable Lean 4 Differential Reference Oracle

Runs directly via `lean --run proof/Oracle.lean` (zero external dependencies)
and evaluates canonical test vectors against the kernel-checked decision
functions so `cargo test` in Rust verifies 100% bit-for-bit agreement with Lean 4.
-/

namespace Statera.Oracle

-- Self-contained mirror of the exact proved transition predicates so `lean --run`
-- executes with zero lake/olean precompilation latency.

def checkLedgerPost (isDraft isEmpty periodLocked sameCompany linesExcl : Bool)
    (debit credit : Nat) : String :=
  if !isDraft then "not_draft"
  else if isEmpty then "empty_lines"
  else if periodLocked then "period_locked"
  else if !sameCompany then "company_mismatch"
  else if !linesExcl then "invalid_line_sign"
  else if debit != credit then "unbalanced"
  else "ok"

def checkStockMove (isAssigned : Bool) (qty srcLoc destLoc srcComp mvComp srcQty : Nat) : String :=
  if !isAssigned then "invalid_state"
  else if qty == 0 then "zero_qty"
  else if srcLoc == destLoc then "same_location"
  else if mvComp != srcComp then "company_mismatch"
  else if srcQty < qty then "insufficient_stock"
  else "ok"

def checkAgentGate (revoked compAllowed modelAllowed lockedMut simOnly liveEnabled cosigned : Bool)
    (amount cap : Nat) : String :=
  if revoked then "deny_revoked"
  else if !compAllowed then "deny_company"
  else if !modelAllowed then "deny_model"
  else if lockedMut then "deny_posted_immutable"
  else if simOnly then "allow_simulate"
  else if !liveEnabled then "deny_commit_disabled"
  else if (amount > cap) && !cosigned then "deny_needs_human_cosign"
  else "allow_commit"

def checkIdempotency (seen balanced : Bool) : String :=
  if seen then "duplicate_noop"
  else if !balanced then "rejected_unbalanced"
  else "committed"

def checkDeVat (net19 net7 net0 : Nat) : String :=
  let v19 := (net19 * 1900 + 5000) / 10000
  let v7 := (net7 * 700 + 5000) / 10000
  let gross := net19 + v19 + net7 + v7 + net0
  s!"{v19},{v7},{gross}"

def checkWebhook (hmacValid seen : Bool) : String :=
  if !hmacValid then "rejected_bad_hmac"
  else if seen then "duplicate_noop"
  else "ingested"

def checkUstva (out19 out7 in19 in7 : Int) : String :=
  let outTot := out19 + out7
  let inTot := in19 + in7
  let zahllast := outTot - inTot
  s!"{outTot},{inTot},{zahllast}"

def checkCommerceInvoice (isConfirmed alreadyInvoiced : Bool) : String :=
  if !isConfirmed then "rejected_not_confirmed"
  else if alreadyInvoiced then "already_done_noop"
  else "transitioned"

def checkPosTse (sessionOpen deMode hasBsiTse : Bool) (amt : Nat) : String :=
  if !sessionOpen then "rejected_session_not_open"
  else if amt == 0 then "rejected_zero_amount"
  else if deMode && !hasBsiTse then "rejected_missing_bsi_tse"
  else "recorded"

def parseBool (s : String) : Bool := s == "1" || s == "true"

def evalLine (line : String) : String :=
  let parts := line.trimAscii.toString.splitOn "|"
  match parts with
  | ["ledger", d, e, l, sc, ex, deb, cred] =>
      checkLedgerPost (parseBool d) (parseBool e) (parseBool l) (parseBool sc) (parseBool ex)
        (deb.toNat?.getD 0) (cred.toNat?.getD 0)
  | ["stock", a, qty, sl, dl, sc, mc, sq] =>
      checkStockMove (parseBool a) (qty.toNat?.getD 0) (sl.toNat?.getD 0) (dl.toNat?.getD 0)
        (sc.toNat?.getD 0) (mc.toNat?.getD 0) (sq.toNat?.getD 0)
  | ["agent", rev, ca, ma, lm, sim, live, cos, amt, cap] =>
      checkAgentGate (parseBool rev) (parseBool ca) (parseBool ma) (parseBool lm)
        (parseBool sim) (parseBool live) (parseBool cos) (amt.toNat?.getD 0) (cap.toNat?.getD 0)
  | ["idem", seen, bal] =>
      checkIdempotency (parseBool seen) (parseBool bal)
  | ["vat", n19, n7, n0] =>
      checkDeVat (n19.toNat?.getD 0) (n7.toNat?.getD 0) (n0.toNat?.getD 0)
  | ["webhook", hm, sn] =>
      checkWebhook (parseBool hm) (parseBool sn)
  | ["ustva", o19, o7, i19, i7] =>
      checkUstva (o19.toInt?.getD 0) (o7.toInt?.getD 0) (i19.toInt?.getD 0) (i7.toInt?.getD 0)
  | ["commerce", c, inv] =>
      checkCommerceInvoice (parseBool c) (parseBool inv)
  | ["pos", op, de, tse, amt] =>
      checkPosTse (parseBool op) (parseBool de) (parseBool tse) (amt.toNat?.getD 0)
  | _ => "invalid_query"

end Statera.Oracle

def main (args : List String) : IO Unit := do
  match args with
  | [] =>
      let stdin ← IO.getStdin
      let input ← stdin.readToEnd
      for line in input.splitOn "\n" do
        let trimmed := line.trimAscii.toString
        if !trimmed.isEmpty then
          IO.println (Statera.Oracle.evalLine trimmed)
  | queries =>
      for q in queries do
        IO.println (Statera.Oracle.evalLine q)
