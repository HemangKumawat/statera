import AgentGate
import ApprovalAndUstva
import Commerce
import GrowthAndWorkflows
import Idempotency
import Inventory
import Ledger
import PonsStaticSafety
import PosTse
import ReconcileAndLocks
import SubscriptionsAndRental
import ValuationAndMrp

/-!
# Statera.OracleCore — Core Ledger, Inventory, Commerce, POS, Locks & Growth Oracles
-/

namespace Statera.Oracle

def parseBool (s : String) : Bool := s == "1" || s == "true"

def checkLedgerPost (isDraft isEmpty periodLocked sameCompany linesExcl : Bool)
    (debit credit : Nat) : String :=
  let lines : List Statera.Ledger.JournalLine :=
    if isEmpty then []
    else if !linesExcl then
      [{ companyId := 1, accountId := 1200, debit := if debit == 0 then 1 else debit, credit := if credit == 0 then 1 else credit }]
    else
      [ { companyId := 1, accountId := 1200, debit := debit, credit := 0 },
        { companyId := if sameCompany then 1 else 2, accountId := 8400, debit := 0, credit := credit } ]
  let m : Statera.Ledger.JournalMove := {
    id := 1
    companyId := 1
    periodId := 1
    state := if isDraft then .draft else .posted
    lines := lines
  }
  let locked : List Nat := if periodLocked then [1] else []
  match Statera.Ledger.postMove locked m with
  | .ok _ => "ok"
  | .error .notDraft => "not_draft"
  | .error .emptyLines => "empty_lines"
  | .error .periodLocked => "period_locked"
  | .error .companyMismatch => "company_mismatch"
  | .error .invalidLineSign => "invalid_line_sign"
  | .error .unbalanced => "unbalanced"

def checkStockMove (isAssigned : Bool) (qty srcLoc destLoc srcComp mvComp srcQty : Nat) : String :=
  let st : Statera.Inventory.TwoLocState := {
    companyId := srcComp, srcLoc := srcLoc, destLoc := destLoc, srcQty := srcQty, destQty := 0
  }
  let m : Statera.Inventory.StockMove := {
    id := 1, companyId := mvComp, productId := 1, srcLoc := srcLoc, destLoc := destLoc,
    qty := qty, state := if isAssigned then .assigned else .draft
  }
  match Statera.Inventory.finalizeMove st m with
  | .ok _ => "ok"
  | .error .invalidState => "invalid_state"
  | .error .zeroQty => "zero_qty"
  | .error .sameLocation => "same_location"
  | .error .companyMismatch => "company_mismatch"
  | .error .insufficientStock => "insufficient_stock"

def checkAgentGate (revoked compAllowed modelAllowed lockedMut simOnly liveEnabled cosigned : Bool)
    (amount cap : Nat) : String :=
  let capObj : Statera.AgentGate.AgentCapability := {
    agentId := "a"
    revoked := revoked
    allowedCompanies := if compAllowed then [1] else [2]
    allowedModels := if modelAllowed then ["m"] else ["other"]
    maxAutoCommitMinor := cap
    allowLiveCommit := liveEnabled
  }
  let actObj : Statera.AgentGate.AgentAction := {
    companyId := 1
    model := "m"
    kind := if lockedMut then .mutateExisting else .post
    targetStatus := if lockedMut then .posted else .draft
    amountMinor := amount
    simulateOnly := simOnly
    humanCosigned := cosigned
  }
  match Statera.AgentGate.evaluateAgentAction capObj actObj with
  | .allowSimulate => "allow_simulate"
  | .allowCommit => "allow_commit"
  | .denyRevoked => "deny_revoked"
  | .denyCompany => "deny_company"
  | .denyModel => "deny_model"
  | .denyPostedImmutable => "deny_posted_immutable"
  | .denyNeedsHumanCosign => "deny_needs_human_cosign"
  | .denyCommitDisabled => "deny_commit_disabled"

def checkIdempotency (seen balanced : Bool) : String :=
  let st : Statera.Idempotency.LedgerSnapshot := {
    seenCommands := if seen then ["k"] else []
    postedCount := 0
    totalBookedMinor := 0
  }
  let cmd : Statera.Idempotency.ExternalCommand := {
    idempotencyKey := "k", amountMinor := 100, balanced := balanced
  }
  match (Statera.Idempotency.applyCmd st cmd).2 with
  | .committed => "committed"
  | .duplicateNoop => "duplicate_noop"
  | .rejectedUnbalanced => "rejected_unbalanced"

def checkDeVat (net19 net7 net0 : Nat) : String :=
  let s := Statera.Idempotency.summarizeDeInvoice [
    { netMinor := net19, rateBps := 1900 },
    { netMinor := net7, rateBps := 700 },
    { netMinor := net0, rateBps := 0 }
  ]
  s!"{s.vat19},{s.vat7},{s.grossTotal}"

def checkWebhook (hmacValid seen : Bool) : String :=
  let log : Statera.ApprovalAndUstva.ThreadLog := {
    seenEventIds := if seen then ["e1"] else []
    entryCount := 0
  }
  let w : Statera.ApprovalAndUstva.InboundWebhook := { eventId := "e1", hmacValid := hmacValid }
  match (Statera.ApprovalAndUstva.ingestWebhook log w).2 with
  | .ingested => "ingested"
  | .duplicateNoop => "duplicate_noop"
  | .rejectedBadHmac => "rejected_bad_hmac"

def checkUstva (out19 out7 in19 in7 : Int) : String :=
  let b : Statera.ApprovalAndUstva.VatAccountBalances := {
    acct1776Output19 := out19
    acct1771Output7 := out7
    acct1576Input19 := in19
    acct1571Input7 := in7
  }
  s!"{Statera.ApprovalAndUstva.ustvaOutputVat b},{Statera.ApprovalAndUstva.ustvaInputVat b},{Statera.ApprovalAndUstva.ustvaZahllast b}"

def checkCommerceInvoice (isConfirmed alreadyInvoiced : Bool) : String :=
  let o : Statera.Commerce.SalesOrder := {
    id := 1, companyId := 1,
    state := if isConfirmed then .confirmed else .draft,
    orderedQty := 1, grossTotalMinor := 1000,
    delivered := false, invoiced := alreadyInvoiced, invoiceCount := 0, deliveryCount := 0
  }
  match (Statera.Commerce.invoiceOrder o).2 with
  | .transitioned => "transitioned"
  | .alreadyDoneNoop => "already_done_noop"
  | .rejectedNotConfirmed => "rejected_not_confirmed"
  | .rejectedZeroQty => "rejected_zero_qty"

def checkPosTse (sessionOpen deMode hasBsiTse : Bool) (amt : Nat) : String :=
  let s : Statera.PosTse.PosSession := {
    id := 1, state := if sessionOpen then .opened else .closed,
    openingCashMinor := 0, cashSalesMinor := 0, cardSalesMinor := 0,
    zReportPosted := false, zReportCount := 0
  }
  let r : Statera.PosTse.PosReceiptInput := {
    amountMinor := amt, method := .cash, isGermanFiscal := deMode,
    tse := if hasBsiTse then some { tseSerial := "TSE-1", signatureCounter := 1, certifiedBsi := true } else none
  }
  match (Statera.PosTse.recordSale s r).2 with
  | .recorded => "recorded"
  | .closedAndBooked => "closed_and_booked"
  | .alreadyClosedNoop => "already_closed_noop"
  | .rejectedSessionNotOpen => "rejected_session_not_open"
  | .rejectedZeroAmount => "rejected_zero_amount"
  | .rejectedMissingBsiTse => "rejected_missing_bsi_tse"

def checkLockDate (hardLock taxLock fiscalLock postDate : Nat) (hasTax : Bool) : String :=
  let l : Statera.ReconcileAndLocks.LockDates := {
    fiscalyearLock := fiscalLock, taxLock := taxLock,
    saleLock := 0, purchaseLock := 0, hardLock := hardLock
  }
  match Statera.ReconcileAndLocks.checkPostDate l postDate .general hasTax with
  | .allowed => "allowed"
  | .rejectedHardLock => "rejected_hard_lock"
  | .rejectedTaxLock => "rejected_tax_lock"
  | .rejectedFiscalLock => "rejected_fiscal_lock"
  | .rejectedSaleLock => "rejected_sale_lock"
  | .rejectedPurchaseLock => "rejected_purchase_lock"

def checkReconcile (bankOpen invOpen amt : Nat) (isProvider : Bool) : String :=
  let s : Statera.ReconcileAndLocks.ReconcileState := {
    bankOpenMinor := bankOpen, invoiceOpenMinor := invOpen, partials := [], nextId := 1
  }
  let (next, out) := Statera.ReconcileAndLocks.applyPartialMatch s 1 1 amt isProvider
  match out with
  | .matched => s!"matched,{next.bankOpenMinor},{next.invoiceOpenMinor}"
  | .rejectedZero => "rejected_zero"
  | .rejectedExceedsOpen => "rejected_exceeds_open"
  | .rejectedProviderMustMatchFull => "rejected_provider_must_match_full"

def checkDeprecLast (base periods : Nat) : String :=
  let sc := Statera.ReconcileAndLocks.straightLineSchedule base periods
  match sc.head?, sc.getLast? with
  | some first, some last => s!"{first},{last}"
  | _, _ => "0,0"

def checkFifoTake (remQty remVal takeQty : Nat) : String :=
  let st : Statera.ValuationAndMrp.ValuationState := {
    layers := [{ layerId := 1, companyId := 1, remQty := remQty, remValMinor := remVal }],
    glStockValMinor := remVal
  }
  let (next, tv, out) := Statera.ValuationAndMrp.issueFromHeadLayer st 1 takeQty
  match out with
  | .applied => s!"applied,{tv},{next.glStockValMinor}"
  | .rejectedZeroQty => "rejected_zero_qty"
  | .rejectedInsufficientLayer => "rejected_insufficient_layer"
  | .rejectedCrossCompany => "rejected_cross_company"

def checkRentalOverlap (s1 e1 s2 e2 : Nat) : String :=
  let existing : List Statera.SubscriptionsAndRental.Reservation :=
    [{ companyId := 1, assetId := 1, startMs := s1, endMs := e1 }]
  let req : Statera.SubscriptionsAndRental.Reservation :=
    { companyId := 1, assetId := 1, startMs := s2, endMs := e2 }
  match (Statera.SubscriptionsAndRental.confirmReservation existing req).2 with
  | .confirmed => "confirmed"
  | .rejectedInvalidRange => "rejected_invalid_range"
  | .rejectedOverlap => "rejected_overlap"

def checkPonsJson2 (tokenValid tokenReadonly methodMutates : Bool) : String :=
  match Statera.PonsStaticSafety.checkJson2Auth tokenValid tokenReadonly methodMutates with
  | .allow => "allow"
  | .denyUnauthorized => "deny_unauthorized"
  | .denyReadonlyScope => "deny_readonly_scope"

def checkGhlSend (globalDnd chPerm promo hasConsent inQuiet knownPrice : Bool) : String :=
  let ch : Statera.Growth.DndStatus := if chPerm then .permanent else .inactive
  let purpose : Statera.Growth.SendPurpose := if promo then .promo else .transactional
  match Statera.Growth.evaluateSendIntent globalDnd ch purpose hasConsent inQuiet knownPrice with
  | .allowSend => "allow_send"
  | .deferQuietWindow => "defer_quiet_window"
  | .holdNeedsCarrierPrice => "hold_needs_carrier_price"
  | .denyBlockedDndOrConsent => "deny_blocked_dnd_or_consent"

def checkGhlGoto (visits maxVisits : Nat) : String :=
  if !Statera.Growth.admitWorkflowEdge true maxVisits then "rejected_zero_budget"
  else
    match (Statera.Growth.evalGotoStep visits maxVisits).2 with
    | .fired => "fired"
    | .stoppedBudget => "stopped_budget"
    | .duplicateNoop => "duplicate_noop"

def checkGhlSnapshot (destVer expectedVer : Nat) (explicitOverride : Bool) : String :=
  let v : Statera.Growth.VaultState := { operationalRows := 10, assetVersion := destVer }
  match (Statera.Growth.applySnapshotAsset v expectedVer (expectedVer + 1) explicitOverride).2 with
  | .applied => "applied"
  | .rejectedStaleVersion => "rejected_stale_version"

end Statera.Oracle
