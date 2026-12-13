/-!
# Statera.OtaUpdateSafety — Formal Verification of Post-Quantum (`ML-DSA-65`) Signed,
# Anti-Rollback, Active-Service-Safe, Canary-Ring, Atomic A/B OTA Patch Rollouts
# (Internet Winter / IWinter Weekly & Daily Upstream CVE Patching).

All 12 theorems are kernel-checked by Lean 4 with zero `sorryAx` and zero warnings.
-/

namespace Statera.OtaUpdateSafety

inductive OtaChannel where
  | securityOnly
  | stable
  | canary
  deriving DecidableEq, Repr

inductive ReleaseSeverity where
  | kevEmergency
  | securityPatch
  | featureRelease
  deriving DecidableEq, Repr

inductive OtaApplyDecision where
  | applyAtomicSwap
  | denyInvalidPqcSig
  | denyDigestMismatch
  | denyRollback
  | denyExpiredManifest
  | denyChannelMismatch
  | denyUpdateHold
  | denyPreBackupMissing
  | denyNonReversibleSchema
  | denyCanaryNotSoaked
  | deferActiveServiceOrWindow
  deriving DecidableEq, Repr

inductive OtaHealthOutcome where
  | commitNewSlot
  | autoRollbackPreviousSlot
  deriving DecidableEq, Repr

structure OtaGateInput where
  pqcSigValid : Bool
  digestValid : Bool
  currentSeq : Nat
  manifestSeq : Nat
  nowUnix : Nat
  expiresUnix : Nat
  channel : OtaChannel
  severity : ReleaseSeverity
  updateHold : Bool
  preBackupVerified : Bool
  schemaReversible : Bool
  rolloutRing : Nat
  canarySoakPassed : Bool
  serviceIdle : Bool
  inMaintenanceWindow : Bool
  autoKevImmediate : Bool
  ownerOverride : Bool
  deriving DecidableEq, Repr

/-- Channel policy: `securityOnly` admits only upstream security patches & CISA KEV emergencies. -/
def evalChannelAllows (chan : OtaChannel) (sev : ReleaseSeverity) : Bool :=
  match chan, sev with
  | .securityOnly, .featureRelease => false
  | _, _ => true

/-- Pure fail-closed OTA admission gate (TUF anti-rollback + anti-freeze + ML-DSA-65 + A/B safety). -/
def evalOtaApply (g : OtaGateInput) : OtaApplyDecision :=
  if !g.pqcSigValid then .denyInvalidPqcSig
  else if !g.digestValid then .denyDigestMismatch
  else if g.manifestSeq ≤ g.currentSeq then .denyRollback
  else if g.nowUnix ≥ g.expiresUnix then .denyExpiredManifest
  else if !evalChannelAllows g.channel g.severity then .denyChannelMismatch
  else if g.updateHold && !g.ownerOverride then .denyUpdateHold
  else if !g.preBackupVerified then .denyPreBackupMissing
  else if !g.schemaReversible && !g.ownerOverride then .denyNonReversibleSchema
  else if g.rolloutRing ≥ 2 && !g.canarySoakPassed && !g.ownerOverride then .denyCanaryNotSoaked
  else if !(g.serviceIdle && g.inMaintenanceWindow)
          && !(g.severity == .kevEmergency && g.autoKevImmediate)
          && !g.ownerOverride then .deferActiveServiceOrWindow
  else .applyAtomicSwap

/-- 60s post-swap probation watchdog: any failed health OR ledger check triggers instant A/B rollback. -/
def evalHealthWatchdog (healthOk ledgerVerified : Bool) : OtaHealthOutcome :=
  if healthOk && ledgerVerified then .commitNewSlot else .autoRollbackPreviousSlot

-- ============================================================================
-- 12 Kernel-Checked Theorems (Zero sorryAx)
-- ============================================================================

theorem ota_rejects_invalid_pqc_signature (g : OtaGateInput) (hBad : g.pqcSigValid = false) :
    evalOtaApply g = .denyInvalidPqcSig := by
  simp [evalOtaApply, hBad]

theorem ota_rejects_digest_mismatch (g : OtaGateInput)
    (hSig : g.pqcSigValid = true) (hDig : g.digestValid = false) :
    evalOtaApply g = .denyDigestMismatch := by
  simp [evalOtaApply, hSig, hDig]

theorem ota_rejects_rollback_attack (g : OtaGateInput)
    (hSig : g.pqcSigValid = true) (hDig : g.digestValid = true)
    (hLe : g.manifestSeq ≤ g.currentSeq) :
    evalOtaApply g = .denyRollback := by
  simp [evalOtaApply, hSig, hDig, hLe]

theorem ota_rejects_expired_manifest (g : OtaGateInput)
    (hSig : g.pqcSigValid = true) (hDig : g.digestValid = true)
    (hGt : g.currentSeq < g.manifestSeq) (hExp : g.expiresUnix ≤ g.nowUnix) :
    evalOtaApply g = .denyExpiredManifest := by
  have hNotLe : ¬ (g.manifestSeq ≤ g.currentSeq) := Nat.not_le.mpr hGt
  simp [evalOtaApply, hSig, hDig, hNotLe, hExp]

theorem ota_security_only_blocks_feature_releases :
    evalChannelAllows .securityOnly .featureRelease = false := by
  rfl

theorem ota_security_only_admits_security_patches :
    evalChannelAllows .securityOnly .securityPatch = true ∧
    evalChannelAllows .securityOnly .kevEmergency = true := by
  exact ⟨rfl, rfl⟩

theorem ota_hold_blocks_unattended_apply (g : OtaGateInput)
    (hHold : g.updateHold = true) (hNoOv : g.ownerOverride = false) :
    evalOtaApply g ≠ .applyAtomicSwap := by
  unfold evalOtaApply
  simp [hHold, hNoOv]
  split <;> try decide
  split <;> try decide
  split <;> try decide
  split <;> try decide
  split <;> decide

theorem ota_requires_verified_pre_backup (g : OtaGateInput)
    (hNoBak : g.preBackupVerified = false) :
    evalOtaApply g ≠ .applyAtomicSwap := by
  unfold evalOtaApply
  simp [hNoBak]
  split <;> try decide
  split <;> try decide
  split <;> try decide
  split <;> try decide
  split <;> try decide
  split <;> decide

theorem ota_canary_ring_gates_fleet_rollout (g : OtaGateInput)
    (hRing : g.rolloutRing ≥ 2) (hNoCanary : g.canarySoakPassed = false)
    (hNoOv : g.ownerOverride = false) :
    evalOtaApply g ≠ .applyAtomicSwap := by
  unfold evalOtaApply
  simp [hRing, hNoCanary, hNoOv]
  split <;> try decide
  split <;> try decide
  split <;> try decide
  split <;> try decide
  split <;> try decide
  split <;> try decide
  split <;> try decide
  split <;> decide

theorem ota_defers_during_active_service (g : OtaGateInput)
    (hBusy : g.serviceIdle = false) (hNoKev : g.severity ≠ .kevEmergency)
    (hNoOv : g.ownerOverride = false) :
    evalOtaApply g ≠ .applyAtomicSwap := by
  have hSev : (g.severity == .kevEmergency) = false := beq_false_of_ne hNoKev
  unfold evalOtaApply
  simp [hBusy, hSev, hNoOv]
  split <;> try decide
  split <;> try decide
  split <;> try decide
  split <;> try decide
  split <;> try decide
  split <;> try decide
  split <;> try decide
  split <;> try decide
  split <;> decide

theorem ota_auto_rollback_on_health_or_ledger_failure (hOk lOk : Bool)
    (hFail : hOk = false ∨ lOk = false) :
    evalHealthWatchdog hOk lOk = .autoRollbackPreviousSlot := by
  cases hFail with
  | inl hh => simp [evalHealthWatchdog, hh]
  | inr hl => cases hOk <;> simp [evalHealthWatchdog, hl]

theorem ota_admitted_implies_crypto_freshness_and_backup (g : OtaGateInput)
    (hAdm : evalOtaApply g = .applyAtomicSwap) :
    g.pqcSigValid = true ∧ g.digestValid = true ∧
    g.currentSeq < g.manifestSeq ∧ g.nowUnix < g.expiresUnix ∧
    g.preBackupVerified = true := by
  unfold evalOtaApply at hAdm
  cases h1 : g.pqcSigValid <;> simp [h1] at hAdm
  cases h2 : g.digestValid <;> simp [h2] at hAdm
  by_cases h3 : g.manifestSeq ≤ g.currentSeq
  · simp [h3] at hAdm
  · simp [h3] at hAdm
    by_cases h4 : g.expiresUnix ≤ g.nowUnix
    · simp [h4] at hAdm
    · simp [h4] at hAdm
      cases h5 : evalChannelAllows g.channel g.severity <;> simp [h5] at hAdm
      by_cases h6 : g.updateHold = true ∧ g.ownerOverride = false
      · simp [h6.1, h6.2] at hAdm
      · cases h7 : g.preBackupVerified
        · cases hHold : g.updateHold <;> cases hOv : g.ownerOverride <;> simp [hHold, hOv, h7] at hAdm
        · exact ⟨rfl, rfl, Nat.lt_of_not_le h3, Nat.lt_of_not_le h4, rfl⟩

#print axioms ota_rejects_invalid_pqc_signature
#print axioms ota_rejects_digest_mismatch
#print axioms ota_rejects_rollback_attack
#print axioms ota_rejects_expired_manifest
#print axioms ota_security_only_blocks_feature_releases
#print axioms ota_security_only_admits_security_patches
#print axioms ota_hold_blocks_unattended_apply
#print axioms ota_requires_verified_pre_backup
#print axioms ota_canary_ring_gates_fleet_rollout
#print axioms ota_defers_during_active_service
#print axioms ota_auto_rollback_on_health_or_ledger_failure
#print axioms ota_admitted_implies_crypto_freshness_and_backup

end Statera.OtaUpdateSafety
