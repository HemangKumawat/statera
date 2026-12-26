import { useCallback, useEffect, useMemo, useState } from 'react';
import { defineComponent } from '@openuidev/react-lang';
import { z } from 'zod/v4';
import { Activity } from 'lucide-react';
import { fmtEur, getJson } from '../api';

interface LivePulsePayload {
  ok?: boolean;
  pulse?: {
    guests_inside_now?: number;
    total_pos_seats?: number;
    clocked_in_staff?: number;
    est_daily_labor_minor?: number;
    posted_sales_minor?: number;
    labor_cost_pct_tenths?: number;
    labor_health?: string;
    sold_out_items_count?: number;
    held_kds_courses_count?: number;
    storno_voids_count?: number;
  };
}

export const LiveMetricStrip = defineComponent({
  name: 'LiveMetricStrip',
  description: 'Auto-refreshing live ops pulse strip listening to real-time Statera SSE updates',
  props: z.object({
    title: z.string(),
    topics: z.array(z.string()).optional(),
  }),
  component: ({ props }) => {
    const [pulse, setPulse] = useState<LivePulsePayload['pulse'] | null>(null);
    const [unavailable, setUnavailable] = useState(false);
    const [updatedAt, setUpdatedAt] = useState<string>('');
    const topicsKey = (props.topics ?? []).join(',');
    const topicFilter = useMemo(
      () => new Set((topicsKey ? topicsKey.split(',') : []).map((t) => t.trim().toLowerCase()).filter(Boolean)),
      [topicsKey],
    );

    const load = useCallback(async () => {
      try {
        const res = await getJson<LivePulsePayload>('/api/v3/ops/live-pulse');
        if (res.pulse) {
          setPulse(res.pulse);
          setUnavailable(false);
          setUpdatedAt(new Date().toLocaleTimeString([], { hour: '2-digit', minute: '2-digit', second: '2-digit' }));
        }
      } catch {
        setUnavailable(true);
      }
    }, []);

    useEffect(() => {
      void load();
      const onTopic = (ev: Event) => {
        const topic = String((ev as CustomEvent<string>).detail ?? '').toLowerCase();
        if (topicFilter.size === 0 || topic === 'reconnect' || topicFilter.has(topic)) {
          void load();
        }
      };
      window.addEventListener('statera:live-topic', onTopic);
      return () => window.removeEventListener('statera:live-topic', onTopic);
    }, [load, topicFilter]);

    if (unavailable || !pulse) return null;

    const items = [
      { label: 'Posted Sales', value: fmtEur(pulse.posted_sales_minor ?? 0) },
      { label: 'Guests Seated', value: `${pulse.guests_inside_now ?? 0} / ${pulse.total_pos_seats ?? 0}` },
      { label: 'Staff On Shift', value: String(pulse.clocked_in_staff ?? 0) },
      { label: 'KDS Held / 86', value: `${pulse.held_kds_courses_count ?? 0} / ${pulse.sold_out_items_count ?? 0}` },
    ];

    return (
      <div
        style={{
          padding: 12,
          borderRadius: 'var(--radius-md)',
          background: 'var(--surface)',
          border: '1px solid var(--border)',
          display: 'flex',
          flexDirection: 'column',
          gap: 10,
        }}
        data-testid="openui-live-metric-strip"
      >
        <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', gap: 8, flexWrap: 'wrap' }}>
          <span style={{ display: 'inline-flex', alignItems: 'center', gap: 6, fontWeight: 700, fontSize: 13 }}>
            <Activity size={14} style={{ color: 'var(--ok)' }} /> {props.title}
          </span>
          <span className="pill ok" style={{ fontSize: 11 }}>
            Live SSE{updatedAt ? ` · ${updatedAt}` : ''}
          </span>
        </div>
        <div style={{ display: 'grid', gridTemplateColumns: 'repeat(auto-fit, minmax(120px, 1fr))', gap: 8 }}>
          {items.map((it) => (
            <div key={it.label} style={{ padding: '8px 10px', borderRadius: 8, background: 'var(--surface-2)' }}>
              <div style={{ fontSize: 11, color: 'var(--ink-muted)' }}>{it.label}</div>
              <div className="num" style={{ fontSize: 16, fontWeight: 800 }}>{it.value}</div>
            </div>
          ))}
        </div>
      </div>
    );
  },
});
