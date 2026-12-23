import { useCallback, useEffect, useRef, useState } from 'react';
import { Check, CheckCheck, FileStack, X } from 'lucide-react';
import type { BootstrapPayload } from '../types';
import { ApiHttpError, UnauthorizedError, getJson, postJson } from '../api';

interface IntakeItemRow {
  id: number;
  company_id: number;
  batch_key: string;
  source_kind: string;
  source_path: string;
  target_domain: string;
  title: string;
  summary: string;
  confidence_bps: number;
  status: string;
  reasoning: string;
}

interface Props {
  data: BootstrapPayload;
  onRefresh: () => Promise<void>;
  onNotify: (msg: string, isError?: boolean) => void;
}

const DOMAIN_META: Record<string, { label: string; dest: string }> = {
  document: { label: 'Document', dest: 'Documents Archive' },
  vendor_bill: { label: 'Vendor Bill', dest: 'Accounting → Vendor Bills' },
  email: { label: 'Email', dest: 'Inbox & Contacts' },
  contact: { label: 'Contact', dest: 'Contacts Directory' },
  opportunity: { label: 'Pipeline Deal', dest: 'CRM Pipeline' },
  banquet_booking: { label: 'Banquet', dest: 'Banquet Calendar' },
  menu_item: { label: 'Menu Item', dest: 'POS Menu & Prices' },
  property_lease: { label: 'Property Lease', dest: 'Real Estate & Leases' },
  contract: { label: 'Contract', dest: 'Contracts & E-Sign' },
};

export function IntakeQueuePanel({ data, onRefresh, onNotify }: Props) {
  const [items, setItems] = useState<IntakeItemRow[]>([]);
  const [accessDenied, setAccessDenied] = useState(false);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [busyId, setBusyId] = useState<number | 'batch' | null>(null);
  const reqIdRef = useRef(0);
  const canEdit = Boolean(data.capabilities?.mutate_ledger);
  const stagedHint = data.intake_summary?.staged ?? 0;

  useEffect(() => {
    setItems([]);
    setLoadError(null);
  }, [data.company.id]);

  const loadQueue = useCallback(async (signal?: AbortSignal) => {
    const reqId = ++reqIdRef.current;
    try {
      const res = await getJson<{ ok: boolean; items?: IntakeItemRow[] }>(
        '/api/v3/intake/items?status=staged&limit=40',
        { signal }
      );
      if (signal?.aborted || reqId !== reqIdRef.current) return;
      setAccessDenied(false);
      setLoadError(null);
      if (res.ok) setItems(res.items ?? []);
    } catch (err) {
      if (signal?.aborted || reqId !== reqIdRef.current || (err instanceof DOMException && err.name === 'AbortError')) return;
      if (err instanceof UnauthorizedError || (err instanceof ApiHttpError && (err.status === 401 || err.status === 403))) {
        setAccessDenied(true);
        setLoadError(null);
        setItems([]);
      } else {
        setLoadError(err instanceof Error ? err.message : 'Could not load intake review queue');
      }
    }
  }, []);

  useEffect(() => {
    const ac = new AbortController();
    void loadQueue(ac.signal);
    return () => ac.abort();
  }, [loadQueue, stagedHint, data.event_seq, data.company.id]);

  const commitOne = async (item: IntakeItemRow) => {
    setBusyId(item.id);
    try {
      await postJson(`/api/v3/intake/items/${item.id}/commit`, {});
      const meta = DOMAIN_META[item.target_domain] ?? { label: item.target_domain, dest: 'Workspace' };
      onNotify(`Filed "${item.title}" → ${meta.dest}`);
      await Promise.all([loadQueue(), onRefresh()]);
    } catch (err) {
      onNotify(err instanceof Error ? err.message : String(err), true);
    } finally {
      setBusyId(null);
    }
  };

  const rejectOne = async (item: IntakeItemRow) => {
    setBusyId(item.id);
    try {
      await postJson(`/api/v3/intake/items/${item.id}/reject`, { reason: 'Dismissed in review queue' });
      onNotify(`Dismissed "${item.title}"`);
      await Promise.all([loadQueue(), onRefresh()]);
    } catch (err) {
      onNotify(err instanceof Error ? err.message : String(err), true);
    } finally {
      setBusyId(null);
    }
  };

  const reassignEntity = async (item: IntakeItemRow, targetCompanyId: number) => {
    setBusyId(item.id);
    try {
      await postJson(`/api/v3/intake/items/${item.id}/reassign`, { target_company_id: targetCompanyId });
      const ent = data.company_entities.find((c) => c.id === targetCompanyId);
      onNotify(`Moved "${item.title}" to ${ent?.name ?? `Entity #${targetCompanyId}`}`);
      await Promise.all([loadQueue(), onRefresh()]);
    } catch (err) {
      onNotify(err instanceof Error ? err.message : String(err), true);
    } finally {
      setBusyId(null);
    }
  };

  const readyItems = items.filter((i) => i.confidence_bps >= 9000);

  const approveAllReady = async () => {
    if (readyItems.length === 0) return;
    setBusyId('batch');
    try {
      const res = await postJson<{ committed?: number; errors?: Array<{ id: number; error: string }> }>(
        '/api/v3/intake/commit-batch',
        { ids: readyItems.map((i) => i.id) }
      );
      const okCount = res.committed ?? 0;
      const failList = res.errors ?? [];
      if (failList.length > 0) {
        onNotify(
          `Filed ${okCount} item${okCount === 1 ? '' : 's'}; ${failList.length} failed (${failList[0].error})`,
          true
        );
      } else {
        onNotify(`Filed ${okCount} ready item${okCount === 1 ? '' : 's'} into your workspace`);
      }
      await Promise.all([loadQueue(), onRefresh()]);
    } catch (err) {
      onNotify(err instanceof Error ? err.message : String(err), true);
    } finally {
      setBusyId(null);
    }
  };

  if (accessDenied) return null;
  if (loadError && items.length === 0) {
    return (
      <div role="alert" className="card card-pad" style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', gap: 10, flexWrap: 'wrap' }}>
        <span style={{ fontSize: 12.5, color: 'var(--danger)' }}>Could not load intake queue: {loadError}</span>
        <button type="button" className="btn btn-sm" onClick={() => void loadQueue()}>Retry</button>
      </div>
    );
  }
  if (items.length === 0) return null;

  return (
    <div className="card organic-stage" data-testid="intake-queue-panel" style={{ borderColor: 'color-mix(in srgb, var(--warn) 30%, var(--border))' }}>
      <div className="card-head" style={{ background: 'color-mix(in srgb, var(--warn-soft) 45%, var(--surface))' }}>
        <div style={{ display: 'flex', alignItems: 'center', gap: 8 }}>
          <FileStack size={16} style={{ color: 'var(--warn)' }} />
          <div>
            <h3 className="card-title">Smart Intake Queue ({items.length} awaiting your glance)</h3>
            <div style={{ fontSize: 11.5, color: 'var(--ink-muted)' }}>
              Review proposed folders and entities before filing: nothing touches your ledger until you approve.
            </div>
          </div>
        </div>
        {canEdit && readyItems.length > 0 && (
          <button
            type="button"
            className="btn btn-sm btn-primary"
            disabled={busyId !== null}
            onClick={() => void approveAllReady()}
            data-testid="intake-approve-all-ready"
          >
            <CheckCheck size={14} /> {busyId === 'batch' ? 'Filing…' : `Approve Ready (${readyItems.length})`}
          </button>
        )}
      </div>

      <div style={{ display: 'flex', flexDirection: 'column' }}>
        {items.map((item) => {
          const pct = Math.min(100, Math.round(item.confidence_bps / 100));
          const isReady = pct >= 90;
          const meta = DOMAIN_META[item.target_domain] ?? { label: item.target_domain, dest: 'Workspace' };
          return (
            <div
              key={item.id}
              data-testid={`intake-item-${item.id}`}
              style={{
                display: 'flex',
                alignItems: 'flex-start',
                justifyContent: 'space-between',
                gap: 12,
                padding: '12px 18px',
                borderBottom: '1px solid var(--border)',
                flexWrap: 'wrap',
              }}
            >
              <div style={{ minWidth: 0, flex: '1 1 260px' }}>
                <div style={{ display: 'flex', alignItems: 'center', gap: 7, flexWrap: 'wrap' }}>
                  <span className="badge badge-brand">{meta.label}</span>
                  <strong style={{ fontSize: 13.5 }}>{item.title}</strong>
                  <span style={{ display: 'inline-flex', alignItems: 'center', gap: 5, fontSize: 11.5, color: isReady ? 'var(--ok)' : 'var(--warn)', fontWeight: 600 }}>
                    <span className="confidence-bar">
                      <span className={`confidence-bar-fill ${isReady ? '' : 'review'}`} style={{ width: `${pct}%` }} />
                    </span>
                    {pct}% {isReady ? 'Ready' : 'Needs glance'}
                  </span>
                </div>
                <div style={{ fontSize: 12, color: 'var(--ink-muted)', marginTop: 4 }}>
                  Files into <strong>{data.company.name}</strong> → <strong>{meta.dest}</strong>
                  {item.source_path ? ` · from ${item.source_path.split('/').pop()}` : ''}
                </div>
                {(item.reasoning || item.summary) && (
                  <div style={{ fontSize: 12, color: 'var(--ink-secondary)', marginTop: 3 }}>
                    {item.reasoning || item.summary}
                  </div>
                )}
              </div>

              {canEdit && (
                <div style={{ display: 'flex', alignItems: 'center', gap: 6, flexWrap: 'wrap' }}>
                  {data.company_entities.length > 1 && (
                    <select
                      className="select"
                      aria-label={`Assign entity for ${item.title}`}
                      style={{ width: 'auto', minHeight: 30, padding: '3px 8px', fontSize: 11.5 }}
                      value={item.company_id}
                      disabled={busyId !== null}
                      onChange={(e) => void reassignEntity(item, Number(e.target.value))}
                    >
                      {data.company_entities.map((ent) => (
                        <option key={ent.id} value={ent.id}>{ent.name}</option>
                      ))}
                    </select>
                  )}
                  <button
                    type="button"
                    className="btn btn-sm btn-primary"
                    disabled={busyId !== null}
                    onClick={() => void commitOne(item)}
                    data-testid={`intake-commit-${item.id}`}
                  >
                    <Check size={13} /> {busyId === item.id ? 'Filing…' : 'Approve & File'}
                  </button>
                  <button
                    type="button"
                    className="btn btn-sm"
                    disabled={busyId !== null}
                    onClick={() => void rejectOne(item)}
                    title="Dismiss from queue"
                    aria-label={`Dismiss ${item.title} from review queue`}
                    data-testid={`intake-reject-${item.id}`}
                  >
                    <X size={13} />
                  </button>
                </div>
              )}
            </div>
          );
        })}
      </div>
    </div>
  );
}
