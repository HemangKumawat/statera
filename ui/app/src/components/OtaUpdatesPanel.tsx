import { useCallback, useEffect, useState } from 'react';
import {
  CheckCircle2,
  Download,
  Lock,
  Play,
  RefreshCw,
  RotateCcw,
  Server,
  ShieldAlert,
  ShieldCheck,
  Terminal,
  Unlock,
} from 'lucide-react';
import { getJson, postJson } from '../api';
import { ReorderableSectionGrid, type ReorderableBox } from './ReorderableSectionGrid';

interface OtaPolicy {
  channel: 'security_only' | 'stable' | 'canary';
  auto_apply_security: boolean;
  auto_apply_kev_immediately: boolean;
  maintenance_window_start: string;
  maintenance_window_end: string;
  update_hold: boolean;
  hold_reason: string;
  rollout_ring: number;
  health_watchdog_sec: number;
  release_feed_url: string;
  current_version: string;
  current_seq: number;
  active_slot: string;
}

interface OtaRelease {
  id: number;
  version: string;
  release_seq: number;
  channel: string;
  severity: string;
  cves_fixed: string[];
  upstream_patches: string[];
  container_digest: string;
  schema_reversible: boolean;
  expires_utc: string;
  sig_verified: boolean;
  state: string;
  notes: string;
}

interface OtaFleetNode {
  id: number;
  node_name: string;
  place_kind: string;
  rollout_ring: number;
  current_version: string;
  current_seq: number;
  active_slot: string;
  health_status: string;
  canary_soak_hours: number;
  canary_soak_passed: boolean;
}

interface OtaHistory {
  id: number;
  version: string;
  action: string;
  decision: string;
  from_slot: string;
  to_slot: string;
  actor_email: string;
  entry_sha3_256: string;
  notes: string;
  created_at: string;
}

interface OtaOverviewRes {
  ota: {
    policy: OtaPolicy;
    releases: OtaRelease[];
    fleet_nodes: OtaFleetNode[];
    history: OtaHistory[];
    open_pos_checks: number;
    service_idle: boolean;
    in_maintenance_window: boolean;
    canary_ring_soaked: boolean;
  };
}

interface Props {
  isOwner?: boolean;
  reorganiseMode?: boolean;
  onNotify: (msg: string, isError?: boolean) => void;
}

export function OtaUpdatesPanel({ isOwner = true, reorganiseMode = false, onNotify }: Props) {
  const [data, setData] = useState<OtaOverviewRes['ota'] | null>(null);
  const [loading, setLoading] = useState(true);
  const [runnerScript, setRunnerScript] = useState<string | null>(null);
  const [lastEval, setLastEval] = useState<string | null>(null);

  // Policy form state
  const [channel, setChannel] = useState<'security_only' | 'stable' | 'canary'>('security_only');
  const [autoSec, setAutoSec] = useState(true);
  const [winStart, setWinStart] = useState('03:00');
  const [winEnd, setWinEnd] = useState('05:00');
  const [hold, setHold] = useState(false);
  const [holdReason, setHoldReason] = useState('');
  const [autoKev, setAutoKev] = useState(false);
  const [rolloutRing, setRolloutRing] = useState(1);
  const [watchdogSec, setWatchdogSec] = useState(60);
  const [feedUrl, setFeedUrl] = useState('');
  const [allowOverride, setAllowOverride] = useState(false);
  const [stageVer, setStageVer] = useState('');
  const [stageSeq, setStageSeq] = useState(11);
  const [stageSev, setStageSev] = useState<'security_patch' | 'kev_emergency' | 'feature_release'>('security_patch');
  const [stageNotes, setStageNotes] = useState('');
  const [stageAmd64, setStageAmd64] = useState('');
  const [stageArm64, setStageArm64] = useState('');
  const [stageSig, setStageSig] = useState('');
  const [nodeName, setNodeName] = useState('');
  const [nodePlace, setNodePlace] = useState('restaurant');
  const [nodeRing, setNodeRing] = useState(2);

  const load = useCallback(async () => {
    try {
      const res = await getJson<OtaOverviewRes>('/api/v3/ota/overview');
      setData(res.ota);
      setChannel(res.ota.policy.channel);
      setAutoSec(res.ota.policy.auto_apply_security);
      setWinStart(res.ota.policy.maintenance_window_start);
      setWinEnd(res.ota.policy.maintenance_window_end);
      setHold(res.ota.policy.update_hold);
      setHoldReason(res.ota.policy.hold_reason);
      setAutoKev(res.ota.policy.auto_apply_kev_immediately);
      setRolloutRing(res.ota.policy.rollout_ring);
      setWatchdogSec(res.ota.policy.health_watchdog_sec);
      setFeedUrl(res.ota.policy.release_feed_url);
      setStageSeq(Math.max(res.ota.policy.current_seq + 1, ...res.ota.releases.map((r) => r.release_seq + 1)));
    } catch (e) {
      onNotify(String(e), true);
    } finally {
      setLoading(false);
    }
  }, [onNotify]);

  useEffect(() => { void load(); }, [load]);

  if (loading || !data) return <div className="skeleton" style={{ height: 220 }} />;

  const savePolicy = async (e: React.FormEvent) => {
    e.preventDefault();
    try {
      await postJson('/api/v3/ota/policy', {
        channel,
        auto_apply_security: autoSec,
        auto_apply_kev_immediately: autoKev,
        maintenance_window_start: winStart,
        maintenance_window_end: winEnd,
        update_hold: hold,
        hold_reason: holdReason,
        rollout_ring: rolloutRing,
        health_watchdog_sec: watchdogSec,
        release_feed_url: feedUrl.trim(),
      });
      onNotify(`Saved IWinter OTA policy (${channel}, ring ${rolloutRing}, hold=${hold ? 'ON' : 'OFF'})`);
      await load();
    } catch (err) { onNotify(String(err), true); }
  };

  const stageRelease = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!stageVer.trim()) return;
    try {
      await postJson('/api/v3/ota/releases/stage', {
        version: stageVer.trim(), release_seq: stageSeq,
        channel: stageSev === 'feature_release' ? 'stable' : 'security_only', severity: stageSev,
        amd64_sha3_256: stageAmd64.trim(), arm64_sha3_256: stageArm64.trim() || stageAmd64.trim(),
        ml_dsa_65_sig_hex: stageSig.trim(), schema_reversible: true,
        sign_with_local_key: stageSig.trim().length === 0,
        notes: stageNotes.trim() || 'Staged upstream IWinter patch bundle',
      });
      setStageVer(''); setStageNotes(''); setStageAmd64(''); setStageArm64(''); setStageSig('');
      onNotify(`Staged ML-DSA-65 release v${stageVer.trim()} (seq #${stageSeq})`);
      await load();
    } catch (err) { onNotify(String(err), true); }
  };

  const registerFleetNode = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!nodeName.trim()) return;
    try {
      await postJson('/api/v3/ota/fleet/nodes', {
        node_name: nodeName.trim(),
        place_kind: nodePlace,
        rollout_ring: nodeRing,
        current_version: data.policy.current_version,
        current_seq: data.policy.current_seq,
        active_slot: 'slot_a',
        health_status: 'healthy',
      });
      setNodeName('');
      onNotify(`Registered Ring ${nodeRing} fleet node '${nodeName.trim()}'`);
      await load();
    } catch (err) { onNotify(String(err), true); }
  };

  const evaluateRelease = async (id: number) => {
    try {
      const res = await postJson<{ evaluation: { version: string; decision: string } }>(
        `/api/v3/ota/releases/${id}/evaluate`,
        { owner_override: false, pre_backup_verified: true }
      );
      setLastEval(`${res.evaluation.version}: Lean 4 Gate → ${res.evaluation.decision}`);
      onNotify(`Evaluated ${res.evaluation.version}: ${res.evaluation.decision}`);
    } catch (err) { onNotify(String(err), true); }
  };

  const applyRelease = async (id: number, ownerOverride: boolean, simFail = false) => {
    try {
      const res = await postJson<{ result: { version: string; gate_decision: string; health_outcome?: string; active_slot: string } }>(
        `/api/v3/ota/releases/${id}/apply`,
        { owner_override: ownerOverride, pre_backup_verified: true, simulate_health_failure: simFail }
      );
      const r = res.result;
      setLastEval(`${r.version}: gate=${r.gate_decision}, watchdog=${r.health_outcome ?? 'deferred'}, slot=${r.active_slot}`);
      onNotify(`OTA ${r.version}: ${r.health_outcome ?? r.gate_decision} (${r.active_slot})`);
      await load();
    } catch (err) { onNotify(String(err), true); }
  };

  const rollbackRelease = async (id: number) => {
    try {
      const res = await postJson<{ active_slot: string }>(`/api/v3/ota/releases/${id}/rollback`, {
        reason: 'Operator triggered instant A/B rollback from UI',
      });
      onNotify(`Rolled back cleanly to ${res.active_slot}`);
      await load();
    } catch (err) { onNotify(String(err), true); }
  };

  const exportRunner = async () => {
    try {
      const res = await getJson<{ runner_script: string }>('/api/v3/ota/export-runner');
      setRunnerScript(res.runner_script);
      onNotify('Exported Atomic A/B Binary Updater & Podman Quadlet');
    } catch (err) { onNotify(String(err), true); }
  };

  const boxes: ReorderableBox[] = [
    {
      id: 'ota-policy',
      title: 'IWinter Patch Policy, Maintenance Window & Active-Service Guard',
      badge: `v${data.policy.current_version} · seq #${data.policy.current_seq} · ${data.policy.active_slot}`,
      span: 'full',
      render: () => (
        <div style={{ display: 'flex', flexDirection: 'column', gap: 12 }}>
          <div style={{ display: 'flex', gap: 8, flexWrap: 'wrap', alignItems: 'center' }}>
            <span className="badge badge-ok"><ShieldCheck size={12} /> ML-DSA-65 Signed · Anti-Rollback seq &gt; {data.policy.current_seq}</span>
            <span className={`badge ${data.service_idle ? 'badge-ok' : 'badge-warn'}`}>
              {data.service_idle ? 'Service Idle (0 Open Tables · Safe)' : `${data.open_pos_checks} Active POS Table(s) · Deferring Unattended OTA`}
            </span>
            <span className={`badge ${data.canary_ring_soaked ? 'badge-ok' : 'badge-warn'}`}>
              Canary Ring 1: {data.canary_ring_soaked ? '24h Soak PASS' : 'Soaking / Blocked'}
            </span>
            <button type="button" className="btn btn-sm" style={{ marginLeft: 'auto' }} onClick={() => void exportRunner()}>
              <Terminal size={12} /> Export A/B Updater &amp; Podman Quadlet
            </button>
          </div>

          {isOwner ? (
            <form onSubmit={(e) => void savePolicy(e)} style={{ display: 'grid', gridTemplateColumns: 'repeat(auto-fit, minmax(190px, 1fr))', gap: 8, alignItems: 'end' }}>
              <div>
                <label className="field-label">Update Channel</label>
                <select className="select" value={channel} onChange={(e) => setChannel(e.target.value as OtaPolicy['channel'])}>
                  <option value="security_only">Security Patches Only (Recommended)</option>
                  <option value="stable">Stable (Security + Features)</option>
                  <option value="canary">Canary (Ring 1 Early Soak)</option>
                </select>
              </div>
              <div>
                <label className="field-label">Maintenance Window (UTC)</label>
                <div style={{ display: 'flex', gap: 4 }}>
                  <input className="input mono" value={winStart} onChange={(e) => setWinStart(e.target.value)} />
                  <input className="input mono" value={winEnd} onChange={(e) => setWinEnd(e.target.value)} />
                </div>
              </div>
              <div>
                <label className="field-label">Freeze / Hold Reason</label>
                <input className="input" value={holdReason} onChange={(e) => setHoldReason(e.target.value)} aria-label="e.g. Wedding weekend / exam week" placeholder="e.g. Wedding weekend / exam week" />
              </div>
              <div>
                <label className="field-label">Ring &amp; Watchdog (s)</label>
                <div style={{ display: 'flex', gap: 4 }}>
                  <select className="select" value={rolloutRing} onChange={(e) => setRolloutRing(Number(e.target.value))}>
                    <option value={0}>Ring 0 (Staging)</option><option value={1}>Ring 1 (Canary)</option><option value={2}>Ring 2 (Fleet)</option>
                  </select>
                  <input className="input mono" style={{ width: 68 }} type="number" min={15} max={600} value={watchdogSec} onChange={(e) => setWatchdogSec(Number(e.target.value))} />
                </div>
              </div>
              <div>
                <label className="field-label">Signed Release Feed URL</label>
                <input className="input mono" value={feedUrl} onChange={(e) => setFeedUrl(e.target.value)} aria-label="https://github.com/.../ota-manifest.json" placeholder="https://github.com/.../ota-manifest.json" />
              </div>
              <div style={{ display: 'flex', flexDirection: 'column', gap: 4 }}>
                <label style={{ display: 'flex', alignItems: 'center', gap: 6, fontSize: 12, cursor: 'pointer' }}>
                  <input type="checkbox" checked={autoSec} onChange={(e) => setAutoSec(e.target.checked)} />
                  Auto-Apply Security Patches in Window
                </label>
                <label style={{ display: 'flex', alignItems: 'center', gap: 6, fontSize: 12, cursor: 'pointer' }}>
                  <input type="checkbox" checked={hold} onChange={(e) => setHold(e.target.checked)} />
                  {hold ? <Lock size={12} /> : <Unlock size={12} />} Freeze All Unattended Updates
                </label>
                <label style={{ display: 'flex', alignItems: 'center', gap: 6, fontSize: 12, cursor: 'pointer' }}>
                  <input type="checkbox" checked={autoKev} onChange={(e) => setAutoKev(e.target.checked)} />
                  Auto-Apply CISA KEV Emergencies Immediately
                </label>
              </div>
              <button type="submit" className="btn btn-primary btn-sm"><RefreshCw size={12} /> Save OTA Policy</button>
            </form>
          ) : (
            <div style={{ fontSize: 12, color: 'var(--ink-muted)' }}>
              Channel: <strong>{channel}</strong> · Window: <span className="mono">{winStart}–{winEnd} UTC</span> · Hold: <strong>{hold ? 'ON' : 'OFF'}</strong> (Owner role required to mutate OTA policy or apply/rollback slots)
            </div>
          )}

          {lastEval && (
            <div className="mono" style={{ fontSize: 11.5, padding: '8px 10px', borderRadius: 8, background: 'var(--surface-2)', border: '1px solid var(--border)' }}>
              {lastEval}
            </div>
          )}
          {runnerScript && (
            <pre className="mono" style={{ fontSize: 11, padding: 10, borderRadius: 8, background: 'var(--surface-2)', overflowX: 'auto', margin: 0 }}>{runnerScript}</pre>
          )}
        </div>
      ),
    },
    {
      id: 'ota-releases',
      title: 'PQC-Signed Upstream Patch Queue (Zero Custom Hacks — Verified Upstream Fixes)',
      badge: `${data.releases.length} staged`,
      span: 'full',
      render: () => (
        <div style={{ display: 'flex', flexDirection: 'column', gap: 10 }}>
          {data.releases.map((r) => (
            <div key={r.id} style={{ padding: 12, borderRadius: 10, border: '1px solid var(--border)', background: 'var(--surface-2)' }}>
              <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', gap: 8, flexWrap: 'wrap' }}>
                <div style={{ display: 'flex', alignItems: 'center', gap: 6, flexWrap: 'wrap' }}>
                  <strong className="mono" style={{ fontSize: 13.5 }}>v{r.version}</strong>
                  <span className="badge badge-neutral mono" style={{ fontSize: 10.5 }}>seq #{r.release_seq}</span>
                  <span className={`badge ${r.severity === 'feature_release' ? 'badge-info' : 'badge-danger'}`} style={{ fontSize: 10.5 }}>{r.severity}</span>
                  <span className={`badge ${r.sig_verified ? 'badge-ok' : 'badge-danger'}`} style={{ fontSize: 10.5 }}>
                    {r.sig_verified ? 'ML-DSA-65 VALID' : 'INVALID SIG'}
                  </span>
                  <span className="badge badge-neutral" style={{ fontSize: 10.5 }}>{r.state}</span>
                </div>
                <div style={{ display: 'flex', gap: 6, flexWrap: 'wrap' }}>
                  <button type="button" className="btn btn-sm" onClick={() => void evaluateRelease(r.id)}>
                    <CheckCircle2 size={11} /> Evaluate Gate
                  </button>
                  {isOwner && (
                    <>
                      {r.state !== 'applied' && (
                        <button type="button" className="btn btn-sm btn-primary" onClick={() => void applyRelease(r.id, allowOverride, false)}>
                          <Play size={11} /> Backup &amp; Atomic Apply
                        </button>
                      )}
                      {r.state !== 'applied' && (
                        <button type="button" className="btn btn-sm" onClick={() => void applyRelease(r.id, allowOverride, true)} title="Test 60s health watchdog automatic A/B rollback">
                          <ShieldAlert size={11} /> Test Auto-Rollback
                        </button>
                      )}
                      {r.state === 'applied' && (
                        <button type="button" className="btn btn-sm" style={{ color: 'var(--danger)' }} onClick={() => void rollbackRelease(r.id)}>
                          <RotateCcw size={11} /> Rollback
                        </button>
                      )}
                    </>
                  )}
                </div>
              </div>
              {r.cves_fixed.length > 0 && (
                <div style={{ display: 'flex', gap: 4, flexWrap: 'wrap', marginTop: 6 }}>
                  {r.cves_fixed.map((c) => <span key={c} className="badge badge-ok mono" style={{ fontSize: 10 }}>FIXED {c}</span>)}
                </div>
              )}
              {r.upstream_patches.length > 0 && (
                <div className="mono" style={{ fontSize: 11.5, marginTop: 6, color: 'var(--ink-muted)' }}>
                  Upstream patches: {r.upstream_patches.join(' · ')}
                </div>
              )}
              <div style={{ fontSize: 11, color: 'var(--ink-muted)', marginTop: 4 }}>
                {r.notes}, Reversible schema: {r.schema_reversible ? 'YES' : 'NO'}, Expires: {r.expires_utc.slice(0, 16)}
              </div>
            </div>
          ))}
          {isOwner && (
            <div style={{ display: 'flex', flexDirection: 'column', gap: 8, paddingTop: 8, borderTop: '1px solid var(--border)' }}>
              <label style={{ display: 'inline-flex', alignItems: 'center', gap: 6, fontSize: 12, cursor: 'pointer' }}>
                <input type="checkbox" checked={allowOverride} onChange={(e) => setAllowOverride(e.target.checked)} />
                Owner Override (bypass maintenance window / service-idle deferral on manual Apply)
              </label>
              <form onSubmit={(e) => void stageRelease(e)} style={{ display: 'flex', gap: 6, flexWrap: 'wrap' }}>
                <input className="input mono" style={{ width: 120 }} value={stageVer} onChange={(e) => setStageVer(e.target.value)} aria-label="0.8.3-sec1" placeholder="0.8.3-sec1" required />
                <input className="input mono" style={{ width: 72 }} type="number" min={1} value={stageSeq} onChange={(e) => setStageSeq(Number(e.target.value))} title="Monotonic release_seq" />
                <select className="select" style={{ width: 150 }} value={stageSev} onChange={(e) => setStageSev(e.target.value as typeof stageSev)}>
                  <option value="security_patch">security_patch</option><option value="kev_emergency">kev_emergency</option><option value="feature_release">feature_release</option>
                </select>
                <input className="input mono" style={{ flex: 1, minWidth: 180 }} value={stageAmd64} onChange={(e) => setStageAmd64(e.target.value)} aria-label="amd64 SHA3-256 (64 hex)" placeholder="amd64 SHA3-256 (64 hex)" required pattern="[0-9a-fA-F]{64}" />
                <input className="input mono" style={{ flex: 1, minWidth: 160 }} value={stageArm64} onChange={(e) => setStageArm64(e.target.value)} aria-label="arm64 SHA3-256 (opt, defaults amd64)" placeholder="arm64 SHA3-256 (opt, defaults amd64)" />
                <input className="input mono" style={{ flex: 1, minWidth: 160 }} value={stageSig} onChange={(e) => setStageSig(e.target.value)} aria-label="ML-DSA-65 sig hex (req in de_prod)" placeholder="ML-DSA-65 sig hex (req in de_prod)" />
                <input className="input" style={{ flex: 1, minWidth: 160 }} value={stageNotes} onChange={(e) => setStageNotes(e.target.value)} aria-label="Upstream CVE patch summary" placeholder="Upstream CVE patch summary..." />
                <button type="submit" className="btn btn-sm btn-primary">Stage Release</button>
              </form>
            </div>
          )}
        </div>
      ),
    },
    {
      id: 'ota-rings',
      title: 'Staged Multi-Venue Rollout Rings (Ring 0 Staging → Ring 1 Canary 24h → Ring 2 Fleet)',
      badge: `${data.fleet_nodes.length} nodes`,
      span: 'half',
      render: () => (
        <div style={{ display: 'flex', flexDirection: 'column', gap: 8 }}>
          {data.fleet_nodes.map((n) => (
            <div key={n.id} style={{ padding: 10, borderRadius: 8, border: '1px solid var(--border)', background: 'var(--surface-2)', display: 'flex', justifyContent: 'space-between', alignItems: 'center', gap: 8 }}>
              <div>
                <div style={{ fontWeight: 700, fontSize: 12.5 }}>
                  <Server size={12} style={{ display: 'inline', marginRight: 5 }} />
                  {n.node_name}
                </div>
                <div className="mono" style={{ fontSize: 11, color: 'var(--ink-muted)' }}>
                  Ring {n.rollout_ring}, v{n.current_version} (seq #{n.current_seq}), {n.active_slot}
                </div>
              </div>
              <span className={`badge ${n.health_status === 'healthy' ? 'badge-ok' : 'badge-danger'}`} style={{ fontSize: 10.5 }}>
                {n.rollout_ring <= 1 ? (n.canary_soak_passed ? `SOAKED ${n.canary_soak_hours}h` : 'SOAKING') : n.health_status.toUpperCase()}
              </span>
            </div>
          ))}
          {isOwner && (
            <form onSubmit={(e) => void registerFleetNode(e)} style={{ display: 'flex', gap: 6, flexWrap: 'wrap', paddingTop: 6, borderTop: '1px solid var(--border)' }}>
              <input className="input" style={{ flex: 1, minWidth: 130 }} value={nodeName} onChange={(e) => setNodeName(e.target.value)} aria-label="Node name (e.g. Lab Wing B)" placeholder="Node name (e.g. Lab Wing B)" required />
              <select className="select" style={{ width: 125 }} value={nodePlace} onChange={(e) => setNodePlace(e.target.value)}>
                <option value="restaurant">restaurant</option><option value="banquet_hall">banquet_hall</option><option value="research_lab">research_lab</option><option value="staging">staging</option>
              </select>
              <select className="select" style={{ width: 96 }} value={nodeRing} onChange={(e) => setNodeRing(Number(e.target.value))}>
                <option value={0}>Ring 0</option><option value={1}>Ring 1</option><option value={2}>Ring 2</option>
              </select>
              <button type="submit" className="btn btn-sm btn-primary">+ Node</button>
            </form>
          )}
        </div>
      ),
    },
    {
      id: 'ota-history',
      title: 'Immutable A/B Slot Swap & Auto-Rollback Ledger',
      badge: `${data.history.length} events`,
      span: 'half',
      render: () => (
        <div style={{ display: 'flex', flexDirection: 'column', gap: 6 }}>
          {data.history.length === 0 ? (
            <div style={{ fontSize: 12, color: 'var(--ink-muted)', padding: 10 }}>
              <Download size={14} style={{ display: 'inline', marginRight: 6 }} />
              No OTA slot swaps yet. Evaluate, apply, or test auto-rollback above to record an immutable SHA3-256 entry.
            </div>
          ) : (
            data.history.map((h) => (
              <div key={h.id} style={{ padding: 8, borderRadius: 8, border: '1px solid var(--border)', background: 'var(--surface-2)', fontSize: 11.5 }}>
                <div style={{ display: 'flex', justifyContent: 'space-between' }}>
                  <strong className="mono">v{h.version} · {h.action}</strong>
                  <span className="mono" style={{ fontSize: 10.5, color: 'var(--ink-muted)' }}>{h.from_slot} → {h.to_slot}</span>
                </div>
                <div style={{ color: 'var(--ink-muted)', marginTop: 2 }}>{h.notes}</div>
                <div className="mono" style={{ fontSize: 10, color: 'var(--ink-muted)', marginTop: 2 }}>
                  SHA3 {h.entry_sha3_256.slice(0, 12)} · {h.decision}
                </div>
              </div>
            ))
          )}
        </div>
      ),
    },
  ];

  return (
    <ReorderableSectionGrid
      scopeKey="trust_ota_iwinter_v1"
      boxes={boxes}
      reorganiseMode={reorganiseMode}
    />
  );
}
