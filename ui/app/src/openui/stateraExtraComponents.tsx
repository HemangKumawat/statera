import { useMemo, useState } from 'react';
import { z } from 'zod/v4';
import { defineComponent } from '@openuidev/react-lang';
import { ArrowRight, Search, Users } from 'lucide-react';

function fmtEur(val: number): string {
  return new Intl.NumberFormat('de-DE', { style: 'currency', currency: 'EUR' }).format(val);
}

export const ProgressRing = defineComponent({
  name: 'ProgressRing',
  description: 'Calm circular completion ring showing a 0-100 percentage metric',
  props: z.object({
    title: z.string(),
    percent: z.number(),
    caption: z.string().optional(),
  }),
  component: ({ props }) => {
    const pct = Math.max(0, Math.min(100, Math.round(props.percent || 0)));
    const r = 28;
    const c = 2 * Math.PI * r;
    const offset = c - (pct / 100) * c;
    return (
      <div
        data-testid="openui-progress-ring"
        style={{
          display: 'flex', alignItems: 'center', gap: 14, padding: '12px 14px',
          borderRadius: 'var(--radius-md)', background: 'var(--surface)', border: '1px solid var(--border)',
        }}
      >
        <svg width="70" height="70" viewBox="0 0 70 70" aria-hidden="true" style={{ flexShrink: 0 }}>
          <circle cx="35" cy="35" r={r} fill="none" stroke="var(--surface-2)" strokeWidth="6" />
          <circle
            cx="35" cy="35" r={r} fill="none" stroke="var(--brand)" strokeWidth="6"
            strokeDasharray={c} strokeDashoffset={offset} strokeLinecap="round"
            transform="rotate(-90 35 35)"
            style={{ transition: 'stroke-dashoffset 280ms var(--ease-organic)' }}
          />
          <text x="35" y="39" textAnchor="middle" fontSize="13" fontWeight="700" fill="var(--ink)">{pct}%</text>
        </svg>
        <div style={{ minWidth: 0 }}>
          <div style={{ fontWeight: 700, fontSize: 14 }}>{props.title}</div>
          {props.caption && <div style={{ fontSize: 12, color: 'var(--ink-muted)', marginTop: 2 }}>{props.caption}</div>}
        </div>
      </div>
    );
  },
});

export const FilterableTable = defineComponent({
  name: 'FilterableTable',
  description: 'Searchable responsive table with live instant row filtering',
  props: z.object({
    title: z.string(),
    headers: z.array(z.string()),
    rows: z.array(z.array(z.string())),
  }),
  component: ({ props }) => {
    const [q, setQ] = useState('');
    const filtered = useMemo(() => {
      const needle = q.trim().toLowerCase();
      const rows = props.rows ?? [];
      if (!needle) return rows;
      return rows.filter((r) => r.some((cell) => String(cell).toLowerCase().includes(needle)));
    }, [q, props.rows]);

    return (
      <div
        data-testid="openui-filterable-table"
        style={{ borderRadius: 'var(--radius-md)', border: '1px solid var(--border)', background: 'var(--surface)', overflow: 'hidden' }}
      >
        <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', gap: 10, padding: '10px 14px', borderBottom: '1px solid var(--border)', flexWrap: 'wrap' }}>
          <strong style={{ fontSize: 13.5 }}>{props.title}</strong>
          <div style={{ position: 'relative', minWidth: 160, maxWidth: 240, flex: '1 1 160px' }}>
            <Search size={13} style={{ position: 'absolute', insetInlineStart: 9, top: '50%', transform: 'translateY(-50%)', color: 'var(--ink-muted)' }} />
            <input
              type="search"
              className="input"
              aria-label={`Filter ${props.title}`}
              placeholder="Filter rows…"
              value={q}
              onChange={(e) => setQ(e.target.value)}
              style={{ minHeight: 30, padding: '4px 10px 4px 28px', fontSize: 12 }}
            />
          </div>
        </div>
        <div className="table-wrap" tabIndex={0} role="region" aria-label={props.title}>
          <table className="table" style={{ margin: 0 }}>
            <thead>
              <tr>{(props.headers ?? []).map((h, i) => <th key={i}>{h}</th>)}</tr>
            </thead>
            <tbody>
              {filtered.length === 0 ? (
                <tr><td colSpan={Math.max(1, (props.headers ?? []).length)} style={{ color: 'var(--ink-muted)', fontSize: 12.5 }}>No matching rows.</td></tr>
              ) : (
                filtered.map((r, ri) => (
                  <tr key={ri}>{r.map((cell, ci) => <td key={ci}>{cell}</td>)}</tr>
                ))
              )}
            </tbody>
          </table>
        </div>
      </div>
    );
  },
});

export const SplitCalculator = defineComponent({
  name: 'SplitCalculator',
  description: 'Interactive tip-pool, shift, or cost split calculator with live sliders',
  props: z.object({
    title: z.string(),
    totalAmount: z.number(),
    people: z.number(),
    sharePercent: z.number(),
    shareLabel: z.string().optional(),
  }),
  component: ({ props }) => {
    const [total, setTotal] = useState(Math.max(0, Math.round(props.totalAmount || 400)));
    const [people, setPeople] = useState(Math.max(1, Math.round(props.people || 5)));
    const [sharePct, setSharePct] = useState(Math.max(0, Math.min(80, Math.round(props.sharePercent || 25))));

    const poolA = total * (sharePct / 100);
    const poolB = total - poolA;
    const perPerson = poolB / Math.max(1, people);

    return (
      <div
        data-testid="openui-split-calculator"
        style={{ padding: 16, borderRadius: 'var(--radius-md)', background: 'var(--surface)', border: '1px solid var(--border)', display: 'flex', flexDirection: 'column', gap: 12 }}
      >
        <div style={{ display: 'flex', alignItems: 'center', gap: 8, fontWeight: 700, fontSize: 14 }}>
          <Users size={15} style={{ color: 'var(--brand)' }} />
          <span>{props.title}</span>
        </div>
        <div className="form-grid-3">
          <label style={{ fontSize: 12, display: 'flex', flexDirection: 'column', gap: 4 }}>
            <span>Total Pool: <strong>{fmtEur(total)}</strong></span>
            <input type="range" min={20} max={3000} step={10} value={total} onChange={(e) => setTotal(Number(e.target.value))} />
          </label>
          <label style={{ fontSize: 12, display: 'flex', flexDirection: 'column', gap: 4 }}>
            <span>Team Members: <strong>{people}</strong></span>
            <input type="range" min={1} max={30} step={1} value={people} onChange={(e) => setPeople(Number(e.target.value))} />
          </label>
          <label style={{ fontSize: 12, display: 'flex', flexDirection: 'column', gap: 4 }}>
            <span>{props.shareLabel || 'Kitchen Share %'}: <strong>{sharePct}%</strong></span>
            <input type="range" min={0} max={60} step={5} value={sharePct} onChange={(e) => setSharePct(Number(e.target.value))} />
          </label>
        </div>
        <div className="form-grid-3" style={{ paddingTop: 8, borderTop: '1px solid var(--border)' }}>
          <div><div style={{ fontSize: 11, color: 'var(--ink-muted)' }}>Per Person (Floor)</div><strong style={{ fontSize: 18, color: 'var(--brand)' }}>{fmtEur(perPerson)}</strong></div>
          <div><div style={{ fontSize: 11, color: 'var(--ink-muted)' }}>{props.shareLabel || 'Kitchen Pool'}</div><strong>{fmtEur(poolA)}</strong></div>
          <div><div style={{ fontSize: 11, color: 'var(--ink-muted)' }}>Floor Pool ({people}x)</div><strong>{fmtEur(poolB)}</strong></div>
        </div>
      </div>
    );
  },
});

const STAGES = [
  { id: 'todo', label: 'To Do' },
  { id: 'doing', label: 'In Progress' },
  { id: 'done', label: 'Done' },
] as const;

export const MiniKanban = defineComponent({
  name: 'MiniKanban',
  description: 'Interactive 3-column mini operations board encoded as stage|title|tag',
  props: z.object({
    title: z.string(),
    cards: z.array(z.string()),
  }),
  component: ({ props }) => {
    const [items, setItems] = useState(() =>
      (props.cards ?? []).map((raw, idx) => {
        const [st, text, tag] = raw.split('|');
        const stage = st === 'doing' || st === 'done' ? st : 'todo';
        return { id: idx, stage, text: (text || raw).trim(), tag: (tag || '').trim() };
      }),
    );

    const advance = (id: number) => {
      setItems((prev) =>
        prev.map((it) => {
          if (it.id !== id) return it;
          const next = it.stage === 'todo' ? 'doing' : it.stage === 'doing' ? 'done' : 'todo';
          return { ...it, stage: next };
        }),
      );
    };

    return (
      <div
        data-testid="openui-mini-kanban"
        style={{ padding: 14, borderRadius: 'var(--radius-md)', background: 'var(--surface)', border: '1px solid var(--border)', display: 'flex', flexDirection: 'column', gap: 10 }}
      >
        <strong style={{ fontSize: 13.5 }}>{props.title}</strong>
        <div className="form-grid-3">
          {STAGES.map((col) => {
            const colItems = items.filter((i) => i.stage === col.id);
            return (
              <div key={col.id} style={{ padding: 10, borderRadius: 8, background: 'var(--surface-2)', display: 'flex', flexDirection: 'column', gap: 6 }}>
                <div style={{ display: 'flex', justifyContent: 'space-between', fontSize: 11.5, fontWeight: 700, color: 'var(--ink-muted)' }}>
                  <span>{col.label}</span>
                  <span>{colItems.length}</span>
                </div>
                {colItems.map((card) => (
                  <button
                    key={card.id}
                    type="button"
                    onClick={() => advance(card.id)}
                    title="Click to move to next stage"
                    style={{
                      textAlign: 'start', padding: '8px 9px', borderRadius: 7, border: '1px solid var(--border)',
                      background: 'var(--surface)', color: 'var(--ink)', cursor: 'pointer', display: 'flex',
                      flexDirection: 'column', gap: 4,
                    }}
                  >
                    <span style={{ fontSize: 12.5, fontWeight: 600 }}>{card.text}</span>
                    <span style={{ display: 'inline-flex', alignItems: 'center', justifyContent: 'space-between', fontSize: 11, color: 'var(--ink-muted)' }}>
                      <span>{card.tag || 'Move stage'}</span>
                      <ArrowRight size={11} />
                    </span>
                  </button>
                ))}
              </div>
            );
          })}
        </div>
      </div>
    );
  },
});
