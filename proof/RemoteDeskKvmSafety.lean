/-
  Statera Formal Specification: Frontier Edge Ops Remote Desk & Hardware IP-KVM Safety.

  Proves 12 kernel-checked invariants over passkey-gated GPU streaming (Apollo/Sunshine/
  Selkies/Moonlight/Wolf), unattended RustDesk support, and out-of-band hardware IP-KVM
  (JetKVM/PiKVM/NanoKVM/UniFi KVM/IPMI Redfish):
  - WebAuthn passkey verification is mandatory (never password-only)
  - Disabled hosts are strictly blocked
  - Non-admin roles require an active, non-expired break-glass diagnostic lease
  - Out-of-band ATX power, Virtual Media ISO mount & serial console are strictly forbidden
    on software-only hosts
  - 10-bit HDR10 (Rec.2020) strictly requires 10-bit depth and host HDR support
  - Frontier 4K 240Hz 10-bit HDR10 YUV 4:4:4 profile is formally witnessed valid
-/

namespace Statera.RemoteDeskKvmSafety

inductive RemoteActionKind where
  | viewStream
  | controlInput
  | powerAtx
  | mountVirtualIso
  | serialConsole
  deriving DecidableEq, Repr

inductive RemoteAccessDecision where
  | allowSession
  | denyPasskeyRequired
  | denyHostDisabled
  | denyRoleForbidden
  | denyLeaseExpired
  | denyOutOfBandForbidden
  deriving DecidableEq, Repr

def isOutOfBandAction (a : RemoteActionKind) : Bool :=
  match a with
  | RemoteActionKind.powerAtx => true
  | RemoteActionKind.mountVirtualIso => true
  | RemoteActionKind.serialConsole => true
  | _ => false

def evalRemoteDeskAccess
    (passkeyVerified hostEnabled isOwnerOrManager isTechWithLease isOutOfBandHardware : Bool)
    (action : RemoteActionKind)
    (leaseExpiresAt nowUnix : Nat) : RemoteAccessDecision :=
  if !passkeyVerified then
    RemoteAccessDecision.denyPasskeyRequired
  else if !hostEnabled then
    RemoteAccessDecision.denyHostDisabled
  else if !isOwnerOrManager && !isTechWithLease then
    RemoteAccessDecision.denyRoleForbidden
  else if !isOwnerOrManager && isTechWithLease && nowUnix ≥ leaseExpiresAt then
    RemoteAccessDecision.denyLeaseExpired
  else if isOutOfBandAction action && !isOutOfBandHardware then
    RemoteAccessDecision.denyOutOfBandForbidden
  else
    RemoteAccessDecision.allowSession

def evalStreamCapabilityBounds
    (reqWidth reqHeight reqFps reqBitDepth : Nat)
    (reqHdr reqYuv444 hostHdr hostYuv444 : Bool) : Bool :=
  decide (640 ≤ reqWidth ∧ reqWidth ≤ 7680 ∧
          480 ≤ reqHeight ∧ reqHeight ≤ 4320 ∧
          30 ≤ reqFps ∧ reqFps ≤ 240 ∧
          (reqBitDepth = 8 ∨ reqBitDepth = 10)) &&
  (!reqHdr || (hostHdr && decide (reqBitDepth = 10))) &&
  (!reqYuv444 || hostYuv444)

theorem unverified_passkey_always_denied
    (en own tech oob : Bool) (act : RemoteActionKind) (exp now : Nat) :
    evalRemoteDeskAccess false en own tech oob act exp now =
      RemoteAccessDecision.denyPasskeyRequired := by
  simp [evalRemoteDeskAccess]

theorem disabled_host_always_denied
    (own tech oob : Bool) (act : RemoteActionKind) (exp now : Nat) :
    evalRemoteDeskAccess true false own tech oob act exp now =
      RemoteAccessDecision.denyHostDisabled := by
  simp [evalRemoteDeskAccess]

theorem unauthorized_role_always_denied
    (oob : Bool) (act : RemoteActionKind) (exp now : Nat) :
    evalRemoteDeskAccess true true false false oob act exp now =
      RemoteAccessDecision.denyRoleForbidden := by
  simp [evalRemoteDeskAccess]

theorem expired_tech_lease_denied
    (oob : Bool) (act : RemoteActionKind) (exp now : Nat) (hExp : exp ≤ now) :
    evalRemoteDeskAccess true true false true oob act exp now =
      RemoteAccessDecision.denyLeaseExpired := by
  simp [evalRemoteDeskAccess, hExp]

theorem power_atx_on_software_host_denied
    (exp now : Nat) :
    evalRemoteDeskAccess true true true false false RemoteActionKind.powerAtx exp now =
      RemoteAccessDecision.denyOutOfBandForbidden := by
  simp [evalRemoteDeskAccess, isOutOfBandAction]

theorem virtual_iso_on_software_host_denied
    (exp now : Nat) :
    evalRemoteDeskAccess true true true false false RemoteActionKind.mountVirtualIso exp now =
      RemoteAccessDecision.denyOutOfBandForbidden := by
  simp [evalRemoteDeskAccess, isOutOfBandAction]

theorem serial_console_on_software_host_denied
    (exp now : Nat) :
    evalRemoteDeskAccess true true true false false RemoteActionKind.serialConsole exp now =
      RemoteAccessDecision.denyOutOfBandForbidden := by
  simp [evalRemoteDeskAccess, isOutOfBandAction]

theorem owner_with_passkey_allowed_stream
    (oob : Bool) (exp now : Nat) :
    evalRemoteDeskAccess true true true false oob RemoteActionKind.controlInput exp now =
      RemoteAccessDecision.allowSession := by
  simp [evalRemoteDeskAccess, isOutOfBandAction]

theorem owner_with_passkey_allowed_atx_on_kvm
    (exp now : Nat) :
    evalRemoteDeskAccess true true true false true RemoteActionKind.powerAtx exp now =
      RemoteAccessDecision.allowSession := by
  simp [evalRemoteDeskAccess, isOutOfBandAction]

theorem allow_implies_passkey_and_enabled
    (pk en own tech oob : Bool) (act : RemoteActionKind) (exp now : Nat)
    (hOk : evalRemoteDeskAccess pk en own tech oob act exp now = RemoteAccessDecision.allowSession) :
    pk = true ∧ en = true := by
  unfold evalRemoteDeskAccess at hOk
  cases pk
  · simp at hOk
  · cases en
    · simp at hOk
    · exact ⟨rfl, rfl⟩

theorem hdr10_requires_10bit_and_host_support
    (w h fps : Nat) (yuv hYuv : Bool) :
    evalStreamCapabilityBounds w h fps 8 true yuv true hYuv = false ∧
    evalStreamCapabilityBounds w h fps 10 true yuv false hYuv = false := by
  simp [evalStreamCapabilityBounds]

theorem frontier_4k_240hz_hdr10_yuv444_valid :
    evalStreamCapabilityBounds 3840 2160 240 10 true true true true = true := by
  decide

#print axioms unverified_passkey_always_denied
#print axioms disabled_host_always_denied
#print axioms unauthorized_role_always_denied
#print axioms expired_tech_lease_denied
#print axioms power_atx_on_software_host_denied
#print axioms virtual_iso_on_software_host_denied
#print axioms serial_console_on_software_host_denied
#print axioms owner_with_passkey_allowed_stream
#print axioms owner_with_passkey_allowed_atx_on_kvm
#print axioms allow_implies_passkey_and_enabled
#print axioms hdr10_requires_10bit_and_host_support
#print axioms frontier_4k_240hz_hdr10_yuv444_valid

end Statera.RemoteDeskKvmSafety
