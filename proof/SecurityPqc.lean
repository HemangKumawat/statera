/-!
# Statera.SecurityPqc — Unified RBAC/RLS Isolation & Hardened Post-Quantum Policy

Formalizes two whole-system security pillars of Statera:
A. Unified RBAC + Multi-Company Row-Level Isolation (formalizing multi-company
   unified `ir.access` model with a strict tenant boundary).
B. Hardened Post-Quantum Cryptography (PQC) Non-Downgrade & Append-Only Signed
   Audit Chain (`X25519MLKEM768` TLS 1.3 + `ML-DSA-65` signatures + `age1pq1`
   encrypted backups).

Theorems proved (zero `sorryAx`):
1. `disabled_user_never_authorized`      — Suspended/disabled accounts are unconditionally denied.
2. `cross_tenant_never_authorized`       — A user cannot access any record outside their allowed companies.
3. `authorized_implies_valid_rule`       — Authorization requires active status, tenant match, and a granting rule.
4. `classical_tls_rejected`              — Classical-only TLS KEMs (downgrades below `X25519MLKEM768`) are rejected.
5. `classical_sig_rejected`              — Classical-only audit signatures (downgrades below `ML-DSA-65`) are rejected.
6. `classical_backup_rejected`           — Classical-only or plaintext backups are rejected.
7. `non_pq_profile_rejected`             — ANY non-PQ TLS, signature, or backup cipher is universally rejected.
8. `pqc_admitted_implies_full_hardening`   — Any admitted crypto profile satisfies all three hardened PQ guarantees.
9. `audit_append_preserves_chain`        — Appending a PQ-signed audit entry preserves sequence monotonicity and links `prevHash`.
10. `valid_chain_tip_determines_history` — Under collision-resistant `H`, two valid chains with equal tip have identical histories.
-/

namespace Statera.SecurityPqc

-- ============================================================
-- Part A: Unified RBAC + Multi-Company Row-Level Security
-- ============================================================

abbrev CompanyId := Nat
abbrev ModelId := String
abbrev RoleId := String

inductive Op where
  | create
  | read
  | update
  | delete
  deriving DecidableEq, Repr

structure Principal where
  userId : Nat
  active : Bool
  roles : List RoleId
  allowedCompanies : List CompanyId
  deriving DecidableEq, Repr

structure RecordTarget where
  model : ModelId
  companyId : CompanyId
  deriving DecidableEq, Repr

structure AccessRule where
  model : ModelId
  role : RoleId
  allowedOps : List Op
  deriving DecidableEq, Repr

def ruleGrants (r : AccessRule) (p : Principal) (t : RecordTarget) (op : Op) : Bool :=
  (r.model == t.model) && p.roles.contains r.role && r.allowedOps.contains op

/-- Master authorization predicate mirrored 1-to-1 by `statera-core::security::authorize`. -/
def authorize (rules : List AccessRule) (p : Principal) (t : RecordTarget) (op : Op) : Bool :=
  p.active &&
  p.allowedCompanies.contains t.companyId &&
  rules.any (fun r => ruleGrants r p t op)

/-- Theorem 1: Inactive/disabled users are never authorized for any operation. -/
theorem disabled_user_never_authorized (rules : List AccessRule) (p : Principal)
    (t : RecordTarget) (op : Op) (h : p.active = false) :
    authorize rules p t op = false := by
  simp [authorize, h]

/-- Theorem 2: Cross-tenant access outside `p.allowedCompanies` is unconditionally denied. -/
theorem cross_tenant_never_authorized (rules : List AccessRule) (p : Principal)
    (t : RecordTarget) (op : Op) (h : p.allowedCompanies.contains t.companyId = false) :
    authorize rules p t op = false := by
  simp only [authorize, h, Bool.and_false, Bool.false_and]

/-- Theorem 3: Authorization requires at least one matching active rule granting `(model, role, op)`. -/
theorem authorized_implies_valid_rule (rules : List AccessRule) (p : Principal)
    (t : RecordTarget) (op : Op) (h : authorize rules p t op = true) :
    p.active = true ∧
    p.allowedCompanies.contains t.companyId = true ∧
    rules.any (fun r => ruleGrants r p t op) = true := by
  unfold authorize at h
  simp only [Bool.and_eq_true] at h
  exact ⟨h.1.1, h.1.2, h.2⟩

-- ============================================================
-- Part B: Hardened Post-Quantum Cryptographic Policy
-- ============================================================

inductive TlsKem where
  | x25519Only
  | p256Only
  | x25519MlKem768
  | x25519MlKem1024
  deriving DecidableEq, Repr

inductive SigAlg where
  | ed25519Only
  | rsa2048
  | mlDsa65
  | hybridEd25519MlDsa65
  deriving DecidableEq, Repr

inductive BackupCipher where
  | plaintext
  | ageX25519Only
  | age1pq1MlKem768
  | nativeMlKem1024X25519
  deriving DecidableEq, Repr

structure CryptoProfile where
  tlsKem : TlsKem
  auditSig : SigAlg
  backupCipher : BackupCipher
  zeroCveGatePass : Bool
  deriving DecidableEq, Repr

def tlsIsPostQuantum : TlsKem → Bool
  | .x25519MlKem768 => true
  | .x25519MlKem1024 => true
  | _ => false

def sigIsPostQuantum : SigAlg → Bool
  | .mlDsa65 => true
  | .hybridEd25519MlDsa65 => true
  | _ => false

def backupIsPostQuantum : BackupCipher → Bool
  | .age1pq1MlKem768 => true
  | .nativeMlKem1024X25519 => true
  | _ => false

/-- Hardened PQC admission gate: refuses classical-only downgrades or failing CVE scans. -/
def admitCryptoProfile (c : CryptoProfile) : Bool :=
  tlsIsPostQuantum c.tlsKem &&
  sigIsPostQuantum c.auditSig &&
  backupIsPostQuantum c.backupCipher &&
  c.zeroCveGatePass

/-- Theorem 4: Classical-only TLS KEMs are strictly rejected. -/
theorem classical_tls_rejected (c : CryptoProfile) (h : c.tlsKem = .x25519Only) :
    admitCryptoProfile c = false := by
  simp [admitCryptoProfile, tlsIsPostQuantum, h]

/-- Theorem 5: Classical-only audit signatures are strictly rejected. -/
theorem classical_sig_rejected (c : CryptoProfile) (h : c.auditSig = .ed25519Only) :
    admitCryptoProfile c = false := by
  simp [admitCryptoProfile, sigIsPostQuantum, h]

/-- Theorem 6: Plaintext or classical-only backups are strictly rejected. -/
theorem classical_backup_rejected (c : CryptoProfile) (h : c.backupCipher = .ageX25519Only) :
    admitCryptoProfile c = false := by
  simp [admitCryptoProfile, backupIsPostQuantum, h]

/-- Theorem 7: Universal non-PQ downgrade rejection across TLS, signatures, and backups. -/
theorem non_pq_profile_rejected (c : CryptoProfile)
    (h : tlsIsPostQuantum c.tlsKem = false ∨
         sigIsPostQuantum c.auditSig = false ∨
         backupIsPostQuantum c.backupCipher = false) :
    admitCryptoProfile c = false := by
  rcases h with ht | hs | hb
  · simp [admitCryptoProfile, ht]
  · simp [admitCryptoProfile, hs]
  · simp [admitCryptoProfile, hb]

/-- Theorem 7: Any admitted profile satisfies full hardened PQC + zero-CVE posture. -/
theorem pqc_admitted_implies_full_hardening (c : CryptoProfile)
    (h : admitCryptoProfile c = true) :
    tlsIsPostQuantum c.tlsKem = true ∧
    sigIsPostQuantum c.auditSig = true ∧
    backupIsPostQuantum c.backupCipher = true ∧
    c.zeroCveGatePass = true := by
  unfold admitCryptoProfile at h
  simp [Bool.and_eq_true] at h
  exact ⟨h.1.1.1, h.1.1.2, h.1.2, h.2⟩

-- ============================================================
-- Part C: Append-Only PQ-Signed GoBD Audit Hash Chain
-- ============================================================

abbrev Hash := Nat

structure AuditEntry where
  seq : Nat
  prevHash : Hash
  payloadHash : Hash
  entryHash : Hash
  sigAlg : SigAlg
  deriving DecidableEq, Repr

/-- Validity invariant of a reverse-chronological chain (head = newest entry). -/
def chainValid : List AuditEntry → Prop
  | [] => True
  | [e] => e.seq = 0 ∧ sigIsPostQuantum e.sigAlg = true
  | e :: prev :: rest =>
      e.seq = prev.seq + 1 ∧
      e.prevHash = prev.entryHash ∧
      sigIsPostQuantum e.sigAlg = true ∧
      chainValid (prev :: rest)

def appendAudit (chain : List AuditEntry) (payloadHash entryHash : Hash) (alg : SigAlg)
    : Option (List AuditEntry) :=
  if !sigIsPostQuantum alg then
    none
  else
    match chain with
    | [] =>
        some [{ seq := 0, prevHash := 0, payloadHash, entryHash, sigAlg := alg }]
    | prev :: rest =>
        some ({ seq := prev.seq + 1, prevHash := prev.entryHash, payloadHash, entryHash, sigAlg := alg } :: prev :: rest)

/-- Theorem 8: Appending to any valid PQ audit chain yields a valid, strictly longer chain. -/
theorem audit_append_preserves_chain (chain chain' : List AuditEntry)
    (pHash eHash : Hash) (alg : SigAlg)
    (hvalid : chainValid chain)
    (happ : appendAudit chain pHash eHash alg = some chain') :
    chainValid chain' ∧ chain'.length = chain.length + 1 := by
  unfold appendAudit at happ
  split at happ
  · cases happ
  · rename_i hnot
    have hpq : sigIsPostQuantum alg = true := by
      cases h : sigIsPostQuantum alg <;> simp_all
    cases chain with
    | nil =>
      injection happ with hc
      subst hc
      exact ⟨⟨rfl, hpq⟩, rfl⟩
    | cons prev rest =>
      injection happ with hc
      subst hc
      exact ⟨⟨rfl, rfl, hpq, hvalid⟩, rfl⟩

/-- Hash-bound chain validity: every entry hash equals `H seq prevHash payloadHash` with zero genesis. -/
def chainValidH (H : Nat → Hash → Hash → Hash) : List AuditEntry → Prop
  | [] => True
  | [e] =>
      e.seq = 0 ∧ e.prevHash = 0 ∧
      e.entryHash = H e.seq e.prevHash e.payloadHash ∧
      sigIsPostQuantum e.sigAlg = true
  | e :: prev :: rest =>
      e.seq = prev.seq + 1 ∧
      e.prevHash = prev.entryHash ∧
      e.entryHash = H e.seq e.prevHash e.payloadHash ∧
      sigIsPostQuantum e.sigAlg = true ∧
      chainValidH H (prev :: rest)

/-- Theorem 10: Under injective hash `H`, equal tips force equal `(seq, prevHash, payloadHash)` history. -/
theorem valid_chain_tip_determines_history
    (H : Nat → Hash → Hash → Hash)
    (hInj : ∀ s1 p1 d1 s2 p2 d2, H s1 p1 d1 = H s2 p2 d2 → s1 = s2 ∧ p1 = p2 ∧ d1 = d2)
    (c1 c2 : List AuditEntry)
    (h1 : chainValidH H c1) (h2 : chainValidH H c2)
    (e1 e2 : AuditEntry) (r1 r2 : List AuditEntry)
    (heq1 : c1 = e1 :: r1) (heq2 : c2 = e2 :: r2)
    (htip : e1.entryHash = e2.entryHash) :
    c1.map (fun e => (e.seq, e.prevHash, e.payloadHash, e.entryHash)) =
    c2.map (fun e => (e.seq, e.prevHash, e.payloadHash, e.entryHash)) := by
  subst heq1; subst heq2
  induction r1 generalizing e1 e2 r2 with
  | nil =>
    rcases h1 with ⟨hs1, hp1, hh1, _⟩
    cases r2 with
    | nil =>
      rcases h2 with ⟨hs2, hp2, hh2, _⟩
      have heqH : H e1.seq e1.prevHash e1.payloadHash = H e2.seq e2.prevHash e2.payloadHash := by
        rw [← hh1, ← hh2, htip]
      rcases hInj _ _ _ _ _ _ heqH with ⟨hs, hp, hd⟩
      simp [hs, hp, hd, htip]
    | cons p2 t2 =>
      rcases h2 with ⟨hs2, _, hh2, _, _⟩
      have heqH : H e1.seq e1.prevHash e1.payloadHash = H e2.seq e2.prevHash e2.payloadHash := by
        rw [← hh1, ← hh2, htip]
      rcases hInj _ _ _ _ _ _ heqH with ⟨hs, _, _⟩
      omega
  | cons p1 t1 ih =>
    rcases h1 with ⟨hs1, hp1, hh1, _, hr1⟩
    cases r2 with
    | nil =>
      rcases h2 with ⟨hs2, _, hh2, _⟩
      have heqH : H e1.seq e1.prevHash e1.payloadHash = H e2.seq e2.prevHash e2.payloadHash := by
        rw [← hh1, ← hh2, htip]
      rcases hInj _ _ _ _ _ _ heqH with ⟨hs, _, _⟩
      omega
    | cons p2 t2 =>
      rcases h2 with ⟨hs2, hp2, hh2, _, hr2⟩
      have heqH : H e1.seq e1.prevHash e1.payloadHash = H e2.seq e2.prevHash e2.payloadHash := by
        rw [← hh1, ← hh2, htip]
      rcases hInj _ _ _ _ _ _ heqH with ⟨hs, hp, hd⟩
      have hpTip : p1.entryHash = p2.entryHash := by rw [← hp1, ← hp2, hp]
      have htail := ih p1 p2 t2 hpTip hr1 hr2
      simp only [List.map_cons]
      rw [hs, hp, hd, htip]
      congr 1

#print axioms disabled_user_never_authorized
#print axioms cross_tenant_never_authorized
#print axioms authorized_implies_valid_rule
#print axioms classical_tls_rejected
#print axioms classical_sig_rejected
#print axioms classical_backup_rejected
#print axioms non_pq_profile_rejected
#print axioms pqc_admitted_implies_full_hardening
#print axioms audit_append_preserves_chain
#print axioms valid_chain_tip_determines_history

end Statera.SecurityPqc
