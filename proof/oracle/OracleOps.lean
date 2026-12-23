import AttributionAndCapi
import BankingAndSecurity
import BridgeSafety
import ExtensionSafety
import HospitalityAndDocs
import SecurityPqc
import TransportsAndPayments

/-!
# Statera.OracleOps — Attribution, Banking, RBAC, PQC, Docs, Bridge & Transport Oracles
-/

namespace Statera.Oracle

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
    | "cleaner" => some .cleaner
    | "technician" => some .technician
    | "lab_technician" => some .labTechnician
    | "temp_worker" => some .tempWorker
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
    | "facility_task" => some .facilityTask
    | "manage_maintenance" => some .manageMaintenance
    | "operate_lab_safety" => some .operateLabSafety
    | "run_diagnostics" => some .runDiagnostics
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

end Statera.Oracle
