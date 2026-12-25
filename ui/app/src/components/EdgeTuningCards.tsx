import { useCallback, useEffect, useRef, useState } from 'react';
import { BellRing, FileCode2, Lock, Sliders, Wifi } from 'lucide-react';
import { getJson, humanizeEnum, postJson } from '../api';
import type { ReorderableBox } from './ReorderableSectionGrid';

interface AlertRule {
  id: number;
  camera_id: number;
  zone_name: string;
  loitering_time_sec: number;
  tripwire_direction: string;
  vlm_verify_enabled: boolean;
  vlm_endpoint_local: string;
  alert_cooldown_sec: number;
  burst_group_window_sec: number;
  arm_schedule_mode: string;
  arm_grace_after_close_min: number;
  tamper_detect_enabled: boolean;
  dsgvo_purge_watchdog_enabled: boolean;
  severity: string;
  notify_channels: string[];
  enabled: boolean;
}

interface LegalHold {
  id: number;
  camera_id: number;
  incident_ref: string;
  clip_sha3_256: string;
  locked_by_email: string;
  max_hold_until: string;
}

interface WifiProfile {
  node_id: number;
  place_kind: string;
  preset_slug: string;
  bw_2g_mhz: number;
  bw_5g_mhz: number;
  tx_power_5g_dbm: number;
  min_rssi_kick_dbm: number;
  dot11r_ft_enabled: boolean;
  sqm_qdisc: string;
  sqm_diffserv: string;
  pos_or_lab_dscp: string;
  instrument_vlan_id: number;
  instrument_vlan_airgapped: boolean;
  eduroam_enabled: boolean;
  desired_config_sha3: string;
  degraded_knobs: string[];
}

interface WifiPreset {
  slug: string;
  name: string;
  place_kind: string;
  summary: string;
}

export function useEdgeTuningBoxes(
  cameras: { id: number; name: string }[],
  wifiNodes: { id: number; venue_name: string; vendor: string }[],
  onNotify: (msg: string, isError?: boolean) => void,
  canMutate = true,
  hasLab = false
): ReorderableBox[] {
  const [rules, setRules] = useState<AlertRule[]>([]);
  const [holds, setHolds] = useState<LegalHold[]>([]);
  const [profiles, setProfiles] = useState<WifiProfile[]>([]);
  const [presets, setPresets] = useState<WifiPreset[]>([]);
  const [exportSnippet, setExportSnippet] = useState('');
  const [holdCamId, setHoldCamId] = useState(cameras[0]?.id ?? 0);
  const [holdIncident, setHoldIncident] = useState('');
  const [newRuleZone, setNewRuleZone] = useState('entry_perimeter');
  const [newRuleDwell, setNewRuleDwell] = useState(6);
  const [newRuleDir, setNewRuleDir] = useState('a_to_b');
  const [newRuleArm, setNewRuleArm] = useState('closed_hours');
  const [newRuleCooldown, setNewRuleCooldown] = useState(120);
  const [newRuleVlmUrl, setNewRuleVlmUrl] = useState('http://127.0.0.1:11434/api/generate');
  const [newRuleNotify, setNewRuleNotify] = useState('telegram_owner,statera_inbox');
  const [newRuleVlmVerify, setNewRuleVlmVerify] = useState(false);
  const [newRuleTamperDetect, setNewRuleTamperDetect] = useState(false);
  const [newRulePurgeWatchdog, setNewRulePurgeWatchdog] = useState(false);
  const [wifiTxPower, setWifiTxPower] = useState<Record<number, string>>({});
  const [wifiKickRssi, setWifiKickRssi] = useState<Record<number, string>>({});
  const [wifiEduroam, setWifiEduroam] = useState<Record<number, boolean>>({});
  const [wifiAirgap, setWifiAirgap] = useState<Record<number, boolean>>({});
  const [loadErr, setLoadErr] = useState('');
  const reqIdRef = useRef(0);
  const ctrlRef = useRef<AbortController | null>(null);

  useEffect(() => {
    if (cameras.length > 0 && !cameras.some((c) => c.id === holdCamId)) {
      setHoldCamId(cameras[0].id);
    }
  }, [cameras, holdCamId]);

  const load = useCallback(async (signal?: AbortSignal) => {
    const reqId = ++reqIdRef.current;
    ctrlRef.current?.abort();
    const ac = signal ? null : new AbortController();
    ctrlRef.current = ac;
    const effSignal = signal ?? ac?.signal;
    try {
      const res = await getJson<{
        tuning: { alert_rules: AlertRule[]; legal_holds: LegalHold[]; wifi_tuning_profiles: WifiProfile[] };
        wifi_presets: WifiPreset[];
      }>('/api/v3/edge/tuning/overview', { signal: effSignal });
      if (effSignal?.aborted || reqId !== reqIdRef.current) return;
      setRules(res.tuning.alert_rules);
      setHolds(res.tuning.legal_holds);
      setProfiles(res.tuning.wifi_tuning_profiles);
      setPresets(res.wifi_presets);
      setLoadErr('');
    } catch (e) {
      if (effSignal?.aborted || reqId !== reqIdRef.current || (e instanceof DOMException && e.name === 'AbortError')) return;
      setLoadErr(e instanceof Error ? e.message : String(e));
    }
  }, []);

  useEffect(() => {
    const ac = new AbortController();
    void load(ac.signal);
    const onTopic = (ev: Event) => {
      const t = (ev as CustomEvent<string>).detail;
      if (t === 'edge_ops' || t === 'reconnect') void load();
    };
    window.addEventListener('statera:live-topic', onTopic);
    return () => { reqIdRef.current += 1; ac.abort(); ctrlRef.current?.abort(); detailCtrlRef.current?.abort(); window.removeEventListener('statera:live-topic', onTopic); };
  }, [load]);

  const toggleRuleFlag = async (r: AlertRule, patch: Partial<AlertRule>) => {
    try {
      await postJson('/api/v3/edge/alerts/rules', { ...r, ...patch });
      onNotify(`Updated alert rule '${r.zone_name}'`);
      await load();
    } catch (e) {
      onNotify(String(e), true);
    }
  };

  const createAlertRule = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!holdCamId) { onNotify('Select a camera first', true); return; }
    try {
      await postJson('/api/v3/edge/alerts/rules', {
        camera_id: holdCamId,
        zone_name: newRuleZone.trim() || 'entry_perimeter',
        loitering_time_sec: newRuleDwell,
        tripwire_direction: newRuleDir,
        arm_schedule_mode: newRuleArm,
        alert_cooldown_sec: newRuleCooldown,
        vlm_verify_enabled: newRuleVlmVerify,
        vlm_endpoint_local: newRuleVlmUrl.trim(),
        tamper_detect_enabled: newRuleTamperDetect,
        dsgvo_purge_watchdog_enabled: newRulePurgeWatchdog,
        notify_channels: newRuleNotify.split(',').map((s) => s.trim()).filter(Boolean),
        enabled: true,
      });
      setNewRuleVlmVerify(false);
      setNewRuleTamperDetect(false);
      setNewRulePurgeWatchdog(false);
      onNotify(`Saved CCTV alert rule '${newRuleZone}'`);
      await load();
    } catch (err) {
      onNotify(String(err), true);
    }
  };

  const addLegalHold = async (e: React.FormEvent) => {
    e.preventDefault();
    try {
      const res = await postJson<{ hold_id: number; clip_sha3_256: string }>('/api/v3/edge/legal-holds', {
        camera_id: holdCamId,
        incident_ref: holdIncident,
      });
      setHoldIncident('');
      onNotify(`Art. 6(1)(f) Legal Hold #${res.hold_id} locked (Checksum ${res.clip_sha3_256.slice(0, 12)})`);
      await load();
    } catch (err) {
      onNotify(String(err), true);
    }
  };

  const applyPreset = async (nodeId: number, presetSlug: string) => {
    const txRaw = wifiTxPower[nodeId]?.trim();
    const rssiRaw = wifiKickRssi[nodeId]?.trim();
    try {
      const res = await postJson<{ applied_on_hardware?: boolean }>('/api/v3/edge/wifi/tuning/apply', {
        node_id: nodeId,
        preset_slug: presetSlug,
        ...(txRaw ? { tx_power_5g_dbm_override: Number(txRaw) } : {}),
        ...(rssiRaw ? { min_rssi_kick_dbm_override: Number(rssiRaw) } : {}),
        ...(wifiAirgap[nodeId] !== undefined ? { instrument_vlan_airgapped_override: wifiAirgap[nodeId] } : {}),
        ...(wifiEduroam[nodeId] !== undefined ? { eduroam_enabled_override: wifiEduroam[nodeId] } : {}),
      });
      onNotify(
        res.applied_on_hardware === false
          ? `Saved '${humanizeEnum(presetSlug)}' RF/QoS preset for node #${nodeId} — export router config to apply on hardware`
          : `Applied '${humanizeEnum(presetSlug)}' RF/QoS preset to node #${nodeId}`
      );
      await load();
    } catch (err) {
      onNotify(String(err), true);
    }
  };

  const detailCtrlRef = useRef<AbortController | null>(null);
  const exportDryRun = async (nodeId: number) => {
    detailCtrlRef.current?.abort();
    const ac = new AbortController(); detailCtrlRef.current = ac;
    try {
      const res = await getJson<{ dry_run_snippet: string }>(`/api/v3/edge/wifi/tuning/${nodeId}/export`, { signal: ac.signal });
      if (!ac.signal.aborted) { setExportSnippet(res.dry_run_snippet); onNotify(`Generated dry-run router config for node #${nodeId}`); }
    } catch (err) {
      if (ac.signal.aborted || (err instanceof DOMException && err.name === 'AbortError')) return;
      onNotify(String(err), true);
    }
  };

  return [
    {
      id: 'cctv-alert-toggles',
      title: 'Pro Local CCTV Alert Engine Toggles (Frigate 0.17, Local VLM, Legal Holds)',
      badge: `${rules.length} rules · ${holds.length} legal holds`,
      span: 'full',
      render: () => (
        <div style={{ display: 'flex', flexDirection: 'column', gap: 12 }} data-testid="cctv-alert-toggles-card">
          {loadErr && (
            <div role="alert" style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', gap: 10, padding: '8px 12px', borderRadius: 8, border: '1px solid var(--danger)', background: 'var(--danger-soft)', color: 'var(--danger)', fontSize: 12 }}>
              <span>Edge tuning telemetry error: {loadErr}</span>
              <button type="button" className="btn btn-sm" onClick={() => void load()}>Retry</button>
            </div>
          )}
          <div style={{ display: 'grid', gridTemplateColumns: 'repeat(auto-fit, minmax(320px, 1fr))', gap: 10 }}>
            {rules.map((r) => {
              const cam = cameras.find((c) => c.id === r.camera_id);
              return (
                <div key={r.id} style={{ padding: 12, borderRadius: 8, border: '1px solid var(--border)', background: 'var(--surface-2)', display: 'flex', flexDirection: 'column', gap: 8 }}>
                  <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center' }}>
                    <strong style={{ display: 'flex', alignItems: 'center', gap: 6 }}><BellRing size={14} /> {cam?.name ?? `Cam #${r.camera_id}`} · {humanizeEnum(r.zone_name)}</strong>
                    <span className={`pill ${r.enabled ? 'ok' : 'warn'}`}>{humanizeEnum(r.severity)}</span>
                  </div>
                  <div className="mono" style={{ fontSize: 11.5, color: 'var(--ink-muted)' }}>
                    Dwell ≥ {r.loitering_time_sec}s, Tripwire {humanizeEnum(r.tripwire_direction)}, Cooldown {r.alert_cooldown_sec}s, Burst {r.burst_group_window_sec}s, Arm: {humanizeEnum(r.arm_schedule_mode)} (+{r.arm_grace_after_close_min}m grace)
                  </div>
                  <div style={{ display: 'flex', gap: 6, flexWrap: 'wrap' }}>
                    {canMutate ? (
                      <>
                        <button type="button" aria-pressed={r.enabled} className={`btn btn-sm ${r.enabled ? 'btn-primary' : ''}`} onClick={() => void toggleRuleFlag(r, { enabled: !r.enabled })}>
                          Rule: {r.enabled ? 'ON' : 'OFF'}
                        </button>
                        <button type="button" aria-pressed={r.vlm_verify_enabled} className={`btn btn-sm ${r.vlm_verify_enabled ? 'btn-primary' : ''}`} onClick={() => void toggleRuleFlag(r, { vlm_verify_enabled: !r.vlm_verify_enabled })}>
                          Local VLM Verify: {r.vlm_verify_enabled ? 'ON' : 'OFF'}
                        </button>
                        <button type="button" aria-pressed={r.tamper_detect_enabled} className={`btn btn-sm ${r.tamper_detect_enabled ? 'btn-primary' : ''}`} onClick={() => void toggleRuleFlag(r, { tamper_detect_enabled: !r.tamper_detect_enabled })}>
                          Tamper Watchdog: {r.tamper_detect_enabled ? 'ON' : 'OFF'}
                        </button>
                        <button type="button" aria-pressed={r.dsgvo_purge_watchdog_enabled} className={`btn btn-sm ${r.dsgvo_purge_watchdog_enabled ? 'btn-primary' : ''}`} onClick={() => void toggleRuleFlag(r, { dsgvo_purge_watchdog_enabled: !r.dsgvo_purge_watchdog_enabled })}>
                          48h Purge Guard: {r.dsgvo_purge_watchdog_enabled ? 'ON' : 'OFF'}
                        </button>
                      </>
                    ) : (
                      <>
                        <span className={`pill ${r.vlm_verify_enabled ? 'ok' : ''}`}>Local VLM Verify: {r.vlm_verify_enabled ? 'ON' : 'OFF'}</span>
                        <span className={`pill ${r.tamper_detect_enabled ? 'ok' : ''}`}>Tamper Watchdog: {r.tamper_detect_enabled ? 'ON' : 'OFF'}</span>
                        <span className={`pill ${r.dsgvo_purge_watchdog_enabled ? 'ok' : ''}`}>48h Purge Guard: {r.dsgvo_purge_watchdog_enabled ? 'ON' : 'OFF'}</span>
                      </>
                    )}
                  </div>
                  <div style={{ fontSize: 11.5, color: 'var(--ink-muted)' }}>Routes: {r.notify_channels.map((c) => humanizeEnum(c)).join(', ') || 'Local log only'}</div>
                </div>
              );
            })}
          </div>
          {canMutate && (
            <>
              <form onSubmit={createAlertRule} style={{ display: 'flex', flexDirection: 'column', gap: 8, paddingTop: 8, borderTop: '1px solid var(--border)' }} data-testid="create-cctv-rule-form">
                <div style={{ display: 'grid', gridTemplateColumns: 'repeat(auto-fit, minmax(150px, 1fr))', gap: 8 }}>
                  <select className="select" aria-label="Camera for alert rule" value={holdCamId} onChange={(e) => setHoldCamId(Number(e.target.value))}>
                    {cameras.map((c) => <option key={c.id} value={c.id}>{c.name}</option>)}
                  </select>
                  <input className="input" value={newRuleZone} onChange={(e) => setNewRuleZone(e.target.value)} aria-label="Zone name" placeholder="Zone name" required />
                  <input className="input" type="number" min={1} max={300} value={newRuleDwell} onChange={(e) => setNewRuleDwell(Number(e.target.value))} title="Loitering dwell (sec)" aria-label="Dwell sec" placeholder="Dwell sec" />
                  <select className="select" aria-label="Tripwire direction" value={newRuleDir} onChange={(e) => setNewRuleDir(e.target.value)}>
                    <option value="a_to_b">Tripwire A → B</option><option value="b_to_a">Tripwire B → A</option><option value="bidirectional">Bidirectional</option>
                  </select>
                  <select className="select" aria-label="Arming schedule mode" value={newRuleArm} onChange={(e) => setNewRuleArm(e.target.value)}>
                    <option value="closed_hours">Closed Hours</option><option value="always">Always Armed</option><option value="manual_night">Manual Night</option>
                  </select>
                  <input className="input" type="number" min={10} max={3600} value={newRuleCooldown} onChange={(e) => setNewRuleCooldown(Number(e.target.value))} title="Alert cooldown (sec)" aria-label="Cooldown sec" placeholder="Cooldown sec" />
                  <button type="submit" className="btn btn-sm btn-primary"><BellRing size={12} /> Save Alert Rule</button>
                </div>
                <details style={{ fontSize: 12 }}>
                  <summary style={{ cursor: 'pointer', color: 'var(--ink-muted)' }}>Advanced: Local VLM URL &amp; notify channels</summary>
                  <div style={{ display: 'grid', gridTemplateColumns: '1fr 1fr', gap: 8, marginTop: 6 }}>
                    <input className="input mono" value={newRuleVlmUrl} onChange={(e) => setNewRuleVlmUrl(e.target.value)} aria-label="Local Ollama VLM URL" placeholder="http://127.0.0.1:11434" />
                    <input className="input" value={newRuleNotify} onChange={(e) => setNewRuleNotify(e.target.value)} aria-label="Notify channels (csv)" placeholder="Notify channels (csv)" />
                  </div>
                </details>
                <div style={{ display: 'flex', gap: 14, flexWrap: 'wrap', fontSize: 12, color: 'var(--ink-muted)' }}>
                  <label style={{ display: 'inline-flex', alignItems: 'center', gap: 5 }}><input type="checkbox" checked={newRuleVlmVerify} onChange={(e) => setNewRuleVlmVerify(e.target.checked)} /> Local VLM verification enabled</label>
                  <label style={{ display: 'inline-flex', alignItems: 'center', gap: 5 }}><input type="checkbox" checked={newRuleTamperDetect} onChange={(e) => setNewRuleTamperDetect(e.target.checked)} /> Tamper detection watchdog enabled</label>
                  <label style={{ display: 'inline-flex', alignItems: 'center', gap: 5 }}><input type="checkbox" checked={newRulePurgeWatchdog} onChange={(e) => setNewRulePurgeWatchdog(e.target.checked)} /> 48h DSGVO purge watchdog verified</label>
                </div>
              </form>
              <form onSubmit={addLegalHold} style={{ display: 'flex', gap: 8, flexWrap: 'wrap', paddingTop: 6, borderTop: '1px solid var(--border)' }}>
                <select className="select" aria-label="Camera for legal hold" style={{ width: 210 }} value={holdCamId} onChange={(e) => setHoldCamId(Number(e.target.value))}>
                  {cameras.map((c) => <option key={c.id} value={c.id}>{c.name}</option>)}
                </select>
                <input className="input mono" style={{ flex: 1, minWidth: 220 }} value={holdIncident} onChange={(e) => setHoldIncident(e.target.value)} aria-label="Incident or police case reference" placeholder={`Incident / Case Reference (e.g. REF-${new Date().getFullYear()}-991)`} required />
                <button type="submit" className="btn btn-sm btn-primary"><Lock size={12} /> Lock Art. 6(1)(f) Legal Hold</button>
              </form>
            </>
          )}
          {holds.length > 0 && (
            <div style={{ display: 'flex', flexDirection: 'column', gap: 5, fontSize: 12 }}>
              <strong>Active Art. 6(1)(f) Legal Holds ({holds.length})</strong>
              {holds.map((h) => (
                <div key={h.id} className="mono" style={{ padding: '6px 10px', borderRadius: 6, border: '1px solid var(--border)', background: 'var(--surface-2)' }}>
                  #{h.id} · Cam #{h.camera_id} · <strong>{h.incident_ref}</strong> · Checksum {h.clip_sha3_256.slice(0, 16)}… · until {h.max_hold_until} ({h.locked_by_email})
                </div>
              ))}
            </div>
          )}
        </div>
      ),
    },
    {
      id: 'wifi-unified-tuning',
      title: hasLab ? 'Unified Multi-Site & Campus Wi-Fi RF / QoS / eduroam Tuning' : 'Unified Multi-Site Wi-Fi RF & QoS Tuning',
      badge: `${profiles.length} tuned places · ${presets.length} presets`,
      span: 'full',
      render: () => (
        <div style={{ display: 'flex', flexDirection: 'column', gap: 12 }} data-testid="wifi-tuning-dashboard">
          {loadErr && (
            <div role="alert" style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', gap: 10, padding: '8px 12px', borderRadius: 8, border: '1px solid var(--danger)', background: 'var(--danger-soft)', color: 'var(--danger)', fontSize: 12 }}>
              <span>Wi-Fi tuning telemetry error: {loadErr}</span>
              <button type="button" className="btn btn-sm" onClick={() => void load()}>Retry</button>
            </div>
          )}
          <div style={{ display: 'grid', gridTemplateColumns: 'repeat(auto-fit, minmax(310px, 1fr))', gap: 10 }}>
            {wifiNodes.map((n) => {
              const prof = profiles.find((p) => p.node_id === n.id);
              return (
                <div key={n.id} style={{ padding: 12, borderRadius: 8, border: '1px solid var(--border)', background: 'var(--surface-2)', display: 'flex', flexDirection: 'column', gap: 7 }}>
                  <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center' }}>
                    <strong style={{ display: 'flex', alignItems: 'center', gap: 6 }}><Sliders size={13} /> {n.venue_name}</strong>
                    <span className="pill">{humanizeEnum(n.vendor)}</span>
                  </div>
                  {prof && (
                    <>
                      <div className="mono" style={{ fontSize: 11.5 }}>
                        2.4G {prof.bw_2g_mhz}MHz, 5G {prof.bw_5g_mhz}MHz ({prof.tx_power_5g_dbm}dBm), Kick {prof.min_rssi_kick_dbm}dBm, {prof.sqm_qdisc}/{prof.sqm_diffserv} ({prof.pos_or_lab_dscp})
                      </div>
                      <div style={{ display: 'flex', gap: 5, flexWrap: 'wrap', fontSize: 11 }}>
                        {prof.instrument_vlan_airgapped && <span className="pill ok">Air-Gapped Lab VLAN {prof.instrument_vlan_id}</span>}
                        {prof.eduroam_enabled && <span className="pill info">eduroam 802.1X</span>}
                        {prof.dot11r_ft_enabled && <span className="pill">802.11r/k/v</span>}
                        {prof.degraded_knobs.length > 0 && (
                          <span className="pill warn" title={prof.degraded_knobs.map((k) => humanizeEnum(k)).join(' · ')}>
                            Vendor limits: {prof.degraded_knobs.map((k) => humanizeEnum(k)).join(', ')}
                          </span>
                        )}
                      </div>
                    </>
                  )}
                  {canMutate && (
                    <div style={{ display: 'flex', gap: 6, flexWrap: 'wrap', alignItems: 'center', fontSize: 11.5 }}>
                      <input className="input" aria-label={`5G TX power dBm for ${n.venue_name}`} style={{ width: 92 }} type="number" placeholder="5G dBm" value={wifiTxPower[n.id] ?? ''} onChange={(e) => setWifiTxPower((m) => ({ ...m, [n.id]: e.target.value }))} />
                      <input className="input" aria-label={`Minimum RSSI kick dBm for ${n.venue_name}`} style={{ width: 96 }} type="number" placeholder="Kick dBm" value={wifiKickRssi[n.id] ?? ''} onChange={(e) => setWifiKickRssi((m) => ({ ...m, [n.id]: e.target.value }))} />
                      {hasLab && (
                        <>
                          <label style={{ display: 'inline-flex', alignItems: 'center', gap: 4 }}><input type="checkbox" checked={wifiAirgap[n.id] ?? Boolean(prof?.instrument_vlan_airgapped)} onChange={(e) => setWifiAirgap((m) => ({ ...m, [n.id]: e.target.checked }))} /> Lab Air-Gap</label>
                          <label style={{ display: 'inline-flex', alignItems: 'center', gap: 4 }}><input type="checkbox" checked={wifiEduroam[n.id] ?? Boolean(prof?.eduroam_enabled)} onChange={(e) => setWifiEduroam((m) => ({ ...m, [n.id]: e.target.checked }))} /> eduroam</label>
                        </>
                      )}
                    </div>
                  )}
                  <div style={{ display: 'flex', gap: 6, flexWrap: 'wrap' }}>
                    {canMutate ? (
                      <select
                        className="select"
                        aria-label={`RF and QoS preset for ${n.venue_name}`}
                        style={{ flex: 1, minWidth: 180 }}
                        value={
                          prof?.preset_slug && presets.some((pr) => pr.slug === prof.preset_slug)
                            ? prof.preset_slug
                            : (presets[0]?.slug ?? 'office_campus_standard')
                        }
                        onChange={(e) => void applyPreset(n.id, e.target.value)}
                      >
                        {presets.map((pr) => <option key={pr.slug} value={pr.slug}>{pr.name}</option>)}
                      </select>
                    ) : (
                      <span className="pill" style={{ alignSelf: 'center' }}>Preset: {humanizeEnum(prof?.preset_slug ?? presets[0]?.slug ?? 'office_campus_standard')}</span>
                    )}
                    <button type="button" className="btn btn-sm" onClick={() => void exportDryRun(n.id)} data-testid={`wifi-export-${n.id}`}>
                      <FileCode2 size={12} /> Dry-Run Config
                    </button>
                  </div>
                </div>
              );
            })}
          </div>
          {exportSnippet && (
            <pre className="mono" style={{ margin: 0, padding: 10, borderRadius: 8, background: 'var(--surface-2)', fontSize: 11, maxHeight: 200, overflow: 'auto' }}>
              <Wifi size={12} style={{ marginInlineEnd: 6 }} />{exportSnippet}
            </pre>
          )}
        </div>
      ),
    },
  ];
}
