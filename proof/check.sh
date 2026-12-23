#!/usr/bin/env bash
set -euo pipefail

LEAN_BIN="${LEAN_BIN:-$HOME/.elan/bin/lean}"
if [[ ! -x "$LEAN_BIN" ]]; then
  LEAN_BIN="$(command -v lean || true)"
fi
if [[ -z "$LEAN_BIN" || ! -x "$LEAN_BIN" ]]; then
  echo "FAIL: lean binary not found (expected ~/.elan/bin/lean or on PATH)" >&2
  exit 1
fi

PROOF_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "$PROOF_DIR/.." && pwd)"
cd "$REPO_ROOT"
BUILD_DIR="$PROOF_DIR/.build"
mkdir -p "$BUILD_DIR"
for old_olean in "$BUILD_DIR"/*.olean "$BUILD_DIR"/_kernel_audit.lean; do
  [[ -e "$old_olean" ]] && rm -f "$old_olean"
done

echo "Statera Lean 4 Verification Gate ($("$LEAN_BIN" --version | head -n1))"

# 1. Spec -> (Formal Proof + Rust Kernel) zero-drift verification gate (fail closed)
if [[ ! -f "$REPO_ROOT/scripts/spec_synth.py" ]]; then
  echo "FAIL: missing spec drift verifier $REPO_ROOT/scripts/spec_synth.py" >&2
  exit 1
fi
python3 "$REPO_ROOT/scripts/spec_synth.py" --check

# Static Lean lexer check: strips nested block comments (/- ... -/), line comments (-- ...),
# char literals ('...'), and string literals; rejects ANY custom `axiom` or escape-hatch keyword
# and verifies 100% `#print axioms` coverage for every declared theorem/lemma in proof modules.
audit_lean_source() {
  local f="$1"
  local label="$2"
  local require_print_axioms="$3"
  python3 - "$f" "$label" "$require_print_axioms" <<'PY'
import re, sys
path, label, req_pa = sys.argv[1], sys.argv[2], sys.argv[3] == "1"
src = open(path, encoding="utf-8").read()

# Strip comments, char literals, and string literals cleanly (fail closed on unclosed delimiters)
out = []
i, n = 0, len(src)
while i < n:
    if src[i] == '«':
        # Lean 4 guillemet identifier («...»): never treat contents as comments or strings
        j = src.find('»', i + 1)
        if j == -1:
            print(f"FAIL [{label}]: unclosed guillemet identifier", file=sys.stderr)
            sys.exit(1)
        out.append(src[i:j+1])
        i = j + 1
    elif src[i:i+2] == "/-":
        depth = 1
        i += 2
        while i < n and depth > 0:
            if src[i:i+2] == "/-":
                depth += 1; i += 2
            elif src[i:i+2] == "-/":
                depth -= 1; i += 2
            else:
                if src[i] == "\n": out.append("\n")
                i += 1
        if depth != 0:
            print(f"FAIL [{label}]: unclosed block comment", file=sys.stderr)
            sys.exit(1)
        out.append(" ")
    elif src[i:i+2] == "--":
        while i < n and src[i] != "\n": i += 1
    elif src[i] == '"':
        i += 1
        closed = False
        while i < n:
            if src[i] == '\\':
                i += 2
            elif src[i] == '"':
                i += 1; closed = True; break
            else:
                i += 1
        if not closed:
            print(f"FAIL [{label}]: unclosed string literal", file=sys.stderr)
            sys.exit(1)
        out.append('""')
    elif src[i] == "'" and (i == 0 or not (src[i-1].isalnum() or src[i-1] in "_»")):
        # Lean 4 character literal ('a', '\n', '\"', '\'', '\uXXXX') — NOT identifier prime (x')
        j = i + 1
        if j < n and src[j] == '\\':
            j += 2
            while j < n and src[j] != "'" and src[j] != "\n":
                j += 1
        elif j < n and src[j] != "\n":
            j += 1
        if j < n and src[j] == "'":
            i = j + 1
            out.append("''")
        else:
            out.append(src[i]); i += 1
    else:
        out.append(src[i]); i += 1
clean = "".join(out)

# Forbid ANY standalone `axiom` keyword (catches multi-line `axiom\n foo`, `@[attr] axiom`, `noncomputable axiom`, `unsafe axiom`, etc.)
if re.search(r'(?<!#print\s)(?<!\w)\baxiom\b(?!\w)', clean):
    print(f"FAIL [{label}]: custom axiom declaration is forbidden!", file=sys.stderr)
    sys.exit(1)
if re.search(r'\b(?:implemented_by|extern|unsafe|native_decide|elab|macro|run_cmd|initialize|opaque|partial|ofReduceBool|trustCompiler)\b|\._unsafe_rec\b|\.ctorIdx\._impl\b', clean):
    print(f"FAIL [{label}]: forbidden escape-hatch, metaprogramming keyword, or reserved compiler-aux name detected!", file=sys.stderr)
    sys.exit(1)

if req_pa:
    ident = r'(?:«[^»]+»|[A-Za-z_][A-Za-z0-9_\'\.]*)'
    thms = re.findall(rf'(?:^|[\s;])(?:theorem|lemma)\s+({ident})', clean)
    printed = set(re.findall(rf'#print\s+axioms\s+({ident})', clean))
    missing = [t for t in thms if t not in printed and not any(p.endswith("." + t) for p in printed)]
    if missing:
        print(f"FAIL [{label}]: theorem(s) missing #print axioms coverage: {missing}", file=sys.stderr)
        sys.exit(1)
PY
}

checked=0
total_theorems=0
check_lean_file() {
  local f="$1"
  local label="$2"
  local mod="$3"
  audit_lean_source "$f" "$label" "1"
  local out
  if ! out="$(LEAN_PATH="$BUILD_DIR" "$LEAN_BIN" -o "$BUILD_DIR/$mod.olean" "$f" 2>&1)"; then
    echo "FAIL [$label]: Lean kernel rejected proof!" >&2
    echo "$out" >&2
    exit 1
  fi
  if echo "$out" | grep -qE '\bsorryAx\b|declaration uses '\''sorry'\'''; then
    echo "FAIL [$label]: contains sorry / sorryAx!" >&2
    exit 1
  fi
  if ! printf '%s' "$out" | python3 -c '
import re, sys
s = sys.stdin.read()
allowed = {"propext", "Classical.choice", "Quot.sound"}
bad = []
for m in re.finditer(r"depends on axioms:\s*\[([^\]]*)\]", s, re.S):
    for ax in m.group(1).split(","):
        a = ax.strip()
        if a and a not in allowed:
            bad.append(a)
if bad:
    print("Non-standard axioms:", sorted(set(bad)), file=sys.stderr)
    sys.exit(1)
'; then
    echo "FAIL [$label]: theorem depends on non-standard axiom(s)!" >&2
    exit 1
  fi
  if echo "$out" | grep -q 'warning:'; then
    echo "FAIL [$label]: warnings present (strict mode)!" >&2
    echo "$out" >&2
    exit 1
  fi
  local theorems
  theorems="$(echo "$out" | grep -cE "depends on axioms:|does not depend on any axioms" || true)"
  total_theorems=$((total_theorems + theorems))
  echo "  PASS $label ($theorems theorems kernel-checked, 0 sorryAx)"
  checked=$((checked + 1))
}

for f in "$PROOF_DIR"/*.lean; do
  [[ -e "$f" ]] || continue
  base="$(basename "$f")"
  [[ "$base" == "Oracle.lean" ]] && continue
  check_lean_file "$f" "$base" "${base%.lean}"
done

# 2. Kernel-check all synthesized Spec -> Lean 4 generated modules
for f in "$PROOF_DIR"/generated/*.lean; do
  [[ -e "$f" ]] || continue
  base="$(basename "$f")"
  check_lean_file "$f" "generated/$base" "gen_${base%.lean}"
done

if [[ "$checked" -eq 0 ]]; then
  echo "FAIL: no .lean proof files found in $PROOF_DIR" >&2
  exit 1
fi

# 3. Kernel-check modular Oracle helpers & direct-import Oracle.lean against all compiled spec .oleans
for f in "$PROOF_DIR"/oracle/*.lean; do
  [[ -e "$f" ]] || continue
  base="$(basename "$f")"
  audit_lean_source "$f" "oracle/$base" "0"
  if ! helper_out="$(LEAN_PATH="$BUILD_DIR" "$LEAN_BIN" -o "$BUILD_DIR/${base%.lean}.olean" "$f" 2>&1)"; then
    echo "FAIL [oracle/$base]: Lean kernel rejected oracle helper!" >&2
    echo "$helper_out" >&2
    exit 1
  fi
  if echo "$helper_out" | grep -qE '\bsorryAx\b|declaration uses '\''sorry'\''|warning:'; then
    echo "FAIL [oracle/$base]: warnings or sorryAx present!" >&2
    echo "$helper_out" >&2
    exit 1
  fi
done
audit_lean_source "$PROOF_DIR/Oracle.lean" "Oracle.lean" "0"
if ! oracle_out="$(LEAN_PATH="$BUILD_DIR" "$LEAN_BIN" -o "$BUILD_DIR/Oracle.olean" "$PROOF_DIR/Oracle.lean" 2>&1)"; then
  echo "FAIL [Oracle.lean]: Lean kernel rejected direct-import oracle!" >&2
  echo "$oracle_out" >&2
  exit 1
fi
if echo "$oracle_out" | grep -qE '\bsorryAx\b|declaration uses '\''sorry'\''|warning:'; then
  echo "FAIL [Oracle.lean]: warnings or sorryAx present!" >&2
  echo "$oracle_out" >&2
  exit 1
fi
echo "  PASS Oracle.lean (direct-import over spec modules, 0 sorryAx)"

# 4. Kernel-level environment axiom & CollectAxioms verification across ALL compiled .olean modules
# (directly inspects Lean's compiled Environment & theorem dependency closure — un-bypassable by source lexer tricks)
KERNEL_AUDIT="$BUILD_DIR/_kernel_audit.lean"
cat > "$KERNEL_AUDIT" <<'LEAN'
import Lean
import Lean.Util.CollectAxioms
open Lean

def main : IO Unit := do
  initSearchPath (← findSysroot)
  let buildDir : System.FilePath := "proof/.build"
  let entries ← buildDir.readDir
  let mut mods : Array Import := #[]
  let mut modNames : Array Name := #[]
  for e in entries do
    let name := e.fileName
    if name.endsWith ".olean" then
      if let some stem := e.path.fileStem then
        let m := Name.mkSimple stem
        mods := mods.push { module := m }
        modNames := modNames.push m
  let env ← importModules mods {}
  let ourModIdxs : Array ModuleIdx := modNames.filterMap (env.getModuleIdx? ·)
  if mods.isEmpty || ourModIdxs.size != mods.size then
    throw <| IO.userError s!"FAIL [kernel-env]: expected all {mods.size} .olean modules loaded, resolved {ourModIdxs.size}"
  let allowed : List Name := [`propext, `Classical.choice, `Quot.sound]
  let ((customAxioms, badDeps, thmCount), _) ← (do
    let mut customAxioms : Array String := #[]
    let mut badDeps : Array String := #[]
    let mut thmCount : Nat := 0
    for (n, info) in env.constants.map₁.toList do
      if let some idx := env.getModuleIdxFor? n then
        if ourModIdxs.contains idx then
          match info with
          | ConstantInfo.axiomInfo _ => customAxioms := customAxioms.push n.toString
          | ConstantInfo.opaqueInfo _ => customAxioms := customAxioms.push s!"opaque:{n}"
          | ConstantInfo.thmInfo _ =>
            thmCount := thmCount + 1
            let axs ← Lean.collectAxioms n
            for ax in axs do
              if !(allowed.contains ax) then
                badDeps := badDeps.push s!"{n}->{ax}"
          | ConstantInfo.defnInfo v =>
            let ns := n.toString
            let isCompilerAux := ns.endsWith ".ctorIdx._impl" || ns.endsWith "._unsafe_rec"
            if !isCompilerAux && v.safety != DefinitionSafety.safe then
              badDeps := badDeps.push s!"unsafe-def:{n}"
            let axs ← Lean.collectAxioms n
            for ax in axs do
              if !(allowed.contains ax) then
                badDeps := badDeps.push s!"{n}->{ax}"
          | _ => pure ()
    return (customAxioms, badDeps, thmCount)
  : CoreM (Array String × Array String × Nat)).toIO { fileName := "<kernel-audit>", fileMap := default } { env := env }
  if !customAxioms.isEmpty then
    throw <| IO.userError s!"FAIL [kernel-env]: custom axiom(s) declared in proof modules: {customAxioms}"
  if !badDeps.isEmpty then
    throw <| IO.userError s!"FAIL [kernel-env]: forbidden axiom dependencies found: {badDeps}"
  IO.println s!"  PASS kernel-env ({mods.size} .olean modules, {thmCount} theorems kernel-audited, 0 custom axioms, 0 sorryAx/trustCompiler)"
LEAN
if ! LEAN_PATH="$BUILD_DIR" "$LEAN_BIN" --run "$KERNEL_AUDIT"; then
  rm -f "$KERNEL_AUDIT"
  exit 1
fi
rm -f "$KERNEL_AUDIT"

# 5. Smoke-test direct-import oracle execution
smoke="$(LEAN_PATH="$BUILD_DIR" "$LEAN_BIN" --run "$PROOF_DIR/Oracle.lean" "role_policy|waiter_pos|edit_crm|1" "role_policy|owner|edit_crm|0" "ledger|1|0|0|1|1|100|100")"
expected=$'deny\nallow\nok'
if [[ "$smoke" != "$expected" ]]; then
  echo "FAIL [Oracle.lean]: unexpected smoke output: $smoke" >&2
  exit 1
fi
# 6. Verify statera-core constants match live kernel-checked module & theorem counts
CORE_LIB="$REPO_ROOT/crates/statera-core/src/lib.rs"
DECL_SPECS="$(grep -E '^pub const LEAN_SPEC_MODULES:' "$CORE_LIB" | sed -E 's/.*=[[:space:]]*([0-9]+);/\1/')"
DECL_MODS="$(grep -E '^pub const LEAN_PROOF_MODULES:' "$CORE_LIB" | sed -E 's/.*=[[:space:]]*([0-9]+);/\1/')"
DECL_THMS="$(grep -E '^pub const LEAN_THEOREMS:' "$CORE_LIB" | sed -E 's/.*=[[:space:]]*([0-9]+);/\1/')"
if [[ "$DECL_SPECS" != "$checked" || "$DECL_MODS" != "$((checked + 1))" || "$DECL_THMS" != "$total_theorems" ]]; then
  echo "FAIL [lib.rs parity]: LEAN_SPEC_MODULES=${DECL_SPECS} (actual ${checked}), LEAN_PROOF_MODULES=${DECL_MODS} (actual $((checked + 1))), LEAN_THEOREMS=${DECL_THMS} (actual ${total_theorems})" >&2
  exit 1
fi
echo "ALL $((checked + 1)) PROOF MODULES VERIFIED ($total_theorems theorems, 0 sorryAx, 0 custom axioms, 100% #print axioms coverage, 0 spec<->Rust drift, direct-import oracle PASS)."
