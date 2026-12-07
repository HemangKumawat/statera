/-!
  Statera.PonsStaticSafety — Formal Verification of Slice S5 Pons Inspector & `/json/2/` Gate
  Derived from clean-room Odoo 19.0/20.0 ORM & Pons RE (docs/re/04-pons-orm-views-transpiler.md):
    Enforces the clean-room license firewall (OEEL-1/OPL-1 always refused),
    sound Tier 1/2/3 addon classification, bounded coverage math, and `/json/2/` read-only bearer gate.

  Zero `sorry` / `sorryAx`. Kernel-verified in Lean 4.
-/

namespace Statera.PonsStaticSafety

inductive AddonLicense where
  | lgpl3
  | mit
  | apache2
  | bsd
  | agpl3
  | oeel1
  | opl1
  | otherProprietary
  deriving Repr, DecidableEq

def isOsiAllowed : AddonLicense → Bool
  | AddonLicense.lgpl3   => true
  | AddonLicense.mit     => true
  | AddonLicense.apache2 => true
  | AddonLicense.bsd     => true
  | AddonLicense.agpl3   => true
  | _                    => false

structure AddonSignals where
  license         : AddonLicense
  hasSql          : Bool
  hasHttpRoute    : Bool
  hasEval         : Bool
  hasInitHooks    : Bool
  hasExternalPy   : Bool
  hasJsAssets     : Bool
  hasPyMethods    : Bool
  deriving Repr, DecidableEq

inductive InspectResult where
  | refusedProprietaryLicense
  | tier1Static
  | tier2ClosedSubsetCandidate
  | tier3SidecarBridge
  deriving Repr, DecidableEq

def classifyServerTier (s : AddonSignals) : InspectResult :=
  if !isOsiAllowed s.license then
    InspectResult.refusedProprietaryLicense
  else if s.hasSql || s.hasHttpRoute || s.hasEval || s.hasInitHooks || s.hasExternalPy then
    InspectResult.tier3SidecarBridge
  else if !s.hasPyMethods then
    InspectResult.tier1Static
  else
    InspectResult.tier2ClosedSubsetCandidate

def classifyFullModule (s : AddonSignals) : InspectResult :=
  match classifyServerTier s with
  | InspectResult.refusedProprietaryLicense => InspectResult.refusedProprietaryLicense
  | InspectResult.tier3SidecarBridge        => InspectResult.tier3SidecarBridge
  | _ => if s.hasJsAssets then InspectResult.tier3SidecarBridge else classifyServerTier s

/-- Theorem 1 (License Firewall): Proprietary `OEEL-1`, `OPL-1`, or closed licenses are ALWAYS refused. -/
theorem proprietary_license_refused (s : AddonSignals)
    (hprop : s.license = AddonLicense.oeel1 ∨ s.license = AddonLicense.opl1 ∨ s.license = AddonLicense.otherProprietary) :
    classifyFullModule s = InspectResult.refusedProprietaryLicense := by
  unfold classifyFullModule classifyServerTier
  rcases hprop with h | h | h <;> simp [h, isOsiAllowed]

/-- Theorem 2: Raw SQL, HTTP routes, `eval`, init hooks, or external Python deps force Tier 3. -/
theorem server_escape_hatch_forces_tier3 (s : AddonSignals)
    (hosi : isOsiAllowed s.license = true)
    (hesc : (s.hasSql || s.hasHttpRoute || s.hasEval || s.hasInitHooks || s.hasExternalPy) = true) :
    classifyFullModule s = InspectResult.tier3SidecarBridge := by
  unfold classifyFullModule classifyServerTier
  simp [hosi, hesc]

/-- Theorem 3: Any client JavaScript asset forces full-module Tier 3 even when server Python is Tier 1/2. -/
theorem js_forces_full_tier3 (s : AddonSignals)
    (hosi : isOsiAllowed s.license = true) (hjs : s.hasJsAssets = true) :
    classifyFullModule s = InspectResult.tier3SidecarBridge := by
  unfold classifyFullModule classifyServerTier
  by_cases hesc : (s.hasSql || s.hasHttpRoute || s.hasEval || s.hasInitHooks || s.hasExternalPy) = true
  · simp [hosi, hesc]
  · by_cases hpy : s.hasPyMethods = true
    · simp [hosi, hesc, hpy, hjs]
    · simp [hosi, hesc, hpy, hjs]

/-- Theorem 4: An OSI-licensed addon with zero methods, escape hatches, or JS classifies as Tier 1 static. -/
theorem static_data_only_is_tier1 (s : AddonSignals)
    (hosi : isOsiAllowed s.license = true)
    (hnoEsc : (s.hasSql || s.hasHttpRoute || s.hasEval || s.hasInitHooks || s.hasExternalPy) = false)
    (hnoPy : s.hasPyMethods = false) (hnoJs : s.hasJsAssets = false) :
    classifyFullModule s = InspectResult.tier1Static := by
  unfold classifyFullModule classifyServerTier
  simp [hosi, hnoEsc, hnoPy, hnoJs]

/-- Theorem 5: Integer auto-conversion coverage percentage is strictly bounded by 100. -/
def coveragePct (covered total : Nat) : Nat :=
  if total = 0 then 0 else (100 * covered) / total

theorem coverage_bounded_100 (covered total : Nat) (hle : covered ≤ total) :
    coveragePct covered total ≤ 100 := by
  unfold coveragePct
  by_cases hz : total = 0
  · simp [hz]
  · simp only [hz, ↓reduceIte]
    have hpos : total > 0 := by omega
    have h1 : 100 * covered ≤ 100 * total := Nat.mul_le_mul_left 100 hle
    have h2 : (100 * covered) / total ≤ (100 * total) / total := Nat.div_le_div_right h1
    rw [Nat.mul_div_cancel 100 hpos] at h2
    exact h2

/-- Theorem 6 (`/json/2/` Bearer Scope Gate): A read-only bearer token calling a write method is always denied. -/
inductive Json2AuthDecision where
  | allow
  | denyUnauthorized
  | denyReadonlyScope
  deriving Repr, DecidableEq

def checkJson2Auth (tokenValid tokenReadonly methodMutates : Bool) : Json2AuthDecision :=
  if !tokenValid then Json2AuthDecision.denyUnauthorized
  else if tokenReadonly && methodMutates then Json2AuthDecision.denyReadonlyScope
  else Json2AuthDecision.allow

theorem json2_readonly_key_blocks_write :
    checkJson2Auth true true true = Json2AuthDecision.denyReadonlyScope := by
  rfl

#print axioms proprietary_license_refused
#print axioms server_escape_hatch_forces_tier3
#print axioms js_forces_full_tier3
#print axioms static_data_only_is_tier1
#print axioms coverage_bounded_100
#print axioms json2_readonly_key_blocks_write

end Statera.PonsStaticSafety
