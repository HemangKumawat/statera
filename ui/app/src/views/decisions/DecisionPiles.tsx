import { ChevronDown, ChevronRight } from 'lucide-react';
import type { DecisionCardItem } from '../../types';
import { batchable, floorPill } from './labels';

interface Props {
  now: DecisionCardItem[];
  glance: DecisionCardItem[];
  quiet: DecisionCardItem[];
  resolved: DecisionCardItem[];
  glanceOpen: boolean;
  quietOpen: boolean;
  selectedId: string | null;
  busy: boolean;
  onToggleGlance: () => void;
  onToggleQuiet: () => void;
  onSelect: (id: string) => void;
  onBatch: () => void;
}

function Row({ item, selected, onSelect }: { item: DecisionCardItem; selected: boolean; onSelect: (id: string) => void }) {
  return (
    <button
      type="button"
      className="btn"
      aria-pressed={selected}
      onClick={() => onSelect(String(item.id))}
      style={{
        width: '100%',
        minHeight: 44,
        height: 'auto',
        justifyContent: 'flex-start',
        textAlign: 'start',
        background: selected ? 'var(--surface-2)' : 'var(--surface)',
        borderColor: selected ? 'var(--accent)' : 'var(--border)',
      }}
    >
      <span style={{ display: 'flex', flexDirection: 'column', alignItems: 'flex-start', gap: 4, width: '100%' }}>
        <strong style={{ color: 'var(--ink)', whiteSpace: 'normal' }}>{item.title || 'Untitled decision'}</strong>
        <span className="badge badge-neutral">{floorPill(item)}</span>
      </span>
    </button>
  );
}

function PileHead({
  title, count, open, onToggle, always,
}: { title: string; count: number; open: boolean; onToggle?: () => void; always?: boolean }) {
  if (always) {
    return (
      <div style={{ display: 'flex', alignItems: 'center', gap: 8 }}>
        <strong style={{ color: 'var(--ink)' }}>{title}</strong>
        <span className="badge badge-brand">{count}</span>
      </div>
    );
  }
  return (
    <button type="button" className="btn" aria-expanded={open} onClick={onToggle} style={{ justifyContent: 'flex-start' }}>
      {open ? <ChevronDown size={14} /> : <ChevronRight size={14} className="rtl-flip" />}
      {title}
      <span className="badge badge-neutral">{count}</span>
    </button>
  );
}

export function DecisionPiles(props: Props) {
  const batchCount = props.glance.filter(batchable).slice(0, 5).length;
  return (
    <div style={{ display: 'flex', flexDirection: 'column', gap: 14 }}>
      <section style={{ display: 'flex', flexDirection: 'column', gap: 8 }}>
        <PileHead title="Now" count={props.now.length} open always />
        {props.now.length === 0 && <p style={{ margin: 0, color: 'var(--ink-secondary)' }}>Nothing needs you right now.</p>}
        {props.now.map((item) => (
          <Row key={String(item.id)} item={item} selected={props.selectedId === String(item.id)} onSelect={props.onSelect} />
        ))}
      </section>

      <section style={{ display: 'flex', flexDirection: 'column', gap: 8 }}>
        <PileHead title="Glance" count={props.glance.length} open={props.glanceOpen} onToggle={props.onToggleGlance} />
        {props.glanceOpen && batchCount > 0 && (
          <button type="button" className="btn" disabled={props.busy} onClick={props.onBatch}>
            Batch approve open items (max 5)
          </button>
        )}
        {props.glanceOpen && props.glance.map((item) => (
          <Row key={String(item.id)} item={item} selected={props.selectedId === String(item.id)} onSelect={props.onSelect} />
        ))}
      </section>

      <section style={{ display: 'flex', flexDirection: 'column', gap: 8 }}>
        <PileHead
          title="Quiet & Taste Rules"
          count={props.quiet.length + props.resolved.length}
          open={props.quietOpen}
          onToggle={props.onToggleQuiet}
        />
        {props.quietOpen && props.quiet.length === 0 && props.resolved.length === 0 && (
          <p style={{ margin: 0, color: 'var(--ink-secondary)' }}>Nothing is quieted yet.</p>
        )}
        {props.quietOpen && props.quiet.map((item) => (
          <div key={String(item.id)} style={{ display: 'flex', flexDirection: 'column', gap: 4 }}>
            <Row item={item} selected={props.selectedId === String(item.id)} onSelect={props.onSelect} />
            {item.quiet_reason && <p style={{ margin: 0, color: 'var(--ink)', fontSize: 13.5 }}>{item.quiet_reason}</p>}
          </div>
        ))}
        {props.quietOpen && props.resolved.map((item) => (
          <div key={`r-${String(item.id)}`} style={{ display: 'flex', flexDirection: 'column', gap: 4 }}>
            <Row item={item} selected={props.selectedId === String(item.id)} onSelect={props.onSelect} />
            <p style={{ margin: 0, color: 'var(--ink-secondary)', fontSize: 13 }}>{item.quiet_reason || 'Already handled'}</p>
          </div>
        ))}
      </section>
    </div>
  );
}
