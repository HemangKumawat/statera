#!/usr/bin/env python3
"""Lanyon-style deterministic Spec -> (Lean 4 Proof + Rust Kernel) dual-target compiler.

Inspired by Lanyon AI's open specification/proof/implementation architecture
(https://github.com/lanyonai), adapted natively for Statera's Lean 4 + Rust stack:
  - Single Source of Truth: `specifications/<kernel>.toml`
  - Synthesized Lean 4 proof: `proof/generated/<PascalName>.lean`
  - Synthesized Rust kernel:  `crates/statera-core/src/verified_kernels/<snake_name>.rs`
  - Zero-drift CI gate:       `python3 scripts/lanyon_synth.py --check`

Zero external dependencies (Python 3.11+ stdlib `tomllib` only).
"""

from __future__ import annotations

import argparse
import pathlib
import sys
import tomllib
from typing import Any

ROOT = pathlib.Path(__file__).resolve().parent.parent
SPEC_DIR = ROOT / "specifications"
LEAN_OUT_DIR = ROOT / "proof" / "generated"
RUST_OUT_DIR = ROOT / "crates" / "statera-core" / "src" / "verified_kernels"

LEAN_TYPE = {"nat": "Nat", "bool": "Bool"}
RUST_TYPE = {"nat": "u64", "bool": "bool"}


def tokenize(src: str) -> list[str]:
    tokens: list[str] = []
    i = 0
    n = len(src)
    while i < n:
        c = src[i]
        if c.isspace():
            i += 1
        elif c in "()":
            tokens.append(c)
            i += 1
        else:
            j = i
            while j < n and not src[j].isspace() and src[j] not in "()":
                j += 1
            tokens.append(src[i:j])
            i = j
    return tokens


def parse_sexpr(src: str) -> Any:
    toks = tokenize(src)
    pos = 0

    def parse_one() -> Any:
        nonlocal pos
        if pos >= len(toks):
            raise ValueError(f"Unexpected end of expression in: {src}")
        tok = toks[pos]
        pos += 1
        if tok == "(":
            lst = []
            while pos < len(toks) and toks[pos] != ")":
                lst.append(parse_one())
            if pos >= len(toks) or toks[pos] != ")":
                raise ValueError(f"Unclosed '(' in: {src}")
            pos += 1
            if not lst:
                raise ValueError(f"Empty '()' in: {src}")
            return lst
        if tok == ")":
            raise ValueError(f"Unexpected ')' in: {src}")
        if tok.isdigit():
            return int(tok)
        return tok

    ast = parse_one()
    if pos != len(toks):
        raise ValueError(f"Trailing tokens in expression: {src}")
    return ast


def expr_uses_wide(ast: Any) -> bool:
    if isinstance(ast, list):
        if ast[0] in ("*", "div"):
            return True
        return any(expr_uses_wide(a) for a in ast[1:])
    return False


def collect_vars(ast: Any, out: set[str]) -> None:
    if isinstance(ast, str) and ast not in ("true", "false"):
        out.add(ast)
    elif isinstance(ast, list):
        for a in ast[1:]:
            collect_vars(a, out)


def emit_lean_expr(ast: Any, scope: dict[str, tuple[str, str]]) -> str:
    if isinstance(ast, int):
        return str(ast)
    if isinstance(ast, str):
        if ast in ("true", "false"):
            return ast
        if ast in scope:
            owner, field = scope[ast]
            return f"{owner}.{field}"
        raise ValueError(f"Unknown identifier '{ast}' in Lean emitter")
    op, *args = ast
    if op == "not":
        assert len(args) == 1
        return f"(!({emit_lean_expr(args[0], scope)}))"
    if op == "and":
        return "(" + " && ".join(emit_lean_expr(a, scope) for a in args) + ")"
    if op == "or":
        return "(" + " || ".join(emit_lean_expr(a, scope) for a in args) + ")"
    if op == "if":
        assert len(args) == 3
        c, t, e = (emit_lean_expr(a, scope) for a in args)
        return f"(if {c} then {t} else {e})"
    if op in ("+", "-", "*", "div"):
        assert len(args) == 2
        sym = "/" if op == "div" else op
        return f"({emit_lean_expr(args[0], scope)} {sym} {emit_lean_expr(args[1], scope)})"
    if op in ("min", "max"):
        assert len(args) == 2
        return f"({op} {emit_lean_expr(args[0], scope)} {emit_lean_expr(args[1], scope)})"
    if op in ("=", "!=", "<", "<=", ">", ">="):
        assert len(args) == 2
        sym = "=" if op == "=" else op
        return f"decide ({emit_lean_expr(args[0], scope)} {sym} {emit_lean_expr(args[1], scope)})"
    raise ValueError(f"Unsupported S-expr operator '{op}'")


def strip_outer_parens(s: str) -> str:
    while len(s) >= 2 and s[0] == "(" and s[-1] == ")":
        depth = 0
        balanced = True
        for idx, ch in enumerate(s):
            if ch == "(":
                depth += 1
            elif ch == ")":
                depth -= 1
                if depth == 0 and idx != len(s) - 1:
                    balanced = False
                    break
        if balanced and depth == 0:
            s = s[1:-1]
        else:
            break
    return s


def fmt_rust_int(n: int) -> str:
    if n >= 10_000:
        return f"{n:_}"
    return str(n)


def emit_rust_expr(
    ast: Any,
    scope: dict[str, tuple[str, str]],
    types: dict[str, str],
    wide: bool,
) -> str:
    if isinstance(ast, int):
        lit = fmt_rust_int(ast)
        return f"{lit}_u128" if wide else f"{lit}_u64"
    if isinstance(ast, str):
        if ast in ("true", "false"):
            return ast
        if ast in scope:
            owner, field = scope[ast]
            access = f"{owner}.{field}"
            if wide and types[ast] == "nat":
                return f"u128::from({access})"
            return access
        raise ValueError(f"Unknown identifier '{ast}' in Rust emitter")
    op, *args = ast
    if op == "not":
        assert len(args) == 1
        return f"!{emit_rust_expr(args[0], scope, types, wide)}"
    if op == "and":
        return "(" + " && ".join(emit_rust_expr(a, scope, types, wide) for a in args) + ")"
    if op == "or":
        return "(" + " || ".join(emit_rust_expr(a, scope, types, wide) for a in args) + ")"
    if op == "if":
        assert len(args) == 3
        c = strip_outer_parens(emit_rust_expr(args[0], scope, types, wide))
        t = strip_outer_parens(emit_rust_expr(args[1], scope, types, wide))
        e = strip_outer_parens(emit_rust_expr(args[2], scope, types, wide))
        if e.startswith("if "):
            return f"if {c} {{ {t} }} else {e}"
        return f"if {c} {{ {t} }} else {{ {e} }}"
    if op == "+":
        assert len(args) == 2
        a = emit_rust_expr(args[0], scope, types, wide)
        b = strip_outer_parens(emit_rust_expr(args[1], scope, types, wide))
        return f"{a}.saturating_add({b})"
    if op == "-":
        assert len(args) == 2
        a = emit_rust_expr(args[0], scope, types, wide)
        b = strip_outer_parens(emit_rust_expr(args[1], scope, types, wide))
        return f"{a}.saturating_sub({b})"
    if op == "*":
        assert len(args) == 2
        a = emit_rust_expr(args[0], scope, types, wide)
        b = strip_outer_parens(emit_rust_expr(args[1], scope, types, wide))
        return f"{a}.saturating_mul({b})"
    if op == "div":
        assert len(args) == 2
        a = emit_rust_expr(args[0], scope, types, wide)
        if isinstance(args[1], int) and args[1] > 0:
            b = emit_rust_expr(args[1], scope, types, wide)
            return f"({a} / {b})"
        b = emit_rust_expr(args[1], scope, types, wide)
        return f"{{ let d = {b}; if d == 0 {{ 0 }} else {{ {a} / d }} }}"
    if op in ("min", "max"):
        assert len(args) == 2
        a, b = emit_rust_expr(args[0], scope, types, wide), emit_rust_expr(args[1], scope, types, wide)
        cmp = "<=" if op == "min" else ">="
        return f"{{ let lhs = {a}; let rhs = {b}; if lhs {cmp} rhs {{ lhs }} else {{ rhs }} }}"
    if op in ("=", "!=", "<", "<=", ">", ">="):
        assert len(args) == 2
        sym = "==" if op == "=" else op
        a, b = emit_rust_expr(args[0], scope, types, wide), emit_rust_expr(args[1], scope, types, wide)
        return f"({a} {sym} {b})"
    raise ValueError(f"Unsupported S-expr operator '{op}'")


def build_scope(spec: dict[str, Any]) -> tuple[dict[str, tuple[str, str]], dict[str, str]]:
    scope: dict[str, tuple[str, str]] = {}
    types: dict[str, str] = {}
    for f in spec.get("parameters", []):
        scope[f["name"]] = ("p", f["name"])
        types[f["name"]] = f["type"]
    for f in spec.get("state", []):
        if f["name"] in scope:
            raise ValueError(f"Duplicate identifier '{f['name']}' across parameters and state")
        scope[f["name"]] = ("u", f["name"])
        types[f["name"]] = f["type"]
    return scope, types


def generate_lean(spec: dict[str, Any]) -> str:
    snake = spec["name"]
    pascal = spec["pascal_name"]
    doc = spec["doc"]
    scope, _ = build_scope(spec)

    lines: list[str] = [
        f"/- AUTO-GENERATED from `specifications/{snake}.toml` by `scripts/lanyon_synth.py`.",
        "   DO NOT EDIT BY HAND — verified byte-for-byte in `proof/check.sh` and CI.",
        f"   {doc} -/",
        "",
        f"namespace Statera.Verified.{pascal}",
        "",
        "structure Parameters where",
    ]
    params = spec.get("parameters", [])
    if params:
        for f in params:
            lines.append(f"  {f['name']} : {LEAN_TYPE[f['type']]}")
    else:
        lines.append("  unit : Unit := ()")
    lines += ["  deriving Repr, DecidableEq", "", "structure State where"]
    for f in spec["state"]:
        lines.append(f"  {f['name']} : {LEAN_TYPE[f['type']]}")
    lines += ["  deriving Repr, DecidableEq", ""]

    p_assumps = spec.get("parameter_assumptions", [])
    p_expr = (
        " && ".join(emit_lean_expr(parse_sexpr(e), scope) for e in p_assumps)
        if p_assumps
        else "true"
    )
    p_vbind = "(p : Parameters)" if p_assumps else "(_p : Parameters)"
    s_assumps = spec.get("state_assumptions", [])
    s_expr = (
        " && ".join(emit_lean_expr(parse_sexpr(e), scope) for e in s_assumps)
        if s_assumps
        else "true"
    )
    s_vbind = "(u : State)" if s_assumps else "(_u : State)"
    lines += [
        f"def paramsValid {p_vbind} : Bool :=",
        f"  {p_expr}",
        "",
        f"def stateValid {s_vbind} : Bool :=",
        f"  {s_expr}",
        "",
    ]

    for fn in spec["functions"]:
        ast = parse_sexpr(fn["expr"])
        body = emit_lean_expr(ast, scope)
        ret = LEAN_TYPE[fn["returns"]]
        used: set[str] = set()
        collect_vars(ast, used)
        p_bind = "(p : Parameters)" if any(scope[v][0] == "p" for v in used) else "(_p : Parameters)"
        u_bind = "(u : State)" if any(scope[v][0] == "u" for v in used) else "(_u : State)"
        lines += [
            f"def {fn['lean_name']} {p_bind} {u_bind} : {ret} :=",
            f"  {body}",
            "",
        ]

    for thm in spec["theorems"]:
        lines.append(f"theorem {thm['name']} {thm['binders']} :")
        lines.append(f"    {thm['statement']} := by")
        for step in thm["proof"].strip().splitlines():
            lines.append(f"  {step}")
        lines.append("")
        lines.append(f"#print axioms {thm['name']}")
        lines.append("")

    lines.append(f"end Statera.Verified.{pascal}")
    lines.append("")
    return "\n".join(lines)


def format_rust_val(val: Any, ty: str) -> str:
    if ty == "bool":
        return "true" if bool(val) else "false"
    return fmt_rust_int(int(val))


def generate_rust(spec: dict[str, Any]) -> str:
    snake = spec["name"]
    doc = spec["doc"]
    scope, types = build_scope(spec)

    lines: list[str] = [
        f"//! AUTO-GENERATED from `specifications/{snake}.toml` by `scripts/lanyon_synth.py`.",
        "//! DO NOT EDIT BY HAND — drift fails `proof/check.sh` and CI.",
        f"// Spec summary: {doc}",
        "",
    ]
    params = spec.get("parameters", [])
    if sum(1 for f in params if f["type"] == "bool") > 3:
        lines.append('#[expect(clippy::struct_excessive_bools, reason = "auto-synthesized 1:1 mirror of Lean Parameters structure")]')
    lines += ["#[derive(Debug, Clone, Copy, PartialEq, Eq)]", "pub struct Parameters {"]
    for f in params:
        lines.append(f"    pub {f['name']}: {RUST_TYPE[f['type']]},")
    lines += ["}", ""]
    if sum(1 for f in spec["state"] if f["type"] == "bool") > 3:
        lines.append('#[expect(clippy::struct_excessive_bools, reason = "auto-synthesized 1:1 mirror of Lean State structure")]')
    lines += ["#[derive(Debug, Clone, Copy, PartialEq, Eq)]", "pub struct State {"]
    for f in spec["state"]:
        lines.append(f"    pub {f['name']}: {RUST_TYPE[f['type']]},")
    lines += ["}", ""]

    p_assumps = spec.get("parameter_assumptions", [])
    p_expr = strip_outer_parens(
        " && ".join(emit_rust_expr(parse_sexpr(e), scope, types, False) for e in p_assumps)
        if p_assumps
        else "true"
    )
    p_arg = "p: &Parameters" if p_assumps else "_p: &Parameters"
    s_assumps = spec.get("state_assumptions", [])
    s_expr = strip_outer_parens(
        " && ".join(emit_rust_expr(parse_sexpr(e), scope, types, False) for e in s_assumps)
        if s_assumps
        else "true"
    )
    s_arg = "u: &State" if s_assumps else "_u: &State"
    lines += [
        f"pub const fn params_valid({p_arg}) -> bool {{",
        f"    {p_expr}",
        "}",
        "",
        f"pub const fn state_valid({s_arg}) -> bool {{",
        f"    {s_expr}",
        "}",
        "",
    ]

    fn_map = {fn["name"]: fn for fn in spec["functions"]}
    for fn in spec["functions"]:
        ast = parse_sexpr(fn["expr"])
        wide = expr_uses_wide(ast)
        used: set[str] = set()
        collect_vars(ast, used)
        p_arg = "p: &Parameters" if any(scope[v][0] == "p" for v in used) else "_p: &Parameters"
        u_arg = "u: &State" if any(scope[v][0] == "u" for v in used) else "_u: &State"
        ret = RUST_TYPE[fn["returns"]]
        qual = "pub fn" if wide else "pub const fn"
        body = strip_outer_parens(emit_rust_expr(ast, scope, types, wide))
        if wide and fn["returns"] == "nat":
            body = f"u64::try_from({body}).unwrap_or(u64::MAX)"
        lines += [
            f"{qual} {fn['name']}({p_arg}, {u_arg}) -> {ret} {{",
            f"    {body}",
            "}",
            "",
        ]

    witnesses = spec.get("witnesses", [])
    if witnesses:
        lines += ["#[cfg(test)]", "mod generated_tests {", "    use super::*;"]
        lines += ["", "    #[test]", f"    fn {snake}_spec_witnesses() {{"]
        for w in witnesses:
            p_fields = ", ".join(
                f"{f['name']}: {format_rust_val(w.get('params', {}).get(f['name'], 0), f['type'])}"
                for f in params
            )
            s_fields = ", ".join(
                f"{f['name']}: {format_rust_val(w['state'][f['name']], f['type'])}"
                for f in spec["state"]
            )
            fn_def = fn_map[w["fn"]]
            lines.append(f"        let p = Parameters {{ {p_fields} }};")
            lines.append(f"        let u = State {{ {s_fields} }};")
            if fn_def["returns"] == "bool":
                if bool(w["expect"]):
                    lines.append(f"        assert!({w['fn']}(&p, &u));")
                else:
                    lines.append(f"        assert!(!{w['fn']}(&p, &u));")
            else:
                exp = format_rust_val(w["expect"], fn_def["returns"])
                lines.append(f"        assert_eq!({w['fn']}(&p, &u), {exp});")
        lines += ["    }", "}", ""]
    return "\n".join(lines)


def generate_rust_mod(specs: list[dict[str, Any]]) -> str:
    lines = [
        "//! Lanyon-style Spec-Synthesized Verified Rust Kernels.",
        "//! AUTO-GENERATED from `specifications/*.toml` by `scripts/lanyon_synth.py`.",
        "//! Every kernel here has a 1:1 Lean 4 proof in `proof/generated/*.lean` synthesized",
        "//! from the exact same AST and verified drift-free by `proof/check.sh` and CI.",
        "",
    ]
    for s in specs:
        lines.append(f"pub mod {s['name']};")
    lines.append("")
    lines.append(f"pub const VERIFIED_SPEC_COUNT: usize = {len(specs)};")
    lines.append("")
    return "\n".join(lines)


def load_specs() -> list[dict[str, Any]]:
    paths = sorted(SPEC_DIR.glob("*.toml"))
    if not paths:
        raise SystemExit(f"FAIL: no specification .toml files found in {SPEC_DIR}")
    specs = []
    for p in paths:
        with p.open("rb") as fh:
            spec = tomllib.load(fh)
        if spec["name"] != p.stem:
            raise SystemExit(f"FAIL: {p.name} name '{spec['name']}' != file stem '{p.stem}'")
        specs.append(spec)
    return specs


def main() -> int:
    ap = argparse.ArgumentParser(description="Synthesize or drift-check Lean 4 + Rust kernels from specifications/*.toml")
    mode = ap.add_mutually_exclusive_group(required=True)
    mode.add_argument("--write", action="store_true", help="Write generated Lean 4 proofs & Rust kernels")
    mode.add_argument("--check", action="store_true", help="Fail non-zero if any generated file drifts from specifications/*.toml")
    args = ap.parse_args()

    specs = load_specs()
    expected: dict[pathlib.Path, str] = {}
    for s in specs:
        expected[LEAN_OUT_DIR / f"{s['pascal_name']}.lean"] = generate_lean(s)
        expected[RUST_OUT_DIR / f"{s['name']}.rs"] = generate_rust(s)
    expected[RUST_OUT_DIR / "mod.rs"] = generate_rust_mod(specs)

    if args.write:
        LEAN_OUT_DIR.mkdir(parents=True, exist_ok=True)
        RUST_OUT_DIR.mkdir(parents=True, exist_ok=True)
        for path, content in expected.items():
            path.write_text(content, encoding="utf-8")
        print(f"LANYON_SYNTH_OK: synthesized {len(specs)} specs -> {len(specs)} Lean 4 proofs + {len(specs)} Rust kernels")
        return 0

    drifted: list[str] = []
    for path, content in expected.items():
        if not path.is_file() or path.read_text(encoding="utf-8") != content:
            drifted.append(str(path.relative_to(ROOT)))
    for existing in sorted(LEAN_OUT_DIR.glob("*.lean")):
        if existing not in expected:
            drifted.append(f"unexpected:{existing.relative_to(ROOT)}")
    for existing in sorted(RUST_OUT_DIR.glob("*.rs")):
        if existing not in expected:
            drifted.append(f"unexpected:{existing.relative_to(ROOT)}")
    if drifted:
        print("FAIL [lanyon_synth --check]: spec <-> proof/Rust drift detected:", file=sys.stderr)
        for d in drifted:
            print(f"  - {d}", file=sys.stderr)
        print("Run `python3 scripts/lanyon_synth.py --write` to resynthesize.", file=sys.stderr)
        return 1
    print(f"LANYON_SYNTH_CHECK: PASS ({len(specs)} specs, 0 spec<->proof<->Rust drift)")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
