# Statera Verified Specifications (Deterministic Spec-to-Proof & Rust Synthesis)

Statera eliminates **Specification <-> Implementation drift** by synthesizing BOTH targets deterministically from the **exact same S-expression AST**:

```
specifications/<kernel>.toml          (Single Source of Truth: types, assumptions, pure math, laws)
            │
            ▼   python3 scripts/spec_synth.py --write
   ┌────────┴──────────────────────────────────────────────┐
   ▼                                                       ▼
proof/generated/<PascalName>             crates/statera-core/src/verified_kernels/<kernel>.rs
(kernel-checked formal module)           (#![forbid(unsafe_code)] Rust called live by statera-core)
```

## Drift-Zero Guarantee

1. **`proof/check.sh` and GitHub Actions CI run `python3 scripts/spec_synth.py --check`** on every push. Editing either a generated proof module or a generated `.rs` kernel without updating `specifications/<kernel>.toml` fails CI immediately.
2. **Exact Total Arithmetic Equivalence:** Total unsigned integer arithmetic (`+`, saturating `-`, `*`, total `/` with `x / 0 = 0`) compiles 1:1 into panic-free Rust `u64`/`u128` saturating & total expressions with zero `as` casts and zero `unsafe`.
3. **Zero External Dependencies:** Pure Python 3.11+ stdlib (`tomllib`) + pure standard proof core (`omega`, `simp`, `decide`) — zero external math package download required; all generated proofs kernel-check in milliseconds.

## Adding a New Verified Kernel

1. Add `specifications/<my_kernel>.toml` with `state`, `parameters`, `functions` (S-expressions), `theorems`, and concrete `witnesses`.
2. Run `python3 scripts/spec_synth.py --write`.
3. Run `bash proof/check.sh` and `cargo test --workspace --locked`.
4. Call `crate::verified_kernels::<my_kernel>::*` directly from `statera-core`.
