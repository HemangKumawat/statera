import test from 'node:test';
import assert from 'node:assert/strict';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { build } from 'esbuild';

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const srcRoot = path.resolve(__dirname, '../src');

async function loadTsModule(entryRel) {
  const res = await build({
    entryPoints: [path.join(srcRoot, entryRel)],
    bundle: true,
    write: false,
    format: 'esm',
    platform: 'neutral',
    target: 'es2022',
    plugins: [
      {
        name: 'stub-ui-deps',
        setup(b) {
          b.onResolve({ filter: /^(react|react\/jsx-runtime|lucide-react)$/ }, (args) => ({
            path: args.path,
            namespace: 'stub',
          }));
          b.onLoad({ filter: /.*/, namespace: 'stub' }, () => ({
            contents:
              'const noop = () => null; export default {}; export const jsx = noop; export const jsxs = noop; export const Fragment = noop;' +
              'export const useCallback = (f) => f; export const useEffect = noop; export const useMemo = (f) => f(); export const useRef = (v) => ({ current: v }); export const useState = (v) => [typeof v === "function" ? v() : v, noop];' +
              'export const Ban = noop; export const PenLine = noop; export const Mail = noop; export const MessageCircle = noop; export const Phone = noop; export const Search = noop; export const X = noop;',
            loader: 'js',
          }));
        },
      },
    ],
  });
  const code = res.outputFiles[0].text;
  const b64 = Buffer.from(code, 'utf8').toString('base64');
  return import(`data:text/javascript;base64,${b64}`);
}

function installMockStorage() {
  const map = new Map();
  globalThis.window = {
    localStorage: {
      get length() { return map.size; },
      key(i) { return Array.from(map.keys())[i] ?? null; },
      getItem(k) { return map.has(k) ? map.get(k) : null; },
      setItem(k, v) { map.set(k, String(v)); },
      removeItem(k) { map.delete(k); },
      clear() { map.clear(); },
    },
  };
  return map;
}

const draftsMod = await loadTsModule('views/inbox/inboxDrafts.ts');
const threadsMod = await loadTsModule('views/inbox/InboxThreadList.tsx');

test('drafts isolate per user+company v2, purge legacy v1, preserve Subject/Channel/inReplyTo with empty body, and wipe on sign-out', () => {
  const store = installMockStorage();
  store.set('statera:inbox-drafts:v1:1', JSON.stringify({ t1: { body: 'legacy' } }));

  const thread = {
    key: 't-alpha',
    threadKey: 't-alpha',
    subject: 'Privatfeier 40 Personen',
    msgs: [{ id: 10, channel: 'email', external_ref: 'msg:orig-10@venue.de', body: 'Hallo' }],
    last: { id: 10, channel: 'email' },
  };
  const base = draftsMod.defaultThreadDraft(thread);
  assert.equal(base.subject, 'Re: Privatfeier 40 Personen');
  assert.equal(base.inReplyTo, 'orig-10@venue.de');

  // Empty-body Subject edit + Channel edit + reply-target edit MUST be dirty and survive save/load roundtrip!
  const subjectOnly = { ...base, subject: 'Re: Custom Subject', updatedAt: Date.now() };
  const channelOnly = { ...base, channel: 'whatsapp', updatedAt: Date.now() };
  const targetOnly = { ...base, inReplyTo: 'older-5@venue.de', updatedAt: Date.now() };
  assert.equal(draftsMod.isDraftDirty(subjectOnly, base), true);
  assert.equal(draftsMod.isDraftDirty(channelOnly, base), true);
  assert.equal(draftsMod.isDraftDirty(targetOnly, base), true);

  draftsMod.saveCompanyDrafts('owner@venue.de', 1, {
    't-subj': subjectOnly,
    't-chan': channelOnly,
    't-tgt': targetOnly,
  });

  // Other user & other company MUST NOT see owner@venue.de's drafts
  assert.deepEqual(draftsMod.loadCompanyDrafts('manager@venue.de', 1), {});
  assert.deepEqual(draftsMod.loadCompanyDrafts('owner@venue.de', 2), {});
  assert.equal(store.has('statera:inbox-drafts:v1:1'), false, 'legacy v1 key must be purged');

  // Same user+company reloads all three empty-body drafts cleanly
  const loaded = draftsMod.loadCompanyDrafts('owner@venue.de', 1);
  assert.equal(loaded['t-subj']?.subject, 'Re: Custom Subject');
  assert.equal(loaded['t-chan']?.channel, 'whatsapp');
  assert.equal(loaded['t-tgt']?.inReplyTo, 'older-5@venue.de');

  // Sign-out wipes ALL statera:inbox-drafts:* keys
  draftsMod.clearAllStoredInboxDrafts();
  assert.deepEqual(Array.from(store.keys()), []);
});

test('Forward -> Cancel / Reply / Channel-switch / Re-Forward transitions leave zero Cc, Fwd:, or stale forwarded block', () => {
  const base = {
    body: '',
    subject: 'Re: Anfrage',
    cc: '',
    toOverride: '',
    mode: 'reply',
    inReplyTo: 'orig-1@venue.de',
    channel: 'email',
    isInternalNote: false,
    updatedAt: 0,
  };

  // Forward Message 1 with user intro and manual Cc
  let d = draftsMod.applyCardReplyDraft({ ...base, body: 'FYI team' }, base, 'forward', 'Anfrage', '', '', 'Guest <g@x.de>', 'Message 1 body');
  d = { ...d, toOverride: 'colleague@venue.de', cc: 'boss@venue.de' };
  assert.equal(d.mode, 'forward');
  assert.equal(d.subject, 'Fwd: Anfrage');
  assert.match(d.body, /^FYI team\n\n---------- Forwarded message ----------/);
  assert.match(d.body, /Message 1 body/);

  // Re-forwarding Message 2 MUST replace Message 1 quote while keeping user intro!
  const d2 = draftsMod.applyCardReplyDraft(d, base, 'forward', 'Zweite Mail', '', '', 'Guest <g@x.de>', 'Message 2 body');
  assert.equal(d2.subject, 'Fwd: Zweite Mail');
  assert.match(d2.body, /^FYI team\n\n---------- Forwarded message ----------/);
  assert.match(d2.body, /Message 2 body/);
  assert.doesNotMatch(d2.body, /Message 1 body/);

  // Cancel forward clears Cc, toOverride, Fwd: subject, and forwarded block
  const cancelled = draftsMod.resetComposeModeDraft(d, base);
  assert.equal(cancelled.mode, 'reply');
  assert.equal(cancelled.cc, '');
  assert.equal(cancelled.toOverride, '');
  assert.equal(cancelled.subject, 'Re: Anfrage');
  assert.equal(cancelled.inReplyTo, 'orig-1@venue.de');
  assert.equal(cancelled.body, 'FYI team');

  // Forward -> Reply strips forwarded block and preserves inReplyTo fallback when card lacks msg:
  const toReply = draftsMod.applyCardReplyDraft(d, base, 'reply', 'Anfrage', '', '', 'Guest <g@x.de>', 'Message 1 body');
  assert.equal(toReply.mode, 'reply');
  assert.equal(toReply.toOverride, '');
  assert.equal(toReply.cc, '');
  assert.equal(toReply.inReplyTo, 'orig-1@venue.de');
  assert.equal(toReply.body, 'FYI team');

  // Forward -> WhatsApp strips forwarded block, Cc, toOverride, and Fwd: subject
  const toWa = draftsMod.applyChannelChangeDraft(d, base, 'whatsapp');
  assert.equal(toWa.channel, 'whatsapp');
  assert.equal(toWa.mode, 'reply');
  assert.equal(toWa.toOverride, '');
  assert.equal(toWa.cc, '');
  assert.equal(toWa.subject, 'Re: Anfrage');
  assert.equal(toWa.body, 'FYI team');
});

test('buildInboxThreads prevents outbound imbox leakage, aligns German umlaut slugs, allows spam search, and tracks multi-message workflow flags', () => {
  const contacts = [
    { id: 1, name: 'Suspicious Sender', email_lower: 'spammer@bad.example', phone_e164: '', global_dnd: true },
    { id: 2, name: 'Invoice Vendor', email_lower: 'billing@vendor.de', phone_e164: '', global_dnd: false },
    { id: 3, name: 'Maria Müller', email_lower: 'maria@guest.de', phone_e164: '', global_dnd: false },
  ];
  const messages = [
    // Spam message forwarded to colleague -> outbound has bucket 'imbox', inbound has 'probable_spam'
    { id: 101, contact_id: 1, channel: 'email', direction: 'inbound', message_type: 'email_inbound', subject: 'Win Prize', body: 'Suspicious offer', thread_key: 'tk-spam', created_at: '2026-12-20T09:00:00Z' },
    { id: 102, contact_id: 1, channel: 'email', direction: 'outbound', message_type: 'email_forward', subject: 'Fwd: Win Prize', body: 'FYI security', thread_key: 'tk-spam', created_at: '2026-12-20T09:05:00Z' },
    // Paper Trail invoice with outbound reply -> outbound has bucket 'imbox', inbound has 'paper_trail'
    { id: 201, contact_id: 2, channel: 'email', direction: 'inbound', message_type: 'email_inbound', subject: 'Rechnung 42', body: 'Rechnung im Anhang', thread_key: 'tk-inv', created_at: '2026-12-20T09:10:00Z' },
    { id: 202, contact_id: 2, channel: 'email', direction: 'outbound', message_type: 'email_reply', subject: 'Re: Rechnung 42', body: 'Danke erhalten', thread_key: 'tk-inv', created_at: '2026-12-20T09:15:00Z' },
    // Legacy messages without thread_key using German umlauts + multi-message reply_later flag
    { id: 301, contact_id: 3, channel: 'email', direction: 'inbound', message_type: 'email_inbound', subject: 'Menü für 40 Gäste', body: 'Erste Nachricht', created_at: '2026-12-20T09:20:00Z' },
    { id: 302, contact_id: 3, channel: 'email', direction: 'inbound', message_type: 'email_inbound', subject: 'Re: Menü für 40 Gäste', body: 'Noch eine Frage', created_at: '2026-12-20T09:25:00Z' },
  ];
  const stateByMsgId = new Map([
    [101, { message_id: 101, bucket: 'probable_spam', workflow_flag: 'none' }],
    [102, { message_id: 102, bucket: 'imbox', workflow_flag: 'none' }],
    [201, { message_id: 201, bucket: 'paper_trail', workflow_flag: 'none' }],
    [202, { message_id: 202, bucket: 'imbox', workflow_flag: 'none' }],
    [301, { message_id: 301, bucket: 'imbox', workflow_flag: 'reply_later' }],
    [302, { message_id: 302, bucket: 'imbox', workflow_flag: 'none' }],
  ]);
  const ruleBySender = new Map([
    ['maria@guest.de', { sender_key: 'maria@guest.de', rule: 'allow_imbox' }],
  ]);

  // 1. Inbox (`imbox`) MUST contain ONLY Maria (id=3) — NEVER the forwarded spammer or replied Paper Trail!
  const imboxThreads = threadsMod.buildInboxThreads(contacts, messages, stateByMsgId, ruleBySender, 'imbox', 'all', '');
  assert.deepEqual(imboxThreads.map((t) => t.contact.id), [3]);
  // Maria's two umlaut messages grouped into ONE thread, with workflowMsgId=302 and flaggedMsgIds=[301]
  assert.equal(imboxThreads[0].msgs.length, 2);
  assert.equal(imboxThreads[0].workflowMsgId, 302);
  assert.deepEqual(imboxThreads[0].flaggedMsgIds, [301]);

  // 2. All Mail hides probable_spam when search is empty, but surfaces it when searched!
  const allNoSearch = threadsMod.buildInboxThreads(contacts, messages, stateByMsgId, ruleBySender, 'all', 'all', '');
  assert.equal(allNoSearch.some((t) => t.contact.id === 1), false);
  const allWithSearch = threadsMod.buildInboxThreads(contacts, messages, stateByMsgId, ruleBySender, 'all', 'all', 'Suspicious');
  assert.deepEqual(allWithSearch.map((t) => t.contact.id), [1]);
});
