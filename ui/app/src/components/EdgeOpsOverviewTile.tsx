import { useEffect, useState } from 'react';
import { ArrowRight, Camera, ShieldCheck, Wifi } from 'lucide-react';
import { getJson } from '../api';

interface EdgeSummary {
  dsgvo_compliant_cameras: number;
  dsgvo_blocked_cameras: number;
  wifi_online_nodes: number;
  wifi_total_active_clients: number;
  open_wifi_alerts: number;
  wifi_nodes: { id: number; venue_name: string; vendor: string; active_clients: number }[];
}

interface Props {
  venue: string;
  onOpenEdgeOps: () => void;
}

export function EdgeOpsOverviewTile({ venue, onOpenEdgeOps }: Props) {
  const [ov, setOv] = useState<EdgeSummary | null>(null);
  const [err, setErr] = useState('');

  useEffect(() => {
    let active = true;
    const q = venue && venue !== 'ALL' ? `?venue=${encodeURIComponent(venue)}` : '';
    getJson<{ overview: EdgeSummary }>(`/api/v3/edge/overview${q}`)
      .then((res) => {
        if (active) {
          setOv(res.overview);
          setErr('');
        }
      })
      .catch((e) => {
        if (active) setErr(e instanceof Error ? e.message : String(e));
      });
    return () => { active = false; };
  }, [venue]);

  if (err && !ov) {
    return (
      <div style={{ fontSize: 12, color: 'var(--ink-muted)', display: 'flex', flexDirection: 'column', gap: 8 }}>
        <span>Edge Ops telemetry unavailable: {err}</span>
        <button type="button" className="btn btn-sm" onClick={onOpenEdgeOps} style={{ alignSelf: 'flex-start' }}>
          Open CCTV &amp; Wi-Fi Monitor <ArrowRight size={12} />
        </button>
      </div>
    );
  }
  if (!ov) return <div className="skeleton" style={{ height: 140 }} />;

  return (
    <div style={{ display: 'flex', flexDirection: 'column', justifyContent: 'space-between', height: '100%', gap: 12 }}>
      <div className="adaptive-split">
        <div>
          <div style={{ fontSize: 12, color: 'var(--ink-muted)', fontWeight: 600, display: 'flex', alignItems: 'center', gap: 5 }}>
            <Camera size={13} /> Local CCTV (DSGVO)
          </div>
          <div className="num" style={{ fontSize: 26, fontWeight: 800, color: 'var(--ok)' }}>
            {ov.dsgvo_compliant_cameras} <span style={{ fontSize: 12, fontWeight: 500, color: 'var(--ink-muted)' }}>local-only</span>
          </div>
        </div>
        <div style={{ textAlign: 'right' }}>
          <div style={{ fontSize: 12, color: 'var(--ink-muted)', fontWeight: 600, display: 'flex', alignItems: 'center', gap: 5, justifyContent: 'flex-end' }}>
            <Wifi size={13} /> Guest Wi-Fi
          </div>
          <div className="num" style={{ fontSize: 26, fontWeight: 800 }}>
            {ov.wifi_total_active_clients} <span style={{ fontSize: 12, fontWeight: 500, color: 'var(--ink-muted)' }}>live</span>
          </div>
        </div>
      </div>

      <div style={{ display: 'flex', gap: 6, flexWrap: 'wrap', fontSize: 11.5 }}>
        <span className="pill ok"><ShieldCheck size={11} /> Zero Audio · Zero Cloud</span>
        <span className="pill">{ov.wifi_online_nodes} AP/GW online</span>
        {ov.open_wifi_alerts > 0 && <span className="pill warn">{ov.open_wifi_alerts} Wi-Fi alerts</span>}
      </div>

      <button type="button" className="btn btn-sm" onClick={onOpenEdgeOps} style={{ alignSelf: 'flex-start' }}>
        Open CCTV &amp; Wi-Fi Monitor <ArrowRight size={12} />
      </button>
    </div>
  );
}
