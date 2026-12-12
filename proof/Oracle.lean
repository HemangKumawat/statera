import AgentGate
import ApprovalAndUstva
import ArbzgMilogCompliance
import AttributionAndCapi
import AvcoFifoGlEquality
import BankingAndSecurity
import BegIvDsgvoShredding
import BridgeSafety
import CalmMail
import CashBasisVatConservation
import Commerce
import ConsolidationControlGate
import DeliveryAggregators
import ExtensionSafety
import FintsEbicsIdempotency
import FxRevaluationBalance
import GermanTaxFiling
import GrowthAndWorkflows
import HospitalityAndDocs
import Idempotency
import Inventory
import Ledger
import MinijobCrossEntityAlert
import MultiTenantSnapshotIsolation
import OmarchyWorkflows
import PasskeyAndHospitality
import PonsStaticSafety
import PosTse
import ReconcileAndLocks
import SecurityPqc
import SubscriptionsAndRental
import SupportDeskSafety
import TaxAuditCompliance
import TransportsAndPayments
import ValuationAndMrp
import WasmCapabilityConfinement

/-!
# Statera.Oracle — Direct-Import Executable Lean 4 Differential Reference Oracle

Directly imports all 36 kernel-checked proof modules (zero hand-copied mirror
predicates; any drift between proved theorems and the differential oracle is a
compile-time error). Runs via `LEAN_PATH=proof/.build lean --run proof/Oracle.lean`.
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

def checkCapi (consent gdnd hashed seen reqRev posted rev pqc : Bool) : String :=
  let inp : Statera.AttributionAndCapi.CapiInput := {
    hasTrackingConsent := consent, globalDnd := gdnd, piiHashed := hashed,
    eventIdSeen := seen, requiresPostedRevenue := reqRev, sourcePosted := posted,
    revenueMinor := if rev then 1000 else 0, pqcSigned := pqc
  }
  match Statera.AttributionAndCapi.evaluateCapiDispatch inp with
  | .admitted => "admitted"
  | .denyNoConsent => "deny_no_consent"
  | .denyGlobalDnd => "deny_global_dnd"
  | .denyUnHashedPii => "deny_unhashed_pii"
  | .denyUnverifiedRevenue => "deny_unverified_revenue"
  | .denyUnsignedPqc => "deny_unsigned_pqc"
  | .duplicateNoop => "duplicate_noop"

def checkRoas (rev spend : Nat) : String :=
  s!"{Statera.AttributionAndCapi.computeRoasBps rev spend}"

def checkInboxReply (gdnd chActive chPerm : Bool) : String :=
  let ch : Statera.AttributionAndCapi.ChannelDnd :=
    if chPerm then .permanent else if chActive then .active else .inactive
  if Statera.AttributionAndCapi.canSendInboxReply gdnd ch then "allowed" else "blocked"

def checkSepaBatch (amt thr : Nat) (locked passkey pqc : Bool) : String :=
  match Statera.BankingAndSecurity.evaluateSepaBatch amt thr locked passkey pqc with
  | .admitted => "admitted"
  | .rejectedZero => "rejected_zero"
  | .rejectedLockedPeriod => "rejected_locked_period"
  | .rejectedNeedsDualControl => "rejected_needs_dual_control"
  | .rejectedUnsignedPqc => "rejected_unsigned_pqc"

def checkCedar (hasPermit hasForbid : Bool) : String :=
  match Statera.BankingAndSecurity.evalCedar hasPermit hasForbid with
  | .allow => "allow"
  | .deny => "deny"

def checkRolePolicy (roleStr actStr : String) (pv : Bool) : String :=
  let role : Option Statera.BankingAndSecurity.Role := match roleStr with
    | "owner" => some .owner
    | "manager" => some .manager
    | "waiter_pos" => some .waiterPos
    | "order_taker" => some .orderTaker
    | "kitchen_kds" => some .kitchenKds
    | "host_desk" => some .hostDesk
    | "tax_advisor" => some .taxAdvisor
    | "betriebspruefer" => some .betriebspruefer
    | "ai_agent" => some .aiAgent
    | _ => none
  let act : Option Statera.BankingAndSecurity.Action := match actStr with
    | "read_ledger" => some .readLedger
    | "take_order" => some .takeOrder
    | "ring_pos" => some .ringPos
    | "void_pos_item" => some .voidPosItem
    | "view_kds" => some .viewKds
    | "manage_menu_86" => some .manageMenu86
    | "book_table" => some .bookTable
    | "edit_crm" => some .editCrm
    | "export_pii" => some .exportPii
    | "mutate_ledger" => some .mutateLedger
    | "change_lock_date" => some .changeLockDate
    | "approve_sepa_batch" => some .approveSepaBatch
    | "rotate_keys" => some .rotateKeys
    | _ => none
  match role, act with
  | some r, some a =>
      match Statera.BankingAndSecurity.evalRolePolicy r a pv with
      | .allow => "allow"
      | .deny => "deny"
  | _, _ => "invalid_query"

def checkPasskeyCount (stored next : Nat) : String :=
  if Statera.BankingAndSecurity.checkPasskeySignCount stored next then "ok" else "replay_rejected"

def checkVoucherRedeem (bal amt : Nat) : String :=
  match Statera.HospitalityAndDocs.redeemVoucher bal amt with
  | .redeemed rem => s!"redeemed,{rem}"
  | .rejectedZero => "rejected_zero"
  | .rejectedInsufficient => "rejected_insufficient"

def checkDocIngest (seen pathSafe pqc : Bool) : String :=
  match Statera.HospitalityAndDocs.evaluateDocIngest seen pathSafe pqc with
  | .stored => "stored"
  | .duplicateExisting => "duplicate_existing"
  | .rejectedUnsafePath => "rejected_unsafe_path"
  | .rejectedUnsignedPqc => "rejected_unsigned_pqc"

def checkDocMut (gobdLocked pqc isSupersede : Bool) : String :=
  let op : Statera.HospitalityAndDocs.DocMutation := if isSupersede then .supersede else .delete
  match Statera.HospitalityAndDocs.evaluateDocMutation gobdLocked pqc op with
  | .allowed => "allowed"
  | .denyGobdImmutable => "deny_gobd_immutable"
  | .denyUnsignedPqc => "deny_unsigned_pqc"

def checkHospVat (mode : String) : String :=
  let m : Statera.HospitalityAndDocs.DiningMode :=
    if mode == "dine_in" then .dineIn
    else if mode == "takeaway" then .takeaway
    else .taxExempt
  s!"{Statera.HospitalityAndDocs.hospitalityVatBps m}"

def checkPqcProfile (pqTls pqSig pqBak zeroCve : Bool) : String :=
  let c : Statera.SecurityPqc.CryptoProfile := {
    tlsKem := if pqTls then .x25519MlKem768 else .x25519Only
    auditSig := if pqSig then .mlDsa65 else .ed25519Only
    backupCipher := if pqBak then .age1pq1MlKem768 else .plaintext
    zeroCveGatePass := zeroCve
  }
  if Statera.SecurityPqc.admitCryptoProfile c then "admitted" else "rejected"

def checkBridge (opStr : String) : String :=
  let op : Statera.BridgeSafety.BridgeOp := match opStr with
    | "raw_sql" => .rawSql
    | "mutate_posted" => .rpcMutatePosted
    | "post_entry" => .rpcPostEntry
    | _ => .rpcRead
  let call : Statera.BridgeSafety.BridgeCall := {
    pluginName := "sidecar", pluginCompany := 1, targetCompany := 1,
    op := op, debitTotal := 100, creditTotal := 100, auditSignedMlDsa65 := true
  }
  match Statera.BridgeSafety.checkBridgeCall call with
  | .admit => "admitted"
  | .denyRawSql => "deny_raw_sql"
  | .denyCrossCompany => "deny_cross_company"
  | .denyMutatePosted => "deny_mutate_posted"
  | .denyUnbalanced => "deny_unbalanced"
  | .denyUnsignedAudit => "deny_unsigned_audit"

def checkExtension (ns : String) (rawSql : Bool) : String :=
  let ext : Statera.ExtensionSafety.ExtensionManifest := {
    name := "ext", namespacePrefix := ns,
    requestedCaps := if rawSql then [.rawSqlBypass] else [.readModel],
    addedFields := ["x_custom"], droppedNonEmptyFields := [], signedMlDsa65 := true
  }
  match Statera.ExtensionSafety.checkExtension ext with
  | .admit => "admitted"
  | .rejectUnsigned => "reject_unsigned"
  | .rejectProtectedNamespace => "reject_protected_namespace"
  | .rejectForbiddenCap => "reject_forbidden_cap"
  | .rejectDestructiveDrop => "reject_destructive_drop"

def checkPayWebhook (sigValid seen : Bool) (gross fee : Nat) : String :=
  let st : Statera.TransportsAndPayments.PaymentWebhookState := {
    seenEventIds := if seen then ["evt_1"] else []
    postedMoves := 0
  }
  let inp : Statera.TransportsAndPayments.PaymentWebhookInput := {
    eventId := "evt_1"
    signatureValid := sigValid
    kind := .capture
    grossMinor := gross
    feeMinor := fee
  }
  match (Statera.TransportsAndPayments.applyPaymentWebhook st inp).2 with
  | .posted => "posted"
  | .duplicateNoop => "duplicate_noop"
  | .rejectedSignature => "rejected_signature"
  | .rejectedInvalidAmount => "rejected_invalid_amount"

def checkOutboxDispatch (answered dnd : Bool) (attempts maxAttempts : Nat) : String :=
  match Statera.TransportsAndPayments.decideOutboxDispatch answered dnd attempts maxAttempts with
  | .dispatchNow => "dispatch_now"
  | .cancelledAnswered => "cancelled_answered"
  | .blockedDnd => "blocked_dnd"
  | .deadLetter => "dead_letter"

def checkDagStep (dnd answered : Bool) (steps maxSteps : Nat) : String :=
  match Statera.TransportsAndPayments.decideDagStep dnd answered steps maxSteps with
  | .executeNode => "execute_node"
  | .haltedStepLimit => "halted_step_limit"
  | .cancelledDnd => "cancelled_dnd"
  | .cancelledAnswered => "cancelled_answered"

def checkConsolidation (bps : Nat) (ctrl : Bool) (amt : Nat) : String :=
  let rel := Statera.ConsolidationControlGate.classifyHgbRelation false
    { votingShareBps := bps, hasControlAgreement := ctrl }
  match Statera.ConsolidationControlGate.evaluateIntercompanyElimination .parent rel amt with
  | .eliminateFull e => s!"eliminate,{e}"
  | .excludedNotControlled => "excluded_not_controlled"
  | .rejectedZeroAmount => "rejected_zero"

def checkCashVat (gross totalVat paidAlready payNow : Nat) : String :=
  let inv : Statera.CashBasisVatConservation.CashBasisInvoice :=
    { grossMinor := gross, totalVatMinor := totalVat, paidSoFarMinor := paidAlready, releasedVatMinor := 0 }
  let (next, delta) := Statera.CashBasisVatConservation.releaseVatOnPayment inv payNow
  s!"{delta},{Statera.CashBasisVatConservation.deferredRemaining next}"

def checkFxReval (oldHome newHome : Nat) : String :=
  let e := Statera.FxRevaluationBalance.computeRevalEntry oldHome newHome
  s!"{e.assetDebit},{e.assetCredit},{e.fxGainCredit},{e.fxLossDebit}"

def checkAvco (qty totalVal addQty addVal takeQty landed : Nat) : String :=
  let p0 : Statera.AvcoFifoGlEquality.AvcoPool := { qty := qty, totalValMinor := totalVal, glStockMinor := totalVal }
  let p1 := Statera.AvcoFifoGlEquality.avcoReceive p0 addQty addVal
  let p2 := Statera.AvcoFifoGlEquality.avcoAddLandedCost p1 landed
  let (p3, taken) := Statera.AvcoFifoGlEquality.avcoIssue p2 takeQty
  s!"{p3.qty},{p3.totalValMinor},{p3.glStockMinor},{taken}"

def checkArbzg (work brk rest hosp lag : Nat) : String :=
  let inp : Statera.ArbzgMilogCompliance.ShiftCheckInput := {
    netWorkMins := work, breakMins := brk, restSincePriorEndMins := rest,
    hospitalityRestException := hosp == 1, daysLagToRecord := lag
  }
  match Statera.ArbzgMilogCompliance.evaluateShiftCompliance inp with
  | .compliant => "compliant"
  | .violationDailyMax10h => "violation_daily_max_10h"
  | .violationBreakInsufficient => "violation_break_insufficient"
  | .violationRestPeriod => "violation_rest_period"
  | .violationMilog7DayLate => "violation_milog_7day_late"

def checkMinijob (cap warn w1 w2 : Nat) : String :=
  match Statera.MinijobCrossEntityAlert.evaluateMinijobCap cap warn
      [{ companyId := 1, grossMinor := w1 }, { companyId := 2, grossMinor := w2 }] with
  | .withinCap rem => s!"within,{rem}"
  | .nearCapWarning rem => s!"near,{rem}"
  | .breachCrossEntityCap ex => s!"breach,{ex}"

def checkTenantSnap (destVer expVer : Nat) (sigValid onlyTmpl ov : Bool) : String :=
  let d : Statera.MultiTenantSnapshotIsolation.TenantState :=
    { tenantId := 2, configVersion := destVer, configHash := "h0", priorConfigHash := "", operationalContacts := 5, secretKeysCount := 1 }
  let s : Statera.MultiTenantSnapshotIsolation.SignedSnapshot :=
    { sourceTenantId := 1, targetVersion := expVer + 1, expectedBaseVersion := expVer, newConfigHash := "h1", signatureValidMlDsa65 := sigValid, containsOnlyTemplates := onlyTmpl }
  match (Statera.MultiTenantSnapshotIsolation.applyAgencySnapshot d s ov).2 with
  | .applied => "applied"
  | .rejectedUnsigned => "rejected_unsigned"
  | .rejectedContainsTenantData => "rejected_contains_tenant_data"
  | .rejectedStaleVersion => "rejected_stale_version"

def checkBegIv (ageYears : Nat) (isVoucher : Bool) : String :=
  let r : Statera.BegIvDsgvoShredding.ArchivedRecord :=
    { retention := if isVoucher then .voucher8yBegIv else .books10y, ageYears := ageYears, piiCleared := false, glDebitMinor := 1000, glCreditMinor := 1000 }
  match Statera.BegIvDsgvoShredding.evaluateHardDelete r with
  | .hardDeleted => "hard_deleted"
  | .cryptoShreddedPiiOnly => "crypto_shredded"
  | .blockedActiveRetention => "blocked_active_retention"

def checkBankFeed (isBooked seen : Bool) (amt : Nat) : String :=
  let st : Statera.FintsEbicsIdempotency.BankFeedState :=
    { seenRefs := if seen then ["REF-1"] else [], importedCount := 0, totalBookedMinor := 0 }
  let ln : Statera.FintsEbicsIdempotency.BankLine :=
    { entryRef := "REF-1", status := if isBooked then .booked else .pending, amountMinor := amt }
  match (Statera.FintsEbicsIdempotency.admitBankLine st ln).2 with
  | .admitted => "admitted"
  | .skippedNotBooked => "skipped_not_booked"
  | .duplicateNoop => "duplicate_noop"
  | .rejectedZeroAmount => "rejected_zero_amount"

def checkWasmCap (ns capStr : String) (dropCol signed : Bool) (fuel : Nat) : String :=
  let cap : Statera.WasmCapabilityConfinement.WasmHostCap := match capStr with
    | "raw_sql" => .rawSql
    | "fs" => .filesystemIo
    | "socket" => .rawSocket
    | "pqc_downgrade" => .pqcDowngrade
    | "write_custom" => .writeCustomField
    | _ => .readModelScoped
  let m : Statera.WasmCapabilityConfinement.WasmPluginManifest := {
    pluginId := "p1", namespacePrefix := ns, caps := [cap],
    dropsNonEmptyColumn := dropCol, signedMlDsa65 := signed, fuelLimit := fuel
  }
  match Statera.WasmCapabilityConfinement.evaluateWasmPlugin m with
  | .admitted => "admitted"
  | .denyUnsigned => "deny_unsigned"
  | .denyZeroFuel => "deny_zero_fuel"
  | .denyProtectedNamespace => "deny_protected_namespace"
  | .denyForbiddenCapability => "deny_forbidden_capability"
  | .denyDestructiveColumnDrop => "deny_destructive_column_drop"

def checkSupportOtp (actStr : String) (rc rs oc os : Nat) (ver : Bool) (att mx now exp : Nat) : String :=
  let act : Statera.SupportDeskSafety.SensitiveAction := match actStr with
    | "modify_booking" => .modifyBooking
    | "lookup_order" => .lookupOrder
    | "lookup_invoice" => .lookupInvoice
    | "access_private_ticket" => .accessPrivateTicket
    | _ => .publicFaq
  let ctx : Statera.SupportDeskSafety.OtpContext := {
    reqCompanyId := rc, reqSessionId := rs, otpCompanyId := oc, otpSessionId := os,
    verified := ver, attempts := att, maxAttempts := mx, nowSecs := now, expiresSecs := exp
  }
  match Statera.SupportDeskSafety.evaluateOtpGate act ctx with
  | .allow => "allow"
  | .denyNeedsOtp => "deny_needs_otp"
  | .denyExpired => "deny_expired"
  | .denyAttemptsExhausted => "deny_attempts_exhausted"
  | .denyBindingMismatch => "deny_binding_mismatch"

def checkSupportReply (aiEn esc closed : Bool) : String :=
  if Statera.SupportDeskSafety.canAiAutoReply aiEn esc closed then "allow" else "skip"

def checkLoginPolicy (po active enrolled valid isPasskey : Bool) : String :=
  let m : Statera.PasskeyAndHospitality.LoginMethod := if isPasskey then .passkey else .password
  match Statera.PasskeyAndHospitality.evalLoginPolicy po active enrolled valid m with
  | .allow => "allow"
  | .denyPasskeyOnly => "deny_passkey_only"
  | .denyInactive => "deny_inactive"
  | .denyNoPasskey => "deny_no_passkey"
  | .denyInvalidAssertion => "deny_invalid_assertion"

def checkPasskeyInvite (consumed active : Bool) (nowSecs expSecs : Nat) : String :=
  match Statera.PasskeyAndHospitality.evalPasskeyInvite consumed active nowSecs expSecs with
  | .allowEnroll => "allow_enroll"
  | .denyConsumed => "deny_consumed"
  | .denyExpired => "deny_expired"
  | .denyInactive => "deny_inactive"

def checkWebauthnLoginSc (stored next : Nat) (sync : Bool) : String :=
  if Statera.PasskeyAndHospitality.checkWebauthnLoginSignCount stored next sync then "ok" else "replay_rejected"

def checkServiceSlot (party minP maxP booked maxCov : Nat) (fits noOv : Bool) : String :=
  match Statera.PasskeyAndHospitality.admitServiceSlot party minP maxP booked maxCov fits noOv with
  | .admitted => "admitted"
  | .rejectedPartySize => "rejected_party_size"
  | .rejectedPacingFull => "rejected_pacing_full"
  | .rejectedNoTable => "rejected_no_table"
  | .rejectedOverlap => "rejected_overlap"

def checkWaitlistPromote (party seats : Nat) (waiting : Bool) : String :=
  match Statera.PasskeyAndHospitality.decideWaitlistPromotion party seats waiting with
  | .promote => "promote"
  | .denyNotWaiting => "deny_not_waiting"
  | .denyZeroParty => "deny_zero_party"
  | .denyExceedsSeats => "deny_exceeds_seats"

def checkDeliveryWebhook (en sig seen : Bool) : String :=
  match Statera.DeliveryAggregators.evaluateDeliveryWebhook en sig seen with
  | .accepted => "accepted"
  | .rejectedBadSignature => "rejected_bad_signature"
  | .rejectedChannelDisabled => "rejected_channel_disabled"
  | .duplicateNoop => "duplicate_noop"

def checkDeliverySettle (gross bps ref : Nat) (regStr : String) : String :=
  let reg : Statera.DeliveryAggregators.CommissionTaxRegime := match regStr with
    | "de_vat_19" => .deVat19
    | "eu_reverse_charge_13b" => .euReverseCharge13b
    | _ => .directZero
  let s := Statera.DeliveryAggregators.computeDeliverySettlement gross bps ref reg
  let rc := if s.reverseCharge13b then "1" else "0"
  s!"{s.bookedGrossRevenue},{s.commissionMinor},{s.commissionVatMinor},{s.netPayoutMinor},{rc}"

def checkDeliveryPause (en aa : Bool) (now paused : Nat) : String :=
  if Statera.DeliveryAggregators.canAutoAcceptDelivery en aa now paused then "auto_accept" else "manual_only"

def parseDelivStatus (s : String) : Statera.DeliveryAggregators.DeliveryStatus :=
  match s with
  | "incoming" => .incoming
  | "accepted" => .accepted
  | "preparing" => .preparing
  | "ready_for_pickup" => .readyForPickup
  | "picked_up" => .pickedUp
  | "delivered" => .delivered
  | "rejected" => .rejected
  | _ => .cancelled

def checkDeliveryTransition (fromS toS : String) : String :=
  if Statera.DeliveryAggregators.canTransitionDelivery (parseDelivStatus fromS) (parseDelivStatus toS)
  then "allow" else "deny"

def checkDeliveryReconcile (exp adj bank : Nat) : String :=
  if Statera.DeliveryAggregators.checkPayoutReconcile exp adj bank then "balanced" else "mismatch"

def checkOmarchyWorkflow (wfEn modEn safe urlOk dry : Bool) (cnt d mx : Nat) : String :=
  match Statera.OmarchyWorkflows.evaluateOmarchyWorkflow wfEn modEn safe urlOk dry cnt d mx with
  | .execute => "execute"
  | .dryRunOnly => "dry_run_only"
  | .deniedModuleDisabled => "denied_module_disabled"
  | .deniedWorkflowDisabled => "denied_workflow_disabled"
  | .deniedUnsafeAction => "denied_unsafe_action"
  | .deniedWebhookUnsafeUrl => "denied_webhook_unsafe_url"
  | .deniedDepthExceeded => "denied_depth_exceeded"
  | .deniedActionLimit => "denied_action_limit"

def checkModuleGate (ring0 modEn : Bool) : String :=
  if Statera.OmarchyWorkflows.canAccessModuleEndpoint ring0 modEn then "allow" else "deny"

def parseSenderRule (s : String) : Statera.CalmMail.SenderRule :=
  match s with
  | "allow_imbox" => .allowImbox
  | "allow_feed" => .allowFeed
  | "allow_paper_trail" => .allowPaperTrail
  | "human_blocked_spam" => .humanBlockedSpam
  | _ => .unscreened

def checkCalmMailRoute (rule : String) (cold inv news : Bool) : String :=
  match Statera.CalmMail.routeIncoming (parseSenderRule rule) cold inv news with
  | .screener => "screener"
  | .imbox => "imbox"
  | .theFeed => "the_feed"
  | .paperTrail => "paper_trail"
  | .probableSpam => "probable_spam"
  | .spam => "spam"

def checkEffectivePasskey (deProd polPo : Bool) (masters : Nat) : String :=
  if Statera.PasskeyAndHospitality.effectivePasskeyOnly deProd polPo masters then "sealed" else "open_kitchen"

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
  | ["idem", seen, bal] => checkIdempotency (parseBool seen) (parseBool bal)
  | ["vat", n19, n7, n0] => checkDeVat (n19.toNat?.getD 0) (n7.toNat?.getD 0) (n0.toNat?.getD 0)
  | ["webhook", hm, sn] => checkWebhook (parseBool hm) (parseBool sn)
  | ["ustva", o19, o7, i19, i7] =>
      checkUstva (o19.toInt?.getD 0) (o7.toInt?.getD 0) (i19.toInt?.getD 0) (i7.toInt?.getD 0)
  | ["commerce", c, inv] => checkCommerceInvoice (parseBool c) (parseBool inv)
  | ["pos", op, de, tse, amt] =>
      checkPosTse (parseBool op) (parseBool de) (parseBool tse) (amt.toNat?.getD 0)
  | ["lock", hl, tl, fl, pd, ht] =>
      checkLockDate (hl.toNat?.getD 0) (tl.toNat?.getD 0) (fl.toNat?.getD 0) (pd.toNat?.getD 0) (parseBool ht)
  | ["reconcile", bo, io, amt, prov] =>
      checkReconcile (bo.toNat?.getD 0) (io.toNat?.getD 0) (amt.toNat?.getD 0) (parseBool prov)
  | ["deprec", base, n] => checkDeprecLast (base.toNat?.getD 0) (n.toNat?.getD 0)
  | ["fifo", rq, rv, tq] => checkFifoTake (rq.toNat?.getD 0) (rv.toNat?.getD 0) (tq.toNat?.getD 0)
  | ["rental", s1, e1, s2, e2] =>
      checkRentalOverlap (s1.toNat?.getD 0) (e1.toNat?.getD 0) (s2.toNat?.getD 0) (e2.toNat?.getD 0)
  | ["json2", tv, tro, mm] => checkPonsJson2 (parseBool tv) (parseBool tro) (parseBool mm)
  | ["ghl_send", gd, cp, pr, hc, qw, kp] =>
      checkGhlSend (parseBool gd) (parseBool cp) (parseBool pr) (parseBool hc) (parseBool qw) (parseBool kp)
  | ["ghl_goto", v, mv] => checkGhlGoto (v.toNat?.getD 0) (mv.toNat?.getD 0)
  | ["ghl_snap", dv, ev, ov] => checkGhlSnapshot (dv.toNat?.getD 0) (ev.toNat?.getD 0) (parseBool ov)
  | ["capi", c, gd, h, sn, rr, p, rv, pq] =>
      checkCapi (parseBool c) (parseBool gd) (parseBool h) (parseBool sn)
        (parseBool rr) (parseBool p) (parseBool rv) (parseBool pq)
  | ["roas", rev, spend] => checkRoas (rev.toNat?.getD 0) (spend.toNat?.getD 0)
  | ["inbox_reply", gd, ca, cp] => checkInboxReply (parseBool gd) (parseBool ca) (parseBool cp)
  | ["sepa", amt, thr, lk, pk, pq] =>
      checkSepaBatch (amt.toNat?.getD 0) (thr.toNat?.getD 0) (parseBool lk) (parseBool pk) (parseBool pq)
  | ["cedar", hp, hf] => checkCedar (parseBool hp) (parseBool hf)
  | ["role_policy", r, a, pv] => checkRolePolicy r a (parseBool pv)
  | ["passkey", st, nx] => checkPasskeyCount (st.toNat?.getD 0) (nx.toNat?.getD 0)
  | ["voucher", bal, amt] => checkVoucherRedeem (bal.toNat?.getD 0) (amt.toNat?.getD 0)
  | ["doc_ingest", sn, ps, pq] => checkDocIngest (parseBool sn) (parseBool ps) (parseBool pq)
  | ["doc_mut", lk, pq, sp] => checkDocMut (parseBool lk) (parseBool pq) (parseBool sp)
  | ["hosp_vat", mode] => checkHospVat mode
  | ["pqc", tls, sig, bak, cve] =>
      checkPqcProfile (parseBool tls) (parseBool sig) (parseBool bak) (parseBool cve)
  | ["bridge", op] => checkBridge op
  | ["ext", ns, sql] => checkExtension ns (parseBool sql)
  | ["pay_webhook", sv, sn, g, f] =>
      checkPayWebhook (parseBool sv) (parseBool sn) (g.toNat?.getD 0) (f.toNat?.getD 0)
  | ["outbox_dispatch", ans, dnd, att, mx] =>
      checkOutboxDispatch (parseBool ans) (parseBool dnd) (att.toNat?.getD 0) (mx.toNat?.getD 0)
  | ["dag_step", dnd, ans, stp, mx] =>
      checkDagStep (parseBool dnd) (parseBool ans) (stp.toNat?.getD 0) (mx.toNat?.getD 0)
  | ["consol", bps, ctrl, amt] =>
      checkConsolidation (bps.toNat?.getD 0) (parseBool ctrl) (amt.toNat?.getD 0)
  | ["cash_vat", g, tv, pa, pn] =>
      checkCashVat (g.toNat?.getD 0) (tv.toNat?.getD 0) (pa.toNat?.getD 0) (pn.toNat?.getD 0)
  | ["fx_reval", oh, nh] =>
      checkFxReval (oh.toNat?.getD 0) (nh.toNat?.getD 0)
  | ["avco", q, tv, aq, av, tq, lc] =>
      checkAvco (q.toNat?.getD 0) (tv.toNat?.getD 0) (aq.toNat?.getD 0) (av.toNat?.getD 0)
        (tq.toNat?.getD 0) (lc.toNat?.getD 0)
  | ["arbzg", w, b, r, h, l] =>
      checkArbzg (w.toNat?.getD 0) (b.toNat?.getD 0) (r.toNat?.getD 0) (h.toNat?.getD 0) (l.toNat?.getD 0)
  | ["minijob", cap, warn, w1, w2] =>
      checkMinijob (cap.toNat?.getD 0) (warn.toNat?.getD 0) (w1.toNat?.getD 0) (w2.toNat?.getD 0)
  | ["tenant_snap", dv, ev, sv, ot, ov] =>
      checkTenantSnap (dv.toNat?.getD 0) (ev.toNat?.getD 0) (parseBool sv) (parseBool ot) (parseBool ov)
  | ["beg_iv", age, iv] =>
      checkBegIv (age.toNat?.getD 0) (parseBool iv)
  | ["bank_feed", bk, sn, amt] =>
      checkBankFeed (parseBool bk) (parseBool sn) (amt.toNat?.getD 0)
  | ["wasm_cap", ns, cap, drp, sig, fl] =>
      checkWasmCap ns cap (parseBool drp) (parseBool sig) (fl.toNat?.getD 0)
  | ["support_otp", act, rc, rs, oc, os, ver, att, mx, now, exp] =>
      checkSupportOtp act (rc.toNat?.getD 0) (rs.toNat?.getD 0) (oc.toNat?.getD 0)
        (os.toNat?.getD 0) (parseBool ver) (att.toNat?.getD 0) (mx.toNat?.getD 0)
        (now.toNat?.getD 0) (exp.toNat?.getD 0)
  | ["support_reply", ai, esc, cl] =>
      checkSupportReply (parseBool ai) (parseBool esc) (parseBool cl)
  | ["login_policy", po, act, enr, val, pk] =>
      checkLoginPolicy (parseBool po) (parseBool act) (parseBool enr) (parseBool val) (parseBool pk)
  | ["passkey_invite", cs, act, now, exp] =>
      checkPasskeyInvite (parseBool cs) (parseBool act) (now.toNat?.getD 0) (exp.toNat?.getD 0)
  | ["webauthn_login_sc", st, nx, sy] =>
      checkWebauthnLoginSc (st.toNat?.getD 0) (nx.toNat?.getD 0) (parseBool sy)
  | ["service_slot", p, mn, mx, bk, mc, ft, no] =>
      checkServiceSlot (p.toNat?.getD 0) (mn.toNat?.getD 0) (mx.toNat?.getD 0)
        (bk.toNat?.getD 0) (mc.toNat?.getD 0) (parseBool ft) (parseBool no)
  | ["waitlist_promote", p, s, w] =>
      checkWaitlistPromote (p.toNat?.getD 0) (s.toNat?.getD 0) (parseBool w)
  | ["delivery_webhook", en, sig, sn] =>
      checkDeliveryWebhook (parseBool en) (parseBool sig) (parseBool sn)
  | ["delivery_settle", g, bps, r, reg] =>
      checkDeliverySettle (g.toNat?.getD 0) (bps.toNat?.getD 0) (r.toNat?.getD 0) reg
  | ["delivery_pause", en, aa, now, p] =>
      checkDeliveryPause (parseBool en) (parseBool aa) (now.toNat?.getD 0) (p.toNat?.getD 0)
  | ["delivery_transition", fs, ts] =>
      checkDeliveryTransition fs ts
  | ["delivery_reconcile", e, a, b] =>
      checkDeliveryReconcile (e.toNat?.getD 0) (a.toNat?.getD 0) (b.toNat?.getD 0)
  | ["omarchy_wf", we, me, sf, uo, dr, c, d, m] =>
      checkOmarchyWorkflow (parseBool we) (parseBool me) (parseBool sf) (parseBool uo) (parseBool dr)
        (c.toNat?.getD 0) (d.toNat?.getD 0) (m.toNat?.getD 0)
  | ["module_gate", r0, me] =>
      checkModuleGate (parseBool r0) (parseBool me)
  | ["calm_mail_route", r, c, i, n] =>
      checkCalmMailRoute r (parseBool c) (parseBool i) (parseBool n)
  | ["effective_passkey", dp, pp, m] =>
      checkEffectivePasskey (parseBool dp) (parseBool pp) (m.toNat?.getD 0)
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
