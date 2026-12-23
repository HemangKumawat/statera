/-!
# Statera.StaffAccessAndDiagnostics — Formal Verification of Time-Bounded Temporary
# Staff Access Leases (Sweeper/Cleaner, Technician, Lab Tech, Seasonal/Contractor) and
# Opt-In Scoped Break-Glass Diagnostic Grants for External System Outages.

All 12 theorems are kernel-checked by Lean 4 with zero `sorryAx` and zero warnings.
-/

namespace Statera.StaffAccessAndDiagnostics

inductive LeaseDecision where
  | allow
  | denyRevoked
  | denyNotYetActive
  | denyExpired
  | denyLeaseRequired
  deriving DecidableEq, Repr

inductive DiagnosticScope where
  | diagNetworkWifi
  | diagCctvHealth
  | diagPosTsePrinters
  | diagLabInstruments
  | diagExternalBridges
  | diagBlackboxLogs
  | diagRemoteDesk
  | diagIpKvmPower
  deriving DecidableEq, Repr

inductive DiagPayloadField where
  | healthTelemetry
  | rawVideoFrames
  | vaultSecrets
  | financialPii
  deriving DecidableEq, Repr

inductive DiagDecision where
  | allow
  | denyNoGrant
  | denyRevoked
  | denyExpired
  | denyScopeMismatch
  deriving DecidableEq, Repr

/-- Evaluate a temporary/contractor/employee time-bounded access lease (fail-closed). -/
def evalTempLease (isTempRole hasLease revoked : Bool)
    (nowUnix validFromUnix validUntilUnix : Nat) : LeaseDecision :=
  if isTempRole && !hasLease then .denyLeaseRequired
  else if !hasLease then .allow
  else if revoked then .denyRevoked
  else if nowUnix < validFromUnix then .denyNotYetActive
  else if nowUnix ≥ validUntilUnix then .denyExpired
  else .allow

/-- Evaluate an opt-in break-glass diagnostic grant for a specific external-outage scope. -/
def evalDiagnosticGrant (hasGrant revoked : Bool)
    (nowUnix validUntilUnix : Nat)
    (grantedScope requestedScope : DiagnosticScope) : DiagDecision :=
  if !hasGrant then .denyNoGrant
  else if revoked then .denyRevoked
  else if nowUnix ≥ validUntilUnix then .denyExpired
  else if grantedScope != requestedScope then .denyScopeMismatch
  else .allow

/-- Structured field-projection redaction policy per diagnostic scope: health telemetry is allowed,
    while sensitive fields (raw video frames, secrets, financial PII) are structurally redacted. -/
def diagPermitsField (s : DiagnosticScope) (f : DiagPayloadField) : Bool :=
  match s, f with
  | .diagNetworkWifi, .healthTelemetry => true
  | .diagCctvHealth, .healthTelemetry => true
  | .diagPosTsePrinters, .healthTelemetry => true
  | .diagLabInstruments, .healthTelemetry => true
  | .diagExternalBridges, .healthTelemetry => true
  | .diagBlackboxLogs, .healthTelemetry => true
  | .diagRemoteDesk, .healthTelemetry => true
  | .diagIpKvmPower, .healthTelemetry => true
  | _, .rawVideoFrames => false
  | _, .vaultSecrets => false
  | _, .financialPii => false

/-- DSGVO DSK-OH § 5.3 separation: NO diagnostic scope ever exposes raw CCTV video frames. -/
def diagAllowsVideoFrames (s : DiagnosticScope) : Bool := diagPermitsField s .rawVideoFrames

/-- Secret isolation: NO diagnostic scope ever exposes router passwords, vault keys, or API tokens. -/
def diagAllowsSecrets (s : DiagnosticScope) : Bool := diagPermitsField s .vaultSecrets

/-- Privacy separation: NO diagnostic scope ever exposes customer PII, payroll, or revenue totals. -/
def diagAllowsFinancialPii (s : DiagnosticScope) : Bool := diagPermitsField s .financialPii

-- ============================================================================
-- 12 Kernel-Checked Theorems (Zero sorryAx)
-- ============================================================================

theorem temp_worker_requires_explicit_lease (revoked : Bool) (now f u : Nat) :
    evalTempLease true false revoked now f u = .denyLeaseRequired := by
  rfl

theorem revoked_lease_always_denied (isTemp : Bool) (now f u : Nat) :
    evalTempLease isTemp true true now f u = .denyRevoked := by
  cases isTemp <;> rfl

theorem not_yet_active_lease_denied (isTemp : Bool) (now f u : Nat) (hLt : now < f) :
    evalTempLease isTemp true false now f u = .denyNotYetActive := by
  cases isTemp <;> simp [evalTempLease, hLt]

theorem expired_lease_always_denied (isTemp : Bool) (now f u : Nat)
    (hGeF : f ≤ now) (hExp : u ≤ now) :
    evalTempLease isTemp true false now f u = .denyExpired := by
  have hNotLt : ¬ (now < f) := Nat.not_lt.mpr hGeF
  cases isTemp <;> simp [evalTempLease, hNotLt, hExp]

theorem allowed_lease_within_window (isTemp : Bool) (now f u : Nat)
    (hAllow : evalTempLease isTemp true false now f u = .allow) :
    f ≤ now ∧ now < u := by
  by_cases h1 : now < f
  · cases isTemp <;> simp [evalTempLease, h1] at hAllow
  · by_cases h2 : u ≤ now
    · cases isTemp <;> simp [evalTempLease, h1, h2] at hAllow
    · exact ⟨Nat.le_of_not_lt h1, Nat.lt_of_not_le h2⟩

theorem diag_denied_without_grant (rev : Bool) (now u : Nat) (g r : DiagnosticScope) :
    evalDiagnosticGrant false rev now u g r = .denyNoGrant := by
  rfl

theorem diag_revoked_always_denied (now u : Nat) (g r : DiagnosticScope) :
    evalDiagnosticGrant true true now u g r = .denyRevoked := by
  rfl

theorem diag_expired_always_denied (now u : Nat) (g r : DiagnosticScope) (hExp : u ≤ now) :
    evalDiagnosticGrant true false now u g r = .denyExpired := by
  simp [evalDiagnosticGrant, hExp]

theorem diag_scope_must_match (now u : Nat) (g r : DiagnosticScope)
    (hLt : now < u) (hNe : g ≠ r) :
    evalDiagnosticGrant true false now u g r = .denyScopeMismatch := by
  have hNotGe : ¬ (u ≤ now) := Nat.not_le.mpr hLt
  have hBne : (g != r) = true := bne_iff_ne.mpr hNe
  simp [evalDiagnosticGrant, hNotGe, hBne]

theorem diag_never_allows_video_frames (s : DiagnosticScope) :
    diagAllowsVideoFrames s = false := by
  cases s <;> rfl

theorem diag_never_allows_secrets (s : DiagnosticScope) :
    diagAllowsSecrets s = false := by
  cases s <;> rfl

theorem diag_never_allows_financial_pii (s : DiagnosticScope) :
    diagAllowsFinancialPii s = false := by
  cases s <;> rfl

#print axioms temp_worker_requires_explicit_lease
#print axioms revoked_lease_always_denied
#print axioms not_yet_active_lease_denied
#print axioms expired_lease_always_denied
#print axioms allowed_lease_within_window
#print axioms diag_denied_without_grant
#print axioms diag_revoked_always_denied
#print axioms diag_expired_always_denied
#print axioms diag_scope_must_match
#print axioms diag_never_allows_video_frames
#print axioms diag_never_allows_secrets
#print axioms diag_never_allows_financial_pii

end Statera.StaffAccessAndDiagnostics
