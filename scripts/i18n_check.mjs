#!/usr/bin/env node
/**
 * CI i18n parity checker (`Phase 2 Exit Gate 2`, `D23`):
 * Properly lexes TS object literals (supporting single/double quotes and escaped quotes),
 * detects duplicate or malformed entries strictly, and verifies 100% key parity,
 * non-empty translations, and `{placeholder}` parity across `en.ts`, `de.ts`, `hi.ts`, `ar.ts`.
 */
import fs from 'node:fs';
import path from 'node:path';

const i18nDir = path.resolve(path.dirname(new URL(import.meta.url).pathname), '../ui/app/src/i18n');

function readJsString(src, startIdx) {
  const quote = src[startIdx];
  let i = startIdx + 1;
  let out = '';
  while (i < src.length) {
    const ch = src[i];
    if (ch === '\\') {
      if (i + 1 >= src.length) throw new Error(`Unterminated escape at offset ${i}`);
      const next = src[i + 1];
      if (next === 'n') out += '\n';
      else if (next === 't') out += '\t';
      else if (next === 'r') out += '\r';
      else out += next;
      i += 2;
      continue;
    }
    if (ch === quote) return { value: out, nextIdx: i + 1 };
    if (ch === '\n') throw new Error(`Unterminated string literal at offset ${startIdx}`);
    out += ch;
    i++;
  }
  throw new Error(`Unterminated string literal starting at offset ${startIdx}`);
}

function extractEntries(filePath) {
  const src = fs.readFileSync(filePath, 'utf8');
  const decl = src.match(/export\s+const\s+[A-Z0-9_]+[^=]*=\s*\{/);
  if (!decl || decl.index === undefined) {
    throw new Error(`${path.basename(filePath)}: missing exported messages object literal`);
  }
  const openBrace = decl.index + decl[0].length - 1;
  const closeBrace = src.lastIndexOf('}');
  if (closeBrace <= openBrace) {
    throw new Error(`${path.basename(filePath)}: missing closing object literal brace`);
  }
  const body = src.slice(openBrace + 1, closeBrace);
  const map = new Map();
  let i = 0;
  const skipWsAndComments = () => {
    while (i < body.length) {
      if (/\s/.test(body[i])) { i++; continue; }
      if (body[i] === '/' && body[i + 1] === '/') {
        while (i < body.length && body[i] !== '\n') i++;
        continue;
      }
      if (body[i] === '/' && body[i + 1] === '*') {
        i += 2;
        while (i < body.length && !(body[i] === '*' && body[i + 1] === '/')) i++;
        i += 2;
        continue;
      }
      break;
    }
  };

  while (i < body.length) {
    skipWsAndComments();
    if (i >= body.length) break;
    let key;
    if (body[i] === '\'' || body[i] === '"') {
      const res = readJsString(body, i);
      key = res.value;
      i = res.nextIdx;
    } else {
      throw new Error(`${path.basename(filePath)}: expected quoted key near "${body.slice(i, i + 30)}"`);
    }
    skipWsAndComments();
    if (body[i] !== ':') {
      throw new Error(`${path.basename(filePath)}: expected ':' after key '${key}'`);
    }
    i++;
    skipWsAndComments();
    if (body[i] !== '\'' && body[i] !== '"') {
      throw new Error(`${path.basename(filePath)}: expected quoted value for key '${key}'`);
    }
    const valRes = readJsString(body, i);
    i = valRes.nextIdx;
    if (map.has(key)) {
      throw new Error(`${path.basename(filePath)}: duplicate key '${key}'`);
    }
    map.set(key, valRes.value);
    skipWsAndComments();
    if (body[i] === ',') i++;
  }
  return map;
}

function placeholders(str) {
  return [...str.matchAll(/\{(\w+)\}/g)].map((m) => m[1]).sort().join(',');
}

const base = extractEntries(path.join(i18nDir, 'en.ts'));
if (base.size === 0) {
  console.error('FAIL: en.ts has 0 keys');
  process.exit(1);
}

const locales = ['de.ts', 'hi.ts', 'ar.ts'];
const errors = [];

// Verify SUPPORTED_LOCALES in index.ts matches the checked locale packs 1-to-1.
const idxSrc = fs.readFileSync(path.join(i18nDir, 'index.ts'), 'utf8');
const declaredCodes = [...idxSrc.matchAll(/code:\s*'([a-z]{2})'/g)].map((m) => m[1]).sort();
const expectedCodes = ['en', ...locales.map((f) => f.replace(/\.ts$/, ''))].sort();
if (declaredCodes.join(',') !== expectedCodes.join(',')) {
  errors.push(`index.ts SUPPORTED_LOCALES (${declaredCodes.join(',')}) != checked packs (${expectedCodes.join(',')})`);
}

for (const file of locales) {
  const pack = extractEntries(path.join(i18nDir, file));
  for (const [k, enVal] of base.entries()) {
    if (!pack.has(k)) {
      errors.push(`${file}: missing key '${k}'`);
      continue;
    }
    const locVal = pack.get(k);
    if (!locVal || !locVal.trim()) {
      errors.push(`${file}: empty translation for '${k}'`);
    }
    if (placeholders(enVal) !== placeholders(locVal)) {
      errors.push(`${file}: placeholder mismatch for '${k}' (en={${placeholders(enVal)}} vs ${file}={${placeholders(locVal)}})`);
    }
  }
  for (const k of pack.keys()) {
    if (!base.has(k)) {
      errors.push(`${file}: extra unknown key '${k}'`);
    }
  }
}

// Verify every static t(locale, 'key') call site across ui/app/src exists in en.ts.
const uiSrcRoot = path.resolve(i18nDir, '..');
function walkTs(dir) {
  const out = [];
  for (const ent of fs.readdirSync(dir, { withFileTypes: true })) {
    const full = path.join(dir, ent.name);
    if (ent.isDirectory()) out.push(...walkTs(full));
    else if (/\.(ts|tsx)$/.test(ent.name)) out.push(full);
  }
  return out;
}
let callSites = 0;
for (const file of walkTs(uiSrcRoot)) {
  const src = fs.readFileSync(file, 'utf8');
  for (const m of src.matchAll(/\bt\(\s*[^,]+,\s*(['"])([^'"]+)\1/g)) {
    callSites++;
    if (!base.has(m[2])) {
      errors.push(`${path.relative(uiSrcRoot, file)}: unknown i18n key '${m[2]}'`);
    }
  }
}

if (errors.length > 0) {
  for (const e of errors) console.error('FAIL:', e);
  process.exit(1);
}

console.log(`i18n_check: PASS (${base.size} keys verified across en + ${locales.join(', ')}; ${callSites} call sites checked; 0 errors)`);
