import { useContext, useState } from 'react';
import { createLibrary, defineComponent, useTriggerAction } from '@openuidev/react-lang';
import { z } from 'zod/v4';
import { ArrowRight, Calculator, CheckSquare, Sparkles, Square } from 'lucide-react';
import { FilterableTable, MiniKanban, ProgressRing, SplitCalculator } from './stateraExtraComponents';
import { LiveMetricStrip } from './LiveOpenUiWidgets';
import { OpenUiFormExecutorContext } from './useOpenUiStudio';

const HeroBanner = defineComponent({
  name: 'HeroBanner',
  description: 'Warm summary banner introducing the generated tool or brief',
  props: z.object({
    title: z.string(),
    subtitle: z.string(),
    tone: z.enum(['calm', 'live', 'warn']).optional(),
  }),
  component: ({ props }) => {
    const border = props.tone === 'live' ? 'var(--ok)' : props.tone === 'warn' ? 'var(--warn)' : 'var(--brand)';
    return (
      <div style={{ padding: '14px 16px', borderRadius: 'var(--radius-md)', background: 'var(--surface-2)', border: `1px solid ${border}`, display: 'flex', flexDirection: 'column', gap: 4 }}>
        <div style={{ display: 'flex', alignItems: 'center', gap: 7, fontWeight: 700, fontSize: 15 }}>
          <Sparkles size={15} style={{ color: border, flexShrink: 0 }} />
          <span>{props.title}</span>
        </div>
        <div style={{ fontSize: 13, color: 'var(--ink-muted)', lineHeight: 1.45 }}>{props.subtitle}</div>
      </div>
    );
  },
});

const MetricTile = defineComponent({
  name: 'MetricTile',
  description: 'Single KPI metric card',
  props: z.object({
    label: z.string(),
    value: z.string(),
    detail: z.string().optional(),
    tone: z.enum(['calm', 'ok', 'warn']).optional(),
  }),
  component: ({ props }) => (
    <div style={{ padding: 12, borderRadius: 'var(--radius-md)', background: 'var(--surface)', border: '1px solid var(--border)', display: 'flex', flexDirection: 'column', gap: 4 }}>
      <div style={{ fontSize: 11.5, color: 'var(--ink-muted)', fontWeight: 600 }}>{props.label}</div>
      <div className="num" style={{ fontSize: 22, fontWeight: 800, color: props.tone === 'ok' ? 'var(--ok)' : props.tone === 'warn' ? 'var(--warn)' : 'var(--ink)' }}>{props.value}</div>
      {props.detail && <div style={{ fontSize: 11.5, color: 'var(--ink-muted)' }}>{props.detail}</div>}
    </div>
  ),
});

const SectionGrid = defineComponent({
  name: 'SectionGrid',
  description: 'Responsive grid arranging child cards or metric tiles',
  props: z.object({
    items: z.array(z.any()),
  }),
  component: ({ props, renderNode }) => (
    <div style={{ display: 'grid', gridTemplateColumns: 'repeat(auto-fit, minmax(150px, 1fr))', gap: 10 }}>
      {(props.items ?? []).map((item, idx) => <div key={idx}>{renderNode(item)}</div>)}
    </div>
  ),
});

const BarChart = defineComponent({
  name: 'BarChart',
  description: 'Clean horizontal bar chart comparing live business counts or amounts',
  props: z.object({
    title: z.string(),
    bars: z.array(z.tuple([z.string(), z.number(), z.string()])),
  }),
  component: ({ props }) => {
    const rows = props.bars ?? [];
    const maxVal = Math.max(1, ...rows.map((r) => Number(r[1]) || 0));
    return (
      <div style={{ padding: 14, borderRadius: 'var(--radius-md)', background: 'var(--surface)', border: '1px solid var(--border)', display: 'flex', flexDirection: 'column', gap: 10 }}>
        <strong style={{ fontSize: 13.5 }}>{props.title}</strong>
        {rows.map(([label, val, disp], i) => {
          const pct = Math.max(4, Math.min(100, Math.round(((Number(val) || 0) / maxVal) * 100)));
          return (
            <div key={i} style={{ display: 'flex', flexDirection: 'column', gap: 4 }}>
              <div style={{ display: 'flex', justifyContent: 'space-between', fontSize: 12 }}>
                <span>{label}</span>
                <strong className="mono">{disp}</strong>
              </div>
              <div style={{ height: 8, borderRadius: 99, background: 'var(--surface-2)', overflow: 'hidden' }}>
                <div style={{ height: '100%', width: `${pct}%`, borderRadius: 99, background: 'var(--brand)', transition: 'width 260ms ease' }} />
              </div>
            </div>
          );
        })}
      </div>
    );
  },
});

const DataTable = defineComponent({
  name: 'DataTable',
  description: 'Compact structured table of live business records',
  props: z.object({
    title: z.string(),
    columns: z.array(z.string()),
    rows: z.array(z.array(z.string())),
  }),
  component: ({ props }) => (
    <div style={{ padding: 14, borderRadius: 'var(--radius-md)', background: 'var(--surface)', border: '1px solid var(--border)', display: 'flex', flexDirection: 'column', gap: 8 }}>
      <strong style={{ fontSize: 13.5 }}>{props.title}</strong>
      <div style={{ overflowX: 'auto' }}>
        <table className="data-table" style={{ width: '100%', fontSize: 12.5 }}>
          <thead>
            <tr>{(props.columns ?? []).map((c, i) => <th key={i}>{c}</th>)}</tr>
          </thead>
          <tbody>
            {(props.rows ?? []).map((r, ri) => (
              <tr key={ri}>{r.map((cell, ci) => <td key={ci}>{cell}</td>)}</tr>
            ))}
          </tbody>
        </table>
      </div>
    </div>
  ),
});

const EventCalculator = defineComponent({
  name: 'EventCalculator',
  description: 'Live interactive event & catering quote calculator with German 7%/19% VAT sliders',
  props: z.object({
    title: z.string(),
    defaultGuests: z.number(),
    defaultFoodEur: z.number(),
    defaultDrinkEur: z.number(),
    vatFoodPct: z.number(),
    vatDrinkPct: z.number(),
  }),
  component: ({ props }) => {
    const [guests, setGuests] = useState(Math.max(1, props.defaultGuests || 50));
    const [foodEur, setFoodEur] = useState(Math.max(0, props.defaultFoodEur || 45));
    const [drinkEur, setDrinkEur] = useState(Math.max(0, props.defaultDrinkEur || 25));
    const triggerAction = useTriggerAction();
    const foodGross = guests * foodEur;
    const drinkGross = guests * drinkEur;
    const totalGross = foodGross + drinkGross;
    const foodVat = foodGross - foodGross / (1 + (props.vatFoodPct || 7) / 100);
    const drinkVat = drinkGross - drinkGross / (1 + (props.vatDrinkPct || 19) / 100);
    const totalNet = totalGross - foodVat - drinkVat;
    const fmt = (n: number) => `${n.toLocaleString('de-DE', { minimumFractionDigits: 2, maximumFractionDigits: 2 })} €`;
    return (
      <div style={{ padding: 14, borderRadius: 'var(--radius-md)', background: 'var(--surface)', border: '1px solid var(--border)', display: 'flex', flexDirection: 'column', gap: 12 }} data-testid="openui-event-calculator">
        <div style={{ display: 'flex', alignItems: 'center', gap: 7, fontWeight: 700, fontSize: 14 }}>
          <Calculator size={15} style={{ color: 'var(--brand)' }} /> <span>{props.title}</span>
        </div>
        <div style={{ display: 'grid', gridTemplateColumns: 'repeat(auto-fit, minmax(150px, 1fr))', gap: 10 }}>
          <label style={{ fontSize: 12, display: 'flex', flexDirection: 'column', gap: 4 }}>
            <span>Guests: <strong>{guests}</strong></span>
            <input type="range" min={10} max={300} step={5} value={guests} onChange={(e) => setGuests(Number(e.target.value))} />
          </label>
          <label style={{ fontSize: 12, display: 'flex', flexDirection: 'column', gap: 4 }}>
            <span>Food / guest ({props.vatFoodPct}% USt): <strong>{foodEur} €</strong></span>
            <input type="range" min={15} max={140} step={1} value={foodEur} onChange={(e) => setFoodEur(Number(e.target.value))} />
          </label>
          <label style={{ fontSize: 12, display: 'flex', flexDirection: 'column', gap: 4 }}>
            <span>Drinks / guest ({props.vatDrinkPct}% USt): <strong>{drinkEur} €</strong></span>
            <input type="range" min={0} max={90} step={1} value={drinkEur} onChange={(e) => setDrinkEur(Number(e.target.value))} />
          </label>
        </div>
        <div style={{ display: 'grid', gridTemplateColumns: 'repeat(auto-fit, minmax(120px, 1fr))', gap: 8, padding: 10, borderRadius: 8, background: 'var(--surface-2)' }}>
          <div><div style={{ fontSize: 11, color: 'var(--ink-muted)' }}>Total Gross</div><strong className="num" style={{ fontSize: 16 }}>{fmt(totalGross)}</strong></div>
          <div><div style={{ fontSize: 11, color: 'var(--ink-muted)' }}>Total Net</div><strong className="num" style={{ fontSize: 15 }}>{fmt(totalNet)}</strong></div>
          <div><div style={{ fontSize: 11, color: 'var(--ink-muted)' }}>{props.vatFoodPct}% + {props.vatDrinkPct}% USt</div><strong className="num" style={{ fontSize: 14 }}>{fmt(foodVat + drinkVat)}</strong></div>
          <div><div style={{ fontSize: 11, color: 'var(--ink-muted)' }}>Per Guest</div><strong className="num" style={{ fontSize: 14 }}>{fmt(totalGross / Math.max(1, guests))}</strong></div>
        </div>
        <button type="button" className="btn btn-sm btn-primary" style={{ alignSelf: 'flex-start' }} onClick={() => void triggerAction(`Open Banquet with ${guests} guests (${fmt(totalGross)})`, undefined, { type: 'navigate:banquet', params: { guests, totalGross } })}>
          Open in Banquet Calendar <ArrowRight size={13} />
        </button>
      </div>
    );
  },
});

const Checklist = defineComponent({
  name: 'Checklist',
  description: 'Interactive step-by-step checklist where items prefixed with done: start checked',
  props: z.object({
    title: z.string(),
    items: z.array(z.string()),
  }),
  component: ({ props }) => {
    const parsed = (props.items ?? []).map((raw) => raw.startsWith('done:') ? { done: true, text: raw.slice(5) } : { done: false, text: raw.replace(/^todo:/, '') });
    const [checked, setChecked] = useState<boolean[]>(() => parsed.map((p) => p.done));
    const doneCount = checked.filter(Boolean).length;
    const pct = parsed.length ? Math.round((doneCount / parsed.length) * 100) : 0;
    return (
      <div style={{ padding: 14, borderRadius: 'var(--radius-md)', background: 'var(--surface)', border: '1px solid var(--border)', display: 'flex', flexDirection: 'column', gap: 8 }}>
        <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center' }}>
          <strong style={{ fontSize: 13.5 }}>{props.title}</strong>
          <span className="pill">{doneCount}/{parsed.length} ({pct}%)</span>
        </div>
        {parsed.map((item, idx) => (
          <button key={idx} type="button" onClick={() => setChecked((prev) => prev.map((v, i) => (i === idx ? !v : v)))} style={{ display: 'flex', alignItems: 'center', gap: 8, padding: '7px 9px', borderRadius: 8, border: '1px solid var(--border)', background: checked[idx] ? 'var(--surface-2)' : 'transparent', textAlign: 'start', cursor: 'pointer', color: 'var(--ink)' }}>
            {checked[idx] ? <CheckSquare size={15} style={{ color: 'var(--ok)', flexShrink: 0 }} /> : <Square size={15} style={{ color: 'var(--ink-muted)', flexShrink: 0 }} />}
            <span style={{ fontSize: 13, textDecoration: checked[idx] ? 'line-through' : 'none', opacity: checked[idx] ? 0.72 : 1 }}>{item.text}</span>
          </button>
        ))}
      </div>
    );
  },
});

const QuickActionForm = defineComponent({
  name: 'QuickActionForm',
  description: 'Working form that creates a live task, contact, or operator note directly in Statera',
  props: z.object({
    title: z.string(),
    actionKind: z.enum(['create_task', 'create_contact', 'create_note']),
    fields: z.array(z.string()),
    submitLabel: z.string(),
  }),
  component: ({ props }) => {
    const [vals, setVals] = useState<Record<string, string>>({});
    const [status, setStatus] = useState<'idle' | 'saving' | 'saved' | 'error'>('idle');
    const [errText, setErrText] = useState('');
    const triggerAction = useTriggerAction();
    const formExec = useContext(OpenUiFormExecutorContext);
    const fieldList = props.fields && props.fields.length > 0 ? props.fields : ['Title'];
    return (
      <form onSubmit={async (e) => {
        e.preventDefault();
        setStatus('saving');
        setErrText('');
        const orderedValues = fieldList.map((f) => (vals[f] ?? '').trim());
        try {
          if (formExec) {
            await formExec({ type: props.actionKind, params: vals, orderedValues, humanFriendlyMessage: props.title });
          } else {
            triggerAction(props.title, props.actionKind, { type: props.actionKind, params: vals });
          }
          setStatus('saved');
          setVals({});
        } catch (err) {
          setStatus('error');
          setErrText(err instanceof Error ? err.message : String(err));
        }
      }} style={{ padding: 14, borderRadius: 'var(--radius-md)', background: 'var(--surface)', border: '1px solid var(--border)', display: 'flex', flexDirection: 'column', gap: 8 }}>
        <strong style={{ fontSize: 13.5 }}>{props.title}</strong>
        <div className="form-grid-2">
          {fieldList.map((f, idx) => (
            <label key={f} style={{ display: 'flex', flexDirection: 'column', gap: 3, fontSize: 12 }}>
              <span style={{ color: 'var(--ink-muted)', fontWeight: 600 }}>{f}</span>
              <input className="input" aria-label={f} placeholder={f} value={vals[f] ?? ''} onChange={(e) => { setStatus('idle'); setVals((p) => ({ ...p, [f]: e.target.value })); }} required={idx === 0} />
            </label>
          ))}
        </div>
        <div style={{ display: 'flex', alignItems: 'center', gap: 10, flexWrap: 'wrap' }}>
          <button type="submit" className="btn btn-sm btn-primary" disabled={status === 'saving'}>
            {status === 'saving' ? 'Saving…' : props.submitLabel}
          </button>
          {status === 'saved' && <span style={{ fontSize: 12, color: 'var(--ok)' }}>Saved to workspace</span>}
          {status === 'error' && <span style={{ fontSize: 12, color: 'var(--danger)' }}>{errText || 'Could not save entry'}</span>}
        </div>
      </form>
    );
  },
});

const ActionStrip = defineComponent({
  name: 'ActionStrip',
  description: 'Row of one-click navigation or prompt buttons encoded as Label|action_id',
  props: z.object({
    buttons: z.array(z.string()),
  }),
  component: ({ props }) => {
    const triggerAction = useTriggerAction();
    return (
      <div style={{ display: 'flex', gap: 8, flexWrap: 'wrap' }}>
        {(props.buttons ?? []).map((raw, i) => {
          const [label, act] = raw.includes('|') ? raw.split('|', 2) : [raw, 'navigate:overview'];
          return (
            <button key={i} type="button" className="btn btn-sm" onClick={() => void triggerAction(label, undefined, { type: act.trim() })}>
              {label.trim()} <ArrowRight size={12} />
            </button>
          );
        })}
      </div>
    );
  },
});

const Callout = defineComponent({
  name: 'Callout',
  description: 'Calm info, draft, or warning strip',
  props: z.object({ title: z.string(), message: z.string(), tone: z.enum(['info', 'draft', 'warn']).optional() }),
  component: ({ props }) => (
    <div className={`consequence-strip ${props.tone === 'warn' ? 'warn' : 'draft'}`}>
      <strong>{props.title}:</strong> <span>{props.message}</span>
    </div>
  ),
});

const Surface = defineComponent({
  name: 'Surface',
  description: 'Root container for a generated Statera interactive view or mini-app',
  props: z.object({
    title: z.string(),
    subtitle: z.string().optional(),
    badge: z.string().optional(),
    children: z.array(z.any()),
  }),
  component: ({ props, renderNode }) => (
    <div style={{ display: 'flex', flexDirection: 'column', gap: 12 }} data-testid="openui-surface">
      <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'baseline', gap: 8, flexWrap: 'wrap' }}>
        <div>
          <h3 style={{ margin: 0, fontSize: 17 }}>{props.title}</h3>
          {props.subtitle && <div style={{ fontSize: 12, color: 'var(--ink-muted)' }}>{props.subtitle}</div>}
        </div>
        {props.badge && <span className="pill ok">{props.badge}</span>}
      </div>
      {(props.children ?? []).map((child, idx) => <div key={idx}>{renderNode(child)}</div>)}
    </div>
  ),
});

export const stateraOpenUiLibrary = createLibrary({
  root: 'Surface',
  components: [
    Surface, SectionGrid, HeroBanner, MetricTile, BarChart, DataTable,
    EventCalculator, Checklist, QuickActionForm, ActionStrip, Callout,
    ProgressRing, FilterableTable, SplitCalculator, MiniKanban, LiveMetricStrip,
  ],
});
