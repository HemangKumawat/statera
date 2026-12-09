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
BUILD_DIR="$PROOF_DIR/.build"
mkdir -p "$BUILD_DIR"

echo "Statera Lean 4 Verification Gate ($("$LEAN_BIN" --version | head -n1))"

checked=0
total_theorems=0
for f in "$PROOF_DIR"/*.lean; do
  [[ -e "$f" ]] || continue
  base="$(basename "$f")"
  [[ "$base" == "Oracle.lean" ]] && continue
  mod="${base%.lean}"
  if ! out="$(LEAN_PATH="$BUILD_DIR" "$LEAN_BIN" -o "$BUILD_DIR/$mod.olean" "$f" 2>&1)"; then
    echo "FAIL [$base]: Lean kernel rejected proof!" >&2
    echo "$out" >&2
    exit 1
  fi
  if echo "$out" | grep -qE '\bsorryAx\b|declaration uses '\''sorry'\'''; then
    echo "FAIL [$base]: contains sorry / sorryAx!" >&2
    exit 1
  fi
  if echo "$out" | grep -q 'warning:'; then
    echo "FAIL [$base]: warnings present (strict mode)!" >&2
    echo "$out" >&2
    exit 1
  fi
  theorems="$(echo "$out" | grep -cE "depends on axioms:|does not depend on any axioms" || true)"
  total_theorems=$((total_theorems + theorems))
  echo "  PASS $base ($theorems theorems kernel-checked, 0 sorryAx)"
  checked=$((checked + 1))
done

if [[ "$checked" -eq 0 ]]; then
  echo "FAIL: no .lean proof files found in $PROOF_DIR" >&2
  exit 1
fi

# Kernel-check direct-import Oracle.lean against all compiled spec .oleans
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
echo "  PASS Oracle.lean (direct-import over all $checked spec modules, 0 sorryAx)"

# Smoke-test direct-import oracle execution
smoke="$(LEAN_PATH="$BUILD_DIR" "$LEAN_BIN" --run "$PROOF_DIR/Oracle.lean" "role_policy|waiter_pos|edit_crm|1" "role_policy|owner|edit_crm|0" "ledger|1|0|0|1|1|100|100")"
expected=$'deny\nallow\nok'
if [[ "$smoke" != "$expected" ]]; then
  echo "FAIL [Oracle.lean]: unexpected smoke output: $smoke" >&2
  exit 1
fi
echo "ALL $((checked + 1)) PROOF MODULES VERIFIED ($total_theorems theorems, 0 sorryAx, direct-import oracle PASS)."
