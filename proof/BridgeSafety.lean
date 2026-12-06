/-!
# Statera.BridgeSafety — Kernel-checked Containment for the `Pons` Odoo Plugin Bridge

Formalizes the security and conservation boundary between legacy translated
Odoo Community / OCA plugins (running inside the optional `Pons` bridge plugin)
and Statera's formally verified Rust kernel:

1. `bridge_cannot_bypass_kernel_sql`    — No bridged plugin call may execute raw SQL against Statera storage.
2. `bridge_cannot_bypass_tenant_wall`   — No bridged plugin call may access records outside its scoped company.
3. `bridge_cannot_post_unbalanced`      — No bridged plugin call may commit an unbalanced accounting entry.
4. `bridge_cannot_mutate_posted`        — No bridged plugin call may mutate or delete a posted/finalized record.
5. `bridge_cannot_downgrade_pqc`        — Bridged plugins can never weaken or bypass `ML-DSA-65` audit signing.
6. `admitted_bridge_call_is_fully_safe` — Every bridged call admitted by the kernel satisfies all five invariants.

Checked with Lean 4 (zero `sorryAx`).
-/

namespace Statera.BridgeSafety

abbrev CompanyId := Nat

inductive BridgeOp where
  | rpcRead
  | rpcDraft
  | rpcPostEntry
  | rpcMutatePosted
  | rawSql
  deriving DecidableEq, Repr

structure BridgeCall where
  pluginName : String
  pluginCompany : CompanyId
  targetCompany : CompanyId
  op : BridgeOp
  debitTotal : Nat
  creditTotal : Nat
  auditSignedMlDsa65 : Bool
  deriving DecidableEq, Repr

inductive BridgeVerdict where
  | admit
  | denyRawSql
  | denyCrossCompany
  | denyMutatePosted
  | denyUnbalanced
  | denyUnsignedAudit
  deriving DecidableEq, Repr

/-- Master kernel gate sitting in front of every call arriving from `statera-pons`. -/
def checkBridgeCall (c : BridgeCall) : BridgeVerdict :=
  if c.op == .rawSql then
    .denyRawSql
  else if c.pluginCompany != c.targetCompany then
    .denyCrossCompany
  else if c.op == .rpcMutatePosted then
    .denyMutatePosted
  else if (c.op == .rpcPostEntry) && (c.debitTotal != c.creditTotal) then
    .denyUnbalanced
  else if !c.auditSignedMlDsa65 then
    .denyUnsignedAudit
  else
    .admit

/-- Theorem 1: Bridged Odoo plugins can never execute raw SQL against Statera's database. -/
theorem bridge_cannot_bypass_kernel_sql (c : BridgeCall) (h : c.op = .rawSql) :
    checkBridgeCall c = .denyRawSql := by
  simp [checkBridgeCall, h]

/-- Theorem 2: Bridged plugins can never cross company/tenant boundaries. -/
theorem bridge_cannot_bypass_tenant_wall (c : BridgeCall) (h : c.pluginCompany ≠ c.targetCompany) :
    checkBridgeCall c ≠ .admit := by
  unfold checkBridgeCall
  split
  · decide
  · have hne : (c.pluginCompany != c.targetCompany) = true := by
      simp [bne, h]
    simp only [hne, ↓reduceIte]
    decide

/-- Theorem 3: Bridged plugins can never mutate or delete posted/finalized records. -/
theorem bridge_cannot_mutate_posted (c : BridgeCall) (h : c.op = .rpcMutatePosted) :
    checkBridgeCall c ≠ .admit := by
  unfold checkBridgeCall
  split
  · decide
  · split
    · decide
    · simp only [h, beq_self_eq_true, ↓reduceIte]
      decide

/-- Theorem 4: Bridged plugins can never post an unbalanced journal entry. -/
theorem bridge_cannot_post_unbalanced (c : BridgeCall)
    (hpost : c.op = .rpcPostEntry) (hunbal : c.debitTotal ≠ c.creditTotal) :
    checkBridgeCall c ≠ .admit := by
  unfold checkBridgeCall
  split
  · decide
  · split
    · decide
    · split
      · decide
      · have hne : (c.debitTotal != c.creditTotal) = true := by
          simp [bne, hunbal]
        simp only [hpost, beq_self_eq_true, hne, Bool.and_self, ↓reduceIte]
        decide

/-- Theorem 5: Bridged plugins can never commit without a valid ML-DSA-65 PQ audit signature. -/
theorem bridge_cannot_downgrade_pqc (c : BridgeCall) (h : c.auditSignedMlDsa65 = false) :
    checkBridgeCall c ≠ .admit := by
  unfold checkBridgeCall
  split
  · decide
  · split
    · decide
    · split
      · decide
      · split
        · decide
        · simp only [h, Bool.not_false, ↓reduceIte]
          decide

/-- Theorem 6: Every admitted bridged call obeys all five kernel invariants simultaneously. -/
theorem admitted_bridge_call_is_fully_safe (c : BridgeCall) (h : checkBridgeCall c = .admit) :
    c.op ≠ .rawSql ∧
    c.pluginCompany = c.targetCompany ∧
    c.op ≠ .rpcMutatePosted ∧
    (c.op = .rpcPostEntry → c.debitTotal = c.creditTotal) ∧
    c.auditSignedMlDsa65 = true := by
  unfold checkBridgeCall at h
  split at h
  · cases h
  · split at h
    · cases h
    · split at h
      · cases h
      · split at h
        · cases h
        · split at h
          · cases h
          · rename_i hsql hcomp hmut hbal hsig
            refine ⟨?_, ?_, ?_, ?_, ?_⟩
            · intro heq; simp [heq] at hsql
            · by_cases heq : c.pluginCompany = c.targetCompany
              · exact heq
              · have : (c.pluginCompany != c.targetCompany) = true := by simp [bne, heq]
                exact False.elim (hcomp this)
            · intro heq; simp [heq] at hmut
            · intro hpost
              by_cases heq : c.debitTotal = c.creditTotal
              · exact heq
              · have : (c.debitTotal != c.creditTotal) = true := by simp [bne, heq]
                simp [hpost, this] at hbal
            · cases hs : c.auditSignedMlDsa65 <;> simp_all

#print axioms bridge_cannot_bypass_kernel_sql
#print axioms bridge_cannot_bypass_tenant_wall
#print axioms bridge_cannot_mutate_posted
#print axioms bridge_cannot_post_unbalanced
#print axioms bridge_cannot_downgrade_pqc
#print axioms admitted_bridge_call_is_fully_safe

end Statera.BridgeSafety
