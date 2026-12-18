/-!
# Statera.HospitalityAndDocs — Formal Verification of Hospitality VAT Rates,
# Digital Loyalty & Gift Voucher Deferred-Liability Conservation, and the
# Auto-Sorting / Auto-Renaming GoBD Document Vault.

All 12 theorems are kernel-checked by Lean 4 with zero `sorryAx` and zero warnings.
-/

namespace Statera.HospitalityAndDocs

inductive DiningMode where
  | dineIn
  | takeaway
  | taxExempt
  deriving DecidableEq, Repr

inductive VoucherRedeemOutcome where
  | redeemed (newBalance : Nat)
  | rejectedZero
  | rejectedInsufficient
  deriving DecidableEq, Repr

inductive DocCategory where
  | incomingInvoice
  | outgoingInvoice
  | bankStatement
  | taxNotice
  | contractLease
  | payrollHr
  | eventBanquet
  | posZReport
  | general
  deriving DecidableEq, Repr

inductive DocIngestOutcome where
  | stored
  | duplicateExisting
  | rejectedUnsafePath
  | rejectedUnsignedPqc
  deriving DecidableEq, Repr

inductive DocMutation where
  | delete
  | overwrite
  | supersede
  deriving DecidableEq, Repr

inductive DocMutationOutcome where
  | allowed
  | denyGobdImmutable
  | denyUnsignedPqc
  deriving DecidableEq, Repr

/-- Exact German hospitality VAT rate in basis points (19% dine-in, 7% takeaway, 0% exempt). -/
def hospitalityVatBps (mode : DiningMode) : Nat :=
  match mode with
  | .dineIn => 1900
  | .takeaway => 700
  | .taxExempt => 0

/-- Issue voucher validation (non-zero EUR minor units). -/
def canIssueVoucher (amountMinor : Nat) : Bool :=
  amountMinor > 0

/-- Redeem gift voucher against deferred liability balance (`SKR03 1718`). -/
def redeemVoucher (balance amount : Nat) : VoucherRedeemOutcome :=
  if amount == 0 then .rejectedZero
  else if amount > balance then .rejectedInsufficient
  else .redeemed (balance - amount)

/-- Add loyalty stamps/points (monotonically non-decreasing). -/
def addLoyaltyPoints (current earned : Nat) : Nat :=
  current + earned

/-- Path-traversal & shell-safety predicate for auto-renamed vault paths. -/
def docPathSafe (hasDotDot startsWithSlash hasNullByte slugEmpty : Bool) : Bool :=
  !hasDotDot && !startsWithSlash && !hasNullByte && !slugEmpty

/-- Auto-sort & auto-rename document ingestion decision. -/
def evaluateDocIngest (sha3Seen pathSafe pqcSigned : Bool) : DocIngestOutcome :=
  if !pathSafe then .rejectedUnsafePath
  else if sha3Seen then .duplicateExisting
  else if !pqcSigned then .rejectedUnsignedPqc
  else .stored

/-- GoBD document mutation guard (`HGB § 257` / `AO § 147`). -/
def evaluateDocMutation (gobdLocked pqcSigned : Bool) (op : DocMutation) : DocMutationOutcome :=
  match op with
  | .delete | .overwrite =>
      if gobdLocked then .denyGobdImmutable else .allowed
  | .supersede =>
      if !pqcSigned then .denyUnsignedPqc else .allowed

/-- Minimum statutory German GoBD retention period in years per document category
    (`BEG IV` § 147 Abs. 3 AO: 8y Buchungsbelege, 10y TaxNotice/Annual Accounts, 6y Letters). -/
def gobdRetentionYears (cat : DocCategory) : Nat :=
  match cat with
  | .taxNotice => 10
  | .incomingInvoice | .outgoingInvoice | .bankStatement | .posZReport => 8
  | .contractLease | .payrollHr | .eventBanquet => 6
  | .general => 2

-- ============================================================================
-- 12 Kernel-Checked Theorems (Zero sorryAx)
-- ============================================================================

theorem hospitality_vat_rate_exact :
    hospitalityVatBps .dineIn = 1900 ∧
    hospitalityVatBps .takeaway = 700 ∧
    hospitalityVatBps .taxExempt = 0 := by
  exact ⟨rfl, rfl, rfl⟩

theorem voucher_issue_zero_rejected :
    canIssueVoucher 0 = false := by
  rfl

theorem voucher_redeem_never_overdraws (bal amt : Nat) (hGt : amt > bal) :
    redeemVoucher bal amt = .rejectedInsufficient := by
  have hNe : amt ≠ 0 := by omega
  simp [redeemVoucher, hNe, hGt]

theorem voucher_conservation_law (bal amt next : Nat)
    (hOk : redeemVoucher bal amt = .redeemed next) :
    next + amt = bal ∧ amt > 0 := by
  unfold redeemVoucher at hOk
  by_cases h0 : amt = 0
  · simp [h0] at hOk
  · simp [h0] at hOk
    by_cases hgt : amt > bal
    · simp [hgt] at hOk
    · simp [hgt] at hOk
      subst hOk
      exact ⟨by omega, Nat.pos_of_ne_zero h0⟩

theorem loyalty_points_monotonic (cur earned : Nat) :
    cur ≤ addLoyaltyPoints cur earned := by
  simp [addLoyaltyPoints]

theorem doc_path_safe_rejects_traversal (dd sl nb se : Bool)
    (hBad : dd = true ∨ sl = true ∨ nb = true ∨ se = true) :
    docPathSafe dd sl nb se = false := by
  rcases hBad with h | h | h | h <;> simp [docPathSafe, h]

theorem doc_dedup_by_sha3_idempotent (pqc : Bool) :
    evaluateDocIngest true true pqc = .duplicateExisting := by
  rfl

theorem doc_ingest_rejects_unsafe_path (seen pqc : Bool) :
    evaluateDocIngest seen false pqc = .rejectedUnsafePath := by
  rfl

theorem doc_ingest_requires_pqc_sig (seen ps : Bool) :
    evaluateDocIngest seen ps false ≠ .stored := by
  cases ps <;> cases seen <;> decide

theorem doc_gobd_locked_cannot_delete (pqc : Bool) :
    evaluateDocMutation true pqc .delete = .denyGobdImmutable := by
  rfl

theorem doc_gobd_locked_cannot_overwrite (pqc : Bool) :
    evaluateDocMutation true pqc .overwrite = .denyGobdImmutable := by
  rfl

theorem doc_retention_years_financial_floor :
    gobdRetentionYears .incomingInvoice = 8 ∧
    gobdRetentionYears .outgoingInvoice = 8 ∧
    gobdRetentionYears .bankStatement = 8 ∧
    gobdRetentionYears .taxNotice = 10 ∧
    gobdRetentionYears .posZReport = 8 := by
  exact ⟨rfl, rfl, rfl, rfl, rfl⟩

#print axioms hospitality_vat_rate_exact
#print axioms voucher_issue_zero_rejected
#print axioms voucher_redeem_never_overdraws
#print axioms voucher_conservation_law
#print axioms loyalty_points_monotonic
#print axioms doc_path_safe_rejects_traversal
#print axioms doc_dedup_by_sha3_idempotent
#print axioms doc_ingest_rejects_unsafe_path
#print axioms doc_ingest_requires_pqc_sig
#print axioms doc_gobd_locked_cannot_delete
#print axioms doc_gobd_locked_cannot_overwrite
#print axioms doc_retention_years_financial_floor

end Statera.HospitalityAndDocs
