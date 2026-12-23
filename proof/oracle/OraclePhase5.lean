import ForgeReleaseSafety
import GermanTaxFiling
import GutscheinAndGuarantee
import MeetingCrmSafety
import NgoOperations
import OtaUpdateSafety
import RemoteDeskKvmSafety
import StaffAccessAndDiagnostics
import StatutoryRulepackSafety
import TaxAuditCompliance

/-!
# Statera.OraclePhase5 — Direct-Import Oracles for Forge Releases, Gutschein/Guarantees,
Meeting CRM, NGO Operations, OTA Safety, Remote Desk/KVM, Staff Leases & Statutory Rulepacks.
-/

namespace Statera.Oracle

def checkForgePromote (sig lean canary : Bool) (cur nxt minApi curApi : Nat) (chanStr : String) : String :=
  let ch : Statera.ForgeReleaseSafety.ForgeChannel := match chanStr with
    | "canary" => .ring0Canary
    | "early" => .ring1Early
    | _ => .ring2Stable
  match Statera.ForgeReleaseSafety.evalForgePromotion sig lean canary cur nxt minApi curApi ch with
  | .allowPromotion => "allow"
  | .denyUnsigned => "deny_unsigned"
  | .denyUnverifiedLean => "deny_unverified_lean"
  | .denyVersionRegression => "deny_version_regression"
  | .denyIncompatibleApi => "deny_incompatible_api"
  | .denyUnhealthyCanary => "deny_unhealthy_canary"

def checkGutscheinSplit (bal f7 d19 : Nat) : String :=
  match Statera.GutscheinAndGuarantee.evalVoucherSplitRedeem bal f7 d19 with
  | .redeemed rem => s!"redeemed:{rem}"
  | .rejectZero => "reject_zero"
  | .rejectInsufficient => "reject_insufficient"

def checkMeetingScorecard (raw : Nat) : String :=
  toString (Statera.MeetingCrmSafety.clampScorecard raw)

def checkNgoStipend (kindStr : String) (ytd amt : Nat) : String :=
  let k : Statera.NgoOperations.StipendKind :=
    if kindStr == "uebungsleiter" then .uebungsleiter26 else .ehrenamt26a
  match Statera.NgoOperations.checkStipendCap k ytd amt with
  | .allow => "allow"
  | .denyZeroAmount => "deny_zero"
  | .denyCapExceeded => "deny_cap_exceeded"

def checkOtaChannel (chanStr sevStr : String) : String :=
  let ch : Statera.OtaUpdateSafety.OtaChannel := match chanStr with
    | "security_only" => .securityOnly
    | "canary" => .canary
    | _ => .stable
  let sev : Statera.OtaUpdateSafety.ReleaseSeverity := match sevStr with
    | "kev" => .kevEmergency
    | "security_patch" => .securityPatch
    | _ => .featureRelease
  if Statera.OtaUpdateSafety.evalChannelAllows ch sev then "allow" else "deny"

def checkRemoteStream (w h fps bits : Nat) (rHdr r444 hHdr h444 : Bool) : String :=
  if Statera.RemoteDeskKvmSafety.evalStreamCapabilityBounds w h fps bits rHdr r444 hHdr h444
  then "allow" else "deny"

def checkTempLease (isTemp hasLease revoked : Bool) (now fromU untilU : Nat) : String :=
  match Statera.StaffAccessAndDiagnostics.evalTempLease isTemp hasLease revoked now fromU untilU with
  | .allow => "allow"
  | .denyLeaseRequired => "deny_lease_required"
  | .denyRevoked => "deny_revoked"
  | .denyNotYetActive => "deny_not_yet_active"
  | .denyExpired => "deny_expired"

def parseDiagScope (s : String) : Statera.StaffAccessAndDiagnostics.DiagnosticScope :=
  match s with
  | "wifi" => .diagNetworkWifi
  | "cctv" => .diagCctvHealth
  | "pos" => .diagPosTsePrinters
  | "lab" => .diagLabInstruments
  | "blackbox" => .diagBlackboxLogs
  | "remote" => .diagRemoteDesk
  | "ipkvm" => .diagIpKvmPower
  | _ => .diagExternalBridges

def checkDiagGrant (hasGrant revoked : Bool) (now untilU : Nat) (g r : String) : String :=
  match Statera.StaffAccessAndDiagnostics.evalDiagnosticGrant hasGrant revoked now untilU (parseDiagScope g) (parseDiagScope r) with
  | .allow => "allow"
  | .denyNoGrant => "deny_no_grant"
  | .denyRevoked => "deny_revoked"
  | .denyExpired => "deny_expired"
  | .denyScopeMismatch => "deny_scope_mismatch"

def checkStatutoryWage (year : Nat) : String :=
  toString (Statera.StatutoryRulepackSafety.statutoryMindestlohnMinor year)

def checkGermanTaxGewst (profit freibetrag hebesatz : Nat) : String :=
  toString (Statera.GermanTaxFiling.gewstTaxMinor profit freibetrag hebesatz)

def checkGermanTaxKst (profit : Nat) : String :=
  let (kst, solz) := Statera.GermanTaxFiling.kstAndSolzMinor profit
  s!"{kst},{solz}"

def checkTaxAuditKassenminus (opening d1 d2 : Int) : String :=
  match Statera.TaxAuditCompliance.firstNegativeIndex opening [d1, d2] with
  | none => "none"
  | some idx => s!"neg:{idx}"

def checkTaxAuditGaps (a b c : Nat) : String :=
  toString (Statera.TaxAuditCompliance.findGaps [a, b, c]).length

end Statera.Oracle
