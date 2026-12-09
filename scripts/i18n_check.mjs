#!/usr/bin/env node
/**
 * CI i18n parity checker (`Phase 2 Exit Gate 2`, `D23`):
 * Verifies every locale pack (`de.ts`, `hi.ts`, `ar.ts`) contains 100% of keys
 * defined in `en.ts`, zero extra/unknown keys, zero empty values, and exact
 * `{placeholder}` interpolation parity. Exits 0 on pass, 1 on any violation.
 */
import fs from 'node:fs';
import path from 'node:path';

const i18nDir = path.resolve(path.dirname(new URL(import.meta.url).pathname), '../ui/app/src/i18n');

function extractEntries(filePath) {
  const src = fs.readFileSync(filePath, 'utf8');
  const map = new Map();
  const re = /'([^']+)':\s*'([^']*)'/g;
  let m;
  while ((m = re.exec(src)) !== null) {
    map.set(m[1], m[2]);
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

if (errors.length > 0) {
  for (const e of errors) console.error('FAIL:', e);
  process.exit(1);
}

console.log(`i18n_check: PASS (${base.size} keys verified across en + ${locales.join(', ')}; 0 errors)`);
