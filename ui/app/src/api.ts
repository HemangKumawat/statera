import type { AuthSession, BootstrapPayload, ChatterItem, DocVaultRow } from './types';

function broadcastChange(): void {
  try {
    if (typeof BroadcastChannel !== 'undefined') {
      const ch = new BroadcastChannel('statera-live');
      ch.postMessage({ type: 'refresh', ts: Date.now() });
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

export async function fetchMe(): Promise<{ session: AuthSession; fiscal_mode: string } | null> {
  const res = await fetch('/api/v3/auth/me', { credentials: 'same-origin' });
  if (res.status === 401) return null;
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

export async function fetchBootstrap(): Promise<BootstrapPayload> {
  const res = await fetch('/api/v2/bootstrap', { credentials: 'same-origin' });
  if (res.status === 401) throw new UnauthorizedError();
  if (!res.ok) throw new Error(`Bootstrap failed (${res.status})`);
  return res.json() as Promise<BootstrapPayload>;
}

/** Subscribe to Server-Sent Events (`/api/v3/stream`) for real-time cross-device sync (`D16`). */
export function subscribeLiveStream(onEvent: (topic: string) => void): () => void {
  if (typeof EventSource === 'undefined') return () => {};
  const es = new EventSource('/api/v3/stream');
  const topics = [
    'auth',
    'inbox',
    'pipeline',
    'contacts',
    'banquet',
    'docs',
    'accounting',
    'pos',
    'kds',
    'sign',
    'workflows',
    'projects',
    'marketing',
    'inventory',
    'team',
    'security',
    'approvals',
  ];
  const handlers: Array<[string, EventListener]> = topics.map((t) => {
    const fn: EventListener = () => onEvent(t);
    es.addEventListener(t, fn);
    return [t, fn];
  });
  es.onmessage = () => onEvent('message');
  return () => {
    for (const [t, fn] of handlers) {
      es.removeEventListener(t, fn);
    }
    es.close();
  };
}

export async function postJson<T = Record<string, unknown>>(
  url: string,
  body: unknown = {}
): Promise<T> {
  const res = await fetch(url, {
    method: 'POST',
    credentials: 'same-origin',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(body),
  });
  if (res.status === 401) throw new UnauthorizedError();
  const data = (await res.json().catch(() => ({}))) as Record<string, unknown>;
  if (!res.ok || data.ok === false) {
    throw new Error(String(data.error ?? `Request failed (${res.status})`));
  }
  broadcastChange();
  return data as T;
}

export async function uploadDocumentFile(
  file: File
): Promise<{ result: { outcome: string; document: DocVaultRow } }> {
  const url = `/api/v2/docs/upload?filename=${encodeURIComponent(file.name)}`;
  const res = await fetch(url, {
    method: 'POST',
    credentials: 'same-origin',
    headers: { 'Content-Type': file.type || 'application/octet-stream' },
    body: file,
  });
  if (res.status === 401) throw new UnauthorizedError();
  const data = (await res.json().catch(() => ({}))) as Record<string, unknown>;
  if (!res.ok || data.ok === false) {
    throw new Error(String(data.error ?? `Upload failed (${res.status})`));
  }
  broadcastChange();
  return data as { result: { outcome: string; document: DocVaultRow } };
}

export async function downloadWithRole(url: string, filename: string): Promise<void> {
  const res = await fetch(url, { credentials: 'same-origin' });
  if (res.status === 401) throw new UnauthorizedError();
  if (!res.ok) {
    const err = (await res.json().catch(() => ({}))) as Record<string, unknown>;
    throw new Error(String(err.error ?? `Export failed (${res.status})`));
  }
  const blob = await res.blob();
  const href = URL.createObjectURL(blob);
  const a = document.createElement('a');
  a.href = href;
  a.download = filename;
  document.body.appendChild(a);
  a.click();
  a.remove();
  URL.revokeObjectURL(href);
}

export async function fetchDocDetail(
  id: number
): Promise<{ document: DocVaultRow; extracted_text: string; has_binary: boolean }> {
  const res = await fetch(`/api/v2/docs/${id}`, { credentials: 'same-origin' });
  if (res.status === 401) throw new UnauthorizedError();
  if (!res.ok) throw new Error(`Doc fetch failed (${res.status})`);
  return res.json() as Promise<{ document: DocVaultRow; extracted_text: string; has_binary: boolean }>;
}

export async function fetchChatter(recordType: string, recordId: number): Promise<ChatterItem[]> {
  const res = await fetch(`/api/v2/chatter/${encodeURIComponent(recordType)}/${recordId}`, {
    credentials: 'same-origin',
  });
  if (!res.ok) return [];
  const data = (await res.json()) as { items?: ChatterItem[] };
  return data.items ?? [];
}

export function fmtEur(minor: number): string {
  const val = (minor || 0) / 100;
  return new Intl.NumberFormat('de-DE', {
    style: 'currency',
    currency: 'EUR',
    minimumFractionDigits: 2,
  }).format(val);
}

export function fmtEurCompact(minor: number): string {
  const val = (minor || 0) / 100;
  return new Intl.NumberFormat('de-DE', {
    style: 'currency',
    currency: 'EUR',
    maximumFractionDigits: 0,
  }).format(val);
}

export function parseEurToMinor(raw: string): number {
  const normalized = raw.trim().replace(/\s/g, '').replace(',', '.');
  const n = Number.parseFloat(normalized);
  if (!Number.isFinite(n) || n < 0) return 0;
  return Math.round(n * 100);
}

export function fmtShortDate(iso: string): string {
  if (!iso) return '—';
  const clean = iso.slice(0, 10);
  const parts = clean.split('-');
  if (parts.length !== 3) return iso;
  return `${parts[2]}.${parts[1]}.${parts[0]}`;
}

export function fmtDateTime(iso: string): string {
  if (!iso) return '—';
  const datePart = fmtShortDate(iso.slice(0, 10));
  const timeMatch = iso.match(/T(\d{2}:\d{2})/);
  return timeMatch ? `${datePart} · ${timeMatch[1]}` : datePart;
}
