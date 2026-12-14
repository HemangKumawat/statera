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
BUILD_DIR="$PROOF_DIR/.build"
mkdir -p "$BUILD_DIR"

echo "Statera Lean 4 Verification Gate ($("$LEAN_BIN" --version | head -n1))"

# 1. Lanyon-style Spec -> (Lean 4 Proof + Rust Kernel) zero-drift verification gate
if [[ -f "$REPO_ROOT/scripts/lanyon_synth.py" ]]; then
  python3 "$REPO_ROOT/scripts/lanyon_synth.py" --check
fi

checked=0
total_theorems=0
check_lean_file() {
  local f="$1"
  local label="$2"
  local mod="$3"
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

# 2. Kernel-check all Lanyon-synthesized Spec -> Lean 4 generated modules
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
if ! oracle_out="$(LEAN_PATH="$BUILD_DIR" "$LEAN_BIN" "$PROOF_DIR/Oracle.lean" 2>&1)"; then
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

# 4. Smoke-test direct-import oracle execution
smoke="$(LEAN_PATH="$BUILD_DIR" "$LEAN_BIN" --run "$PROOF_DIR/Oracle.lean" "role_policy|waiter_pos|edit_crm|1" "role_policy|owner|edit_crm|0" "ledger|1|0|0|1|1|100|100")"
expected=$'deny\nallow\nok'
if [[ "$smoke" != "$expected" ]]; then
  echo "FAIL [Oracle.lean]: unexpected smoke output: $smoke" >&2
  exit 1
fi
echo "ALL $((checked + 1)) PROOF MODULES VERIFIED ($total_theorems theorems, 0 sorryAx, 0 spec<->Rust drift, direct-import oracle PASS)."
