/-!
# Statera.WasmCapabilityConfinement — Sandboxed WASM / WIT Extension Confinement Proofs

The 10th and final Phase 5 named formal obligation (`ExtensionSafety` + WASM host boundary):
Proves that every sandboxed WASM/WIT plugin and runtime custom extension obeys strict
capability confinement:
1. ZERO raw SQL, filesystem read/write, outbound raw socket, or PQC downgrade capabilities.
2. ZERO shadowing of protected core namespaces (`ledger`, `audit`, `auth`, `core`, `pqc`).
3. ZERO destructive drops of non-empty columns/fields.
4. Mandatory `ML-DSA-65` signature verification + deterministic fuel limit (`fuelBudget > 0`).
-/

namespace Statera.WasmCapabilityConfinement

inductive WasmHostCap where
  | readModelScoped
  | writeCustomField
  | emitSignedWebhook
  | rawSql
  | filesystemIo
  | rawSocket
  | pqcDowngrade
  deriving DecidableEq, Repr

def isForbiddenCap (c : WasmHostCap) : Bool :=
  match c with
  | .rawSql => true
  | .filesystemIo => true
  | .rawSocket => true
  | .pqcDowngrade => true
  | .readModelScoped => false
  | .writeCustomField => false
  | .emitSignedWebhook => false

def isAsciiAlnum (c : Char) : Bool :=
  ('0' <= c && c <= '9') || ('A' <= c && c <= 'Z') || ('a' <= c && c <= 'z')

def isNsChar (c : Char) : Bool :=
  isAsciiAlnum c || c == '_' || c == '.'

def isProtectedNamespace (ns : String) : Bool :=
  match ns.toList with
  | 'x' :: '_' :: c :: rest =>
    let tail := c :: rest
    !(tail.any isAsciiAlnum && tail.all isNsChar)
  | _ => true

structure WasmPluginManifest where
  pluginId : String
  namespacePrefix : String
  caps : List WasmHostCap
  dropsNonEmptyColumn : Bool
  signedMlDsa65 : Bool
  fuelLimit : Nat
  deriving DecidableEq, Repr

inductive WasmAdmitVerdict where
  | admitted
  | denyUnsigned
  | denyZeroFuel
  | denyProtectedNamespace
  | denyForbiddenCapability
  | denyDestructiveColumnDrop
  deriving DecidableEq, Repr

def maxWasmFuel : Nat := 10000000

def evaluateWasmPlugin (m : WasmPluginManifest) : WasmAdmitVerdict :=
  if !m.signedMlDsa65 then
    .denyUnsigned
  else if m.fuelLimit == 0 || m.fuelLimit > maxWasmFuel then
    .denyZeroFuel
  else if isProtectedNamespace m.namespacePrefix then
    .denyProtectedNamespace
  else if m.caps.any isForbiddenCap then
    .denyForbiddenCapability
  else if m.dropsNonEmptyColumn then
    .denyDestructiveColumnDrop
  else
    .admitted

theorem raw_sql_plugin_always_denied (m : WasmPluginManifest)
    (hsig : m.signedMlDsa65 = true)
    (hfuel : m.fuelLimit > 0 ∧ m.fuelLimit ≤ maxWasmFuel)
    (hns : isProtectedNamespace m.namespacePrefix = false)
    (hcap : m.caps.any isForbiddenCap = true) :
    evaluateWasmPlugin m = .denyForbiddenCapability := by
  unfold evaluateWasmPlugin
  have hnz : (m.fuelLimit == 0 || decide (m.fuelLimit > maxWasmFuel)) = false := by
    have h1 : (m.fuelLimit == 0) = false := by cases h : m.fuelLimit with | zero => omega | succ _ => rfl
    have h2 : ¬ (m.fuelLimit > maxWasmFuel) := by omega
    simp [h1, h2]
  simp [hsig, hnz, hns, hcap]

theorem protected_ledger_namespace_always_denied (m : WasmPluginManifest)
    (hsig : m.signedMlDsa65 = true)
    (hfuel : m.fuelLimit > 0 ∧ m.fuelLimit ≤ maxWasmFuel)
    (hns : m.namespacePrefix = "ledger") :
    evaluateWasmPlugin m = .denyProtectedNamespace := by
  unfold evaluateWasmPlugin
  have hnz : (m.fuelLimit == 0 || decide (m.fuelLimit > maxWasmFuel)) = false := by
    have h1 : (m.fuelLimit == 0) = false := by cases h : m.fuelLimit with | zero => omega | succ _ => rfl
    have h2 : ¬ (m.fuelLimit > maxWasmFuel) := by omega
    simp [h1, h2]
  have hprot : isProtectedNamespace m.namespacePrefix = true := by
    rw [hns]
    decide
  simp [hsig, hnz, hprot]

theorem unsigned_wasm_always_denied (m : WasmPluginManifest)
    (h : m.signedMlDsa65 = false) :
    evaluateWasmPlugin m = .denyUnsigned := by
  simp [evaluateWasmPlugin, h]

theorem non_empty_drop_always_denied (m : WasmPluginManifest)
    (hsig : m.signedMlDsa65 = true)
    (hfuel : m.fuelLimit > 0 ∧ m.fuelLimit ≤ maxWasmFuel)
    (hns : isProtectedNamespace m.namespacePrefix = false)
    (hcap : m.caps.any isForbiddenCap = false)
    (hdrop : m.dropsNonEmptyColumn = true) :
    evaluateWasmPlugin m = .denyDestructiveColumnDrop := by
  unfold evaluateWasmPlugin
  have hnz : (m.fuelLimit == 0 || decide (m.fuelLimit > maxWasmFuel)) = false := by
    have h1 : (m.fuelLimit == 0) = false := by cases h : m.fuelLimit with | zero => omega | succ _ => rfl
    have h2 : ¬ (m.fuelLimit > maxWasmFuel) := by omega
    simp [h1, h2]
  simp [hsig, hnz, hns, hcap, hdrop]

theorem admitted_plugin_has_no_forbidden_caps (m : WasmPluginManifest)
    (hok : evaluateWasmPlugin m = .admitted) :
    m.signedMlDsa65 = true ∧
    m.fuelLimit > 0 ∧
    m.fuelLimit ≤ maxWasmFuel ∧
    isProtectedNamespace m.namespacePrefix = false ∧
    m.caps.any isForbiddenCap = false ∧
    m.dropsNonEmptyColumn = false := by
  unfold evaluateWasmPlugin at hok
  split at hok
  · contradiction
  · split at hok
    · contradiction
    · split at hok
      · contradiction
      · split at hok
        · contradiction
        · split at hok
          · contradiction
          · rename_i h1 h2 h3 h4 h5
            have hsig : m.signedMlDsa65 = true := by
              cases hb : m.signedMlDsa65
              · simp [hb] at h1
              · rfl
            have hfuel : m.fuelLimit > 0 ∧ m.fuelLimit ≤ maxWasmFuel := by
              simp only [Bool.or_eq_true, beq_iff_eq, decide_eq_true_eq, not_or] at h2
              omega
            have hns : isProtectedNamespace m.namespacePrefix = false := by
              cases hn : isProtectedNamespace m.namespacePrefix
              · rfl
              · simp [hn] at h3
            have hcap : m.caps.any isForbiddenCap = false := by
              cases hc : m.caps.any isForbiddenCap
              · rfl
              · simp [hc] at h4
            have hdrop : m.dropsNonEmptyColumn = false := by
              cases hd : m.dropsNonEmptyColumn
              · rfl
              · simp [hd] at h5
            exact ⟨hsig, hfuel.1, hfuel.2, hns, hcap, hdrop⟩

#print axioms raw_sql_plugin_always_denied
#print axioms protected_ledger_namespace_always_denied
#print axioms unsigned_wasm_always_denied
#print axioms non_empty_drop_always_denied
#print axioms admitted_plugin_has_no_forbidden_caps

end Statera.WasmCapabilityConfinement
