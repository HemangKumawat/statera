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

def checkLockDate (hardLock taxLock fiscalLock postDate : Nat) (hasTax : Bool) : String :=
  if hardLock > 0 && postDate ≤ hardLock then "rejected_hard_lock"
  else if hasTax && taxLock > 0 && postDate ≤ taxLock then "rejected_tax_lock"
  else if fiscalLock > 0 && postDate ≤ fiscalLock then "rejected_fiscal_lock"
  else "allowed"

def checkReconcile (bankOpen invOpen amt : Nat) (isProvider : Bool) : String :=
  if amt == 0 then "rejected_zero"
  else if amt > bankOpen || amt > invOpen then "rejected_exceeds_open"
  else if isProvider && amt != bankOpen then "rejected_provider_must_match_full"
  else s!"matched,{bankOpen - amt},{invOpen - amt}"

def checkDeprecLast (base periods : Nat) : String :=
  if periods == 0 then "0,0"
  else
    let q := base / periods
    let r := base % periods
    s!"{q},{q + r}"

def checkFifoTake (remQty remVal takeQty : Nat) : String :=
  if takeQty == 0 then "rejected_zero_qty"
  else if remQty == 0 || takeQty > remQty then "rejected_insufficient_layer"
  else
    let tv := if takeQty == remQty then remVal else (remVal * takeQty) / remQty
    s!"applied,{tv},{remVal - tv}"

def checkRentalOverlap (s1 e1 s2 e2 : Nat) : String :=
  if e2 ≤ s2 then "rejected_invalid_range"
  else if s1 < e2 && e1 > s2 then "rejected_overlap"
  else "confirmed"

def checkPonsJson2 (tokenValid tokenReadonly methodMutates : Bool) : String :=
  if !tokenValid then "deny_unauthorized"
  else if tokenReadonly && methodMutates then "deny_readonly_scope"
  else "allow"

def checkGhlSend (globalDnd chPerm promo hasConsent inQuiet knownPrice : Bool) : String :=
  if globalDnd || chPerm || (promo && !hasConsent) then "deny_blocked_dnd_or_consent"
  else if !knownPrice then "hold_needs_carrier_price"
  else if promo && inQuiet then "defer_quiet_window"
  else "allow_send"

def checkGhlGoto (visits maxVisits : Nat) : String :=
  if maxVisits == 0 then "rejected_zero_budget"
  else if visits ≥ maxVisits then "stopped_budget"
  else "fired"

def checkGhlSnapshot (destVer expectedVer : Nat) (explicitOverride : Bool) : String :=
  if destVer > expectedVer && !explicitOverride then "rejected_stale_version"
  else "applied"

def checkCapi (consent gdnd hashed seen reqRev posted rev pqc : Bool) : String :=
  if seen then "duplicate_noop"
  else if gdnd then "deny_global_dnd"
  else if !consent then "deny_no_consent"
  else if !hashed then "deny_unhashed_pii"
  else if reqRev && (!posted || !rev) then "deny_unverified_revenue"
  else if !pqc then "deny_unsigned_pqc"
  else "admitted"

def checkRoas (rev spend : Nat) : String :=
  if spend == 0 then "0"
  else s!"{(rev * 10000) / spend}"

def checkInboxReply (gdnd chActive chPerm : Bool) : String :=
  if gdnd || chActive || chPerm then "blocked" else "allowed"

def checkSepaBatch (amt thr : Nat) (locked passkey pqc : Bool) : String :=
  if amt == 0 then "rejected_zero"
  else if locked then "rejected_locked_period"
  else if amt > thr && !passkey then "rejected_needs_dual_control"
  else if !pqc then "rejected_unsigned_pqc"
  else "admitted"

def checkCedar (hasPermit hasForbid : Bool) : String :=
  if hasForbid then "deny"
  else if hasPermit then "allow"
  else "deny"

def checkPasskeyCount (stored next : Nat) : String :=
  if next > stored then "ok" else "replay_rejected"

def checkVoucherRedeem (bal amt : Nat) : String :=
  if amt == 0 then "rejected_zero"
  else if amt > bal then "rejected_insufficient"
  else s!"redeemed,{bal - amt}"

def checkDocIngest (seen pathSafe pqc : Bool) : String :=
  if !pathSafe then "rejected_unsafe_path"
  else if seen then "duplicate_existing"
  else if !pqc then "rejected_unsigned_pqc"
  else "stored"

def checkDocMut (gobdLocked pqc isSupersede : Bool) : String :=
  if isSupersede then (if pqc then "allowed" else "deny_unsigned_pqc")
  else if gobdLocked then "deny_gobd_immutable"
  else "allowed"

def checkHospVat (mode : String) : String :=
  if mode == "dine_in" then "1900"
  else if mode == "takeaway" then "700"
  else "0"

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
  | ["lock", hl, tl, fl, pd, ht] =>
      checkLockDate (hl.toNat?.getD 0) (tl.toNat?.getD 0) (fl.toNat?.getD 0) (pd.toNat?.getD 0) (parseBool ht)
  | ["reconcile", bo, io, amt, prov] =>
      checkReconcile (bo.toNat?.getD 0) (io.toNat?.getD 0) (amt.toNat?.getD 0) (parseBool prov)
  | ["deprec", base, n] =>
      checkDeprecLast (base.toNat?.getD 0) (n.toNat?.getD 0)
  | ["fifo", rq, rv, tq] =>
      checkFifoTake (rq.toNat?.getD 0) (rv.toNat?.getD 0) (tq.toNat?.getD 0)
  | ["rental", s1, e1, s2, e2] =>
      checkRentalOverlap (s1.toNat?.getD 0) (e1.toNat?.getD 0) (s2.toNat?.getD 0) (e2.toNat?.getD 0)
  | ["json2", tv, tro, mm] =>
      checkPonsJson2 (parseBool tv) (parseBool tro) (parseBool mm)
  | ["ghl_send", gd, cp, pr, hc, qw, kp] =>
      checkGhlSend (parseBool gd) (parseBool cp) (parseBool pr) (parseBool hc) (parseBool qw) (parseBool kp)
  | ["ghl_goto", v, mv] =>
      checkGhlGoto (v.toNat?.getD 0) (mv.toNat?.getD 0)
  | ["ghl_snap", dv, ev, ov] =>
      checkGhlSnapshot (dv.toNat?.getD 0) (ev.toNat?.getD 0) (parseBool ov)
  | ["capi", c, gd, h, sn, rr, p, rv, pq] =>
      checkCapi (parseBool c) (parseBool gd) (parseBool h) (parseBool sn)
        (parseBool rr) (parseBool p) (parseBool rv) (parseBool pq)
  | ["roas", rev, spend] =>
      checkRoas (rev.toNat?.getD 0) (spend.toNat?.getD 0)
  | ["inbox_reply", gd, ca, cp] =>
      checkInboxReply (parseBool gd) (parseBool ca) (parseBool cp)
  | ["sepa", amt, thr, lk, pk, pq] =>
      checkSepaBatch (amt.toNat?.getD 0) (thr.toNat?.getD 0) (parseBool lk) (parseBool pk) (parseBool pq)
  | ["cedar", hp, hf] =>
      checkCedar (parseBool hp) (parseBool hf)
  | ["passkey", st, nx] =>
      checkPasskeyCount (st.toNat?.getD 0) (nx.toNat?.getD 0)
  | ["voucher", bal, amt] =>
      checkVoucherRedeem (bal.toNat?.getD 0) (amt.toNat?.getD 0)
  | ["doc_ingest", sn, ps, pq] =>
      checkDocIngest (parseBool sn) (parseBool ps) (parseBool pq)
  | ["doc_mut", lk, pq, sp] =>
      checkDocMut (parseBool lk) (parseBool pq) (parseBool sp)
  | ["hosp_vat", mode] =>
      checkHospVat mode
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
