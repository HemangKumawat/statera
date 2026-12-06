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
echo "Statera Lean 4 Verification Gate ($("$LEAN_BIN" --version | head -n1))"

checked=0
for f in "$PROOF_DIR"/*.lean; do
  [[ -e "$f" ]] || continue
  base="$(basename "$f")"
  if ! out="$("$LEAN_BIN" "$f" 2>&1)"; then
    echo "FAIL [$base]: Lean kernel rejected proof!" >&2
    echo "$out" >&2
    exit 1
  fi
  if echo "$out" | grep -qE '\bsorryAx\b|declaration uses '\''sorry'\'''; then
    echo "FAIL [$base]: contains sorry / sorryAx!" >&2
    echo "$out" >&2
    exit 1
  fi
  if echo "$out" | grep -q 'warning:'; then
    echo "FAIL [$base]: warnings present (strict mode)!" >&2
    echo "$out" >&2
    exit 1
  fi
  theorems="$(echo "$out" | grep -cE "depends on axioms:|does not depend on any axioms" || true)"
  echo "  PASS $base ($theorems theorems kernel-checked, 0 sorryAx)"
  checked=$((checked + 1))
done

if [[ "$checked" -eq 0 ]]; then
  echo "FAIL: no .lean proof files found in $PROOF_DIR" >&2
  exit 1
fi
echo "ALL $checked PROOF MODULES VERIFIED (0 sorryAx)."
