import type { DecisionCardItem } from '../../types';

export function floorPill(item: DecisionCardItem): string {
  if (item.t1_marked || item.floor === 'tier1_strict' || item.floor.endsWith('_t1')) return 'Tier-1 Strict · Local Device Only';
  if (item.art9_marked || item.floor === 'art9') return 'GDPR Art. 9 · Human Approval Required';
  if (item.floor === 'financial') return 'Human Approval Required · Financial / SEPA';
  if (item.floor === 'privilege') return 'Human Approval Required · Privilege';
  if (item.floor === 'external_send') return 'Human Approval Required · External Send';
  if (item.floor === 'destructive') return 'Human Approval Required · Irreversible';
  if (item.source_kind === 'release_candidate') return 'Human Approval Required · Release Candidate';
  if (item.floor === 'unknown') return 'Closed · Needs a Person';
  if (item.undo_class === 'local') return 'Local Only · Reversible';
  return 'Open · A person still decides';
}

export function batchable(item: DecisionCardItem): boolean {
  return item.delegable === true && item.floor === 'open' && !item.t1_marked && !item.art9_marked;
}

export function surpriseLine(bp: number, armed: boolean): string {
  const pct = (Number(bp) / 100).toFixed(1);
  return armed ? `${pct}% surprise · Auto armed` : 'Auto paused — review taste rules';
}

export function berlinStamp(raw: string | number | null | undefined): string {
  if (raw === null || raw === undefined || raw === '' || raw === 0) return '';
  const numeric = typeof raw === 'number' ? raw : Number(raw);
  const date = Number.isFinite(numeric) && numeric > 0
    ? new Date(numeric < 1e12 ? numeric * 1000 : numeric)
    : new Date(String(raw));
  if (Number.isNaN(date.getTime())) return String(raw);
  const formatted = new Intl.DateTimeFormat('en-GB', {
    timeZone: 'Europe/Berlin',
    dateStyle: 'medium',
    timeStyle: 'short',
  }).format(date);
  return `${formatted} Berlin`;
}

export function draftPreview(value: DecisionCardItem['draft_json']): string {
  if (value == null) return '';
  if (typeof value === 'string') return value;
  try {
    return JSON.stringify(value, null, 2);
  } catch {
    return String(value);
  }
}
