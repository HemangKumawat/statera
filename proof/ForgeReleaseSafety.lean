/-
  Statera Formal Specification: `statera-forge` Opt-In Maintainer Control Plane Release Safety.

  Proves 10 kernel-checked invariants over Ring 0/1/2 release promotion and
  module/cartridge semantic version compatibility:
  - Unsigned artifacts can NEVER be promoted
  - Releases without verified 0-sorry Lean 4 proofs can NEVER be promoted
  - Monotonic release sequence numbers (no downgrade / version regression)
  - Core API minimum version compatibility enforced
  - Ring 1 (Early) & Ring 2 (Stable) rollouts strictly require a passing Ring 0 Canary soak
  - Ring 0 Canary itself can enter soak without a prior soak
-/

namespace Statera.ForgeReleaseSafety

inductive ForgeChannel where
  | ring0Canary
  | ring1Early
  | ring2Stable
  deriving DecidableEq, Repr

inductive ForgeReleaseGate where
  | allowPromotion
  | denyUnsigned
  | denyUnverifiedLean
  | denyVersionRegression
  | denyIncompatibleApi
  | denyUnhealthyCanary
  deriving DecidableEq, Repr

def evalForgePromotion
    (signedOk leanZeroSorryOk canaryPassed : Bool)
    (currentSeq nextSeq : Nat)
    (minCoreApi currentCoreApi : Nat)
    (targetChannel : ForgeChannel) : ForgeReleaseGate :=
  if !signedOk then
    ForgeReleaseGate.denyUnsigned
  else if !leanZeroSorryOk then
    ForgeReleaseGate.denyUnverifiedLean
  else if nextSeq ≤ currentSeq then
    ForgeReleaseGate.denyVersionRegression
  else if currentCoreApi < minCoreApi then
    ForgeReleaseGate.denyIncompatibleApi
  else if targetChannel != ForgeChannel.ring0Canary && !canaryPassed then
    ForgeReleaseGate.denyUnhealthyCanary
  else
    ForgeReleaseGate.allowPromotion

def evalModuleCompat (coreMajor coreMinor modMinMajor modMinMinor : Nat) : Bool :=
  decide (coreMajor = modMinMajor ∧ coreMinor ≥ modMinMinor)

theorem unsigned_always_denied
    (leanOk canaryOk : Bool) (cSeq nSeq minApi curApi : Nat) (ch : ForgeChannel) :
    evalForgePromotion false leanOk canaryOk cSeq nSeq minApi curApi ch =
      ForgeReleaseGate.denyUnsigned := by
  simp [evalForgePromotion]

theorem unverified_lean_denied
    (canaryOk : Bool) (cSeq nSeq minApi curApi : Nat) (ch : ForgeChannel) :
    evalForgePromotion true false canaryOk cSeq nSeq minApi curApi ch =
      ForgeReleaseGate.denyUnverifiedLean := by
  simp [evalForgePromotion]

theorem version_regression_denied
    (canaryOk : Bool) (cSeq nSeq minApi curApi : Nat) (ch : ForgeChannel)
    (hReg : nSeq ≤ cSeq) :
    evalForgePromotion true true canaryOk cSeq nSeq minApi curApi ch =
      ForgeReleaseGate.denyVersionRegression := by
  simp [evalForgePromotion, hReg]

theorem incompatible_api_denied
    (canaryOk : Bool) (cSeq nSeq minApi curApi : Nat) (ch : ForgeChannel)
    (hMono : cSeq < nSeq) (hApi : curApi < minApi) :
    evalForgePromotion true true canaryOk cSeq nSeq minApi curApi ch =
      ForgeReleaseGate.denyIncompatibleApi := by
  have hNotLe : ¬ nSeq ≤ cSeq := Nat.not_le_of_gt hMono
  simp [evalForgePromotion, hNotLe, hApi]

theorem stable_without_canary_denied
    (cSeq nSeq minApi curApi : Nat)
    (hMono : cSeq < nSeq) (hApi : minApi ≤ curApi) :
    evalForgePromotion true true false cSeq nSeq minApi curApi ForgeChannel.ring2Stable =
      ForgeReleaseGate.denyUnhealthyCanary := by
  have hNotLe : ¬ nSeq ≤ cSeq := Nat.not_le_of_gt hMono
  have hNotLt : ¬ curApi < minApi := Nat.not_lt_of_ge hApi
  simp [evalForgePromotion, hNotLe, hNotLt]

theorem early_without_canary_denied
    (cSeq nSeq minApi curApi : Nat)
    (hMono : cSeq < nSeq) (hApi : minApi ≤ curApi) :
    evalForgePromotion true true false cSeq nSeq minApi curApi ForgeChannel.ring1Early =
      ForgeReleaseGate.denyUnhealthyCanary := by
  have hNotLe : ¬ nSeq ≤ cSeq := Nat.not_le_of_gt hMono
  have hNotLt : ¬ curApi < minApi := Nat.not_lt_of_ge hApi
  simp [evalForgePromotion, hNotLe, hNotLt]

theorem canary_allowed_without_prior_soak
    (cSeq nSeq minApi curApi : Nat)
    (hMono : cSeq < nSeq) (hApi : minApi ≤ curApi) :
    evalForgePromotion true true false cSeq nSeq minApi curApi ForgeChannel.ring0Canary =
      ForgeReleaseGate.allowPromotion := by
  have hNotLe : ¬ nSeq ≤ cSeq := Nat.not_le_of_gt hMono
  have hNotLt : ¬ curApi < minApi := Nat.not_lt_of_ge hApi
  simp [evalForgePromotion, hNotLe, hNotLt]

theorem allow_implies_signed_lean_and_monotonic
    (signedOk leanOk canaryOk : Bool) (cSeq nSeq minApi curApi : Nat) (ch : ForgeChannel)
    (hOk : evalForgePromotion signedOk leanOk canaryOk cSeq nSeq minApi curApi ch =
      ForgeReleaseGate.allowPromotion) :
    signedOk = true ∧ leanOk = true ∧ cSeq < nSeq ∧ minApi ≤ curApi := by
  unfold evalForgePromotion at hOk
  split at hOk
  · cases hOk
  · split at hOk
    · cases hOk
    · split at hOk
      · cases hOk
      · split at hOk
        · cases hOk
        · rename_i hS hL hLe hLt
          have hs : signedOk = true := by cases signedOk <;> simp_all
          have hl : leanOk = true := by cases leanOk <;> simp_all
          exact ⟨hs, hl, Nat.gt_of_not_le hLe, Nat.le_of_not_lt hLt⟩

theorem compat_rejects_major_mismatch
    (cMaj cMin mMaj mMin : Nat) (hNe : cMaj ≠ mMaj) :
    evalModuleCompat cMaj cMin mMaj mMin = false := by
  simp [evalModuleCompat, hNe]

theorem compat_accepts_same_major_higher_minor
    (maj cMin mMin : Nat) (hGe : mMin ≤ cMin) :
    evalModuleCompat maj cMin maj mMin = true := by
  simp [evalModuleCompat, hGe]

#print axioms unsigned_always_denied
#print axioms unverified_lean_denied
#print axioms version_regression_denied
#print axioms incompatible_api_denied
#print axioms stable_without_canary_denied
#print axioms early_without_canary_denied
#print axioms canary_allowed_without_prior_soak
#print axioms allow_implies_signed_lean_and_monotonic
#print axioms compat_rejects_major_mismatch
#print axioms compat_accepts_same_major_higher_minor

end Statera.ForgeReleaseSafety
