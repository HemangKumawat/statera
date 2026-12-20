import { useCallback, useEffect, useMemo, useState, type RefObject } from 'react';
import type { InboxThreadItem } from './InboxThreadList';

export type ComposeMode = 'reply' | 'reply_all' | 'forward';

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

function storageKey(companyId: number): string {
  return `statera:inbox-drafts:v1:${companyId}`;
}

export function defaultThreadDraft(thread: InboxThreadItem | undefined): ThreadDraft {
  const cleanSubj = thread?.subject?.trim() ?? '';
  const subject = cleanSubj
    ? (/^(re|aw):/i.test(cleanSubj) ? cleanSubj : `Re: ${cleanSubj}`)
    : '';
  return {
    body: '',
    subject,
    cc: '',
    toOverride: '',
    mode: 'reply',
    inReplyTo: thread?.last?.external_ref?.replace(/^msg:/, '') ?? '',
    channel: thread?.last?.channel || 'email',
    isInternalNote: false,
    updatedAt: 0,
  };
}

export function hasDraftContent(d: ThreadDraft | undefined): boolean {
  if (!d) return false;
  return d.body.trim().length > 0 || (d.mode === 'forward' && d.toOverride.trim().length > 0);
}

export function loadCompanyDrafts(companyId: number): ThreadDraftMap {
  if (!companyId || typeof window === 'undefined') return {};
  try {
    const raw = window.localStorage.getItem(storageKey(companyId));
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
      if (hasDraftContent(draft)) out[k] = draft;
    }
    return out;
  } catch {
    return {};
  }
}

export function saveCompanyDrafts(companyId: number, map: ThreadDraftMap): void {
  if (!companyId || typeof window === 'undefined') return;
  try {
    const entries = Object.entries(map)
      .filter(([, v]) => hasDraftContent(v))
      .sort((a, b) => (b[1].updatedAt || 0) - (a[1].updatedAt || 0))
      .slice(0, MAX_STORED_DRAFTS);
    if (entries.length === 0) {
      window.localStorage.removeItem(storageKey(companyId));
      return;
    }
    const compact: ThreadDraftMap = {};
    for (const [k, v] of entries) compact[k] = v;
    window.localStorage.setItem(storageKey(companyId), JSON.stringify(compact));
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
  senderName: string,
  senderEmail: string,
  subject: string,
  body: string,
): string {
  const marker = '---------- Forwarded message ----------';
  if (existing.includes(marker)) return existing;
  const header = `${marker}\nFrom: ${senderName} <${senderEmail}>\nSubject: ${subject}\n\n${body}`;
  const intro = existing.trim();
  return intro ? `${intro}\n\n${header}` : `\n\n${header}`;
}

export function useInboxDrafts(companyId: number, activeThread: InboxThreadItem | undefined) {
  const activeKey = activeThread?.key ?? '';
  const [draftsByThread, setDraftsByThread] = useState<ThreadDraftMap>(() => loadCompanyDrafts(companyId));

  useEffect(() => {
    setDraftsByThread(loadCompanyDrafts(companyId));
  }, [companyId]);

  const currentDraft = useMemo<ThreadDraft>(() => {
    if (activeKey && draftsByThread[activeKey]) return draftsByThread[activeKey];
    return defaultThreadDraft(activeThread);
  }, [activeKey, draftsByThread, activeThread]);

  const draftKeys = useMemo(() => {
    const set = new Set<string>();
    for (const [k, d] of Object.entries(draftsByThread)) {
      if (hasDraftContent(d)) set.add(k);
    }
    return set;
  }, [draftsByThread]);

  const updateDraftFor = useCallback(
    (threadKey: string, updater: (prev: ThreadDraft) => ThreadDraft, fallbackThread = activeThread) => {
      if (!threadKey) return;
      setDraftsByThread((prev) => {
        const base = prev[threadKey] ?? defaultThreadDraft(fallbackThread);
        const nextDraft: ThreadDraft = { ...updater(base), updatedAt: Date.now() };
        const nextMap: ThreadDraftMap = { ...prev };
        if (hasDraftContent(nextDraft) || nextDraft.mode !== 'reply' || nextDraft.isInternalNote) {
          nextMap[threadKey] = nextDraft;
        } else {
          delete nextMap[threadKey];
        }
        saveCompanyDrafts(companyId, nextMap);
        return nextMap;
      });
    },
    [activeThread, companyId],
  );

  const clearDraftFor = useCallback(
    (threadKey: string) => {
      if (!threadKey) return;
      setDraftsByThread((prev) => {
        if (!(threadKey in prev)) return prev;
        const nextMap = { ...prev };
        delete nextMap[threadKey];
        saveCompanyDrafts(companyId, nextMap);
        return nextMap;
      });
    },
    [companyId],
  );

  return { currentDraft, draftKeys, updateDraftFor, clearDraftFor };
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
