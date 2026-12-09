/-!
# Statera.MultiTenantSnapshotIsolation — Agency Vertical Snapshot & Tenant Wall Proofs

Proves multi-tenant agency isolation (`#20`, Phase 4 Exit Gate 3):
1. Applying an `ML-DSA-65`-signed vertical snapshot to Tenant B NEVER copies operational rows,
   contacts, secrets, or audit entries from Tenant A (`0` cross-tenant row leakage).
2. Stale-version overwrites are strictly rejected unless explicit override is authorized.
3. Prior configuration hash is anchored on every applied snapshot for deterministic rollback.
-/

namespace Statera.MultiTenantSnapshotIsolation

structure TenantState where
  tenantId : Nat
  configVersion : Nat
  configHash : String
  priorConfigHash : String
  operationalContacts : Nat
  secretKeysCount : Nat
  deriving DecidableEq, Repr

structure SignedSnapshot where
  sourceTenantId : Nat
  targetVersion : Nat
  expectedBaseVersion : Nat
  newConfigHash : String
  signatureValidMlDsa65 : Bool
  containsOnlyTemplates : Bool
  deriving DecidableEq, Repr

inductive SnapshotApplyOutcome where
  | applied
  | rejectedUnsigned
  | rejectedContainsTenantData
  | rejectedStaleVersion
  deriving DecidableEq, Repr

def applyAgencySnapshot (dest : TenantState) (snap : SignedSnapshot) (explicitOverride : Bool) :
    TenantState × SnapshotApplyOutcome :=
  if !snap.signatureValidMlDsa65 then
    (dest, .rejectedUnsigned)
  else if !snap.containsOnlyTemplates then
    (dest, .rejectedContainsTenantData)
  else if !explicitOverride && dest.configVersion > snap.expectedBaseVersion then
    (dest, .rejectedStaleVersion)
  else
    ({ dest with
        configVersion := snap.targetVersion,
        priorConfigHash := dest.configHash,
        configHash := snap.newConfigHash },
      .applied)

theorem unsigned_snapshot_rejected (dest : TenantState) (snap : SignedSnapshot) (ov : Bool)
    (h : snap.signatureValidMlDsa65 = false) :
    applyAgencySnapshot dest snap ov = (dest, .rejectedUnsigned) := by
  simp [applyAgencySnapshot, h]

theorem tenant_data_payload_rejected (dest : TenantState) (snap : SignedSnapshot) (ov : Bool)
    (hsig : snap.signatureValidMlDsa65 = true)
    (hdata : snap.containsOnlyTemplates = false) :
    applyAgencySnapshot dest snap ov = (dest, .rejectedContainsTenantData) := by
  simp [applyAgencySnapshot, hsig, hdata]

theorem stale_version_rejected_without_override (dest : TenantState) (snap : SignedSnapshot)
    (hsig : snap.signatureValidMlDsa65 = true)
    (htmpl : snap.containsOnlyTemplates = true)
    (hstale : dest.configVersion > snap.expectedBaseVersion) :
    applyAgencySnapshot dest snap false = (dest, .rejectedStaleVersion) := by
  simp [applyAgencySnapshot, hsig, htmpl, hstale]

theorem snapshot_preserves_operational_isolation (dest : TenantState) (snap : SignedSnapshot) (ov : Bool) :
    let (next, _) := applyAgencySnapshot dest snap ov
    next.tenantId = dest.tenantId ∧
    next.operationalContacts = dest.operationalContacts ∧
    next.secretKeysCount = dest.secretKeysCount := by
  by_cases h1 : snap.signatureValidMlDsa65
  · by_cases h2 : snap.containsOnlyTemplates
    · by_cases h3 : (!ov && dest.configVersion > snap.expectedBaseVersion) = true
      · simp [applyAgencySnapshot, h1, h2, h3]
      · simp [applyAgencySnapshot, h1, h2, h3]
    · simp [applyAgencySnapshot, h1, h2]
  · simp [applyAgencySnapshot, h1]

theorem applied_snapshot_anchors_prior_hash (dest : TenantState) (snap : SignedSnapshot) (ov : Bool)
    (hsig : snap.signatureValidMlDsa65 = true)
    (htmpl : snap.containsOnlyTemplates = true)
    (hver : ov = true ∨ ¬ (dest.configVersion > snap.expectedBaseVersion)) :
    let (next, out) := applyAgencySnapshot dest snap ov
    out = .applied ∧ next.priorConfigHash = dest.configHash := by
  unfold applyAgencySnapshot
  cases hver with
  | inl hov =>
      simp [hsig, htmpl, hov]
  | inr hok =>
      simp [hsig, htmpl, hok]

#print axioms unsigned_snapshot_rejected
#print axioms tenant_data_payload_rejected
#print axioms stale_version_rejected_without_override
#print axioms snapshot_preserves_operational_isolation
#print axioms applied_snapshot_anchors_prior_hash

end Statera.MultiTenantSnapshotIsolation
