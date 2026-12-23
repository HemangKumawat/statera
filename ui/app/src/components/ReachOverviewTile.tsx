import { useEffect, useState } from 'react';
import { AlertTriangle, Globe, Star } from 'lucide-react';
import { getJson } from '../api';
import type { ReputationOverviewPayload } from '../views/marketing/SentimentRadarPanel';

interface Props {
  venue: string;
  onOpenMarketing: () => void;
}

const fmtNum = (n: number) => new Intl.NumberFormat('de-DE').format(n);

export function ReachOverviewTile({ venue, onOpenMarketing }: Props) {
  const [ov, setOv] = useState<ReputationOverviewPayload | null>(null);
  const [err, setErr] = useState('');
  const [attempt, setAttempt] = useState(0);

  useEffect(() => {
    const controller = new AbortController();
    setOv(null);
    setErr('');
    const qs = venue && venue !== 'ALL' ? `?venue=${encodeURIComponent(venue)}` : '';
    void getJson<{ overview?: ReputationOverviewPayload }>(`/api/v3/reputation/overview${qs}`, {
      signal: controller.signal,
    })
      .then((body) => {
        if (controller.signal.aborted) return;
        if (body?.overview) {
          setOv(body.overview);
          setErr('');
        } else {
          setErr('Empty reputation overview response');
        }
      })
      .catch((e) => {
        if (!controller.signal.aborted) setErr(e instanceof Error ? e.message : String(e));
      });
    return () => {
      controller.abort();
    };
  }, [venue, attempt]);

  if (err && !ov) {
    return (
      <div role="alert" style={{ fontSize: 12, color: 'var(--ink-muted)', display: 'flex', flexDirection: 'column', gap: 8 }}>
        <span>Web Reach &amp; Sentiment unavailable ({err})</span>
        <div style={{ display: 'flex', gap: 6, flexWrap: 'wrap' }}>
          <button type="button" className="btn btn-sm" onClick={() => setAttempt((n) => n + 1)}>
            Retry
          </button>
          <button type="button" className="btn btn-sm" onClick={onOpenMarketing}>
            Open Sentiment Radar &amp; All Places
          </button>
        </div>
      </div>
    );
  }
  if (!ov) {
    return <div className="skeleton" style={{ height: 150, width: '100%' }} />;
  }

  const rc = ov.reach_card;
  const bestAspect = [...ov.aspects].sort((a, b) => b.avg_score - a.avg_score)[0];
  const watchAspect = [...ov.aspects].sort((a, b) => a.avg_score - b.avg_score)[0];

  return (
    <div style={{ display: 'flex', flexDirection: 'column', justifyContent: 'space-between', height: '100%', gap: 10 }} data-testid="reach-overview-tile">
      <div className="adaptive-split">
        <div>
          <div style={{ fontSize: 11.5, fontWeight: 600, color: 'var(--ink-muted)', display: 'flex', alignItems: 'center', gap: 5 }}>
            <Globe size={12} style={{ color: 'var(--brand)' }} /> Consolidated 30d Web Reach
          </div>
          <div className="adaptive-kpi-value num" style={{ marginTop: 2 }}>
            {fmtNum(rc.total_reach_30d)}
          </div>
          <div style={{ fontSize: 11.5, color: 'var(--ink-muted)' }}>
            {rc.total_places} places ({rc.event_pages_count} event pages) · {fmtNum(rc.total_enquiries_30d)} enquiries
          </div>
        </div>
        <div style={{ textAlign: 'end' }}>
          <div style={{ fontSize: 11.5, fontWeight: 600, color: 'var(--ink-muted)' }}>Weighted Rating</div>
          <div className="num" style={{ fontSize: 22, fontWeight: 800, display: 'inline-flex', alignItems: 'center', gap: 4 }}>
            <Star size={16} style={{ color: 'var(--warn)' }} />
            {rc.weighted_rating_tenths > 0 ? (rc.weighted_rating_tenths / 10).toFixed(1) : '—'}
          </div>
          <div style={{ fontSize: 11, color: 'var(--ink-muted)' }}>
            Sentiment {ov.overall_sentiment_score > 0 ? '+' : ''}{ov.overall_sentiment_score} · {fmtNum(rc.total_platform_reviews)} reviews
          </div>
        </div>
      </div>

      <div style={{ display: 'flex', gap: 6, flexWrap: 'wrap' }}>
        {bestAspect && (
          <span className="badge badge-ok">
            Strength: {bestAspect.label} ({bestAspect.avg_score > 0 ? '+' : ''}{bestAspect.avg_score})
          </span>
        )}
        {watchAspect && watchAspect.avg_score < 20 && (
          <span className="badge badge-danger">
            Watch: {watchAspect.label} ({watchAspect.avg_score})
          </span>
        )}
        {rc.drift_alerts_count > 0 && (
          <span className="badge badge-warn">
            <AlertTriangle size={11} /> {rc.drift_alerts_count} listing drift
          </span>
        )}
      </div>

      <button type="button" className="btn btn-sm" style={{ width: '100%' }} onClick={onOpenMarketing}>
        Open Sentiment Radar &amp; All Places
      </button>
    </div>
  );
}
