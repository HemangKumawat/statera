import { useCallback, useEffect, useRef, useState } from 'react';
import { CheckCircle2, Download, Lock, Play, RefreshCw, RotateCcw, Server, ShieldAlert, ShieldCheck, Terminal, Unlock } from 'lucide-react';
import { getJson, humanizeEnum, postJson } from '../api';
import { requestPasskeyStepupToken } from '../webauthn';
import { ReorderableSectionGrid, type ReorderableBox } from './ReorderableSectionGrid';

interface OtaPolicy {
  channel: 'security_only' | 'stable' | 'canary'; auto_apply_security: boolean; auto_apply_kev_immediately: boolean;
  maintenance_window_start: string; maintenance_window_end: string; update_hold: boolean; hold_reason: string;
  rollout_ring: number; health_watchdog_sec: number; release_feed_url: string;
  current_version: string; current_seq: number; active_slot: string;
}
interface OtaRelease {
  id: number; version: string; release_seq: number; channel: string; severity: string;
  cves_fixed: string[]; upstream_patches: string[]; container_digest: string;
  schema_reversible: boolean; expires_utc: string; sig_verified: boolean; state: string; notes: string;
}
interface OtaFleetNode {
  id: number; node_name: string; place_kind: string; rollout_ring: number; current_version: string;
  current_seq: number; active_slot: string; health_status: string; canary_soak_hours: number; canary_soak_passed: boolean;
}
interface OtaHistory {
  id: number; version: string; action: string; decision: string; from_slot: string; to_slot: string;
  actor_email: string; entry_sha3_256: string; notes: string; created_at: string;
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
    running_binary_version?: string;
  };
}

const OTA_SEV_LABELS: Record<string, string> = {
  security_patch: 'Security Patch',
  kev_emergency: 'Emergency Security Patch',
  feature_release: 'Feature Release',
};
const OTA_STATE_LABELS: Record<string, string> = {
  staged: 'Staged',
  staged_for_host: 'Ready for Host Updater',
  applied: 'Applied',
  rolled_back: 'Rolled Back',
  deferred: 'Deferred',
};

interface Props {
  isOwner?: boolean;
  isHospitality?: boolean;
  isLab?: boolean;
  fiscalMode?: string;
  reorganiseMode?: boolean;
  onNotify: (msg: string, isError?: boolean) => void;
}

export function OtaUpdatesPanel({ isOwner = true, isHospitality = false, isLab = false, fiscalMode = 'de_prod', reorganiseMode = false, onNotify }: Props) {
  const [data, setData] = useState<OtaOverviewRes['ota'] | null>(null);
  const [loading, setLoading] = useState(true);
  const [loadError, setLoadError] = useState('');
  const reqIdRef = useRef(0);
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
  const [preBackupVerified, setPreBackupVerified] = useState(false);
  const [stageVer, setStageVer] = useState('');
  const [stageSeq, setStageSeq] = useState(11);
  const [stageSev, setStageSev] = useState<'security_patch' | 'kev_emergency' | 'feature_release'>('security_patch');
  const [stageNotes, setStageNotes] = useState('');
  const [stageAmd64, setStageAmd64] = useState('');
  const [stageArm64, setStageArm64] = useState('');
  const [stageSig, setStageSig] = useState('');
  const [schemaReversible, setSchemaReversible] = useState(false);
  const [nodeName, setNodeName] = useState('');
  const defaultPlace = isHospitality ? 'restaurant' : isLab ? 'research_lab' : 'primary';
  const [nodePlace, setNodePlace] = useState(defaultPlace);
  const [nodeRing, setNodeRing] = useState(2);
  useEffect(() => { setNodePlace(defaultPlace); }, [defaultPlace]);

  const load = useCallback(async (signal?: AbortSignal) => {
    const reqId = ++reqIdRef.current;
    setLoadError('');
    try {
      const res = await getJson<OtaOverviewRes>('/api/v3/ota/overview', { signal });
      if (signal?.aborted || reqId !== reqIdRef.current) return;
      const p = res.ota.policy;
      setData(res.ota); setChannel(p.channel); setAutoSec(p.auto_apply_security);
      setWinStart(p.maintenance_window_start); setWinEnd(p.maintenance_window_end);
      setHold(p.update_hold); setHoldReason(p.hold_reason); setAutoKev(p.auto_apply_kev_immediately);
      setRolloutRing(p.rollout_ring); setWatchdogSec(p.health_watchdog_sec); setFeedUrl(p.release_feed_url);
      setStageSeq(Math.max(p.current_seq + 1, ...res.ota.releases.map((r) => r.release_seq + 1)));
    } catch (e) {
      if (signal?.aborted || reqId !== reqIdRef.current || (e instanceof DOMException && e.name === 'AbortError')) return;
      const msg = e instanceof Error ? e.message : String(e);
      setLoadError(msg); onNotify(msg, true);
    } finally { if (!signal?.aborted && reqId === reqIdRef.current) setLoading(false); }
  }, [onNotify]);

  useEffect(() => { const ac = new AbortController(); void load(ac.signal); return () => ac.abort(); }, [load]);

  if (loading) return <div className="skeleton" style={{ height: 220 }} />;
  if (!data) {
    return (
      <div role="alert" className="card card-pad" style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', gap: 12 }}>
        <span style={{ color: 'var(--danger)', fontSize: 13 }}>{loadError || 'Unable to load software update policy.'}</span>
        <button type="button" className="btn btn-sm" onClick={() => { setLoading(true); void load(); }}>Retry</button>
      </div>
    );
  }

  const savePolicy = async (e: React.FormEvent) => {
    e.preventDefault();
    try {
      const stepupToken = await requestPasskeyStepupToken({
        action: 'ota_policy', ota_channel: channel, ota_update_hold: hold, ota_rollout_ring: rolloutRing, ota_feed_url: feedUrl.trim(),
        ota_auto_apply_security: autoSec, ota_auto_apply_kev_immediately: autoKev,
        ota_maintenance_window_start: winStart, ota_maintenance_window_end: winEnd, ota_health_watchdog_sec: watchdogSec,
      });
      await postJson('/api/v3/ota/policy', {
        channel, auto_apply_security: autoSec, auto_apply_kev_immediately: autoKev,
        maintenance_window_start: winStart, maintenance_window_end: winEnd, update_hold: hold, hold_reason: holdReason,
        rollout_ring: rolloutRing, health_watchdog_sec: watchdogSec, release_feed_url: feedUrl.trim(), stepup_token: stepupToken,
      });
      onNotify(`Saved update policy (${humanizeEnum(channel)}, tier ${rolloutRing}, hold=${hold ? 'ON' : 'OFF'})`);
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
        ml_dsa_65_sig_hex: stageSig.trim(), schema_reversible: schemaReversible,
        sign_with_local_key: stageSig.trim().length === 0,
        notes: stageNotes.trim() || 'Staged signed update release in audit ledger',
      });
      setStageVer(''); setStageNotes(''); setStageAmd64(''); setStageArm64(''); setStageSig(''); setSchemaReversible(false);
      onNotify(`Staged signed release v${stageVer.trim()} (seq #${stageSeq}) in audit ledger — run host updater to swap binary`);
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
      onNotify(`Registered Tier ${nodeRing} fleet node '${nodeName.trim()}'`);
      await load();
    } catch (err) { onNotify(String(err), true); }
  };

  const evaluateRelease = async (id: number) => {
    try {
      const res = await postJson<{ evaluation: { version: string; decision: string } }>(
        `/api/v3/ota/releases/${id}/evaluate`,
        { owner_override: allowOverride, pre_backup_verified: preBackupVerified }
      );
      const dec = humanizeEnum(res.evaluation.decision);
      setLastEval(`${res.evaluation.version}: Release Gate → ${dec}`);
      onNotify(`Evaluated ${res.evaluation.version}: ${dec}`);
    } catch (err) { onNotify(String(err), true); }
  };

  const applyRelease = async (id: number, ownerOverride: boolean, simFail = false) => {
    try {
      const stepupToken = await requestPasskeyStepupToken({ action: 'ota_apply', release_id: id, pre_backup_verified: preBackupVerified, owner_override: ownerOverride });
      const res = await postJson<{ host_binary_swapped?: boolean; result: { version: string; gate_decision: string; health_outcome?: string; active_slot: string } }>(
        `/api/v3/ota/releases/${id}/apply`,
        { owner_override: ownerOverride, pre_backup_verified: preBackupVerified, simulate_health_failure: simFail, stepup_token: stepupToken }
      );
      setPreBackupVerified(false);
      const r = res.result;
      const swapSuffix = res.host_binary_swapped === false ? ' · staged in A/B ledger (run host updater to swap binary)' : '';
      const slotLbl = humanizeEnum(r.active_slot);
      const gateLbl = humanizeEnum(r.gate_decision);
      const healthLbl = r.health_outcome ? humanizeEnum(r.health_outcome) : 'Deferred';
      setLastEval(`${r.version}: Gate ${gateLbl} · Watchdog ${healthLbl} · ${slotLbl}${swapSuffix}`);
      onNotify(`Update ${r.version}: ${r.health_outcome ? healthLbl : gateLbl} (${slotLbl})${swapSuffix}`);
      await load();
    } catch (err) { onNotify(String(err), true); }
  };

  const rollbackRelease = async (id: number) => {
    try {
      const stepupToken = await requestPasskeyStepupToken({ action: 'ota_rollback', release_id: id });
      const res = await postJson<{ active_slot: string; host_binary_swapped?: boolean }>(`/api/v3/ota/releases/${id}/rollback`, { reason: 'Operator triggered instant A/B rollback from UI', stepup_token: stepupToken });
      const swapSuffix = res.host_binary_swapped === false ? ' (recorded in A/B ledger — run host updater to restore binary)' : '';
      onNotify(`Rolled back to ${humanizeEnum(res.active_slot)}${swapSuffix}`);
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
      title: 'Update Policy, Maintenance Window & Active-Service Guard',
      badge: `running v${data.running_binary_version ?? data.policy.current_version} · target v${data.policy.current_version} · ${humanizeEnum(data.policy.active_slot)}`,
      span: 'full',
      render: () => (
        <div style={{ display: 'flex', flexDirection: 'column', gap: 12 }}>
          <div style={{ display: 'flex', gap: 8, flexWrap: 'wrap', alignItems: 'center' }}>
            <span className="badge badge-ok"><ShieldCheck size={12} /> Signed · Anti-Rollback seq &gt; {data.policy.current_seq}</span>
            <span className={`badge ${data.service_idle ? 'badge-ok' : 'badge-warn'}`}>
              {data.service_idle
                ? (isHospitality ? 'Service Idle (0 Open Tables · Safe)' : 'System Idle (Safe for Unattended OTA)')
                : (isHospitality ? `${data.open_pos_checks} Active POS Table(s) · Deferring Unattended OTA` : `${data.open_pos_checks} Active Session(s) · Deferring Unattended OTA`)}
            </span>
            <span className={`badge ${data.canary_ring_soaked ? 'badge-ok' : 'badge-warn'}`}>
              Canary Soak: {data.canary_ring_soaked ? '24h Soak PASS' : 'Soaking / Blocked'}
            </span>
            <button type="button" className="btn btn-sm" style={{ marginInlineStart: 'auto' }} onClick={() => void exportRunner()}>
              <Terminal size={12} /> Export A/B Updater &amp; Podman Quadlet
            </button>
          </div>

          {isOwner ? (
            <form onSubmit={(e) => void savePolicy(e)} style={{ display: 'grid', gridTemplateColumns: 'repeat(auto-fit, minmax(190px, 1fr))', gap: 8, alignItems: 'end' }}>
              <div>
                <label className="field-label">Update Channel</label>
                <select className="select" aria-label="Update channel" value={channel} onChange={(e) => setChannel(e.target.value as OtaPolicy['channel'])}>
                  <option value="security_only">Security Patches Only (Recommended)</option>
                  <option value="stable">Stable (Security + Features)</option>
                  <option value="canary">Canary (Early Soak)</option>
                </select>
              </div>
              <div>
                <label className="field-label">Maintenance Window (UTC)</label>
                <div style={{ display: 'flex', gap: 4 }}>
                  <input className="input mono" aria-label="Maintenance window start UTC" value={winStart} onChange={(e) => setWinStart(e.target.value)} />
                  <input className="input mono" aria-label="Maintenance window end UTC" value={winEnd} onChange={(e) => setWinEnd(e.target.value)} />
                </div>
              </div>
              <div>
                <label className="field-label">Freeze / Hold Reason</label>
                <input className="input" value={holdReason} onChange={(e) => setHoldReason(e.target.value)} aria-label="Freeze or hold reason" placeholder="e.g. Conference week / year-end close" />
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
              <details style={{ gridColumn: '1 / -1', fontSize: 12 }}>
                <summary style={{ cursor: 'pointer', color: 'var(--ink-muted)' }}>Advanced: custom release feed URL, rollout ring &amp; watchdog</summary>
                <div style={{ display: 'grid', gridTemplateColumns: '1fr 1.6fr', gap: 8, marginTop: 6 }}>
                  <div style={{ display: 'flex', gap: 4 }}>
                    <select className="select" aria-label="Rollout tier" value={rolloutRing} onChange={(e) => setRolloutRing(Number(e.target.value))}>
                      <option value={0}>Staging</option><option value={1}>Canary</option><option value={2}>Stable Fleet</option>
                    </select>
                    <input className="input mono" aria-label="Health watchdog timeout seconds" style={{ width: 68 }} type="number" min={15} max={600} value={watchdogSec} onChange={(e) => setWatchdogSec(Number(e.target.value))} />
                  </div>
                  <input id="ota-feed-url" className="input mono" aria-label="Signed Release Feed URL" value={feedUrl} onChange={(e) => setFeedUrl(e.target.value)} placeholder="Official Statera GitHub Release feed (default)" />
                </div>
              </details>
            </form>
          ) : (
            <div style={{ fontSize: 12, color: 'var(--ink-muted)' }}>
              Channel: <strong>{humanizeEnum(channel)}</strong> · Window: <span className="mono">{winStart}–{winEnd} UTC</span> · Hold: <strong>{hold ? 'ON' : 'OFF'}</strong> (Owner role required to mutate OTA policy or apply/rollback slots)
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
      title: 'Signed Update Queue (Audit Ledger — Host Updater Applies Binary)',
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
                  <span className={`badge ${r.severity === 'feature_release' ? 'badge-info' : 'badge-danger'}`} style={{ fontSize: 10.5 }}>{OTA_SEV_LABELS[r.severity] ?? r.severity}</span>
                  <span className={`badge ${r.sig_verified ? 'badge-ok' : 'badge-danger'}`} style={{ fontSize: 10.5 }}>
                    {r.sig_verified ? 'Signature Valid' : 'Invalid Signature'}
                  </span>
                  <span className="badge badge-neutral" style={{ fontSize: 10.5 }}>{OTA_STATE_LABELS[r.state] ?? r.state}</span>
                </div>
                <div style={{ display: 'flex', gap: 6, flexWrap: 'wrap' }}>
                  <button type="button" className="btn btn-sm" onClick={() => void evaluateRelease(r.id)}>
                    <CheckCircle2 size={11} /> Evaluate Gate
                  </button>
                  {isOwner && (
                    <>
                      {r.state !== 'applied' && r.state !== 'staged_for_host' && (
                        <button type="button" className="btn btn-sm btn-primary" onClick={() => void applyRelease(r.id, allowOverride, false)}>
                          <Play size={11} /> Backup &amp; Stage Slot
                        </button>
                      )}
                      {fiscalMode === 'dev_sandbox' && r.state !== 'applied' && r.state !== 'staged_for_host' && (
                        <button type="button" className="btn btn-sm" onClick={() => void applyRelease(r.id, allowOverride, true)} title="Test 60s health watchdog automatic A/B rollback">
                          <ShieldAlert size={11} /> Test Auto-Rollback
                        </button>
                      )}
                      {(r.state === 'applied' || r.state === 'staged_for_host') && (
                        <button type="button" className="btn btn-sm" style={{ color: 'var(--danger)' }} onClick={() => void rollbackRelease(r.id)}>
                          <RotateCcw size={11} /> Rollback Slot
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
                <input type="checkbox" checked={preBackupVerified} onChange={(e) => setPreBackupVerified(e.target.checked)} />
                Pre-upgrade encrypted backup verified (required before applying a release)
              </label>
              <label style={{ display: 'inline-flex', alignItems: 'center', gap: 6, fontSize: 12, cursor: 'pointer' }}>
                <input type="checkbox" checked={allowOverride} onChange={(e) => setAllowOverride(e.target.checked)} />
                Owner Override (bypass maintenance window / service-idle deferral on manual Apply)
              </label>
              <form onSubmit={(e) => void stageRelease(e)} style={{ display: 'flex', gap: 6, flexWrap: 'wrap' }}>
                <input className="input mono" style={{ width: 120 }} value={stageVer} onChange={(e) => setStageVer(e.target.value)} aria-label="Release version" placeholder="0.8.3-sec1" required />
                <input className="input mono" style={{ width: 72 }} type="number" min={1} value={stageSeq} onChange={(e) => setStageSeq(Number(e.target.value))} aria-label="Monotonic release sequence" title="Release sequence number" />
                <select className="select" aria-label="Release severity" style={{ width: 150 }} value={stageSev} onChange={(e) => setStageSev(e.target.value as typeof stageSev)}>
                  <option value="security_patch">Security Patch</option><option value="kev_emergency">Emergency Patch</option><option value="feature_release">Feature Release</option>
                </select>
                <input className="input mono" style={{ flex: 1, minWidth: 180 }} value={stageAmd64} onChange={(e) => setStageAmd64(e.target.value)} aria-label="amd64 checksum (64 hex)" placeholder="amd64 checksum (64 hex)" required pattern="[0-9a-fA-F]{64}" />
                <input className="input mono" style={{ flex: 1, minWidth: 160 }} value={stageArm64} onChange={(e) => setStageArm64(e.target.value)} aria-label="arm64 checksum (optional, defaults amd64)" placeholder="arm64 checksum (opt, defaults amd64)" />
                <input className="input mono" style={{ flex: 1, minWidth: 160 }} value={stageSig} onChange={(e) => setStageSig(e.target.value)} aria-label="Release signature hex (required in production)" placeholder="Release signature hex (required in production)" />
                <input className="input" style={{ flex: 1, minWidth: 160 }} value={stageNotes} onChange={(e) => setStageNotes(e.target.value)} aria-label="Upstream CVE patch summary" placeholder="Upstream CVE patch summary..." />
                <label style={{ display: 'inline-flex', alignItems: 'center', gap: 5, fontSize: 12, cursor: 'pointer' }}>
                  <input type="checkbox" checked={schemaReversible} onChange={(e) => setSchemaReversible(e.target.checked)} />
                  Schema migration is reversible (A/B rollback safe)
                </label>
                <button type="submit" className="btn btn-sm btn-primary">Stage Release</button>
              </form>
            </div>
          )}
        </div>
      ),
    },
    {
      id: 'ota-rings',
      title: 'Staged Multi-Location Rollout Tiers (Staging → Canary 24h → Stable Fleet)',
      badge: `${data.fleet_nodes.length} nodes`,
      span: 'half',
      render: () => (
        <div style={{ display: 'flex', flexDirection: 'column', gap: 8 }}>
          {data.fleet_nodes.map((n) => (
            <div key={n.id} style={{ padding: 10, borderRadius: 8, border: '1px solid var(--border)', background: 'var(--surface-2)', display: 'flex', justifyContent: 'space-between', alignItems: 'center', gap: 8 }}>
              <div>
                <div style={{ fontWeight: 700, fontSize: 12.5 }}>
                  <Server size={12} style={{ display: 'inline', marginInlineEnd: 5 }} />
                  {n.node_name}
                </div>
                <div className="mono" style={{ fontSize: 11, color: 'var(--ink-muted)' }}>
                  Tier {n.rollout_ring}, v{n.current_version} (seq #{n.current_seq}), {humanizeEnum(n.active_slot)}
                </div>
              </div>
              <span className={`badge ${n.health_status === 'healthy' ? 'badge-ok' : 'badge-danger'}`} style={{ fontSize: 10.5 }}>
                {n.rollout_ring <= 1 ? (n.canary_soak_passed ? `SOAKED ${n.canary_soak_hours}h` : 'SOAKING') : n.health_status.toUpperCase()}
              </span>
            </div>
          ))}
          {isOwner && (
            <form onSubmit={(e) => void registerFleetNode(e)} style={{ display: 'flex', gap: 6, flexWrap: 'wrap', paddingTop: 6, borderTop: '1px solid var(--border)' }}>
              <input
                className="input"
                style={{ flex: 1, minWidth: 130 }}
                value={nodeName}
                onChange={(e) => setNodeName(e.target.value)}
                aria-label={isLab ? 'Node name (e.g. Lab Wing B)' : isHospitality ? 'Node name (e.g. Kitchen POS Node)' : 'Node name (e.g. Primary Hub)'}
                placeholder={isLab ? 'Node name (e.g. Lab Wing B)' : isHospitality ? 'Node name (e.g. Kitchen POS Node)' : 'Node name (e.g. Primary Hub)'}
                required
              />
              <select className="select" aria-label="Node location kind" style={{ width: 140 }} value={nodePlace} onChange={(e) => setNodePlace(e.target.value)}>
                <option value="primary">Primary Hub</option>
                <option value="nonprofit">Chapter / Office</option>
                <option value="agency">Branch / Studio</option>
                <option value="staging">Staging</option>
                {isHospitality && <option value="restaurant">Restaurant</option>}
                {isHospitality && <option value="banquet_hall">Banquet Hall</option>}
                {isLab && <option value="research_lab">Research Lab</option>}
              </select>
              <select className="select" aria-label="Node rollout tier" style={{ width: 96 }} value={nodeRing} onChange={(e) => setNodeRing(Number(e.target.value))}>
                <option value={0}>Staging</option><option value={1}>Canary</option><option value={2}>Stable</option>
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
              <Download size={14} style={{ display: 'inline', marginInlineEnd: 6 }} />
              {fiscalMode === 'dev_sandbox'
                ? 'No update slot swaps yet. Evaluate, apply, or test auto-rollback above to record a tamper-evident entry.'
                : 'No update slot swaps yet. Evaluate or stage a signed release above to record an immutable entry.'}
            </div>
          ) : (
            data.history.map((h) => (
              <div key={h.id} style={{ padding: 8, borderRadius: 8, border: '1px solid var(--border)', background: 'var(--surface-2)', fontSize: 11.5 }}>
                <div style={{ display: 'flex', justifyContent: 'space-between' }}>
                  <strong className="mono">v{h.version} · {humanizeEnum(h.action)}</strong>
                  <span className="mono" style={{ fontSize: 10.5, color: 'var(--ink-muted)' }}>{humanizeEnum(h.from_slot)} → {humanizeEnum(h.to_slot)}</span>
                </div>
                <div style={{ color: 'var(--ink-muted)', marginTop: 2 }}>{h.notes}</div>
                <div className="mono" style={{ fontSize: 10, color: 'var(--ink-muted)', marginTop: 2 }}>
                  Checksum {h.entry_sha3_256.slice(0, 12)} · {humanizeEnum(h.decision)}
                </div>
              </div>
            ))
          )}
        </div>
      ),
    },
  ];

  return <ReorderableSectionGrid scopeKey="trust_ota_release_v1" boxes={boxes} reorganiseMode={reorganiseMode} />;
}
