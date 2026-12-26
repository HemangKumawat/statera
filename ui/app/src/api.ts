import type { AuthSession, BootstrapPayload, ChatterItem, DocVaultRow } from './types';
import {
  SyncOfflineError,
  assertSyncWritable,
  markSyncAlive,
  verifyConnectionOrLock,
} from './sync/syncGuard';

export const TAB_ID =
  typeof crypto !== 'undefined' && typeof crypto.randomUUID === 'function'
    ? crypto.randomUUID()
    : `tab-${Math.random().toString(36).slice(2)}`;

let onUnauthorizedCb: (() => void) | null = null;
export function setUnauthorizedHandler(fn: (() => void) | null): void {
  onUnauthorizedCb = fn;
}

export function notifyUnauthorized(): void {
  onUnauthorizedCb?.();
}

export function handle401(): never {
  onUnauthorizedCb?.();
  throw new UnauthorizedError();
}

function extractApiError(data: Record<string, unknown>, fallback: string): string {
  if (typeof data.error === 'string' && data.error.trim()) return data.error;
  if (typeof data.detail === 'string' && data.detail.trim()) return data.detail;
  if (typeof data.reason === 'string' && data.reason.trim()) return data.reason;
  const resObj = data.result;
  if (resObj && typeof resObj === 'object' && 'reason' in resObj) {
    const r = (resObj as Record<string, unknown>).reason;
    if (typeof r === 'string' && r.trim()) return r;
  }
  return fallback;
}

export function broadcastChange(): void {
  try {
    if (typeof BroadcastChannel !== 'undefined') {
      const ch = new BroadcastChannel('statera-live');
      ch.postMessage({ type: 'refresh', tabId: TAB_ID, ts: Date.now() });
      ch.close();
    }
  } catch {
    // Ignore environments without BroadcastChannel
  }
}

export class UnauthorizedError extends Error {
  constructor(message = 'Authentication required') {
    super(message);
    this.name = 'UnauthorizedError';
  }
}

export class ApiHttpError extends Error {
  status: number;
  constructor(status: number, message: string) {
    super(message);
    this.name = 'ApiHttpError';
    this.status = status;
  }
}

export async function fetchMe(): Promise<{ session: AuthSession; fiscal_mode: string } | null> {
  let res: Response;
  try {
    res = await fetch('/api/v3/auth/me', { credentials: 'same-origin' });
  } catch {
    void verifyConnectionOrLock();
    throw new SyncOfflineError();
  }
  if (res.status === 401) return null;
  if (res.status >= 502) void verifyConnectionOrLock();
  else if (res.status < 500) markSyncAlive();
  if (!res.ok) throw new Error(`Auth check failed (${res.status})`);
  const data = (await res.json()) as { ok: boolean; session: AuthSession; fiscal_mode?: string };
  return { session: data.session, fiscal_mode: data.fiscal_mode ?? 'de_prod' };
}

export async function loginWithPassword(
  email: string,
  password: string,
  companyId?: number
): Promise<{ session: AuthSession; fiscal_mode: string }> {
  const res = await fetch('/api/v3/auth/login', {
    method: 'POST',
    credentials: 'same-origin',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ email, password, company_id: companyId }),
  });
  const data = (await res.json().catch(() => ({}))) as Record<string, unknown>;
  if (!res.ok || data.ok === false) {
    throw new Error(String(data.error ?? `Login failed (${res.status})`));
  }
  markSyncAlive();
  broadcastChange();
  return {
    session: data.session as AuthSession,
    fiscal_mode: String(data.fiscal_mode ?? 'de_prod'),
  };
}

export async function logoutSession(): Promise<void> {
  await fetch('/api/v3/auth/logout', { method: 'POST', credentials: 'same-origin' });
  broadcastChange();
}

export async function switchActiveCompany(companyId: number): Promise<AuthSession> {
  const data = await postJson<{ ok: boolean; session: AuthSession }>('/api/v3/auth/switch-company', {
    company_id: companyId,
  });
  return data.session;
}

/** Sync-guarded binary upload helper with 401 handling, non-JSON error safety & cross-tab broadcast. */
export async function uploadBinaryWithGuard<T = Record<string, unknown>>(
  path: string,
  body: ArrayBuffer | Blob,
  contentType?: string,
): Promise<T> {
  assertSyncWritable();
  let res: Response;
  try {
    const headers: Record<string, string> = {};
    if (contentType) headers['Content-Type'] = contentType;
    res = await fetch(path, { method: 'POST', credentials: 'same-origin', headers, body });
  } catch {
    void verifyConnectionOrLock();
    throw new SyncOfflineError();
  }
  if (res.status === 401) handle401();
  if (res.status >= 502) void verifyConnectionOrLock();
  else if (res.status < 500) markSyncAlive();
  const data = (await res.json().catch(() => ({}))) as Record<string, unknown>;
  if (!res.ok || data.ok === false) {
    throw new Error(String(data.error ?? `Upload failed (${res.status})`));
  }
  broadcastChange();
  return data as T;
}

export async function fetchBootstrap(opts?: { signal?: AbortSignal }): Promise<BootstrapPayload> {
  let res: Response;
  try {
    res = await fetch('/api/v2/bootstrap', { credentials: 'same-origin', signal: opts?.signal });
  } catch (err) {
    if (opts?.signal?.aborted || (err instanceof DOMException && err.name === 'AbortError')) throw err;
    void verifyConnectionOrLock();
    throw new SyncOfflineError();
  }
  if (res.status === 401) handle401();
  if (res.status >= 502) void verifyConnectionOrLock();
  else if (res.status < 500) markSyncAlive();
  if (!res.ok) throw new Error(`Bootstrap failed (${res.status})`);
  return res.json() as Promise<BootstrapPayload>;
}

/** Subscribe to Server-Sent Events (`/api/v3/stream`) for real-time cross-device sync (`D16`). */
export function subscribeLiveStream(
  onEvent: (topic: string) => void,
  onStateChange?: (connected: boolean) => void
): () => void {
  if (typeof EventSource === 'undefined') return () => {};
  const es = new EventSource('/api/v3/stream');
  const topics = [
    'auth',
    'inbox',
    'calm_mail',
    'mail_sync',
    'intake',
    'support',
    'pipeline',
    'contacts',
    'banquet',
    'docs',
    'accounting',
    'pos',
    'kds',
    'delivery',
    'sign',
    'workflow',
    'workflows',
    'projects',
    'marketing',
    'social_autopilot',
    'edge_ops',
    'diagnostics',
    'facility',
    'science_lab',
    'ngo',
    'inventory',
    'team',
    'security',
    'approvals',
    'transports',
    'ui_surface',
    'blackbox',
    'forge',
    'compliance',
    'meetings',
    'tse_alert',
    'workspace',
    'reconnect',
  ];
  const handlers: Array<[string, EventListener]> = topics.map((t) => {
    const fn: EventListener = () => onEvent(t);
    es.addEventListener(t, fn);
    return [t, fn];
  });
  let wasDisconnected = false;
  es.onopen = () => {
    onStateChange?.(true);
    if (wasDisconnected) {
      wasDisconnected = false;
      onEvent('reconnect');
    }
  };
  es.onerror = () => {
    wasDisconnected = true;
    onStateChange?.(false);
  };
  es.onmessage = () => onEvent('message');
  return () => {
    for (const [t, fn] of handlers) {
      es.removeEventListener(t, fn);
    }
    es.close();
  };
}

export async function postPublicJson<T = Record<string, unknown>>(
  url: string,
  body: unknown = {}
): Promise<T> {
  const res = await fetch(url, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(body),
  });
  const data = (await res.json().catch(() => ({}))) as Record<string, unknown>;
  if (!res.ok || data.ok === false) {
    throw new Error(extractApiError(data, `Request failed (${res.status})`));
  }
  return data as T;
}

export async function postJson<T = Record<string, unknown>>(
  url: string,
  body: unknown = {}
): Promise<T> {
  assertSyncWritable();
  let res: Response;
  try {
    res = await fetch(url, {
      method: 'POST',
      credentials: 'same-origin',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify(body),
    });
  } catch {
    void verifyConnectionOrLock();
    throw new SyncOfflineError();
  }
  if (res.status === 401) handle401();
  if (res.status < 500) markSyncAlive();
  else if (res.status >= 502) void verifyConnectionOrLock();
  const data = (await res.json().catch(() => ({}))) as Record<string, unknown>;
  if (!res.ok || data.ok === false) {
    throw new Error(extractApiError(data, `Request failed (${res.status})`));
  }
  broadcastChange();
  return data as T;
}

export async function fetchAuthed(url: string, opts?: { signal?: AbortSignal }): Promise<Response> {
  let res: Response;
  try { res = await fetch(url, { credentials: 'same-origin', signal: opts?.signal }); } catch (err) {
    if (opts?.signal?.aborted || (err instanceof DOMException && err.name === 'AbortError')) throw err;
    void verifyConnectionOrLock(); throw new SyncOfflineError();
  }
  if (res.status === 401) handle401();
  if (res.status < 500) markSyncAlive(); else if (res.status >= 502) void verifyConnectionOrLock();
  return res;
}

export async function getJson<T = Record<string, unknown>>(
  url: string,
  opts?: { signal?: AbortSignal }
): Promise<T> {
  const res = await fetchAuthed(url, opts);
  const data = (await res.json().catch(() => ({}))) as Record<string, unknown>;
  if (!res.ok || data.ok === false) {
    throw new ApiHttpError(res.status, extractApiError(data, `Request failed (${res.status})`));
  }
  return data as T;
}

export async function putJson<T = Record<string, unknown>>(
  url: string,
  body: Record<string, unknown> = {}
): Promise<T> {
  assertSyncWritable();
  let res: Response;
  try {
    res = await fetch(url, {
      method: 'PUT',
      credentials: 'same-origin',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify(body),
    });
  } catch {
    void verifyConnectionOrLock();
    throw new SyncOfflineError();
  }
  if (res.status === 401) handle401();
  if (res.status < 500) markSyncAlive();
  else if (res.status >= 502) void verifyConnectionOrLock();
  const data = (await res.json().catch(() => ({}))) as Record<string, unknown>;
  if (!res.ok || data.ok === false) {
    throw new Error(extractApiError(data, `Request failed (${res.status})`));
  }
  broadcastChange();
  return data as T;
}

export async function patchJson<T = Record<string, unknown>>(
  url: string,
  body: Record<string, unknown> = {}
): Promise<T> {
  assertSyncWritable();
  let res: Response;
  try {
    res = await fetch(url, {
      method: 'PATCH',
      credentials: 'same-origin',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify(body),
    });
  } catch {
    void verifyConnectionOrLock();
    throw new SyncOfflineError();
  }
  if (res.status === 401) handle401();
  if (res.status < 500) markSyncAlive();
  else if (res.status >= 502) void verifyConnectionOrLock();
  const data = (await res.json().catch(() => ({}))) as Record<string, unknown>;
  if (!res.ok || data.ok === false) {
    throw new Error(extractApiError(data, `Request failed (${res.status})`));
  }
  broadcastChange();
  return data as T;
}

export async function deleteJson<T = Record<string, unknown>>(url: string): Promise<T> {
  assertSyncWritable();
  let res: Response;
  try {
    res = await fetch(url, {
      method: 'DELETE',
      credentials: 'same-origin',
    });
  } catch {
    void verifyConnectionOrLock();
    throw new SyncOfflineError();
  }
  if (res.status === 401) handle401();
  if (res.status < 500) markSyncAlive();
  else if (res.status >= 502) void verifyConnectionOrLock();
  const data = (await res.json().catch(() => ({}))) as Record<string, unknown>;
  if (!res.ok || data.ok === false) {
    throw new Error(extractApiError(data, `Request failed (${res.status})`));
  }
  broadcastChange();
  return data as T;
}

export async function uploadDocumentFile(
  file: File
): Promise<{ result: { outcome: string; document: DocVaultRow } }> {
  assertSyncWritable();
  const url = `/api/v2/docs/upload?filename=${encodeURIComponent(file.name)}`;
  let res: Response;
  try {
    res = await fetch(url, {
      method: 'POST',
      credentials: 'same-origin',
      headers: { 'Content-Type': file.type || 'application/octet-stream' },
      body: file,
    });
  } catch {
    void verifyConnectionOrLock();
    throw new SyncOfflineError();
  }
  if (res.status === 401) handle401();
  if (res.status < 500) markSyncAlive();
  else if (res.status >= 502) void verifyConnectionOrLock();
  const data = (await res.json().catch(() => ({}))) as Record<string, unknown>;
  if (!res.ok || data.ok === false) {
    throw new Error(String(data.error ?? `Upload failed (${res.status})`));
  }
  broadcastChange();
  return data as { result: { outcome: string; document: DocVaultRow } };
}

export interface SignedDownloadMeta {
  sha3?: string;
  signature?: string;
  backupCipher?: string;
}

export async function downloadWithRole(url: string, filename: string): Promise<SignedDownloadMeta> {
  const res = await fetchAuthed(url);
  if (!res.ok) {
    const err = (await res.json().catch(() => ({}))) as Record<string, unknown>;
    throw new Error(String(err.error ?? `Export failed (${res.status})`));
  }
  const sha3 = res.headers.get('x-statera-sha3-256') ?? undefined;
  const signature = res.headers.get('x-statera-signature') ?? undefined;
  const backupCipher = res.headers.get('x-statera-backup-cipher') ?? undefined;
  const disp = res.headers.get('content-disposition') ?? '';
  const serverName = disp.match(/filename="([^"]+)"/)?.[1];
  const blob = await res.blob();
  const href = URL.createObjectURL(blob);
  const a = document.createElement('a');
  a.href = href; a.download = serverName || filename;
  document.body.appendChild(a); a.click(); a.remove();
  window.setTimeout(() => URL.revokeObjectURL(href), 10_000);
  return { sha3, signature, backupCipher };
}

export async function fetchDocDetail(id: number): Promise<{ document: DocVaultRow; extracted_text: string; has_binary: boolean }> {
  const res = await fetchAuthed(`/api/v2/docs/${id}`);
  if (!res.ok) throw new Error(`Doc fetch failed (${res.status})`);
  return res.json() as Promise<{ document: DocVaultRow; extracted_text: string; has_binary: boolean }>;
}

export async function fetchChatter(recordType: string, recordId: number): Promise<ChatterItem[]> {
  const res = await fetchAuthed(`/api/v2/chatter/${encodeURIComponent(recordType)}/${recordId}`);
  if (!res.ok) throw new Error(`Failed to load activity feed (HTTP ${res.status})`);
  const data = (await res.json()) as { items?: ChatterItem[] };
  return data.items ?? [];
}

export function safeExternalHref(raw?: string | null, allowed: readonly string[] = ['https:', 'http:']): string | null {
  const s = (raw ?? '').trim();
  if (!s) return null;
  try {
    const u = new URL(s);
    return allowed.includes(u.protocol.toLowerCase()) ? u.toString() : null;
  } catch { return null; }
}

export function fmtEur(minor: number): string {
  return new Intl.NumberFormat('de-DE', { style: 'currency', currency: 'EUR', minimumFractionDigits: 2 }).format((minor || 0) / 100);
}

export function fmtEurCompact(minor: number): string {
  return new Intl.NumberFormat('de-DE', { style: 'currency', currency: 'EUR', maximumFractionDigits: 0 }).format((minor || 0) / 100);
}

/**
 * Locale-safe EUR string to integer cents (`1.234,56` -> `123456`, `1,234.56` -> `123456`,
 * `12,50` -> `1250`, `1.200` -> `120000`, `12.50` -> `1250`). Prevents 1000× German separator bugs.
 */
export function parseEurToMinor(raw: string): number {
  const cleaned = raw.trim().replace(/[€\s\u00a0]/g, '');
  if (!cleaned) return 0;
  let normalized = cleaned;
  const lastComma = cleaned.lastIndexOf(',');
  const lastDot = cleaned.lastIndexOf('.');
  if (lastComma >= 0 && lastDot >= 0) {
    normalized = lastComma > lastDot ? cleaned.replace(/\./g, '').replace(',', '.') : cleaned.replace(/,/g, '');
  } else if (lastComma >= 0) {
    const after = cleaned.slice(lastComma + 1);
    normalized = after.length === 3 && /^\d{3}$/.test(after) ? cleaned.replace(/,/g, '') : cleaned.replace(',', '.');
  } else if (lastDot >= 0 && /^\d{3}$/.test(cleaned.slice(lastDot + 1))) {
    normalized = cleaned.replace(/\./g, '');
  }
  const n = Number.parseFloat(normalized);
  return !Number.isFinite(n) || n < 0 ? 0 : Math.round(n * 100);
}

export function fmtShortDate(iso: string): string {
  if (!iso) return '—';
  const parts = iso.slice(0, 10).split('-');
  return parts.length === 3 ? `${parts[2]}.${parts[1]}.${parts[0]}` : iso;
}
export function fmtDateTime(iso: string): string {
  if (!iso) return '—';
  const datePart = fmtShortDate(iso.slice(0, 10));
  const m = iso.match(/T(\d{2}:\d{2})/);
  return m ? `${datePart} · ${m[1]}` : datePart;
}
export { humanizeEnum } from './humanize';
