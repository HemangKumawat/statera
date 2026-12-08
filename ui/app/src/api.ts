import type { BootstrapPayload, ChatterItem, DocVaultRow, RoleKey } from './types';

let activeRole: RoleKey = (localStorage.getItem('statera_role') as RoleKey | null) ?? 'owner';

export function getActiveRole(): RoleKey {
  return activeRole;
}

export function setActiveRole(role: RoleKey): void {
  activeRole = role;
  localStorage.setItem('statera_role', role);
}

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

function roleHeaders(extra: Record<string, string> = {}): Record<string, string> {
  return {
    'X-Statera-Role': activeRole,
    ...extra,
  };
}

export async function fetchBootstrap(): Promise<BootstrapPayload> {
  const res = await fetch('/api/v2/bootstrap', {
    credentials: 'same-origin',
    headers: roleHeaders(),
  });
  if (!res.ok) throw new Error(`Bootstrap failed (${res.status})`);
  return res.json() as Promise<BootstrapPayload>;
}

export async function fetchLiveEvents(
  since: number
): Promise<{ seq: number; events: { seq: number; topic: string; summary: string; ts: string }[] }> {
  const res = await fetch(`/api/v2/events?since=${since}`, {
    credentials: 'same-origin',
    headers: roleHeaders(),
  });
  if (!res.ok) return { seq: since, events: [] };
  return res.json() as Promise<{ seq: number; events: { seq: number; topic: string; summary: string; ts: string }[] }>;
}

export async function postJson<T = Record<string, unknown>>(
  url: string,
  body: unknown = {}
): Promise<T> {
  const res = await fetch(url, {
    method: 'POST',
    credentials: 'same-origin',
    headers: roleHeaders({ 'Content-Type': 'application/json' }),
    body: JSON.stringify(body),
  });
  const data = (await res.json().catch(() => ({}))) as Record<string, unknown>;
  if (!res.ok || data.ok === false) {
    throw new Error(String(data.error ?? `Request failed (${res.status})`));
  }
  broadcastChange();
  return data as T;
}

export async function uploadDocumentFile(file: File): Promise<{ result: { outcome: string; document: DocVaultRow } }> {
  const url = `/api/v2/docs/upload?filename=${encodeURIComponent(file.name)}`;
  const res = await fetch(url, {
    method: 'POST',
    credentials: 'same-origin',
    headers: roleHeaders({ 'Content-Type': file.type || 'application/octet-stream' }),
    body: file,
  });
  const data = (await res.json().catch(() => ({}))) as Record<string, unknown>;
  if (!res.ok || data.ok === false) {
    throw new Error(String(data.error ?? `Upload failed (${res.status})`));
  }
  broadcastChange();
  return data as { result: { outcome: string; document: DocVaultRow } };
}

export async function downloadWithRole(url: string, filename: string): Promise<void> {
  const res = await fetch(url, {
    credentials: 'same-origin',
    headers: roleHeaders(),
  });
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
  const res = await fetch(`/api/v2/docs/${id}`, {
    credentials: 'same-origin',
    headers: roleHeaders(),
  });
  if (!res.ok) throw new Error(`Doc fetch failed (${res.status})`);
  return res.json() as Promise<{ document: DocVaultRow; extracted_text: string; has_binary: boolean }>;
}

export async function fetchChatter(recordType: string, recordId: number): Promise<ChatterItem[]> {
  const res = await fetch(`/api/v2/chatter/${encodeURIComponent(recordType)}/${recordId}`, {
    credentials: 'same-origin',
    headers: roleHeaders(),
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
