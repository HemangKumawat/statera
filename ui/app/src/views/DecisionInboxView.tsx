import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { ShieldCheck } from 'lucide-react';
import type { DecisionCardItem, DecisionInboxPayload, DecisionVerdict, RoleKey } from '../types';
import { getJson, postJson } from '../api';
import { DecisionDetail } from './decisions/DecisionDetail';
import { DecisionPiles } from './decisions/DecisionPiles';
import { TasteRulesPane } from './decisions/TasteRulesPane';
import { batchable, berlinStamp, surpriseLine } from './decisions/labels';

interface Props {
  fiscalMode?: string;
  onRefresh: () => Promise<void>;
  onNotify: (msg: string, isError?: boolean) => void;
  isOwner?: boolean;
  currentRole?: RoleKey;
}

interface Extra {
  edited_json?: unknown;
  note?: string;
  defer_hours?: number;
  delegate_email?: string;
}

function normalize(raw: DecisionInboxPayload): DecisionInboxPayload {
  return {
    ...raw,
    now: raw.now ?? [],
    glance: raw.glance ?? [],
    quiet: raw.quiet ?? [],
    resolved: raw.resolved ?? [],
    taste_rules: raw.taste_rules ?? [],
    counts: raw.counts ?? { now: 0, glance: 0, quiet: 0, resolved: 0, rules: 0 },
    lean_theorems: raw.lean_theorems ?? 0,
    surprise_bp: raw.surprise_bp ?? 0,
  };
}

function typingTarget(target: EventTarget | null): boolean {
  if (!(target instanceof HTMLElement)) return false;
  const tag = target.tagName;
  return tag === 'INPUT' || tag === 'TEXTAREA' || tag === 'SELECT' || target.isContentEditable;
}

export function DecisionInboxView({ fiscalMode, onRefresh, onNotify }: Props) {
  const [inbox, setInbox] = useState<DecisionInboxPayload | null>(null);
  const [err, setErr] = useState('');
  const [glanceOpen, setGlanceOpen] = useState(false);
  const [quietOpen, setQuietOpen] = useState(false);
  const [selectedId, setSelectedId] = useState<string | null>(null);
  const [composer, setComposer] = useState<'edit' | 'delegate' | null>(null);
  const [busy, setBusy] = useState(false);
  const [dwellReady, setDwellReady] = useState(false);
  const openedAt = useRef(Date.now());
  const detailRef = useRef<HTMLDivElement | null>(null);
  const reqIdRef = useRef(0);

  const load = useCallback(async (signal?: AbortSignal) => {
    const reqId = ++reqIdRef.current;
    try {
      const res = await getJson<DecisionInboxPayload>('/api/v3/decisions/inbox', { signal });
      if (signal?.aborted || reqId !== reqIdRef.current) return;
      setInbox(normalize(res));
      setErr('');
    } catch (e) {
      if (signal?.aborted || reqId !== reqIdRef.current || (e instanceof DOMException && e.name === 'AbortError')) return;
      setErr(e instanceof Error ? e.message : String(e));
    }
  }, []);

  useEffect(() => {
    const ac = new AbortController();
    void load(ac.signal);
    return () => ac.abort();
  }, [load]);

  const cards = useMemo(() => {
    if (!inbox) return [] as DecisionCardItem[];
    return [...inbox.now, ...inbox.glance, ...inbox.quiet, ...inbox.resolved];
  }, [inbox]);

  const visible = useMemo(() => {
    if (!inbox) return [] as DecisionCardItem[];
    const rows = [...inbox.now];
    if (glanceOpen) rows.push(...inbox.glance);
    if (quietOpen) rows.push(...inbox.quiet, ...inbox.resolved);
    return rows;
  }, [inbox, glanceOpen, quietOpen]);

  useEffect(() => {
    if (!inbox) return;
    setSelectedId((cur) => {
      if (cur && cards.some((item) => String(item.id) === cur)) return cur;
      const first = inbox.now[0] ?? cards[0];
      return first ? String(first.id) : null;
    });
  }, [inbox, cards]);

  const selected = cards.find((item) => String(item.id) === selectedId) ?? null;

  useEffect(() => {
    openedAt.current = Date.now();
    setDwellReady(false);
    setComposer(null);
    if (!selected?.delegable) return;
    const timer = window.setTimeout(() => setDwellReady(true), 1500);
    return () => window.clearTimeout(timer);
  }, [selectedId, selected?.delegable]);

  useEffect(() => {
    if (!selectedId || !window.matchMedia('(max-width: 860px)').matches) return;
    detailRef.current?.scrollIntoView({ behavior: 'smooth', block: 'start' });
  }, [selectedId]);

  const reload = useCallback(async () => {
    await Promise.all([load(), onRefresh()]);
  }, [load, onRefresh]);

  const decide = useCallback(async (verdict: DecisionVerdict, extra?: Extra) => {
    if (!selected) return;
    if (extra?.note === '__invalid_json__') {
      onNotify('Draft needs valid JSON before Edit & Approve', true);
      return;
    }
    if (verdict === 'delegate' && !extra?.delegate_email?.includes('@')) {
      onNotify('A colleague email is needed to delegate', true);
      return;
    }
    if (verdict === 'learn_similar' && (!selected.delegable || Date.now() - openedAt.current < 1500)) return;
    setBusy(true);
    try {
      await postJson(`/api/v3/decisions/${encodeURIComponent(String(selected.id))}/decide`, {
        verdict,
        payload_hash: selected.payload_hash,
        dwell_ms: Math.max(0, Date.now() - openedAt.current),
        ...extra,
        note: extra?.note === '__invalid_json__' ? undefined : extra?.note,
      });
      onNotify(verdict === 'reject' ? 'Declined' : 'Decision recorded');
      await reload();
    } catch (e) {
      onNotify(e instanceof Error ? e.message : String(e), true);
    } finally {
      setBusy(false);
    }
  }, [selected, onNotify, reload]);

  const batch = async () => {
    if (!inbox) return;
    const items = inbox.glance.filter(batchable).slice(0, 5).map((item) => ({ id: item.id, payload_hash: item.payload_hash }));
    if (items.length === 0) return;
    setBusy(true);
    try {
      await postJson('/api/v3/decisions/batch-approve', { items });
      onNotify(`Approved ${items.length} open item${items.length === 1 ? '' : 's'}`);
      await reload();
    } catch (e) {
      onNotify(e instanceof Error ? e.message : String(e), true);
    } finally {
      setBusy(false);
    }
  };

  const seed = async () => {
    setBusy(true);
    try {
      await postJson('/api/v3/decisions/seed-starter', {});
      onNotify('Starter examples loaded');
      await reload();
    } catch (e) {
      onNotify(e instanceof Error ? e.message : String(e), true);
    } finally {
      setBusy(false);
    }
  };

  const ruleCall = async (id: string | number, path: 'quarantine' | 'restore') => {
    setBusy(true);
    try {
      const url = `/api/v3/decisions/rules/${encodeURIComponent(String(id))}/${path}`;
      await postJson(url, path === 'quarantine' ? { reason: 'Paused from the Decision Inbox' } : {});
      onNotify(path === 'quarantine' ? 'Rule paused' : 'Rule restored to prompt');
      await reload();
    } catch (e) {
      onNotify(e instanceof Error ? e.message : String(e), true);
    } finally {
      setBusy(false);
    }
  };

  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      if (event.metaKey || event.ctrlKey || event.altKey || event.repeat) return;
      if (typingTarget(event.target)) return;
      const key = event.key.toLowerCase();
      if (key === 'escape') {
        setComposer(null);
        return;
      }
      if (key === 'j' || key === 'k') {
        if (visible.length === 0) return;
        event.preventDefault();
        const idx = visible.findIndex((item) => String(item.id) === selectedId);
        const next = key === 'j' ? Math.min(visible.length - 1, Math.max(0, idx) + (idx < 0 ? 0 : 1)) : Math.max(0, idx < 0 ? 0 : idx - 1);
        const row = visible[next];
        if (row) setSelectedId(String(row.id));
        return;
      }
      if (composer) return;
      if (key === 'a') void decide('approve');
      else if (key === 'e') setComposer('edit');
      else if (key === 'd') void decide('defer', { defer_hours: 24 });
      else if (key === 'x') void decide('reject');
      else if (key === 'h') setComposer('delegate');
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [visible, selectedId, composer, decide]);

  if (err && !inbox) {
    return (
      <div role="alert" className="card card-pad calm-touch" style={{ borderColor: 'var(--danger)', color: 'var(--danger)' }}>
        <strong>Decision Inbox unavailable.</strong> {err}
        <div style={{ marginTop: 10 }}><button type="button" className="btn" onClick={() => void load()}>Try again</button></div>
      </div>
    );
  }
  if (!inbox) {
    return (
      <div className="kpi-grid">
        <div className="skeleton col-3" style={{ height: 96 }} />
        <div className="skeleton col-3" style={{ height: 96 }} />
        <div className="skeleton col-3" style={{ height: 96 }} />
        <div className="skeleton col-3" style={{ height: 96 }} />
        <div className="skeleton col-12" style={{ height: 360 }} />
      </div>
    );
  }

  const empty = cards.length === 0 && inbox.taste_rules.length === 0;
  const sendUntil = berlinStamp(inbox.external_send_until);

  return (
    <div className="calm-touch" style={{ display: 'flex', flexDirection: 'column', gap: 16 }}>
      {err && (
        <div role="alert" className="card card-pad" style={{ borderColor: 'var(--danger)', color: 'var(--danger)', display: 'flex', justifyContent: 'space-between', alignItems: 'center', gap: 10, fontSize: 13 }}>
          <span>Could not refresh Decision Inbox: {err}</span>
          <button type="button" className="btn btn-sm" onClick={() => void load()}>Retry</button>
        </div>
      )}
      <div className="kpi-grid">
        <div className="card kpi-card col-3"><div className="kpi-label">Now</div><div className="kpi-value num">{inbox.counts.now}</div></div>
        <div className="card kpi-card col-3"><div className="kpi-label">Glance</div><div className="kpi-value num">{inbox.counts.glance}</div></div>
        <div className="card kpi-card col-3"><div className="kpi-label">Quiet</div><div className="kpi-value num">{inbox.counts.quiet}</div><div className="kpi-sub">{inbox.counts.resolved} handled</div></div>
        <div className="card kpi-card col-3">
          <div className="kpi-label">Surprise</div>
          <div className="kpi-value" style={{ fontSize: 16 }}>{surpriseLine(inbox.surprise_bp, inbox.autos_armed)}</div>
          {!inbox.autos_armed && <div className="kpi-sub">{(Number(inbox.surprise_bp) / 100).toFixed(1)}% surprise</div>}
        </div>
      </div>
      <div className="card card-pad" style={{ display: 'flex', justifyContent: 'space-between', gap: 10, flexWrap: 'wrap', alignItems: 'center' }}>
        <div style={{ display: 'flex', gap: 8, flexWrap: 'wrap', alignItems: 'center' }}>
          <span className="badge badge-ok"><ShieldCheck size={12} /> Safety Guardrails Active</span>
          <span className="badge badge-neutral">
            {inbox.pack === 'community' ? 'Community' : inbox.pack === 'hospitality' ? 'Hospitality' : inbox.pack === 'lab' ? 'Science Lab' : 'Personal'}
          </span>
          {sendUntil && <span className="badge badge-info">External send until {sendUntil}</span>}
        </div>
        {empty && fiscalMode === 'dev_sandbox' && <button type="button" className="btn btn-primary" disabled={busy} onClick={() => void seed()}>Load Starter Examples</button>}
      </div>
      <div style={{ display: 'flex', gap: 12, flexWrap: 'wrap', color: 'var(--ink-secondary)', fontSize: 12.5 }}>
        <span><kbd>J</kbd>/<kbd>K</kbd> move</span>
        <span><kbd>A</kbd> approve</span>
        <span><kbd>E</kbd> edit</span>
        <span><kbd>D</kbd> defer</span>
        <span><kbd>H</kbd> hand off</span>
        <span><kbd>X</kbd> decline</span>
      </div>
      <div className="di-split">
        <div style={{ display: 'flex', flexDirection: 'column', gap: 12 }}>
          <DecisionPiles
            now={inbox.now}
            glance={inbox.glance}
            quiet={inbox.quiet}
            resolved={inbox.resolved}
            glanceOpen={glanceOpen}
            quietOpen={quietOpen}
            selectedId={selectedId}
            busy={busy}
            onToggleGlance={() => setGlanceOpen((v) => !v)}
            onToggleQuiet={() => setQuietOpen((v) => !v)}
            onSelect={setSelectedId}
            onBatch={() => void batch()}
          />
          <TasteRulesPane rules={inbox.taste_rules} open={quietOpen} busy={busy} onPause={(id) => void ruleCall(id, 'quarantine')} onRestore={(id) => void ruleCall(id, 'restore')} />
        </div>
        <div ref={detailRef}>
          <DecisionDetail item={selected} busy={busy} dwellReady={dwellReady} composer={composer} onComposer={setComposer} onDecide={(verdict, extra) => void decide(verdict, extra)} />
        </div>
      </div>
    </div>
  );
}
