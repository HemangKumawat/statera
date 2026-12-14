import { useCallback, useEffect, useState } from 'react';
import { Camera, FileCheck2, ShieldAlert, ShieldCheck, Wifi } from 'lucide-react';
import { getJson, postJson } from '../api';
import { useEdgeTuningBoxes } from './EdgeTuningCards';
import { ReorderableSectionGrid, type ReorderableBox } from './ReorderableSectionGrid';

interface EdgeCamera {
  id: number;
  venue_name: string;
  name: string;
  zone_role: string;
  stream_protocol: string;
  model_backend: string;
  camera_model: string;
  vlan_ip: string;
  has_hardware_mic: boolean;
  mic_disabled_verified: boolean;
  audio_enabled: boolean;
  p2p_uid_disabled: boolean;
  firmware_privacy_masks_verified: boolean;
  local_only_enforced: boolean;
  retention_hours: number;
  schedule_mode: string;
  dsgvo_signage_l1_ok: boolean;
  dsgvo_vvt_ok: boolean;
  status: string;
}

interface EdgeCameraViewing {
  id: number;
  camera_id: number;
  viewer_email: string;
  purpose: string;
  incident_ref: string;
  footage_window: string;
  created_at: string;
}

interface EdgeWifiNode {
  id: number;
  venue_name: string;
  name: string;
  vendor: string;
  mgmt_ip: string;
  guest_ssid: string;
  pos_vlan_id: number;
  pos_vlan_isolated: boolean;
  camera_vlan_isolated: boolean;
  ap_client_isolation: boolean;
  guest_ipv6_disabled: boolean;
  dns_piracy_shield: boolean;
  captive_portal_kind: string;
  exit_shield: string;
  daily_quota_mb: number;
  fup_throttle_kbps: number;
  midnight_hmac_anon_rollup: boolean;
  status: string;
  latency_ms: number;
  active_clients: number;
  throttled_clients: number;
  new_mac_arrivals_1h: number;
  dns_piracy_blocks_24h: number;
  uplink_mbps: number;
  config_hash: string;
  nft_ruleset_hash: string;
}

interface EdgeWifiAlert {
  id: number;
  node_id: number;
  alert_kind: string;
  severity: string;
  summary: string;
  resolved: boolean;
  created_at: string;
}

interface EdgeOverview {
  cameras: EdgeCamera[];
  viewing_log: EdgeCameraViewing[];
  wifi_nodes: EdgeWifiNode[];
  wifi_alerts: EdgeWifiAlert[];
  dsgvo_compliant_cameras: number;
  dsgvo_blocked_cameras: number;
  wifi_online_nodes: number;
  wifi_total_active_clients: number;
  open_wifi_alerts: number;
}

interface Props {
  venues: string[];
  activeRole?: string;
  reorganiseMode?: boolean;
  onNotify: (msg: string, isError?: boolean) => void;
}

export function VenueEdgeOpsPanel({ venues, activeRole, reorganiseMode = false, onNotify }: Props) {
  const isAdmin = !activeRole || activeRole === 'owner' || activeRole === 'manager';
  const [ov, setOv] = useState<EdgeOverview | null>(null);
  const [loading, setLoading] = useState(true);
  const [evidenceJson, setEvidenceJson] = useState<string>('');
  const [camName, setCamName] = useState('');
  const [camZone, setCamZone] = useState('entrance');
  const [camVenue, setCamVenue] = useState(venues[0] || 'Seeblick Pavillon');

  const load = useCallback(async () => {
    setLoading(true);
    try {
      const res = await getJson<{ overview: EdgeOverview }>('/api/v3/edge/overview');
      setOv(res.overview);
    } catch (e) {
      onNotify(String(e), true);
    } finally {
      setLoading(false);
    }
  }, [onNotify]);

  useEffect(() => {
    void load();
  }, [load]);

  const addCamera = async (e: React.FormEvent) => {
    e.preventDefault();
    try {
      await postJson('/api/v3/edge/cameras', {
        venue_name: camVenue,
        name: camName,
        zone_role: camZone,
        stream_protocol: 'http_flv',
        model_backend: 'frigate_openvino_igpu',
        camera_model: 'Reolink RLC-520A',
        has_hardware_mic: true,
        mic_disabled_verified: true,
        audio_enabled: false,
        p2p_uid_disabled: true,
        firmware_privacy_masks_verified: true,
        local_only_enforced: true,
        retention_hours: 48,
        schedule_mode: camZone === 'cold_rooms' || camZone === 'storage' ? 'always' : 'closed_hours',
        dsgvo_signage_l1_ok: true,
        dsgvo_vvt_ok: true,
      });
      setCamName('');
      onNotify('Local-only DSGVO camera registered');
      await load();
    } catch (err) {
      onNotify(String(err), true);
    }
  };

  const fetchEvidencePack = async (nodeId: number) => {
    try {
      const res = await getJson<{ evidence_pack: unknown }>(`/api/v3/edge/wifi/evidence/${nodeId}`);
      setEvidenceJson(JSON.stringify(res.evidence_pack, null, 2));
      onNotify(`Generated SHA3-256 DDG § 7(3) Abmahnung Evidence Pack for node #${nodeId}`);
    } catch (err) {
      onNotify(String(err), true);
    }
  };

  const tuningBoxes = useEdgeTuningBoxes(ov?.cameras ?? [], ov?.wifi_nodes ?? [], onNotify, isAdmin);

  if (loading && !ov) return <div className="skeleton" style={{ height: 320 }} />;
  if (!ov) return null;

  const boxes: ReorderableBox[] = [
    {
      id: 'cctv',
      title: 'Local-Only CCTV & Frigate OpenVINO (DSGVO Enforced)',
      badge: `${ov.dsgvo_compliant_cameras} compliant · ${ov.dsgvo_blocked_cameras} blocked`,
      span: 'full',
      render: () => (
        <div style={{ display: 'flex', flexDirection: 'column', gap: 12 }}>
          <div style={{ padding: 10, borderRadius: 8, background: 'rgba(16,185,129,0.09)', border: '1px solid var(--ok)', fontSize: 12.5, display: 'flex', gap: 8, alignItems: 'center' }}>
            <ShieldCheck size={16} style={{ color: 'var(--ok)', flexShrink: 0 }} />
            <span>
              <strong>Hard German Legal Guards Active:</strong> DSK-OH § 5.3 blocks dining/kitchen/bar/staff/toilet/occupancy/face/LPR · § 201 StGB enforces <code>audio_enabled = false</code> · Zero cloud uploads · 48h BlnBDI default (≤72h ceiling).
            </span>
          </div>
          <div style={{ display: 'grid', gridTemplateColumns: 'repeat(auto-fit, minmax(290px, 1fr))', gap: 10 }}>
            {ov.cameras.map((c) => (
              <div key={c.id} style={{ padding: 12, borderRadius: 8, border: '1px solid var(--border)', background: 'var(--surface-2)', display: 'flex', flexDirection: 'column', gap: 6 }}>
                <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center' }}>
                  <strong style={{ display: 'flex', alignItems: 'center', gap: 6 }}><Camera size={14} /> {c.name}</strong>
                  <span className={`pill ${c.status === 'blocked_dsgvo' ? 'danger' : 'ok'}`}>{c.status}</span>
                </div>
                <div style={{ fontSize: 12, color: 'var(--ink-muted)' }}>
                  {c.venue_name} · Zone: <strong>{c.zone_role}</strong> ({c.schedule_mode}) · {c.camera_model}
                </div>
                <div className="mono" style={{ fontSize: 11.5, display: 'flex', gap: 6, flexWrap: 'wrap' }}>
                  <span className="pill">{c.model_backend}</span>
                  <span className="pill">{c.retention_hours}h retention</span>
                  <span className={`pill ${!c.has_hardware_mic || c.mic_disabled_verified ? 'ok' : 'warn'}`}>
                    {!c.has_hardware_mic ? 'No Mic' : c.mic_disabled_verified ? 'Mic OFF: verified' : 'Mic OFF: pending'}
                  </span>
                  <span className={`pill ${c.local_only_enforced && c.p2p_uid_disabled ? 'ok' : 'danger'}`}>
                    {c.local_only_enforced ? 'Local-Only' : 'Cloud Risk'} · {c.p2p_uid_disabled ? 'P2P OFF' : 'P2P ON'}
                  </span>
                  <span className={`pill ${c.dsgvo_signage_l1_ok ? 'ok' : 'warn'}`}>{c.dsgvo_signage_l1_ok ? 'DIN 33450 OK' : 'Signage Missing'}</span>
                </div>
              </div>
            ))}
          </div>
          {isAdmin && (
            <form onSubmit={addCamera} style={{ display: 'flex', gap: 8, flexWrap: 'wrap', paddingTop: 6, borderTop: '1px solid var(--border)' }}>
              <input className="input" style={{ width: 170 }} value={camVenue} onChange={(e) => setCamVenue(e.target.value)} placeholder="Venue" required />
              <input className="input" style={{ flex: 1, minWidth: 180 }} value={camName} onChange={(e) => setCamName(e.target.value)} placeholder="Camera name (e.g. Seitenausgang Ost)" required />
              <select className="select" style={{ width: 220 }} value={camZone} onChange={(e) => setCamZone(e.target.value)}>
                <option value="entrance">entrance (closed_hours)</option>
                <option value="delivery_door">delivery_door (closed_hours)</option>
                <option value="staff_door">staff_door (closed_hours)</option>
                <option value="storage">storage (always)</option>
                <option value="cold_rooms">cold_rooms (always)</option>
                <option value="safe">safe (always)</option>
                <option value="dining_room">dining_room (TEST DSGVO BLOCK)</option>
              </select>
              <button type="submit" className="btn btn-sm btn-primary" data-testid="add-edge-camera-btn">Add Local Camera</button>
            </form>
          )}
        </div>
      ),
    },
    {
      id: 'wifi',
      title: 'Multi-Venue Wi-Fi, VLAN Isolation & Guest Fair-Use Monitor',
      badge: `${ov.wifi_online_nodes}/${ov.wifi_nodes.length} online · ${ov.wifi_total_active_clients} clients`,
      span: 'full',
      render: () => (
        <div style={{ display: 'flex', flexDirection: 'column', gap: 12 }}>
          <div style={{ display: 'grid', gridTemplateColumns: 'repeat(auto-fit, minmax(300px, 1fr))', gap: 10 }}>
            {ov.wifi_nodes.map((w) => (
              <div key={w.id} style={{ padding: 12, borderRadius: 8, border: '1px solid var(--border)', background: 'var(--surface-2)', display: 'flex', flexDirection: 'column', gap: 7 }}>
                <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center' }}>
                  <strong style={{ display: 'flex', alignItems: 'center', gap: 6 }}><Wifi size={14} /> {w.venue_name}</strong>
                  <span className={`pill ${w.status === 'online' ? 'ok' : 'warn'}`}>{w.vendor.toUpperCase()} · {w.latency_ms}ms</span>
                </div>
                <div style={{ fontSize: 12, color: 'var(--ink-muted)' }}>
                  {w.name} · SSID <strong>{w.guest_ssid}</strong> · {w.uplink_mbps} Mbps · {w.active_clients} clients ({w.throttled_clients} FUP)
                </div>
                <div className="mono" style={{ fontSize: 11, display: 'flex', gap: 5, flexWrap: 'wrap' }}>
                  <span className={`pill ${w.pos_vlan_isolated ? 'ok' : 'danger'}`}>POS VLAN {w.pos_vlan_id}: {w.pos_vlan_isolated ? 'ISOLATED' : 'DRIFT'}</span>
                  <span className={`pill ${w.guest_ipv6_disabled ? 'ok' : 'warn'}`}>{w.guest_ipv6_disabled ? 'Guest IPv6 OFF' : 'Guest IPv6 ON'}</span>
                  <span className="pill">{w.daily_quota_mb}MB / {w.fup_throttle_kbps}kbps cake</span>
                  <span className="pill">{w.captive_portal_kind}</span>
                  <span className={`pill ${w.midnight_hmac_anon_rollup ? 'ok' : 'warn'}`}>
                    {w.midnight_hmac_anon_rollup ? 'Midnight HMAC Zero-PII' : 'HMAC Rollup OFF'}
                  </span>
                  <span className="pill">DNS Piracy Blocks: {w.dns_piracy_blocks_24h}</span>
                </div>
                <div>
                  <button type="button" className="btn btn-sm" onClick={() => void fetchEvidencePack(w.id)} data-testid={`wifi-evidence-${w.id}`}>
                    <FileCheck2 size={12} /> DDG § 7(3) Abmahnung Evidence Pack
                  </button>
                </div>
              </div>
            ))}
          </div>
          {ov.wifi_alerts.length > 0 && (
            <div style={{ display: 'flex', flexDirection: 'column', gap: 6 }}>
              {ov.wifi_alerts.map((a) => (
                <div key={a.id} style={{ padding: 8, borderRadius: 6, border: '1px solid var(--warn)', fontSize: 12, display: 'flex', alignItems: 'center', gap: 8 }}>
                  <ShieldAlert size={14} style={{ color: 'var(--warn)' }} />
                  <strong>{a.alert_kind}</strong>: {a.summary}
                </div>
              ))}
            </div>
          )}
          {evidenceJson && (
            <pre className="mono" style={{ margin: 0, padding: 10, borderRadius: 8, background: 'var(--surface-2)', fontSize: 11, maxHeight: 200, overflow: 'auto' }}>
              {evidenceJson}
            </pre>
          )}
        </div>
      ),
    },
    {
      id: 'viewing-log',
      title: 'Immutable CCTV Viewing Access Log (Art. 32 DSGVO)',
      badge: `${ov.viewing_log.length} entries`,
      span: 'full',
      render: () => (
        <div style={{ overflowX: 'auto' }}>
          <table className="table">
            <thead>
              <tr><th>Viewer</th><th>Camera #</th><th>Purpose</th><th>Incident Ref</th><th>Footage Window</th></tr>
            </thead>
            <tbody>
              {ov.viewing_log.map((v) => (
                <tr key={v.id}>
                  <td className="mono">{v.viewer_email}</td>
                  <td>#{v.camera_id}</td>
                  <td>{v.purpose}</td>
                  <td className="mono">{v.incident_ref || '—'}</td>
                  <td className="mono">{v.footage_window || '—'}</td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      ),
    },
  ];

  return (
    <div style={{ display: 'flex', flexDirection: 'column', gap: 14 }} data-testid="venue-edge-ops-panel">
      <ReorderableSectionGrid scopeKey="venue-edge-ops" boxes={[...boxes, ...tuningBoxes]} reorganiseMode={reorganiseMode} />
    </div>
  );
}
