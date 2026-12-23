/**
 * Shared rule tables, file walkers, and AST/string extractors for Statera's
 * strict no-allowlist UI, API, CLI, MCP, Catalog, Docs, Packaging & CSS Honesty CI Gate.
 */
import fs from 'node:fs';
import path from 'node:path';

export const PRIVATE_AND_COMPETITOR_RULES = [
  { name: 'local absolute home path leak', re: /\/home\/[a-z][a-z0-9_-]{2,}\//i },
  { name: 'private tailnet domain leak', re: /\btail[0-9a-f]{5,}\.ts\.net\b/i },
  { name: 'internal note leak (Mini-Note)', re: /mini[-_ ]?notes?/i },
  { name: 'internal flag leak (--lean-passed)', re: /--lean-passed/ },
  { name: 'competitor mention (Odoo)', re: /odoo/i },
  { name: 'competitor mention (GoHighLevel)', re: /gohighlevel|highlevel/i },
  { name: 'competitor mention (Starlight)', re: /starlight/i },
  { name: 'competitor mention (Zendesk)', re: /zendesk/i },
  { name: 'competitor mention (Intercom)', re: /intercom(?!pany)/i },
  { name: 'competitor mention (Parsec)', re: /parsec/i },
  { name: 'competitor mention (TeamViewer/AnyDesk)', re: /teamviewer|anydesk/i },
  { name: 'competitor mention (Postiz)', re: /postiz/i },
  { name: 'competitor mention (Zenchef)', re: /zenchef/i },
  { name: 'hardcoded demo venue (Seeblick/Pavillon/Palais)', re: /seeblick|pavillon|\bpalais\b/i },
  { name: 'competitor mention (GHL)', re: /\bGHL\b|[a-z]Ghl\b|Ghl[A-Z_]|ghl_|_ghl|import-ghl/ },
  { name: 'unfilled org placeholder (<your-org>)', re: /<your-org>/i },
];

export const UI_ONLY_FORBIDDEN = [
  { name: 'broken CSS var(--text-muted)', re: /var\(--text-muted\)/ },
  { name: 'raw crypto file extension in UI (.pqenc/.pqkey)', re: /\.(?:pqenc|pqkey)\b/i },
  { name: 'raw hash algorithm jargon in UI (SHA3-256/SHA-256/SHA3)', re: /\bSHA3?-256\b|\bSHA3\b/ },
];

export const JARGON_RULES = [
  { name: 'ML-DSA jargon', re: /ml-dsa|ml_dsa_65_links/i },
  { name: 'ML-KEM jargon', re: /ML-KEM|X25519MLKEM768|ml_kem_1024/i },
  { name: 'PQC / post-quantum jargon', re: /\bPQC\b|(?<![a-z])Pqc(?=[A-Z]|$)|post-quantum|Post-Quantum|POST-QUANTUM|age1pq1|pqvault|PQ\s+(?:vault|backup|seal|key)|PQ-sealed|statera-pqc|\.(?:pqenc|pqkey)\b/i },
  { name: 'Lean / sorryAx jargon', re: /\bLean\s*4?\b|sorryAx|\.lean\b/ },
  { name: 'internal verifier/policy token leak', re: /\b(?:lean_oracle|cedar_lean4?|pqc_admitted)\b/i },
  { name: 'Cedar jargon', re: /\bCedar\b|CedarDenied/ },
  { name: 'Ring-0/1/2/3 jargon', re: /Ring(?:[- ][0-3]\b|\s+\$\{|\s+\{)/ },
  { name: 'FTS5 / Zero Qdrant jargon', re: /\bFTS5\b|Zero Qdrant/ },
  { name: 'AgentGate internal jargon', re: /\bAgentGate\b/ },
  { name: 'Fail-Closed jargon', re: /Fail-Closed/i },
];

export const RUST_SQL_STATEMENT_RE = /^\s*(?:SELECT\b[\s\S]*\bFROM\b|INSERT\s+(?:OR\s+\w+\s+)?INTO\b|UPDATE\s+[a-z_][a-z0-9_]*\s+SET\b|DELETE\s+FROM\b|CREATE\s+(?:UNIQUE\s+)?(?:TABLE|INDEX|TRIGGER|VIEW)\b|ALTER\s+TABLE\b|PRAGMA\s+[a-z_]+|WITH\s+[a-z_][a-z0-9_]*\s+AS\s*\()/i;

export const RUST_BACKEND_ATTESTATION_DEFAULT_TRUE_RE = /#\[serde\(default\s*=\s*"def(?:ault)?_true"\)\]\s*(?:\r?\n\s*)?pub\s+(local_only_enforced|pos_vlan_isolated|camera_vlan_isolated|ap_client_isolation|guest_ipv6_disabled|dns_piracy_shield|midnight_hmac_anon_rollup|vlm_verify_enabled|tamper_detect_enabled|dsgvo_purge_watchdog_enabled|mic_disabled_verified|p2p_uid_disabled|firmware_privacy_masks_verified|dsgvo_signage_l1_ok|dsgvo_vvt_ok|safety_briefing_ok|private_share_ready|schema_reversible|pre_backup_verified|dsgvo_consent|human_reviewed|has_helpline_box|consent_ok|idempotent|snapshot_ready|lean_passed|signed_ml_dsa_65|lean_verified)\b/g;

export const ATTESTATION_PAYLOAD_RE = /\b(safety_briefing_ok|private_share_ready|schema_reversible|pre_backup_verified|dsgvo_consent_ok|dsgvo_consent|human_reviewed|has_helpline_box|consent_ok|idempotent|snapshot_ready|local_only_enforced|pos_vlan_isolated|camera_vlan_isolated|ap_client_isolation|guest_ipv6_disabled|dns_piracy_shield|vlm_verify_enabled|tamper_detect_enabled|dsgvo_purge_watchdog_enabled|mic_disabled_verified|p2p_uid_disabled|firmware_privacy_masks_verified|dsgvo_signage_l1_ok|dsgvo_vvt_ok|lean_passed|signed_ml_dsa_65|lean_verified)\s*:\s*true\b/;

export const RTL_PHYSICAL_CSS_RE = /\b(?:marginLeft|marginRight|paddingLeft|paddingRight|borderLeft|borderRight|borderLeftColor|borderRightColor|borderLeftWidth|borderRightWidth|borderLeftStyle|borderRightStyle|borderTopLeftRadius|borderTopRightRadius|borderBottomLeftRadius|borderBottomRightRadius|scrollMarginLeft|scrollMarginRight)\b|textAlign\s*:\s*['"](?:left|right)['"]|transformOrigin\s*:\s*['"][^'"]*\b(?:left|right)\b|transform-origin\s*:[^;\n]*\b(?:left|right)\b|\b(?:float|clear)\s*:\s*['"]?(?:left|right)\b|\bdirection\s*:\s*['"]?ltr\b|\b(?:margin|padding|border|scroll-margin)-(?:left|right)(?:-(?:color|width|style))?\s*:|\bborder-(?:top|bottom)-(?:left|right)-radius\s*:|\btext-align\s*:\s*(?:left|right)\b|(?:position:\s*'(?:sticky|absolute|fixed)',\s*|[{\s,])(?:left|right)\s*:\s*(?:-?\d+(?:px|rem|em|%)?|['"`][^'"`]+['"`]|Math\.|calc\(|var\()/;

export function walkRecursive(repoRoot, relDir, exts, out = []) {
  const fullDir = path.join(repoRoot, relDir);
  if (!fs.existsSync(fullDir)) return out;
  for (const entry of fs.readdirSync(fullDir, { withFileTypes: true })) {
    const childRel = path.join(relDir, entry.name).replace(/\\/g, '/');
    if (entry.isDirectory()) {
      if (['node_modules', 'target', 'dist', '.git', '.lake'].includes(entry.name)) continue;
      walkRecursive(repoRoot, childRel, exts, out);
    } else if (exts.some((ext) => entry.name.endsWith(ext))) {
      out.push(childRel);
    }
  }
  return out.sort();
}

export function extractRustStringsAndHelp(source, includeClapHelp) {
  const src = source;
  const results = [];
  let i = 0;
  let line = 1;
  const n = src.length;
  while (i < n) {
    const ch = src[i];
    if (ch === '\n') { line++; i++; continue; }
    if (ch === '/' && src[i + 1] === '/') {
      const startLine = line;
      const isDoc = (src[i + 2] === '/' && src[i + 3] !== '/') || src[i + 2] === '!';
      const start = i + (isDoc ? 3 : 2);
      while (i < n && src[i] !== '\n') i++;
      const val = src.slice(start, i).trim();
      if (val) results.push({ line: startLine, value: val, isHelp: includeClapHelp && isDoc, isComment: true });
      continue;
    }
    if (ch === '/' && src[i + 1] === '*') {
      const startLine = line;
      const start = i + 2;
      i += 2;
      while (i < n && !(src[i] === '*' && src[i + 1] === '/')) {
        if (src[i] === '\n') line++;
        i++;
      }
      const val = src.slice(start, i).trim();
      if (val) results.push({ line: startLine, value: val, isComment: true });
      i += 2;
      continue;
    }
    if (ch === '#' && (src[i + 1] === '[' || (src[i + 1] === '!' && src[i + 2] === '['))) {
      const attrStart = i;
      const attrLine = line;
      let depth = 0;
      while (i < n) {
        if (src[i] === '\n') line++;
        else if (src[i] === '[') depth++;
        else if (src[i] === ']') { depth--; if (depth === 0) { i++; break; } }
        else if (src[i] === '"') {
          i++;
          while (i < n && src[i] !== '"') {
            if (src[i] === '\\') i++;
            if (src[i] === '\n') line++;
            i++;
          }
        }
        i++;
      }
      const attrText = src.slice(attrStart, i);
      if (includeClapHelp && /^#!?\[(?:arg|command|clap)\b/.test(attrText)) {
        for (const m of attrText.matchAll(/(?:about|long_about|help|name)\s*=\s*"([^"]+)"/g)) {
          results.push({ line: attrLine, value: m[1], isHelp: true });
        }
      }
      if (/^#\[serde\b/.test(attrText)) {
        for (const m of attrText.matchAll(/(?:rename|alias)\s*=\s*"([^"]+)"/g)) {
          results.push({ line: attrLine, value: m[1], isSerde: true });
        }
      }
      if (/^#\[error\b/.test(attrText)) {
        for (const m of attrText.matchAll(/"([^"]+)"/g)) {
          results.push({ line: attrLine, value: m[1], isErrorAttr: true });
        }
      }
      if (/^#!?\[doc\b/.test(attrText)) {
        for (const m of attrText.matchAll(/doc\s*=\s*"([^"]+)"/g)) {
          results.push({ line: attrLine, value: m[1], isHelp: includeClapHelp, isComment: !includeClapHelp });
        }
      }
      if (/^#!?\[(?:expect|allow|warn|deny|deprecated)\b/.test(attrText)) {
        for (const m of attrText.matchAll(/(?:reason|note)\s*=\s*"([^"]+)"/g)) {
          results.push({ line: attrLine, value: m[1], isComment: true });
        }
      }
      continue;
    }
    if ((ch === 'r' || (ch === 'b' && src[i + 1] === 'r')) && (src[i + 1] === '#' || src[i + 1] === '"' || (ch === 'b' && (src[i + 2] === '#' || src[i + 2] === '"')))) {
      const startLine = line;
      let j = ch === 'b' ? i + 2 : i + 1;
      let hashes = 0;
      while (j < n && src[j] === '#') { hashes++; j++; }
      if (src[j] === '"') {
        j++;
        const start = j;
        const closeSeq = '"' + '#'.repeat(hashes);
        const end = src.indexOf(closeSeq, j);
        if (end !== -1) {
          const val = src.slice(start, end);
          for (let k = start; k < end; k++) if (src[k] === '\n') line++;
          results.push({ line: startLine, value: val });
          i = end + closeSeq.length;
          continue;
        }
      }
    }
    if (ch === '"') {
      const startLine = line;
      i++;
      let val = '';
      while (i < n && src[i] !== '"') {
        if (src[i] === '\\' && i + 1 < n) {
          if (src[i + 1] === '\n') line++;
          val += src[i] + src[i + 1];
          i += 2;
          continue;
        }
        if (src[i] === '\n') line++;
        val += src[i];
        i++;
      }
      i++;
      results.push({ line: startLine, value: val });
      continue;
    }
    if (ch === '\'' && i + 2 < n && (src[i + 1] === '\\' || src[i + 2] === '\'')) {
      i += src[i + 1] === '\\' ? 4 : 3;
      continue;
    }
    i++;
  }
  return results;
}

export function scanOpenTagEnd(src, startIdx) {
  let i = startIdx;
  let depth = 0;
  let inStr = null;
  while (i < src.length) {
    const ch = src[i];
    if (inStr) {
      if (ch === '\\') { i += 2; continue; }
      if (ch === inStr) inStr = null;
    } else {
      if (ch === '"' || ch === "'" || ch === '`') inStr = ch;
      else if (ch === '{') depth++;
      else if (ch === '}') depth = Math.max(0, depth - 1);
      else if (ch === '>' && depth === 0) return i;
    }
    i++;
  }
  return -1;
}

export function extractSelectElements(src) {
  const out = [];
  let pos = 0;
  while (true) {
    const start = src.indexOf('<select', pos);
    if (start === -1) break;
    const lineNum = src.slice(0, start).split('\n').length;
    const tagEnd = scanOpenTagEnd(src, start + 7);
    if (tagEnd === -1) break;
    const openTag = src.slice(start, tagEnd + 1);
    const closeIdx = src.indexOf('</select>', tagEnd + 1);
    if (closeIdx === -1) break;
    const prefix = src.slice(Math.max(0, start - 320), start);
    out.push({ lineNum, openTag, body: src.slice(tagEnd + 1, closeIdx), prefix });
    pos = closeIdx + 9;
  }
  return out;
}

export function checkDialogAccessibility(rel, text, findings) {
  const roleRe = /role\s*=\s*["'](?:alert)?dialog["']/g;
  let hasModalDialog = false;
  for (const m of text.matchAll(roleRe)) {
    const idx = m.index ?? 0;
    if (m[0].includes('"dialog"') || m[0].includes("'dialog'")) hasModalDialog = true;
    const tagStart = text.lastIndexOf('<', idx);
    if (tagStart === -1) continue;
    const tagEnd = scanOpenTagEnd(text, tagStart + 1);
    if (tagEnd === -1) continue;
    const openTag = text.slice(tagStart, tagEnd + 1);
    if (!/\baria-label(?:ledby)?\s*=/.test(openTag)) {
      const lineNum = text.slice(0, tagStart).split('\n').length;
      findings.push(`ui/${rel}:${lineNum} [a11y] dialog/alertdialog missing aria-label or aria-labelledby`);
    }
  }
  if (hasModalDialog && !/\buseEscapeKey\b|['"]Escape['"]/.test(text)) {
    findings.push(`ui/${rel}:1 [a11y] role="dialog" must dismiss on Escape (use useEscapeKey)`);
  }
}
