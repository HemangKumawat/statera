#!/usr/bin/env node
/**
 * Statera Strict No-Allowlist UI, API, CLI, MCP, Catalog, Docs, Packaging & CSS Honesty CI Gate (`v0.12.0`).
 *
 * Fail-closed gate verifying across ALL UI files, ALL Rust CLI/API/MCP/Core/Rune user-facing surfaces,
 * ALL cartridges/banks/services/workflows, ALL skills/notes, ALL public docs, ALL deploy manifests, and CSS.
 */
import fs from 'node:fs';
import path from 'node:path';
import {
  ATTESTATION_PAYLOAD_RE,
  JARGON_RULES,
  PRIVATE_AND_COMPETITOR_RULES,
  RTL_PHYSICAL_CSS_RE,
  RUST_BACKEND_ATTESTATION_DEFAULT_TRUE_RE,
  RUST_SQL_STATEMENT_RE,
  UI_ONLY_FORBIDDEN,
  checkDialogAccessibility,
  extractRustStringsAndHelp,
  extractSelectElements,
  scanOpenTagEnd,
  walkRecursive,
} from './ui_honesty_rules.mjs';

const APP_ROOT = path.resolve(import.meta.dirname, '..');
const REPO_ROOT = path.resolve(APP_ROOT, '..', '..');
const SRC_ROOT = path.resolve(APP_ROOT, 'src');
const walk = (relDir, exts) => walkRecursive(REPO_ROOT, relDir, exts);

const PUBLIC_TEXT_FILES = [
  ...fs.readdirSync(REPO_ROOT).filter((f) => f.endsWith('.md') || f.startsWith('LICENSE')).sort(),
  'Dockerfile',
  'ui/app/index.html',
  'ui/app/vite.config.ts',
  ...walk('rules', ['.toml']),
  ...walk('assets', ['.svg', '.txt', '.md', '.json']),
  ...walk('docs', ['.md', '.json', '.toml']),
  ...walk('deploy', ['.yml', '.yaml', '.toml', '.sh', '.py', '.container']),
  ...walk('cartridges', ['.toml', '.md']),
  ...walk('skills', ['.md']),
  ...walk('.statera/notes', ['.md']),
  ...walk('.github', ['.yml', '.yaml', '.md']),
  ...walk('specifications', ['.toml', '.md']),
  ...walk('hooks', ['']),
  ...walk('eval', ['.md', '.txt', '.json']),
  ...walk('.unslop-anything', ['.md', '.json']),
  ...walk('scripts', ['.mjs', '.js', '.sh']),
  ...walk('ui/app/tests', ['.ts', '.tsx', '.mjs', '.js']),
];

const INTERNAL_TOOL_SCRIPTS = walk('scripts', ['.py']);
const PACKAGE_MANIFEST_FILES = [
  'Cargo.toml',
  'ui/app/package.json',
  'ui/rune/Cargo.toml',
  ...walk('crates', ['Cargo.toml']),
];
const PROOF_LEAN_FILES = walk('proof', ['.lean']);
const TEST_RUST_FILES = [
  ...walk('crates', ['.rs']).filter((rel) => rel.includes('/tests/') || rel.endsWith('/tests.rs') || rel.endsWith('/build.rs')),
  ...walk('ui/rune/tests', ['.rs']),
];
const USER_FACING_RUST_FILES = [
  ...walk('ui/rune/src', ['.rs']),
  ...walk('crates/statera-core/src', ['.rs']),
  ...walk('crates/statera-store/src', ['.rs']),
  ...walk('crates/statera-cli/src', ['.rs']),
  ...walk('crates/statera-pqc/src', ['.rs']),
].filter((rel) => !rel.endsWith('/tests.rs') && !rel.includes('/tests/'));

const findings = [];
const allUiFiles = walk('ui/app/src', ['.ts', '.tsx', '.css']).map((rel) => path.join(REPO_ROOT, rel));

// 1. UI source honesty scan — ZERO file allowlist, ZERO comment/import/header exemptions.
for (const file of allUiFiles) {
  const rel = path.relative(SRC_ROOT, file).replace(/\\/g, '/');
  for (const rule of PRIVATE_AND_COMPETITOR_RULES) {
    if (rule.re.test(rel)) findings.push(`ui/${rel}:0 [${rule.name} (filename)] ${rel}`);
  }
  const lines = fs.readFileSync(file, 'utf8').split('\n');
  lines.forEach((line, idx) => {
    const trimmed = line.trim();
    if (!trimmed) return;
    for (const rule of [...UI_ONLY_FORBIDDEN, ...PRIVATE_AND_COMPETITOR_RULES, ...JARGON_RULES]) {
      if (rule.re.test(line)) {
        findings.push(`ui/${rel}:${idx + 1} [${rule.name}] ${trimmed.slice(0, 120)}`);
      }
    }
  });
}

// 1b. Formal proof (.lean), internal scripts (.py) & integration test (.rs) purity scan.
for (const rel of [...PROOF_LEAN_FILES, ...INTERNAL_TOOL_SCRIPTS, ...TEST_RUST_FILES]) {
  for (const rule of PRIVATE_AND_COMPETITOR_RULES) {
    if (rule.re.test(rel)) findings.push(`${rel}:0 [${rule.name} (filename)] ${rel}`);
  }
  const full = path.join(REPO_ROOT, rel);
  if (!fs.existsSync(full)) continue;
  fs.readFileSync(full, 'utf8').split('\n').forEach((line, idx) => {
    const trimmed = line.trim();
    if (!trimmed) return;
    for (const rule of PRIVATE_AND_COMPETITOR_RULES) {
      if (rule.re.test(line)) findings.push(`${rel}:${idx + 1} [${rule.name}] ${trimmed.slice(0, 120)}`);
    }
  });
}

// 2. Public text/docs/deploy/cartridges/skills/notes/workflows/specs scan — ZERO exemptions.
for (const rel of PUBLIC_TEXT_FILES) {
  for (const rule of PRIVATE_AND_COMPETITOR_RULES) {
    if (rule.re.test(rel)) findings.push(`${rel}:0 [${rule.name} (filename)] ${rel}`);
  }
  const full = path.join(REPO_ROOT, rel);
  if (!fs.existsSync(full) || !fs.statSync(full).isFile()) continue;
  fs.readFileSync(full, 'utf8').split('\n').forEach((line, idx) => {
    const trimmed = line.trim();
    if (!trimmed) return;
    for (const rule of [...PRIVATE_AND_COMPETITOR_RULES, ...JARGON_RULES]) {
      if (rule.re.test(line)) findings.push(`${rel}:${idx + 1} [${rule.name}] ${trimmed.slice(0, 120)}`);
    }
  });
}

// 2b. Package manifests — check private/owner/competitor purity.
for (const rel of PACKAGE_MANIFEST_FILES) {
  const full = path.join(REPO_ROOT, rel);
  if (!fs.existsSync(full)) continue;
  fs.readFileSync(full, 'utf8').split('\n').forEach((line, idx) => {
    const trimmed = line.trim();
    if (!trimmed) return;
    for (const rule of PRIVATE_AND_COMPETITOR_RULES) {
      if (rule.re.test(line)) findings.push(`${rel}:${idx + 1} [${rule.name}] ${trimmed.slice(0, 120)}`);
    }
  });
}

// 3. User-facing Rust scan (ALL 5 crates, FULL files including #[cfg(test)], filenames, identifiers, SQL & #[doc]).
for (const rel of [...new Set(USER_FACING_RUST_FILES)]) {
  for (const rule of PRIVATE_AND_COMPETITOR_RULES) {
    if (rule.re.test(rel)) findings.push(`${rel}:0 [${rule.name} (filename)] ${rel}`);
  }
  const full = path.join(REPO_ROOT, rel);
  if (!fs.existsSync(full)) continue;
  const text = fs.readFileSync(full, 'utf8');
  const testIdx = text.search(/^\s*#\[cfg\(test\)\]/m);
  const prodText = testIdx === -1 ? text : text.slice(0, testIdx);
  for (const dm of prodText.matchAll(RUST_BACKEND_ATTESTATION_DEFAULT_TRUE_RE)) {
    const lineNum = prodText.slice(0, dm.index).split('\n').length;
    findings.push(`${rel}:${lineNum} [backend default_true attestation] '${dm[1]}' must default to false (#[serde(default)])`);
  }
  text.split('\n').forEach((line, idx) => {
    if (!line.trim()) return;
    for (const rule of PRIVATE_AND_COMPETITOR_RULES) {
      if (rule.re.test(line)) findings.push(`${rel}:${idx + 1} [${rule.name}] ${line.trim().slice(0, 120)}`);
    }
  });
  const isCliHelpFile = rel === 'crates/statera-cli/src/cli/args.rs' || /#\[(?:command|arg|clap)\b/.test(text);
  const isUserSurfaceRust = rel.startsWith('crates/statera-cli/src/') || rel.startsWith('ui/rune/src/');
  for (const { line, value, isSerde, isHelp, isErrorAttr, isComment } of extractRustStringsAndHelp(text, isCliHelpFile)) {
    if (!value.trim()) continue;
    if (!isComment && RUST_SQL_STATEMENT_RE.test(value)) {
      for (const sm of value.matchAll(/'((?:''|[^']){3,})'/g)) {
        const sqlLit = sm[1].replace(/''/g, "'");
        for (const rule of JARGON_RULES) {
          if (rule.re.test(sqlLit)) findings.push(`${rel}:${line} [${rule.name} (SQL literal)] ${sqlLit.slice(0, 120)}`);
        }
      }
      continue;
    }
    if (isComment && !isHelp) continue;
    const trimmedClean = value.trim();
    const isSingleTokenJargon = isUserSurfaceRust && !/\s/.test(trimmedClean) && /^(?:ML-DSA(?:-65)?|ML-KEM(?:-1024)?|X25519MLKEM768|PQC|DenyInvalidPqcSig|Cedar|CedarDenied|Lean4?|sorryAx|FTS5|AgentGate|Fail-Closed|Ring-[0-3]|ml_dsa_65_verified)$/i.test(trimmedClean);
    const isUserFacingText = Boolean(isHelp || isSerde || isErrorAttr || /\s/.test(trimmedClean) || /^x-statera-/i.test(trimmedClean) || isSingleTokenJargon);
    if (isUserFacingText) {
      for (const rule of JARGON_RULES) {
        if (rule.re.test(value)) findings.push(`${rel}:${line} [${rule.name}] ${value.replace(/\s+/g, ' ').slice(0, 120)}`);
      }
    }
  }
}

// 4. TSX `<select>`, `<dialog>`, and attestation consent checks
for (const file of allUiFiles) {
  if (!file.endsWith('.tsx')) continue;
  const rel = path.relative(SRC_ROOT, file).replace(/\\/g, '/');
  const text = fs.readFileSync(file, 'utf8');
  checkDialogAccessibility(rel, text, findings);
  const stateInits = new Map();
  for (const m of text.matchAll(/const\s+\[([a-zA-Z0-9_]+),\s*set[A-Z][a-zA-Z0-9_]*\]\s*=\s*useState(?:<[^>]+>)?\(\s*(['"])([^'"]+)\2\s*\)/g)) {
    stateInits.set(m[1], m[3]);
  }
  const constArrays = new Map();
  for (const am of text.matchAll(/const\s+([A-Z_][A-Z0-9_]*|[a-zA-Z0-9_]+)\s*=\s*\[([^\]]+)\]/g)) {
    const vals = [...am[2].matchAll(/(['"])([^'"]+)\1/g)].map((x) => x[2]);
    if (vals.length > 0) constArrays.set(am[1], new Set(vals));
  }
  for (const { lineNum, openTag, body, prefix } of extractSelectElements(text)) {
    const hasAria = /\baria-label(?:ledby)?\s*=/.test(openTag);
    const idMatch = openTag.match(/\bid\s*=\s*["']([^"']+)["']/);
    const hasHtmlFor = Boolean(idMatch && new RegExp(`htmlFor\\s*=\\s*["']${idMatch[1]}["']`).test(text));
    const wrappedInLabel = prefix.lastIndexOf('<label') !== -1 && prefix.lastIndexOf('<label') > prefix.lastIndexOf('</label>');
    if (!hasAria && !hasHtmlFor && !wrappedInLabel) {
      findings.push(`ui/${rel}:${lineNum} [a11y] <select> missing accessible label (aria-label / htmlFor / enclosing <label>)`);
    }
    const vm = openTag.match(/\bvalue=\{([a-zA-Z0-9_]+)\}/);
    if (!vm || !stateInits.has(vm[1])) continue;
    const varName = vm[1];
    const initVal = stateInits.get(varName);
    const optVals = new Set();
    for (const om of body.matchAll(/<option\b[^>]*value=(?:"([^"]*)"|'([^']*)'|\{'([^']*)'\})/g)) {
      optVals.add(om[1] ?? om[2] ?? om[3]);
    }
    if (body.includes('.map(')) {
      const mapMatch = body.match(/([a-zA-Z0-9_]+)\.map\(/);
      if (mapMatch && constArrays.has(mapMatch[1])) {
        if (!constArrays.get(mapMatch[1]).has(initVal) && !optVals.has(initVal)) {
          findings.push(`ui/${rel}:${lineNum} [select-mismatch] useState('${initVal}') for '${varName}' not in mapped const array '${mapMatch[1]}'`);
        }
      } else if (initVal !== '' && !optVals.has(initVal)) {
        const inlineExpr = body.split('.map(')[0] ?? '';
        const inInlineStaticArray = inlineExpr.includes(`'${initVal}'`) || inlineExpr.includes(`"${initVal}"`) || (/^\d+$/.test(initVal) && new RegExp(`(?:\\[|,\\s*)${initVal}(?:\\s*,|\\s*\\])`).test(inlineExpr));
        if (!inInlineStaticArray) {
          const setterRe = new RegExp(`useEffect\\s*\\([\\s\\S]{0,600}\\bset${varName[0].toUpperCase()}${varName.slice(1)}\\s*\\(`);
          if (!setterRe.test(text)) {
            findings.push(`ui/${rel}:${lineNum} [dynamic-select-sync] dynamic <select> state '${varName}' initializes to '${initVal}' without a synchronizing useEffect`);
          }
        }
      }
      continue;
    }
    if (optVals.size > 0 && !optVals.has(initVal)) {
      findings.push(`ui/${rel}:${lineNum} [select-mismatch] useState('${initVal}') for '${varName}' not in static <option> set [${[...optVals].join(', ')}]`);
    }
  }
  text.split('\n').forEach((line, idx) => {
    const trimmed = line.trim();
    if (trimmed.startsWith('//') || trimmed.startsWith('/*') || trimmed.startsWith('*')) return;
    const m = line.match(/const\s+\[([a-zA-Z0-9_]+),\s*set[A-Z][a-zA-Z0-9_]*\]\s*=\s*useState(?:<[^>]+>)?\(\s*true\s*\)/);
    if (m && /(?:verified|signed|ready|idempotent|certified|permitted|dsgvo|consent|dedDoc|relLean|proof|p2p|masks|privateReady|safetyBriefing|schemaReversible)/i.test(m[1])) {
      findings.push(`ui/${rel}:${idx + 1} [pre-ticked attestation] '${m[1]}' must default to useState(false)`);
    }
    const pm = line.match(ATTESTATION_PAYLOAD_RE);
    if (pm) findings.push(`ui/${rel}:${idx + 1} [hardcoded attestation] '${pm[1]}: true' must come from explicit unchecked user consent state`);
  });
}

// 5. Structural vertical-purity & locale checks
const docsView = fs.readFileSync(path.join(SRC_ROOT, 'views/DocumentsView.tsx'), 'utf8');
if (/GOBD_FOLDERS\.map\(/.test(docsView)) findings.push('views/DocumentsView.tsx [vertical-purity] Must map visibleFolders instead of GOBD_FOLDERS');
const mktView = fs.readFileSync(path.join(SRC_ROOT, 'views/MarketingView.tsx'), 'utf8');
if (/defaultPreset=\{[^}]*'generic'/.test(mktView)) findings.push("views/MarketingView.tsx [vertical-purity] defaultPreset must use 'general'");
const wfTab = fs.readFileSync(path.join(SRC_ROOT, 'views/marketing/WorkflowsTab.tsx'), 'utf8');
if (!wfTab.includes('value="contact_enquiry"')) findings.push('views/marketing/WorkflowsTab.tsx [vertical-purity] Missing <option value="contact_enquiry">');
const v4Panel = fs.readFileSync(path.join(SRC_ROOT, 'components/V4CapabilitiesPanel.tsx'), 'utf8');
if (!v4Panel.includes('value="contact_created"')) findings.push('components/V4CapabilitiesPanel.tsx [vertical-purity] Missing <option value="contact_created">');
const topBar = fs.readFileSync(path.join(SRC_ROOT, 'components/TopBarControls.tsx'), 'utf8');
if (/SUPPORTED_LOCALES\.filter\(/.test(topBar)) findings.push('components/TopBarControls.tsx [i18n-purity] Must expose all SUPPORTED_LOCALES');

// 6. CSS custom property definition check
const mainTsx = fs.readFileSync(path.join(SRC_ROOT, 'main.tsx'), 'utf8');
const activeCssFiles = [];
for (const m of mainTsx.matchAll(/import\s+['"](\.\/styles\/[^'"]+\.css)['"]/g)) {
  const full = path.resolve(SRC_ROOT, m[1]);
  if (fs.existsSync(full)) activeCssFiles.push(full);
}
const definedVars = new Set();
for (const file of activeCssFiles) {
  for (const m of fs.readFileSync(file, 'utf8').matchAll(/(--[a-zA-Z0-9_-]+)\s*:/g)) definedVars.add(m[1]);
}
for (const file of allUiFiles) {
  const rel = path.relative(SRC_ROOT, file).replace(/\\/g, '/');
  fs.readFileSync(file, 'utf8').split('\n').forEach((line, idx) => {
    for (const m of line.matchAll(/var\(\s*(--[a-zA-Z0-9_-]+)(?:\s*,[^)]*)?\)/g)) {
      if (!definedVars.has(m[1])) findings.push(`ui/${rel}:${idx + 1} [undefined CSS var] ${m[1]}`);
    }
  });
}

// 7. RTL Logical CSS & Icon-Button/Input Accessibility Gates
for (const file of allUiFiles) {
  const rel = path.relative(SRC_ROOT, file).replace(/\\/g, '/');
  const text = fs.readFileSync(file, 'utf8');
  text.split('\n').forEach((line, idx) => {
    const trimmed = line.trim();
    if (!trimmed || trimmed.startsWith('//') || trimmed.startsWith('/*') || trimmed.startsWith('*')) return;
    if (RTL_PHYSICAL_CSS_RE.test(line)) {
      findings.push(`ui/${rel}:${idx + 1} [rtl-physical-css] use logical CSS (insetInlineStart/End, marginInline*, paddingInline*, borderInline*, textAlign: 'start'|'end'): ${trimmed.slice(0, 110)}`);
    }
  });
  if (!file.endsWith('.tsx')) continue;
  let bpos = 0;
  while (true) {
    const start = text.indexOf('<button', bpos);
    if (start === -1) break;
    if (start + 7 < text.length && /[a-zA-Z0-9_]/.test(text[start + 7])) { bpos = start + 7; continue; }
    const tagEnd = scanOpenTagEnd(text, start + 7);
    if (tagEnd === -1) break;
    const openTag = text.slice(start, tagEnd + 1);
    const isSelfClosing = openTag.endsWith('/>');
    const close = isSelfClosing ? tagEnd : text.indexOf('</button>', tagEnd + 1);
    if (close === -1) break;
    const body = isSelfClosing ? '' : text.slice(tagEnd + 1, close);
    bpos = isSelfClosing ? tagEnd + 1 : close + 9;
    if (!/\btype\s*=\s*(?:"(?:button|submit|reset)"|'(?:button|submit|reset)'|\{[^}]+\})/.test(openTag)) {
      findings.push(`ui/${rel}:${text.slice(0, start).split('\n').length} [a11y] <button> missing explicit type="button"|"submit"|"reset"`);
    }
    if (/\baria-label(?:ledby)?\s*=\s*(?:"[^"\s][^"]*"|'[^'\s][^']*'|\{[^}]+\})/.test(openTag)) continue;
    const stripped = body
      .replace(/\{\/\*[\s\S]*?\*\/\}/g, '')
      .replace(/<[A-Z][A-Za-z0-9_]*\b[^>]*\/?>/g, '')
      .replace(/<\/?[a-z][a-z0-9-]*\b[^>]*>/g, '')
      .replace(/\{([^{}]*)\?([^{}]*):([^{}]*)\}/g, (_m, _c, b1, b2) => `${b1.replace(/<\/?>/g, '').trim()} ${b2.replace(/<\/?>/g, '').trim()}`.trim())
      .replace(/\{[^{}]*&&\s*\}/g, '')
      .replace(/&(?:times|nbsp|mdash|ndash|hellip|larr|rarr|uarr|darr|#\d+|#x[0-9a-f]+);/gi, '')
      .trim();
    if (!stripped || /^[\W_]+$/.test(stripped)) {
      findings.push(`ui/${rel}:${text.slice(0, start).split('\n').length} [a11y] icon-only <button> missing aria-label`);
    }
  }
  for (const tag of ['<input', '<textarea']) {
    let ipos = 0;
    while (true) {
      const start = text.indexOf(tag, ipos);
      if (start === -1) break;
      const nxt = start + tag.length;
      if (nxt < text.length && /[a-zA-Z0-9_]/.test(text[nxt])) { ipos = nxt; continue; }
      const tagEnd = scanOpenTagEnd(text, nxt);
      if (tagEnd === -1) break;
      const openTag = text.slice(start, tagEnd + 1);
      ipos = tagEnd + 1;
      if (/\btype\s*=\s*["']hidden["']/.test(openTag)) continue;
      const hasAria = /\baria-label(?:ledby)?\s*=/.test(openTag);
      const idStatic = openTag.match(/\bid\s*=\s*["']([^"']+)["']/);
      const idExpr = openTag.match(/\bid\s*=\s*\{([^}]+)\}/);
      const hasFor = Boolean(
        (idStatic && new RegExp(`htmlFor\\s*=\\s*["']${idStatic[1].replace(/[.*+?^${}()|[\]\\]/g, '\\$&')}["']`).test(text))
        || (idExpr && text.includes(`htmlFor={${idExpr[1]}}`))
      );
      const prefix = text.slice(Math.max(0, start - 500), start);
      const wrapped = prefix.lastIndexOf('<label') !== -1 && prefix.lastIndexOf('<label') > prefix.lastIndexOf('</label>');
      if (!hasAria && !hasFor && !wrapped) {
        findings.push(`ui/${rel}:${text.slice(0, start).split('\n').length} [a11y] ${tag.slice(1)} missing accessible label (aria-label / htmlFor / enclosing <label>)`);
      }
    }
  }
}

if (findings.length > 0) {
  console.error(`UI & REPO HONESTY CHECK FAILED (${findings.length} violation(s)):`);
  for (const f of findings) console.error('  -', f);
  process.exit(1);
}

console.log(
  `UI & REPO HONESTY CHECK PASS: 0 violations across ${allUiFiles.length} UI files + ${PUBLIC_TEXT_FILES.length} public docs/deploy/cartridges/skills/notes/workflows/specs + ${USER_FACING_RUST_FILES.length} Rust source files (${definedVars.size} CSS tokens verified; zero file allowlists).`
);
