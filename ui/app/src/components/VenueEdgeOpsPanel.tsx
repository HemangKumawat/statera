import { useCallback, useEffect, useRef, useState } from 'react';
import { Camera, FileCheck2, ShieldAlert, ShieldCheck, Wifi } from 'lucide-react';
import { getJson, humanizeEnum, postJson } from '../api';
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
  hasPos?: boolean;
  hasLab?: boolean;
  reorganiseMode?: boolean;
  onNotify: (msg: string, isError?: boolean) => void;
}

export function VenueEdgeOpsPanel({
  venues,
  activeRole,
  hasPos = false,
  hasLab = false,
  reorganiseMode = false,
  onNotify,
}: Props) {
  const isAdmin = !activeRole || activeRole === 'owner' || activeRole === 'manager';
  const [ov, setOv] = useState<EdgeOverview | null>(null);
  const [loading, setLoading] = useState(true);
  const [loadErr, setLoadErr] = useState('');
  const reqIdRef = useRef(0);
  const ctrlRef = useRef<AbortController | null>(null);
  const [evidenceJson, setEvidenceJson] = useState<string>('');
  const [camName, setCamName] = useState('');
  const [camZone, setCamZone] = useState('entrance');
  const [camVenue, setCamVenue] = useState(venues[0] || 'Main Location');
  const [camBackend, setCamBackend] = useState('frigate_openvino_igpu');
  const [camModel, setCamModel] = useState('Reolink RLC-520A');
  const [camVlanIp, setCamVlanIp] = useState('10.20.40.15');
  const [camRetention, setCamRetention] = useState(48);
  const [micDisabledVerified, setMicDisabledVerified] = useState(false);
  const [p2pUidDisabled, setP2pUidDisabled] = useState(false);
  const [privacyMasksVerified, setPrivacyMasksVerified] = useState(false);
  const [localOnlyEnforced, setLocalOnlyEnforced] = useState(false);
  const [dsgvoSignageOk, setDsgvoSignageOk] = useState(false);
  const [dsgvoVvtOk, setDsgvoVvtOk] = useState(false);
  const [viewCamId, setViewCamId] = useState(0);
  const [viewPurpose, setViewPurpose] = useState('');
  const [viewIncident, setViewIncident] = useState('');
  const [wifiVenue, setWifiVenue] = useState(venues[0] || 'Main Location');
  const [wifiName, setWifiName] = useState('');
  const [wifiVendor, setWifiVendor] = useState('openwrt');
  const [wifiSsid, setWifiSsid] = useState('Statera-Guest');
  const [wifiMgmtIp, setWifiMgmtIp] = useState('10.20.10.2');
  const [posVlanIsolated, setPosVlanIsolated] = useState(false);
  const [cameraVlanIsolated, setCameraVlanIsolated] = useState(false);
  const [apClientIsolation, setApClientIsolation] = useState(false);
  const [guestIpv6Disabled, setGuestIpv6Disabled] = useState(false);
  const [dnsPiracyShield, setDnsPiracyShield] = useState(false);

  const load = useCallback(async (signal?: AbortSignal) => {
    const reqId = ++reqIdRef.current;
    ctrlRef.current?.abort();
    const ac = signal ? null : new AbortController();
    ctrlRef.current = ac;
    const effSignal = signal ?? ac?.signal;
    setLoading(true); setLoadErr('');
    try {
      const res = await getJson<{ overview: EdgeOverview }>('/api/v3/edge/overview', { signal: effSignal });
      if (effSignal?.aborted || reqId !== reqIdRef.current) return;
      setOv(res.overview);
    } catch (e) {
      if (effSignal?.aborted || reqId !== reqIdRef.current || (e instanceof DOMException && e.name === 'AbortError')) return;
      setLoadErr(String(e)); onNotify(String(e), true);
    } finally { if (!effSignal?.aborted && reqId === reqIdRef.current) setLoading(false); }
  }, [onNotify]);

  useEffect(() => {
    const ac = new AbortController();
    void load(ac.signal);
    const onTopic = (ev: Event) => { const t = (ev as CustomEvent<string>).detail; if (t === 'edge_ops' || t === 'reconnect') void load(); };
    window.addEventListener('statera:live-topic', onTopic);
    return () => { reqIdRef.current += 1; ac.abort(); ctrlRef.current?.abort(); detailCtrlRef.current?.abort(); window.removeEventListener('statera:live-topic', onTopic); };
  }, [load]);

  useEffect(() => {
    if (!hasPos && (camZone === 'cold_rooms' || camZone === 'dining_room')) setCamZone('entrance');
    if (!hasLab && ['laser_interlock_door', 'cryo_storage', 'cleanroom_airlock', 'hazmat_cabinet_door'].includes(camZone)) {
      setCamZone('entrance');
    }
  }, [hasPos, hasLab, camZone]);

  useEffect(() => {
    if (venues.length > 0 && !venues.includes(camVenue)) setCamVenue(venues[0]);
    if (venues.length > 0 && !venues.includes(wifiVenue)) setWifiVenue(venues[0]);
  }, [venues, camVenue, wifiVenue]);

  useEffect(() => {
    const cams = ov?.cameras ?? [];
    if (cams.length > 0 && !cams.some((c) => c.id === viewCamId)) {
      setViewCamId(cams[0].id);
    }
  }, [ov?.cameras, viewCamId]);

  const addCamera = async (e: React.FormEvent) => {
    e.preventDefault();
    try {
      await postJson('/api/v3/edge/cameras', {
        venue_name: camVenue,
        name: camName,
        zone_role: camZone,
        stream_protocol: 'http_flv',
        model_backend: camBackend,
        camera_model: camModel,
        vlan_ip: camVlanIp,
        has_hardware_mic: true,
        mic_disabled_verified: micDisabledVerified,
        audio_enabled: false,
        p2p_uid_disabled: p2pUidDisabled,
        firmware_privacy_masks_verified: privacyMasksVerified,
        local_only_enforced: localOnlyEnforced,
        retention_hours: camRetention,
        schedule_mode: camZone === 'cold_rooms' || camZone === 'storage' || camZone === 'safe' ? 'always' : 'closed_hours',
        dsgvo_signage_l1_ok: dsgvoSignageOk,
        dsgvo_vvt_ok: dsgvoVvtOk,
      });
      setCamName('');
      setMicDisabledVerified(false);
      setP2pUidDisabled(false);
      setPrivacyMasksVerified(false);
      setLocalOnlyEnforced(false);
      setDsgvoSignageOk(false);
      setDsgvoVvtOk(false);
      onNotify('Local-only DSGVO camera registered');
      await load();
    } catch (err) {
      onNotify(String(err), true);
    }
  };

  const logViewing = async (e: React.FormEvent) => {
    e.preventDefault();
    const cid = viewCamId || ov?.cameras[0]?.id;
    if (!cid || !viewPurpose.trim()) return;
    try {
      await postJson('/api/v3/edge/cameras/viewing-log', {
        camera_id: cid,
        purpose: viewPurpose.trim(),
        incident_ref: viewIncident.trim(),
        footage_window: 'last_24h',
      });
      setViewPurpose('');
      setViewIncident('');
      onNotify('Logged Art. 32 DSGVO CCTV viewing entry');
      await load();
    } catch (err) {
      onNotify(String(err), true);
    }
  };

  const registerWifiNode = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!wifiName.trim()) return;
    try {
      await postJson('/api/v3/edge/wifi/nodes', {
        venue_name: wifiVenue,
        name: wifiName.trim(),
        vendor: wifiVendor,
        mgmt_ip: wifiMgmtIp,
        guest_ssid: wifiSsid,
        pos_vlan_id: 20,
        pos_vlan_isolated: posVlanIsolated,
        camera_vlan_isolated: cameraVlanIsolated,
        ap_client_isolation: apClientIsolation,
        guest_ipv6_disabled: guestIpv6Disabled,
        dns_piracy_shield: dnsPiracyShield,
      });
      setWifiName('');
      setPosVlanIsolated(false);
      setCameraVlanIsolated(false);
      setApClientIsolation(false);
      setGuestIpv6Disabled(false);
      setDnsPiracyShield(false);
      onNotify(`Registered Wi-Fi node '${wifiName.trim()}' (${humanizeEnum(wifiVendor)})`);
      await load();
    } catch (err) {
      onNotify(String(err), true);
    }
  };

  const detailCtrlRef = useRef<AbortController | null>(null);
  const fetchEvidencePack = async (nodeId: number) => {
    detailCtrlRef.current?.abort();
    const ac = new AbortController(); detailCtrlRef.current = ac;
    try {
      const res = await getJson<{ evidence_pack: unknown }>(`/api/v3/edge/wifi/evidence/${nodeId}`, { signal: ac.signal });
      if (!ac.signal.aborted) { setEvidenceJson(JSON.stringify(res.evidence_pack, null, 2)); onNotify(`Generated sealed DDG § 7(3) Evidence Pack for node #${nodeId}`); }
    } catch (err) {
      if (ac.signal.aborted || (err instanceof DOMException && err.name === 'AbortError')) return;
      onNotify(String(err), true);
    }
  };

  const tuningBoxes = useEdgeTuningBoxes(ov?.cameras ?? [], ov?.wifi_nodes ?? [], onNotify, isAdmin, hasLab);

  if (loading && !ov) return <div className="skeleton" style={{ height: 320 }} />;
  if (!ov) {
    return (
      <div role="alert" className="card card-pad" style={{ display: 'flex', flexDirection: 'column', gap: 10 }}>
        <strong>Venue Edge Ops unavailable</strong>
        <span style={{ fontSize: 12.5, color: 'var(--ink-muted)' }}>{loadErr || 'Could not load edge devices.'}</span>
        <div><button type="button" className="btn btn-sm btn-primary" onClick={() => void load()}>Retry</button></div>
      </div>
    );
  }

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
              <strong>Hard German Legal Guards Active:</strong> DSK-OH § 5.3 blocks {hasPos ? 'dining/kitchen/bar/' : ''}staff/restroom/private/occupancy/face/LPR · § 201 StGB enforces silent video (audio permanently disabled) · Zero cloud uploads · 48h BlnBDI default (≤72h ceiling).
            </span>
          </div>
          <div style={{ display: 'grid', gridTemplateColumns: 'repeat(auto-fit, minmax(290px, 1fr))', gap: 10 }}>
            {ov.cameras.map((c) => (
              <div key={c.id} style={{ padding: 12, borderRadius: 8, border: '1px solid var(--border)', background: 'var(--surface-2)', display: 'flex', flexDirection: 'column', gap: 6 }}>
                <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center' }}>
                  <strong style={{ display: 'flex', alignItems: 'center', gap: 6 }}><Camera size={14} /> {c.name}</strong>
                  <span className={`pill ${c.status === 'blocked_dsgvo' ? 'danger' : 'ok'}`}>{humanizeEnum(c.status)}</span>
                </div>
                <div style={{ fontSize: 12, color: 'var(--ink-muted)' }}>
                  {c.venue_name} · Zone: <strong>{humanizeEnum(c.zone_role)}</strong> ({humanizeEnum(c.schedule_mode)}) · {c.camera_model}
                </div>
                <div className="mono" style={{ fontSize: 11.5, display: 'flex', gap: 6, flexWrap: 'wrap' }}>
                  <span className="pill">{humanizeEnum(c.model_backend)}</span>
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
            <form onSubmit={addCamera} style={{ display: 'flex', flexDirection: 'column', gap: 8, paddingTop: 8, borderTop: '1px solid var(--border)' }}>
              <div style={{ display: 'grid', gridTemplateColumns: 'repeat(auto-fit, minmax(150px, 1fr))', gap: 8 }}>
                <input className="input" value={camVenue} onChange={(e) => setCamVenue(e.target.value)} aria-label={hasPos ? 'Venue' : 'Location'} placeholder={hasPos ? 'Venue' : 'Location'} required />
                <input className="input" value={camName} onChange={(e) => setCamName(e.target.value)} aria-label="Camera name" placeholder="Camera name" required />
                <select className="select" aria-label="Camera zone role" value={camZone} onChange={(e) => setCamZone(e.target.value)}>
                  <option value="entrance">Entrance (Closed Hours)</option>
                  <option value="delivery_door">Delivery Entrance (Closed Hours)</option>
                  <option value="staff_door">Staff Entrance (Closed Hours)</option>
                  <option value="storage">Storage Room (Always)</option>
                  {hasPos && <option value="cold_rooms">Cold Rooms (Always)</option>}
                  <option value="safe">Safe / Cash Office (Always)</option>
                  <option value="server_rack">Server Rack (IT)</option>
                  {hasLab && <option value="laser_interlock_door">Laser Interlock Door (Lab)</option>}
                  {hasLab && <option value="cryo_storage">Cryo Storage (Lab)</option>}
                  {hasLab && <option value="cleanroom_airlock">Cleanroom Airlock (Lab)</option>}
                  {hasLab && <option value="hazmat_cabinet_door">Hazmat Cabinet Door (Lab)</option>}
                  {hasPos && <option value="dining_room">Dining Room (Blocked by DSGVO)</option>}
                </select>
                <select className="select" aria-label="Camera inference backend" value={camBackend} onChange={(e) => setCamBackend(e.target.value)}>
                  <option value="frigate_openvino_igpu">Frigate OpenVINO iGPU</option>
                  <option value="frigate_coral_tpu">Frigate Coral TPU</option>
                  <option value="frigate_jetson_trt">Frigate Jetson TensorRT</option>
                  <option value="onvif_nvr_only">ONVIF NVR Only</option>
                </select>
                <input className="input" value={camModel} onChange={(e) => setCamModel(e.target.value)} aria-label="Camera model" placeholder="Camera model" />
                <input className="input mono" value={camVlanIp} onChange={(e) => setCamVlanIp(e.target.value)} aria-label="VLAN IP" placeholder="VLAN IP" />
                <input className="input" type="number" min={1} max={72} value={camRetention} onChange={(e) => setCamRetention(Number(e.target.value))} aria-label="Retention hours" title="Retention hours (≤72h BlnBDI)" />
                <button type="submit" className="btn btn-sm btn-primary" data-testid="add-edge-camera-btn">Add Local Camera</button>
              </div>
              <div style={{ display: 'flex', gap: 14, flexWrap: 'wrap', fontSize: 12, color: 'var(--ink-muted)' }}>
                <label style={{ display: 'inline-flex', alignItems: 'center', gap: 5 }}><input type="checkbox" checked={dsgvoSignageOk} onChange={(e) => setDsgvoSignageOk(e.target.checked)} /> DIN 33450 signage installed</label>
                <label style={{ display: 'inline-flex', alignItems: 'center', gap: 5 }}><input type="checkbox" checked={dsgvoVvtOk} onChange={(e) => setDsgvoVvtOk(e.target.checked)} /> Art. 30 DSGVO VVT logged</label>
                <label style={{ display: 'inline-flex', alignItems: 'center', gap: 5 }}><input type="checkbox" checked={micDisabledVerified} onChange={(e) => setMicDisabledVerified(e.target.checked)} /> Hardware mic disabled (§ 201 StGB)</label>
                <label style={{ display: 'inline-flex', alignItems: 'center', gap: 5 }}><input type="checkbox" checked={p2pUidDisabled} onChange={(e) => setP2pUidDisabled(e.target.checked)} /> Cloud P2P UID disabled</label>
                <label style={{ display: 'inline-flex', alignItems: 'center', gap: 5 }}><input type="checkbox" checked={localOnlyEnforced} onChange={(e) => setLocalOnlyEnforced(e.target.checked)} /> Local-only LAN egress verified</label>
                <label style={{ display: 'inline-flex', alignItems: 'center', gap: 5 }}><input type="checkbox" checked={privacyMasksVerified} onChange={(e) => setPrivacyMasksVerified(e.target.checked)} /> Firmware privacy masks verified</label>
              </div>
            </form>
          )}
        </div>
      ),
    },
    {
      id: 'wifi',
      title: hasPos ? 'Multi-Venue Wi-Fi, VLAN Isolation & Guest Fair-Use Monitor' : 'Site Wi-Fi, VLAN Isolation & Guest Fair-Use Monitor',
      badge: `${ov.wifi_online_nodes}/${ov.wifi_nodes.length} online · ${ov.wifi_total_active_clients} clients`,
      span: 'full',
      render: () => (
        <div style={{ display: 'flex', flexDirection: 'column', gap: 12 }}>
          <div style={{ display: 'grid', gridTemplateColumns: 'repeat(auto-fit, minmax(300px, 1fr))', gap: 10 }}>
            {ov.wifi_nodes.map((w) => (
              <div key={w.id} style={{ padding: 12, borderRadius: 8, border: '1px solid var(--border)', background: 'var(--surface-2)', display: 'flex', flexDirection: 'column', gap: 7 }}>
                <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center' }}>
                  <strong style={{ display: 'flex', alignItems: 'center', gap: 6 }}><Wifi size={14} /> {w.venue_name}</strong>
                  <span className={`pill ${w.status === 'online' ? 'ok' : 'warn'}`}>{humanizeEnum(w.vendor)} · {w.latency_ms}ms</span>
                </div>
                <div style={{ fontSize: 12, color: 'var(--ink-muted)' }}>
                  {w.name} · SSID <strong>{w.guest_ssid}</strong> · {w.uplink_mbps} Mbps · {w.active_clients} clients ({w.throttled_clients} FUP)
                </div>
                <div className="mono" style={{ fontSize: 11, display: 'flex', gap: 5, flexWrap: 'wrap' }}>
                  <span className={`pill ${w.pos_vlan_isolated ? 'ok' : 'danger'}`}>{hasPos ? 'POS VLAN' : 'Operations VLAN'} {w.pos_vlan_id}: {w.pos_vlan_isolated ? 'ISOLATED' : 'DRIFT'}</span>
                  <span className={`pill ${w.guest_ipv6_disabled ? 'ok' : 'warn'}`}>{w.guest_ipv6_disabled ? 'Guest IPv6 OFF' : 'Guest IPv6 ON'}</span>
                  <span className="pill">{w.daily_quota_mb}MB / {w.fup_throttle_kbps}kbps cake</span>
                  <span className="pill">{humanizeEnum(w.captive_portal_kind)}</span>
                  <span className={`pill ${w.midnight_hmac_anon_rollup ? 'ok' : 'warn'}`}>
                    {w.midnight_hmac_anon_rollup ? 'Nightly Anonymous Rollup' : 'Anonymous Rollup OFF'}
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
                  <strong>{humanizeEnum(a.alert_kind)}</strong>: {a.summary}
                </div>
              ))}
            </div>
          )}
          {evidenceJson && (
            <pre className="mono" style={{ margin: 0, padding: 10, borderRadius: 8, background: 'var(--surface-2)', fontSize: 11, maxHeight: 200, overflow: 'auto' }}>
              {evidenceJson}
            </pre>
          )}
          {isAdmin && (
            <form onSubmit={registerWifiNode} style={{ display: 'flex', flexDirection: 'column', gap: 8, paddingTop: 8, borderTop: '1px solid var(--border)' }} data-testid="register-wifi-node-form">
              <div style={{ display: 'grid', gridTemplateColumns: 'repeat(auto-fit, minmax(145px, 1fr))', gap: 8 }}>
                <input className="input" value={wifiVenue} onChange={(e) => setWifiVenue(e.target.value)} aria-label={hasLab ? 'Campus / Building' : 'Site / Location'} placeholder={hasLab ? 'Campus / Building' : 'Site / Location'} required />
                <input className="input" value={wifiName} onChange={(e) => setWifiName(e.target.value)} aria-label="AP / Router name" placeholder="AP / Router name" required />
                <select className="select" aria-label="Wi-Fi router vendor" value={wifiVendor} onChange={(e) => setWifiVendor(e.target.value)}>
                  <option value="openwrt">OpenWrt</option><option value="unifi">UniFi</option><option value="mikrotik">MikroTik</option><option value="aruba_cisco">Aruba / Cisco</option><option value="fritzbox">FRITZ!Box</option>
                </select>
                <input className="input" value={wifiSsid} onChange={(e) => setWifiSsid(e.target.value)} aria-label="Guest SSID" placeholder="Guest SSID" />
                <input className="input mono" value={wifiMgmtIp} onChange={(e) => setWifiMgmtIp(e.target.value)} aria-label="Mgmt IP" placeholder="Mgmt IP" />
                <button type="submit" className="btn btn-sm btn-primary"><Wifi size={12} /> Register Wi-Fi Node</button>
              </div>
              <div style={{ display: 'flex', gap: 14, flexWrap: 'wrap', fontSize: 12, color: 'var(--ink-muted)' }}>
                <label style={{ display: 'inline-flex', alignItems: 'center', gap: 5 }}><input type="checkbox" checked={posVlanIsolated} onChange={(e) => setPosVlanIsolated(e.target.checked)} /> {hasPos ? 'POS VLAN isolated' : 'Operations VLAN isolated'}</label>
                <label style={{ display: 'inline-flex', alignItems: 'center', gap: 5 }}><input type="checkbox" checked={cameraVlanIsolated} onChange={(e) => setCameraVlanIsolated(e.target.checked)} /> Camera VLAN isolated</label>
                <label style={{ display: 'inline-flex', alignItems: 'center', gap: 5 }}><input type="checkbox" checked={apClientIsolation} onChange={(e) => setApClientIsolation(e.target.checked)} /> AP client isolation verified</label>
                <label style={{ display: 'inline-flex', alignItems: 'center', gap: 5 }}><input type="checkbox" checked={guestIpv6Disabled} onChange={(e) => setGuestIpv6Disabled(e.target.checked)} /> Guest IPv6 disabled</label>
                <label style={{ display: 'inline-flex', alignItems: 'center', gap: 5 }}><input type="checkbox" checked={dnsPiracyShield} onChange={(e) => setDnsPiracyShield(e.target.checked)} /> DNS piracy shield active</label>
              </div>
            </form>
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
        <div style={{ display: 'flex', flexDirection: 'column', gap: 10 }}>
          {isAdmin && ov.cameras.length > 0 && (
            <form onSubmit={logViewing} style={{ display: 'flex', gap: 8, flexWrap: 'wrap' }}>
              <select className="select" aria-label="Camera for viewing log" style={{ width: 190 }} value={viewCamId || ov.cameras[0]?.id || 0} onChange={(e) => setViewCamId(Number(e.target.value))}>
                {ov.cameras.map((c) => <option key={c.id} value={c.id}>{c.name}</option>)}
              </select>
              <input className="input" style={{ flex: 1, minWidth: 180 }} value={viewPurpose} onChange={(e) => setViewPurpose(e.target.value)} aria-label="Art. 32 viewing purpose (e.g. Incident review check)" placeholder="Art. 32 viewing purpose (e.g. Incident review check)" required />
              <input className="input mono" style={{ width: 170 }} value={viewIncident} onChange={(e) => setViewIncident(e.target.value)} aria-label="Incident ref (opt)" placeholder="Incident ref (opt)" />
              <button type="submit" className="btn btn-sm btn-primary">Log Viewing</button>
            </form>
          )}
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
                  <td className="mono">{v.footage_window ? humanizeEnum(v.footage_window) : '—'}</td>
                </tr>
              ))}
            </tbody>
          </table>
          </div>
        </div>
      ),
    },
  ];

  return (
    <div style={{ display: 'flex', flexDirection: 'column', gap: 14 }} data-testid="venue-edge-ops-panel">
      {loadErr && (<div role="alert" className="card card-pad" style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', gap: 10, borderColor: 'var(--danger)' }}><span style={{ fontSize: 12.5 }}>{loadErr}</span><button type="button" className="btn btn-sm btn-primary" onClick={() => void load()}>Retry</button></div>)}
      <ReorderableSectionGrid scopeKey="venue-edge-ops" boxes={[...boxes, ...tuningBoxes]} reorganiseMode={reorganiseMode} />
    </div>
  );
}
