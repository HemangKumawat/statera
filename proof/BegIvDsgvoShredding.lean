/-!
# Statera.BegIvDsgvoShredding — German BEG IV Retention vs DSGVO Art. 17 Crypto-Shredding Proofs

Formalizes the legal tension between German statutory retention (`BEG IV`, § 147 AO / § 257 HGB)
and GDPR right to erasure (`DSGVO Art. 17`):
- Books/annual accounts (`10y`), booking vouchers (`8y` under BEG IV), commercial letters (`6y`),
  general ops (`2y`) CANNOT be hard-deleted while under active statutory retention.
- Crypto-shredding PII fields on a DSAR request removes personal data while strictly conserving
  ledger `debitTotal` and `creditTotal` (`0` accounting drift).
-/

namespace Statera.BegIvDsgvoShredding

inductive RetentionClass where
  | books10y
  | voucher8yBegIv
  | letter6y
  | general2y
  deriving DecidableEq, Repr

def retentionYears (c : RetentionClass) : Nat :=
  match c with
  | .books10y => 10
  | .voucher8yBegIv => 8
  | .letter6y => 6
  | .general2y => 2

structure ArchivedRecord where
  retention : RetentionClass
  ageYears : Nat
  piiCleared : Bool
  glDebitMinor : Nat
  glCreditMinor : Nat
  deriving DecidableEq, Repr

inductive ErasureOutcome where
  | hardDeleted
  | cryptoShreddedPiiOnly
  | blockedActiveRetention
  deriving DecidableEq, Repr

def evaluateHardDelete (r : ArchivedRecord) : ErasureOutcome :=
  if r.ageYears >= retentionYears r.retention then
    .hardDeleted
  else
    .blockedActiveRetention

def cryptoShredPii (r : ArchivedRecord) : ArchivedRecord × ErasureOutcome :=
  ({ r with piiCleared := true }, .cryptoShreddedPiiOnly)

theorem voucher_retention_is_8_years_under_beg_iv :
    retentionYears .voucher8yBegIv = 8 := by
  rfl

theorem active_retention_blocks_hard_delete (r : ArchivedRecord)
    (h : r.ageYears < retentionYears r.retention) :
    evaluateHardDelete r = .blockedActiveRetention := by
  unfold evaluateHardDelete
  have hnot : ¬ (r.ageYears ≥ retentionYears r.retention) := by omega
  simp [hnot]

theorem expired_retention_allows_hard_delete (r : ArchivedRecord)
    (h : r.ageYears ≥ retentionYears r.retention) :
    evaluateHardDelete r = .hardDeleted := by
  simp [evaluateHardDelete, h]

theorem crypto_shredding_clears_pii_and_conserves_gl (r : ArchivedRecord) :
    let (next, out) := cryptoShredPii r
    out = .cryptoShreddedPiiOnly ∧
    next.piiCleared = true ∧
    next.glDebitMinor = r.glDebitMinor ∧
    next.glCreditMinor = r.glCreditMinor := by
  simp [cryptoShredPii]

#print axioms voucher_retention_is_8_years_under_beg_iv
#print axioms active_retention_blocks_hard_delete
#print axioms expired_retention_allows_hard_delete
#print axioms crypto_shredding_clears_pii_and_conserves_gl

end Statera.BegIvDsgvoShredding
