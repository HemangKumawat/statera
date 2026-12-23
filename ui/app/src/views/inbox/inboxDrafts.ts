import { useCallback, useEffect, useMemo, useRef, useState, type RefObject } from 'react';
import type { InboxThreadItem } from './InboxThreadList';

export type ComposeMode = 'reply' | 'reply_all' | 'forward';

export interface FocusRequest {
  seq: number;
  target: 'to' | 'body';
}

export interface ThreadDraft {
  body: string;
  subject: string;
  cc: string;
  toOverride: string;
  mode: ComposeMode;
  inReplyTo: string;
  channel: string;
  isInternalNote: boolean;
  updatedAt: number;
}

export type ThreadDraftMap = Record<string, ThreadDraft>;

const MAX_STORED_DRAFTS = 100;
const MAX_HYDRATED_CACHE = 80;
const DRAFT_KEY_PREFIX = 'statera:inbox-drafts:';
const SESSION_LOCAL_CACHE_PREFIXES = ['statera:inbox-drafts:', 'statera_bento_v1:', 'statera_card_order:'];
let activeUiStorageScope = 'anon';
const scopeListeners = new Set<() => void>();

export function hashStorageTag(input: string): string {
  const s = input.trim().toLowerCase();
  let h = 0x811c9dc5;
  for (let i = 0; i < s.length; i += 1) {
    h ^= s.charCodeAt(i);
    h = Math.imul(h, 0x01000193);
  }
  return (h >>> 0).toString(16).padStart(8, '0');
}

export function setUiStorageScope(userEmail?: string | null, companyId?: number | null): void {
  const cleanEmail = (userEmail ?? '').trim().toLowerCase();
  const next = cleanEmail && companyId ? `${companyId}:${hashStorageTag(cleanEmail)}` : 'anon';
  if (next === activeUiStorageScope) return;
  activeUiStorageScope = next;
  for (const fn of scopeListeners) fn();
}

export function getUiStorageScope(): string {
  return activeUiStorageScope;
}

export function subscribeUiStorageScope(listener: () => void): () => void {
  scopeListeners.add(listener);
  return () => { scopeListeners.delete(listener); };
}
const FORWARD_MARKER = '---------- Forwarded message ----------';

export interface CachedRenderedEmail {
  has_html: boolean;
  html: string;
  has_remote_images: boolean;
  remote_image_count: number;
  stripped_trackers: number;
  remote_loaded: boolean;
  sender_allowed: boolean;
}

const hydratedEmailCache = new Map<string, CachedRenderedEmail>();

export function getCachedHydratedEmail(key: string): CachedRenderedEmail | undefined {
  return hydratedEmailCache.get(key);
}

export function setCachedHydratedEmail(key: string, val: CachedRenderedEmail): void {
  if (hydratedEmailCache.size >= MAX_HYDRATED_CACHE) {
    const oldest = hydratedEmailCache.keys().next().value;
    if (oldest) hydratedEmailCache.delete(oldest);
  }
  hydratedEmailCache.set(key, val);
}

export function clearHydratedEmailCache(): void {
  hydratedEmailCache.clear();
}

function storageKey(userScope: string, companyId: number): string {
  return `${DRAFT_KEY_PREFIX}v2:${hashStorageTag(userScope)}:${companyId}`;
}

export function clearAllStoredInboxDrafts(): void {
  if (typeof window === 'undefined') return;
  try {
    const keys: string[] = [];
    for (let i = 0; i < window.localStorage.length; i += 1) {
      const k = window.localStorage.key(i);
      if (k && SESSION_LOCAL_CACHE_PREFIXES.some((p) => k.startsWith(p))) keys.push(k);
    }
    for (const k of keys) window.localStorage.removeItem(k);
  } catch {
    // Private browsing or disabled storage.
  }
}

function purgeLegacyV1Drafts(): void {
  if (typeof window === 'undefined') return;
  try {
    const legacy: string[] = [];
    for (let i = 0; i < window.localStorage.length; i += 1) {
      const k = window.localStorage.key(i);
      if (k && k.startsWith(`${DRAFT_KEY_PREFIX}v1:`)) legacy.push(k);
    }
    for (const k of legacy) window.localStorage.removeItem(k);
  } catch {
    // Ignore storage access errors.
  }
}

export function extractRfcMessageId(externalRef: string | undefined): string {
  const raw = (externalRef || '').trim();
  if (!raw.startsWith('msg:')) return '';
  return raw.slice(4).trim();
}

export function stripSubjectPrefixText(body: string, subject: string): string {
  const cleanSubj = subject.trim();
  if (cleanSubj) {
    const prefix = `[${cleanSubj}] `;
    if (body.startsWith(prefix)) return body.slice(prefix.length);
  }
  return body;
}

export function defaultThreadDraft(thread: InboxThreadItem | undefined): ThreadDraft {
  const cleanSubj = thread?.subject?.trim() ?? '';
  const subject = cleanSubj
    ? (/^(re|aw):/i.test(cleanSubj) ? cleanSubj : `Re: ${cleanSubj}`)
    : '';
  let inReplyTo = '';
  if (thread) {
    for (let i = thread.msgs.length - 1; i >= 0; i -= 1) {
      const mid = extractRfcMessageId(thread.msgs[i].external_ref);
      if (mid) {
        inReplyTo = mid;
        break;
      }
    }
  }
  return {
    body: '',
    subject,
    cc: '',
    toOverride: '',
    mode: 'reply',
    inReplyTo,
    channel: thread?.last?.channel || 'email',
    isInternalNote: false,
    updatedAt: 0,
  };
}

export function hasVisibleDraftBadge(d: ThreadDraft | undefined): boolean {
  if (!d) return false;
  return d.body.trim().length > 0 || (d.mode === 'forward' && d.toOverride.trim().length > 0);
}

export function isDraftDirty(d: ThreadDraft, base: ThreadDraft): boolean {
  return (
    d.body.trim().length > 0 ||
    d.cc.trim().length > 0 ||
    d.toOverride.trim().length > 0 ||
    d.mode !== 'reply' ||
    d.isInternalNote ||
    d.subject !== base.subject ||
    d.channel !== base.channel ||
    d.inReplyTo !== base.inReplyTo
  );
}

export function loadCompanyDrafts(userScope: string, companyId: number): ThreadDraftMap {
  if (!userScope.trim() || !companyId || typeof window === 'undefined') return {};
  purgeLegacyV1Drafts();
  try {
    const raw = window.localStorage.getItem(storageKey(userScope, companyId));
    if (!raw) return {};
    const parsed = JSON.parse(raw) as unknown;
    if (!parsed || typeof parsed !== 'object' || Array.isArray(parsed)) return {};
    const out: ThreadDraftMap = {};
    for (const [k, v] of Object.entries(parsed as Record<string, unknown>)) {
      if (!v || typeof v !== 'object') continue;
      const obj = v as Partial<ThreadDraft>;
      const draft: ThreadDraft = {
        body: typeof obj.body === 'string' ? obj.body : '',
        subject: typeof obj.subject === 'string' ? obj.subject : '',
        cc: typeof obj.cc === 'string' ? obj.cc : '',
        toOverride: typeof obj.toOverride === 'string' ? obj.toOverride : '',
        mode: obj.mode === 'reply_all' || obj.mode === 'forward' ? obj.mode : 'reply',
        inReplyTo: typeof obj.inReplyTo === 'string' ? obj.inReplyTo : '',
        channel: typeof obj.channel === 'string' && obj.channel ? obj.channel : 'email',
        isInternalNote: Boolean(obj.isInternalNote),
        updatedAt: typeof obj.updatedAt === 'number' ? obj.updatedAt : 0,
      };
      if (draft.updatedAt > 0 || hasVisibleDraftBadge(draft) || draft.cc.trim().length > 0 || draft.isInternalNote || draft.mode !== 'reply') {
        out[k] = draft;
      }
    }
    return out;
  } catch {
    return {};
  }
}

export function saveCompanyDrafts(userScope: string, companyId: number, map: ThreadDraftMap): void {
  if (!userScope.trim() || !companyId || typeof window === 'undefined') return;
  try {
    const entries = Object.entries(map)
      .sort((a, b) => (b[1].updatedAt || 0) - (a[1].updatedAt || 0))
      .slice(0, MAX_STORED_DRAFTS);
    const key = storageKey(userScope, companyId);
    if (entries.length === 0) {
      window.localStorage.removeItem(key);
      return;
    }
    const compact: ThreadDraftMap = {};
    for (const [k, v] of entries) compact[k] = v;
    window.localStorage.setItem(key, JSON.stringify(compact));
  } catch {
    // Storage quota or private browsing mode: in-memory per-thread drafts remain active.
  }
}

export function mergeSnippetIntoDraft(existing: string, snippetBody: string): string {
  const trimmed = existing.trimEnd();
  if (!trimmed) return snippetBody;
  return `${trimmed}\n\n${snippetBody}`;
}

export function buildForwardDraft(
  existing: string,
  fromLine: string,
  subject: string,
  body: string,
): string {
  const cleanBody = stripSubjectPrefixText(body, subject);
  const header = `${FORWARD_MARKER}\nFrom: ${fromLine}\nSubject: ${subject}\n\n${cleanBody}`;
  const intro = stripForwardedBlock(existing).trim();
  return intro ? `${intro}\n\n${header}` : `\n\n${header}`;
}

export function stripForwardedBlock(body: string): string {
  const idx = body.indexOf(FORWARD_MARKER);
  if (idx < 0) return body;
  return body.slice(0, idx).trimEnd();
}

export function applyCardReplyDraft(
  prev: ThreadDraft,
  defaults: ThreadDraft,
  mode: ComposeMode,
  subj: string,
  cardInReplyTo: string,
  cardCc: string,
  fromLine: string,
  msgBody: string,
): ThreadDraft {
  if (mode === 'forward') {
    return {
      ...prev,
      isInternalNote: false,
      channel: 'email',
      mode: 'forward',
      inReplyTo: '',
      subject: subj ? (/^fwd:/i.test(subj) ? subj : `Fwd: ${subj}`) : 'Fwd: Email',
      cc: '',
      body: buildForwardDraft(prev.body, fromLine, subj, msgBody),
    };
  }
  const cleanBody = prev.mode === 'forward' ? stripForwardedBlock(prev.body) : prev.body;
  return {
    ...prev,
    isInternalNote: false,
    channel: 'email',
    mode,
    inReplyTo: cardInReplyTo || prev.inReplyTo || defaults.inReplyTo,
    toOverride: '',
    subject: subj ? (/^(re|aw):/i.test(subj) ? subj : `Re: ${subj}`) : (prev.mode === 'forward' ? defaults.subject : prev.subject),
    cc: mode === 'reply_all' ? cardCc : '',
    body: cleanBody,
  };
}

export function resetComposeModeDraft(prev: ThreadDraft, defaults: ThreadDraft): ThreadDraft {
  const wasForward = prev.mode === 'forward';
  return {
    ...prev,
    mode: 'reply',
    toOverride: '',
    cc: '',
    subject: wasForward ? defaults.subject : prev.subject,
    inReplyTo: defaults.inReplyTo,
    body: wasForward ? stripForwardedBlock(prev.body) : prev.body,
  };
}

export function applyChannelChangeDraft(prev: ThreadDraft, defaults: ThreadDraft, ch: string): ThreadDraft {
  if (ch === 'email') return { ...prev, channel: ch };
  const wasForward = prev.mode === 'forward';
  return {
    ...prev,
    channel: ch,
    mode: 'reply',
    toOverride: '',
    cc: '',
    subject: wasForward ? defaults.subject : prev.subject,
    body: wasForward ? stripForwardedBlock(prev.body) : prev.body,
  };
}

export function useInboxDrafts(userScope: string, companyId: number, activeThread: InboxThreadItem | undefined) {
  const activeKey = activeThread?.key ?? '';
  const scopeId = `${userScope.trim().toLowerCase()}:${companyId}`;
  const [draftsByThread, setDraftsByThread] = useState<ThreadDraftMap>(() => loadCompanyDrafts(userScope, companyId));
  const lastScopeRef = useRef(scopeId);
  const skipNextSaveRef = useRef(true);

  useEffect(() => {
    if (lastScopeRef.current !== scopeId) {
      lastScopeRef.current = scopeId;
      skipNextSaveRef.current = true;
      setDraftsByThread(loadCompanyDrafts(userScope, companyId));
    }
  }, [scopeId, userScope, companyId]);

  // Persist outside state updaters so React StrictMode double-invocations never double-write storage.
  useEffect(() => {
    if (skipNextSaveRef.current) {
      skipNextSaveRef.current = false;
      return;
    }
    saveCompanyDrafts(userScope, companyId, draftsByThread);
  }, [userScope, companyId, draftsByThread]);

  const currentDraft = useMemo<ThreadDraft>(() => {
    if (activeKey && draftsByThread[activeKey]) return draftsByThread[activeKey];
    return defaultThreadDraft(activeThread);
  }, [activeKey, draftsByThread, activeThread]);

  const draftKeys = useMemo(() => {
    const set = new Set<string>();
    for (const [k, d] of Object.entries(draftsByThread)) {
      if (hasVisibleDraftBadge(d)) set.add(k);
    }
    return set;
  }, [draftsByThread]);

  const dirtyKeys = useMemo(() => new Set(Object.keys(draftsByThread)), [draftsByThread]);

  const updateDraftFor = useCallback(
    (threadKey: string, updater: (prev: ThreadDraft) => ThreadDraft, fallbackThread = activeThread) => {
      if (!threadKey) return;
      setDraftsByThread((prev) => {
        const defaults = defaultThreadDraft(fallbackThread);
        const base = prev[threadKey] ?? defaults;
        const nextDraft: ThreadDraft = { ...updater(base), updatedAt: Date.now() };
        const nextMap: ThreadDraftMap = { ...prev };
        if (isDraftDirty(nextDraft, defaults)) {
          nextMap[threadKey] = nextDraft;
        } else {
          delete nextMap[threadKey];
        }
        return nextMap;
      });
    },
    [activeThread],
  );

  const clearDraftFor = useCallback(
    (threadKey: string) => {
      if (!threadKey) return;
      setDraftsByThread((prev) => {
        if (!(threadKey in prev)) return prev;
        const nextMap = { ...prev };
        delete nextMap[threadKey];
        return nextMap;
      });
    },
    [],
  );

  return { currentDraft, draftKeys, dirtyKeys, updateDraftFor, clearDraftFor };
}

export function useInboxShortcuts(
  threads: InboxThreadItem[],
  activeKey: string,
  searchInputRef: RefObject<HTMLInputElement | null>,
  onSelectThread: (key: string) => void,
  onFocusReply: () => void,
) {
  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.metaKey || e.ctrlKey || e.altKey) return;
      const target = e.target as HTMLElement | null;
      const tag = target?.tagName;
      if (tag === 'INPUT' || tag === 'TEXTAREA' || tag === 'SELECT' || target?.isContentEditable) return;
      if (e.key === '/') {
        e.preventDefault();
        searchInputRef.current?.focus();
      } else if (e.key === 'r' && activeKey) {
        e.preventDefault();
        onFocusReply();
      } else if ((e.key === 'j' || e.key === 'k') && threads.length > 1) {
        e.preventDefault();
        const idx = threads.findIndex((t) => t.key === activeKey);
        const nextIdx = e.key === 'j'
          ? Math.min(threads.length - 1, idx < 0 ? 0 : idx + 1)
          : Math.max(0, idx <= 0 ? 0 : idx - 1);
        onSelectThread(threads[nextIdx].key);
      }
    };
    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, [activeKey, threads, searchInputRef, onSelectThread, onFocusReply]);
}
