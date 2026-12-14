import ArbzgMilogCompliance
import AvcoFifoGlEquality
import BegIvDsgvoShredding
import CalmMail
import CashBasisVatConservation
import ConsolidationControlGate
import DeliveryAggregators
import FintsEbicsIdempotency
import FxRevaluationBalance
import GermanTaxFiling
import MinijobCrossEntityAlert
import MultiTenantSnapshotIsolation
import OmarchyWorkflows
import PasskeyAndHospitality
import SupportDeskSafety
import TaxAuditCompliance
import WasmCapabilityConfinement

/-!
# Statera.OraclePhase3 — Enterprise Accounting, HR, Support, Passkey, Delivery, Workflows & Calm Mail Oracles
-/

namespace Statera.Oracle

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

end Statera.Oracle
