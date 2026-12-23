/-!
# Statera.BankingAndSecurity — Formal Verification of Open Banking (`ISO 20022` /
# `SEPA GiroCode` / `pain.001` Dual-Control), Declarative Cedar-Compatible Policy
# Evaluation (`Forbid` Overrides `Permit`, Default Deny), and `WebAuthn` Passkey
# Monotonic Sign-Count Anti-Replay.

All 17 theorems are kernel-checked by Lean 4 with zero `sorryAx` and zero warnings.
-/

namespace Statera.BankingAndSecurity

inductive BankImportOutcome where
  | imported
  | duplicateNoop
  | rejectedZero
  deriving DecidableEq, Repr

inductive SepaBatchOutcome where
  | admitted
  | rejectedZero
  | rejectedLockedPeriod
  | rejectedNeedsDualControl
  | rejectedUnsignedPqc
  deriving DecidableEq, Repr

inductive PolicyDecision where
  | allow
  | deny
  deriving DecidableEq, Repr

inductive Role where
  | owner
  | manager
  | waiterPos
  | orderTaker
  | kitchenKds
  | hostDesk
  | cleaner
  | technician
  | labTechnician
  | tempWorker
  | taxAdvisor
  | betriebspruefer
  | aiAgent
  deriving DecidableEq, Repr

inductive Action where
  | readLedger
  | takeOrder
  | ringPos
  | voidPosItem
  | viewKds
  | manageMenu86
  | bookTable
  | facilityTask
  | manageMaintenance
  | operateLabSafety
  | runDiagnostics
  | editCrm
  | exportPii
  | mutateLedger
  | changeLockDate
  | approveSepaBatch
  | rotateKeys
  deriving DecidableEq, Repr

/-- Idempotent bank statement line import (`camt.053` / `FinTS` / `PSD2`). -/
def importBankTx (txHashSeen : Bool) (amountAbsMinor : Nat) : BankImportOutcome :=
  if amountAbsMinor == 0 then .rejectedZero
  else if txHashSeen then .duplicateNoop
  else .imported

/-- Outbound SEPA `pain.001` credit transfer batch gate. -/
def evaluateSepaBatch (amountMinor thresholdMinor : Nat)
    (periodLocked passkeyCosigned pqcSigned : Bool) : SepaBatchOutcome :=
  if amountMinor == 0 then .rejectedZero
  else if periodLocked then .rejectedLockedPeriod
  else if amountMinor > thresholdMinor && !passkeyCosigned then .rejectedNeedsDualControl
  else if !pqcSigned then .rejectedUnsignedPqc
  else .admitted

/-- SEPA GiroCode (`EPC069-12`) payload validity check. -/
def validGiroCode (ibanLen nameLen amountMinor : Nat) : Bool :=
  ibanLen ≥ 15 && nameLen > 0 && amountMinor > 0

/-- Cedar-compatible authorization semantics: default deny, explicit Forbid overrides Permit. -/
def evalCedar (hasPermit hasForbid : Bool) : PolicyDecision :=
  if hasForbid then .deny
  else if hasPermit then .allow
  else .deny

/-- Whether an action requires hardware Passkey (`WebAuthn`) step-up authentication. -/
def requiresPasskey (act : Action) : Bool :=
  match act with
  | .approveSepaBatch | .rotateKeys | .changeLockDate => true
  | _ => false

/-- Built-in Statera role policy evaluation (`Cedar` rules compiled to pure decision fn). -/
def evalRolePolicy (role : Role) (act : Action) (passkeyVerified : Bool) : PolicyDecision :=
  let hasForbid :=
    (requiresPasskey act && !passkeyVerified) ||
    (role == .waiterPos && (act == .readLedger || act == .editCrm || act == .exportPii || act == .changeLockDate || act == .approveSepaBatch || act == .rotateKeys || act == .mutateLedger)) ||
    (role == .orderTaker && (act != .takeOrder && act != .bookTable && act != .viewKds)) ||
    (role == .kitchenKds && (act != .viewKds && act != .manageMenu86)) ||
    (role == .hostDesk && (act != .bookTable)) ||
    (role == .cleaner && (act != .facilityTask)) ||
    (role == .technician && (act != .facilityTask && act != .manageMaintenance && act != .runDiagnostics)) ||
    (role == .labTechnician && (act != .facilityTask && act != .manageMaintenance && act != .operateLabSafety && act != .runDiagnostics)) ||
    (role == .tempWorker && (act != .facilityTask && act != .runDiagnostics)) ||
    (role == .taxAdvisor && act != .readLedger) ||
    (role == .betriebspruefer && act != .readLedger) ||
    (role == .aiAgent && (act == .editCrm || act == .rotateKeys || act == .changeLockDate || act == .approveSepaBatch))
  let hasPermit :=
    match role, act with
    | .owner, _ => true
    | .manager, .rotateKeys => false
    | .manager, _ => true
    | .waiterPos, .takeOrder => true
    | .waiterPos, .ringPos => true
    | .waiterPos, .voidPosItem => true
    | .waiterPos, .viewKds => true
    | .waiterPos, .manageMenu86 => true
    | .waiterPos, .bookTable => true
    | .waiterPos, _ => false
    | .orderTaker, .takeOrder => true
    | .orderTaker, .bookTable => true
    | .orderTaker, .viewKds => true
    | .orderTaker, _ => false
    | .kitchenKds, .viewKds => true
    | .kitchenKds, .manageMenu86 => true
    | .kitchenKds, _ => false
    | .hostDesk, .bookTable => true
    | .hostDesk, _ => false
    | .cleaner, .facilityTask => true
    | .cleaner, _ => false
    | .technician, .facilityTask => true
    | .technician, .manageMaintenance => true
    | .technician, .runDiagnostics => true
    | .technician, _ => false
    | .labTechnician, .facilityTask => true
    | .labTechnician, .manageMaintenance => true
    | .labTechnician, .operateLabSafety => true
    | .labTechnician, .runDiagnostics => true
    | .labTechnician, _ => false
    | .tempWorker, .facilityTask => true
    | .tempWorker, .runDiagnostics => true
    | .tempWorker, _ => false
    | .taxAdvisor, .readLedger => true
    | .taxAdvisor, _ => false
    | .betriebspruefer, .readLedger => true
    | .betriebspruefer, _ => false
    | .aiAgent, .readLedger => true
    | .aiAgent, .bookTable => true
    | .aiAgent, _ => false
  evalCedar hasPermit hasForbid

/-- `WebAuthn` FIDO2 hardware-token clone/replay detection via strictly monotonic signCount. -/
def checkPasskeySignCount (storedCount newCount : Nat) : Bool :=
  newCount > storedCount

-- ============================================================================
-- 17 Kernel-Checked Theorems (Zero sorryAx)
-- ============================================================================

theorem bank_import_idempotent (amt : Nat) (hPos : amt > 0) :
    importBankTx true amt = .duplicateNoop := by
  have hNe : (amt == 0) = false := by
    simp [Nat.ne_of_gt hPos]
  simp [importBankTx, hNe]

theorem sepa_batch_requires_dual_control (amt thr : Nat) (hGt : amt > thr) (pqc : Bool) :
    evaluateSepaBatch amt thr false false pqc = .rejectedNeedsDualControl := by
  have hPos : amt ≠ 0 := by omega
  simp [evaluateSepaBatch, hPos, hGt]

theorem sepa_batch_rejects_zero_or_locked (amt thr : Nat) (lock pass pqc : Bool)
    (hBad : amt = 0 ∨ lock = true) :
    evaluateSepaBatch amt thr lock pass pqc ≠ .admitted := by
  cases hBad with
  | inl hz => simp [evaluateSepaBatch, hz]
  | inr hl =>
      by_cases h0 : amt = 0
      · simp [evaluateSepaBatch, h0]
      · simp [evaluateSepaBatch, h0, hl]

theorem sepa_admitted_implies_all_guards (amt thr : Nat) (lock pass pqc : Bool)
    (hAdm : evaluateSepaBatch amt thr lock pass pqc = .admitted) :
    amt > 0 ∧ lock = false ∧ (amt ≤ thr ∨ pass = true) ∧ pqc = true := by
  unfold evaluateSepaBatch at hAdm
  by_cases h0 : amt = 0
  · simp [h0] at hAdm
  · simp [h0] at hAdm
    cases hl : lock <;> simp [hl] at hAdm
    by_cases hgt : amt > thr
    · simp [hgt] at hAdm
      cases hp : pass <;> simp [hp] at hAdm
      cases hq : pqc <;> simp [hq] at hAdm
      exact ⟨Nat.pos_of_ne_zero h0, rfl, Or.inr rfl, rfl⟩
    · simp [hgt] at hAdm
      cases hq : pqc <;> simp [hq] at hAdm
      exact ⟨Nat.pos_of_ne_zero h0, rfl, Or.inl (Nat.le_of_not_lt hgt), rfl⟩

theorem girocode_valid_requires_iban_name_amount (ibanLen nameLen amt : Nat)
    (h : validGiroCode ibanLen nameLen amt = true) :
    ibanLen ≥ 15 ∧ nameLen > 0 ∧ amt > 0 := by
  simp [validGiroCode] at h
  exact ⟨h.1.1, h.1.2, h.2⟩

theorem policy_default_deny :
    evalCedar false false = .deny := by
  rfl

theorem policy_forbid_overrides_permit (hasPermit : Bool) :
    evalCedar hasPermit true = .deny := by
  rfl

theorem policy_waiter_cannot_export_pii (pv : Bool) :
    evalRolePolicy .waiterPos .exportPii pv = .deny := by
  cases pv <;> rfl

theorem policy_waiter_cannot_edit_crm (pv : Bool) :
    evalRolePolicy .waiterPos .editCrm pv = .deny := by
  cases pv <;> rfl

theorem policy_ai_agent_cannot_edit_crm (pv : Bool) :
    evalRolePolicy .aiAgent .editCrm pv = .deny := by
  cases pv <;> rfl

theorem policy_tax_advisor_read_only (act : Action) (pv : Bool) (hNe : act ≠ .readLedger) :
    evalRolePolicy .taxAdvisor act pv = .deny := by
  cases act <;> cases pv <;> first | contradiction | rfl

theorem policy_betriebspruefer_read_only (act : Action) (pv : Bool) (hNe : act ≠ .readLedger) :
    evalRolePolicy .betriebspruefer act pv = .deny := by
  cases act <;> cases pv <;> first | contradiction | rfl

theorem policy_passkey_required_for_admin_ops (role : Role) (act : Action)
    (hReq : requiresPasskey act = true) :
    evalRolePolicy role act false = .deny := by
  cases act <;> simp [requiresPasskey] at hReq <;> cases role <;> rfl

theorem passkey_sign_count_strictly_monotonic (stored next : Nat)
    (hOk : checkPasskeySignCount stored next = true) :
    stored < next := by
  simp [checkPasskeySignCount] at hOk
  exact hOk

theorem passkey_replay_always_rejected (stored next : Nat) (hLe : next ≤ stored) :
    checkPasskeySignCount stored next = false := by
  simp [checkPasskeySignCount]
  omega

theorem policy_cleaner_never_accesses_ledger_or_pii (pv : Bool) :
    evalRolePolicy .cleaner .readLedger pv = .deny ∧
    evalRolePolicy .cleaner .exportPii pv = .deny ∧
    evalRolePolicy .cleaner .mutateLedger pv = .deny := by
  cases pv <;> exact ⟨rfl, rfl, rfl⟩

theorem policy_technician_never_mutates_ledger_or_sepa (pv : Bool) :
    evalRolePolicy .technician .mutateLedger pv = .deny ∧
    evalRolePolicy .technician .approveSepaBatch pv = .deny ∧
    evalRolePolicy .technician .exportPii pv = .deny := by
  cases pv <;> exact ⟨rfl, rfl, rfl⟩

#print axioms bank_import_idempotent
#print axioms sepa_batch_requires_dual_control
#print axioms sepa_batch_rejects_zero_or_locked
#print axioms sepa_admitted_implies_all_guards
#print axioms girocode_valid_requires_iban_name_amount
#print axioms policy_default_deny
#print axioms policy_forbid_overrides_permit
#print axioms policy_waiter_cannot_export_pii
#print axioms policy_waiter_cannot_edit_crm
#print axioms policy_ai_agent_cannot_edit_crm
#print axioms policy_tax_advisor_read_only
#print axioms policy_betriebspruefer_read_only
#print axioms policy_passkey_required_for_admin_ops
#print axioms passkey_sign_count_strictly_monotonic
#print axioms passkey_replay_always_rejected
#print axioms policy_cleaner_never_accesses_ledger_or_pii
#print axioms policy_technician_never_mutates_ledger_or_sepa

end Statera.BankingAndSecurity
