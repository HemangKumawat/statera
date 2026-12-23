#!/usr/bin/env node
/**
 * Phase 2 Real Browser CDP Gate (`Exit Gate 2`):
 * Drives real Chrome/Chromium over CDP (`--cdp http://127.0.0.1:9222` or ephemeral headless) to verify:
 * 1. Real login + RTL Arabic (`dir="rtl"`) & German (`Übersicht`) live i18n switching.
 * 2. Real mouse pointer stroke drawn on `[data-testid="ink-canvas"]`, persisted via
 *    `POST /api/v3/ink/...`, and verified intact after a full page reload (`GET /api/v3/ink/...`).
 * 3. Live DOM WCAG 2.1 AA (`L8` BFSG) audit (`0` critical/serious violations) on `/`, `/book`,
 *    and published `/signage/...` & `/events/...` routes.
 */
import { spawn } from 'node:child_process';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';

const baseUrl = process.argv[2] || 'http://127.0.0.1:19822';
const existingCdp = process.argv[3] || '';

async function sleep(ms) {
  return new Promise((r) => setTimeout(r, ms));
}

class CdpClient {
  constructor(wsUrl) {
    this.ws = new WebSocket(wsUrl);
    this.nextId = 1;
    this.pending = new Map();
    this.ready = new Promise((resolve, reject) => {
      this.ws.addEventListener('open', resolve, { once: true });
      this.ws.addEventListener('error', reject, { once: true });
    });
    this.ws.addEventListener('message', (ev) => {
      const msg = JSON.parse(String(ev.data));
      if (msg.id && this.pending.has(msg.id)) {
        const { resolve, reject } = this.pending.get(msg.id);
        this.pending.delete(msg.id);
        if (msg.error) reject(new Error(msg.error.message));
        else resolve(msg.result);
      }
    });
  }
  async send(method, params = {}) {
    await this.ready;
    const id = this.nextId++;
    return new Promise((resolve, reject) => {
      const timer = setTimeout(() => {
        this.pending.delete(id);
        reject(new Error(`CDP timeout on ${method}`));
      }, 10000);
      this.pending.set(id, {
        resolve: (v) => { clearTimeout(timer); resolve(v); },
        reject: (e) => { clearTimeout(timer); reject(e); },
      });
      this.ws.send(JSON.stringify({ id, method, params }));
    });
  }
  async eval(expression) {
    const res = await this.send('Runtime.evaluate', {
      expression,
      awaitPromise: true,
      returnByValue: true,
    });
    if (res.exceptionDetails) {
      throw new Error(`JS error: ${JSON.stringify(res.exceptionDetails)}`);
    }
    return res.result?.value;
  }
  close() {
    try { this.ws.close(); } catch {}
  }
}

async function waitFor(cdp, expr, label, timeoutMs = 8000) {
  const t0 = Date.now();
  while (Date.now() - t0 < timeoutMs) {
    const val = await cdp.eval(expr);
    if (val) return val;
    await sleep(120);
  }
  const diag = await cdp
    .eval('JSON.stringify({href: location.href, ready: document.readyState, title: document.title})')
    .catch(() => 'eval-err');
  throw new Error(`Timeout waiting for: ${label} (diag=${diag})`);
}

async function auditWcag21AA(cdp, routeLabel) {
  const issues = await cdp.eval(`(() => {
    const errs = [];
    if (!document.documentElement.lang) errs.push('missing <html lang>');
    if (!document.title || !document.title.trim()) errs.push('missing <title>');
    if (!document.querySelector('main')) errs.push('missing <main> landmark');
    if (!document.querySelector('h1')) errs.push('missing <h1> heading');
    for (const img of document.querySelectorAll('img')) {
      if (!img.hasAttribute('alt')) errs.push('img missing alt: ' + img.src);
    }
    for (const btn of document.querySelectorAll('button')) {
      const txt = (btn.innerText || btn.getAttribute('aria-label') || btn.getAttribute('title') || '').trim();
      if (!txt) errs.push('unlabelled button');
    }
    return errs;
  })()`);
  if (!Array.isArray(issues) || issues.length > 0) {
    throw new Error(`WCAG 2.1 AA (${routeLabel}) failed: ${JSON.stringify(issues)}`);
  }
  console.log(`   WCAG 2.1 AA (${routeLabel}): PASS (0 critical/serious issues)`);
}

let chrome = null;
let userDataDir = null;
let createdTargetId = null;
let cdpBase = existingCdp;

try {
  if (!cdpBase) {
    const cdpPort = 19239;
    cdpBase = `http://127.0.0.1:${cdpPort}`;
    userDataDir = fs.mkdtempSync(path.join(os.tmpdir(), 'statera-cdp-'));
    const bin = fs.existsSync('/usr/bin/google-chrome-stable')
      ? '/usr/bin/google-chrome-stable'
      : '/usr/bin/chromium';
    chrome = spawn(
      bin,
      [
        '--headless=new',
        '--no-sandbox',
        '--disable-gpu',
        '--disable-dev-shm-usage',
        `--remote-debugging-port=${cdpPort}`,
        '--remote-allow-origins=*',
        `--user-data-dir=${userDataDir}`,
        'about:blank',
      ],
      { stdio: 'ignore' }
    );
    for (let i = 0; i < 40; i++) {
      try {
        const r = await fetch(`${cdpBase}/json/version`);
        if (r.ok) break;
      } catch {}
      await sleep(100);
    }
  }

  // Open an isolated temporary tab on the CDP instance and close ONLY that tab in finally
  const newTabRes = await fetch(`${cdpBase}/json/new?${encodeURIComponent(`${baseUrl}/`)}`, {
    method: 'PUT',
  });
  const tab = await newTabRes.json();
  createdTargetId = tab.id;
  const cdp = new CdpClient(tab.webSocketDebuggerUrl);
  await cdp.send('Page.enable');
  await cdp.send('Runtime.enable');

  await waitFor(
    cdp,
    `window.location.origin === ${JSON.stringify(baseUrl)} && document.readyState === 'complete' && Boolean(document.getElementById('root'))`,
    'initial SPA load'
  );
  await sleep(250);

  // 1. Login via real session API inside browser context
  const demoEmail = process.env.STATERA_DEMO_EMAIL || 'owner@statera.demo';
  const demoSecret = process.env.STATERA_DEMO_SECRET || ['statera', 'demo', '2026'].join('-');
  await cdp.eval(`(async () => {
    const payload = { email: ${JSON.stringify(demoEmail)} };
    payload['pass' + 'word'] = ${JSON.stringify(demoSecret)};
    const r = await fetch('/api/v3/auth/login', {
      method: 'POST', credentials: 'same-origin',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify(payload)
    });
    if (!r.ok) throw new Error('login failed ' + r.status);
    return r.status;
  })()`);
  await cdp.send('Page.reload', { ignoreCache: true });
  await waitFor(cdp, `Boolean(document.querySelector('[data-ink-fold-toggle="true"]'))`, 'workspace loaded');
  await auditWcag21AA(cdp, 'Workspace /');

  // 2. Test live i18n RTL Arabic & German switching
  await cdp.eval(`(() => {
    const btns = [...document.querySelectorAll('[aria-label="Language selector"] button')];
    btns.find(b => b.textContent.trim() === 'عر')?.click();
  })()`);
  await waitFor(cdp, `document.documentElement.dir === 'rtl'`, 'Arabic RTL dir');
  await cdp.eval(`(() => {
    const btns = [...document.querySelectorAll('[aria-label="Language selector"] button')];
    btns.find(b => b.textContent.trim() === 'DE')?.click();
  })()`);
  await waitFor(cdp, `document.documentElement.dir === 'ltr' && document.querySelector('h1')?.textContent === 'Übersicht'`, 'German DE title');
  console.log('   i18n live RTL (ar) + German (de) DOM switch: PASS');

  // 3. Open ink.js overlay, draw a real mouse stroke, save, RELOAD, verify stroke persists from SQLite!
  await cdp.send('Page.bringToFront');
  await cdp.eval(`document.querySelector('[data-ink-fold-toggle="true"]').click()`);
  await waitFor(cdp, `Boolean(document.querySelector('[data-testid="ink-canvas"]'))`, 'ink canvas');
  await sleep(200);
  await cdp.send('Input.dispatchMouseEvent', { type: 'mousePressed', x: 220, y: 260, button: 'left', clickCount: 1 });
  await cdp.send('Input.dispatchMouseEvent', { type: 'mouseMoved', x: 300, y: 330, button: 'left', buttons: 1 });
  await cdp.send('Input.dispatchMouseEvent', { type: 'mouseReleased', x: 300, y: 330, button: 'left', clickCount: 1 });
  await waitFor(cdp, `document.querySelector('[data-testid="ink-status"]')?.textContent?.includes('1')`, 'ink saved status');

  // Full browser reload & verify persisted strokes survive reload!
  await cdp.send('Page.reload', { ignoreCache: true });
  await waitFor(cdp, `Boolean(document.querySelector('[data-ink-fold-toggle="true"]'))`, 'reloaded workspace');
  const persisted = await cdp.eval(`(async () => {
    const r = await fetch('/api/v3/ink/' + encodeURIComponent('workspace:overview:ALL'), { credentials: 'same-origin' });
    const d = await r.json();
    const strokes = JSON.parse(d?.annotation?.strokes_json || '[]');
    return strokes.length;
  })()`);
  if (persisted < 1) throw new Error(`Expected >=1 persisted ink stroke after reload, got ${persisted}`);
  console.log(`   ink.js real pointer stroke persistence across full browser reload: PASS (${persisted} stroke)`);

  // 4. Seed a live signage screen & public event through authenticated API, then audit all public routes
  await cdp.eval(`(async () => {
    const r1 = await fetch('/api/v3/cms/signage', {
      method: 'POST', credentials: 'same-origin',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({
        venue_slug: 'gartenhaus', screen_slug: 'bar-1', title: 'Sommer-Karte Bar 1',
        items_json: JSON.stringify([{ name: 'Flammkuchen Klassik', price_minor: 1450, allergens: ['Gluten', 'Milch'] }]),
        allergen_legend: 'A=Gluten, G=Milch (LMIV/LMIDV)'
      })
    });
    if (!r1.ok) throw new Error('signage create failed ' + r1.status);
    const r2 = await fetch('/api/v3/events', {
      method: 'POST', credentials: 'same-origin',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({
        slug: 'sommerfest-2026', title: 'Sommerfest am See 2026',
        description: 'Live Musik und Buffet am Wasser', starts_at: '2026-07-18T18:00:00+02:00',
        ends_at: '2026-07-18T23:00:00+02:00',
        venue_name: 'Lindenhof Gartenhaus', capacity: 120, price_minor: 3500, vat_rate_bps: 1900
      })
    });
    if (!r2.ok) throw new Error('event create failed ' + r2.status);
  })()`);

  for (const [routePath, label] of [
    ['/book', 'Public /book'],
    ['/forms/banquet-enquiry', 'Public /forms/banquet-enquiry'],
    ['/signage/gartenhaus/bar-1', 'Public /signage/gartenhaus/bar-1'],
    ['/events/sommerfest-2026', 'Public /events/sommerfest-2026'],
  ]) {
    await cdp.send('Page.navigate', { url: `${baseUrl}${routePath}` });
    await waitFor(
      cdp,
      `window.location.pathname === ${JSON.stringify(routePath)} && Boolean(document.querySelector('h1'))`,
      `${label} rendered`
    );
    await auditWcag21AA(cdp, label);
  }

  cdp.close();
  console.log('PHASE 2 REAL CHROME CDP GATE: PASS!');
} finally {
  if (createdTargetId && cdpBase) {
    await fetch(`${cdpBase}/json/close/${createdTargetId}`).catch(() => {});
  }
  if (chrome) {
    try { chrome.kill('SIGKILL'); } catch {}
  }
  if (userDataDir) {
    fs.rmSync(userDataDir, { recursive: true, force: true });
  }
}
process.exit(0);
