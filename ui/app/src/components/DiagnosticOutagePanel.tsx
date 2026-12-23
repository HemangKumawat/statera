import { useCallback, useEffect, useRef, useState } from 'react';
import {
  Activity, AlertTriangle, CheckCircle2, ClipboardCheck, Clock,
  KeyRound, ShieldAlert, Terminal, Trash2, Wrench,
} from 'lucide-react';
import { getJson, humanizeEnum, postJson } from '../api';
import { ReorderableSectionGrid, type ReorderableBox } from './ReorderableSectionGrid';

interface StaffLease {
  id: number; user_email: string; display_name: string; role: string; employment_kind: string;
  zone_scope: string; valid_until_utc: string; sponsored_by_email: string; notes: string;
  revoked: boolean; active_now: boolean;
}

interface DiagGrant {
  id: number; grantee_email: string; granted_by_email: string; scopes: string[]; outage_reason: string;
  external_system: string; valid_until_utc: string; grant_sha3_256: string; revoked: boolean; active_now: boolean;
}

interface DiagAudit { id: number; actor_email: string; scope: string; summary: string; created_at: string; }

interface ExtHealth {
  key: string; label: string; diag_scope: string; status: string; open_outages: number; offline_fallback: string;
}

interface ExtOutage {
  id: number; system_key: string; venue_name: string; severity: string; status: string;
  summary: string; fallback_mode_active: boolean; assigned_tech_email: string;
}

interface FacilityTask {
  id: number; venue_name: string; zone_name: string; task_kind: string; title: string;
  assigned_role: string; assigned_email: string; status: string; completed_by: string;
}

interface OverviewRes {
  overview: {
    leases: StaffLease[];
    diagnostic_grants: DiagGrant[];
    diagnostic_audit: DiagAudit[];
    external_health: ExtHealth[];
    outage_incidents: ExtOutage[];
    facility_tasks: FacilityTask[];
  };
  diagnostic_scopes: Array<{ key: string; label: string }>;
}

interface Props {
  activeRole?: string;
  enabledModules?: string[];
  defaultVenue?: string;
  reorganiseMode?: boolean;
  onNotify: (msg: string, isError?: boolean) => void;
}

const ROLE_CHOICES = [
  { v: 'cleaner', l: 'Sweeper / Cleaner (Housekeeping)' },
  { v: 'technician', l: 'Facility / IT / HVAC Technician' },
  { v: 'lab_technician', l: 'Lab Technician / Safety Officer', module: 'science-lab-ops' },
  { v: 'temp_worker', l: 'Temp / Seasonal / Zeitarbeit Helper' },
  { v: 'order_taker', l: 'Field / Floor Helper (Temp Shift)', module: 'hospitality-pos' },
];

export function DiagnosticOutagePanel({ activeRole, enabledModules, defaultVenue = 'Main Location', reorganiseMode = false, onNotify }: Props) {
  const hasLab = Boolean(enabledModules?.includes('science-lab-ops'));
  const hasPos = Boolean(enabledModules?.includes('hospitality-pos'));
  const hasHr = Boolean(enabledModules?.includes('team-hr-de'));
  const hasEdge = Boolean(enabledModules?.includes('venue-edge-ops'));
  const visibleRoles = ROLE_CHOICES.filter((r) => !r.module || enabledModules?.includes(r.module));
  const isAdmin = !activeRole || activeRole === 'owner' || activeRole === 'manager';
  const canResolveOutage = isAdmin || activeRole === 'technician';
  const canProbe = isAdmin || activeRole === 'technician' || activeRole === 'lab_technician' || activeRole === 'temp_worker';
  const [data, setData] = useState<OverviewRes | null>(null);
  const [loading, setLoading] = useState(true);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [probeOut, setProbeOut] = useState<string | null>(null);
  const [leaseInvite, setLeaseInvite] = useState<{ email: string; enroll_url: string; qr_svg: string; expires_at: string } | null>(null);
  const reqIdRef = useRef(0);

  const [outSys, setOutSys] = useState('isp_wan');
  const [outVenue, setOutVenue] = useState(defaultVenue);
  const [outSum, setOutSum] = useState('');
  const [gEmail, setGEmail] = useState('');
  const [gReason, setGReason] = useState('');
  const [gMins, setGMins] = useState(120);
  const [gScopes, setGScopes] = useState<string[]>(['diag_network_wifi']);
  const [lEmail, setLEmail] = useState('');
  const [lName, setLName] = useState('');
  const [lRole, setLRole] = useState('temp_worker');
  const [lKind, setLKind] = useState('temp_agency');
  const [lHrs, setLHrs] = useState(48);
  const [lZone, setLZone] = useState('Main Area');
  const [tTitle, setTTitle] = useState('');
  const [tZone, setTZone] = useState('Main Area');
  const [tKind, setTKind] = useState('cleaning');
  const [tRole, setTRole] = useState('cleaner');
  const ctrlRef = useRef<AbortController | null>(null);
  const probeCtrlRef = useRef<AbortController | null>(null); const probeReqIdRef = useRef(0);
  const load = useCallback(async (signal?: AbortSignal) => {
    const reqId = ++reqIdRef.current;
    let ac: AbortController | null = null;
    if (!signal) { ctrlRef.current?.abort(); ac = new AbortController(); ctrlRef.current = ac; }
    const effSignal = signal ?? ac?.signal;
    try {
      const res = await getJson<OverviewRes>('/api/v3/diagnostics/overview', { signal: effSignal });
      if (effSignal?.aborted || reqId !== reqIdRef.current) return;
      setData(res); setLoadError(null);
    } catch (e) {
      if (effSignal?.aborted || reqId !== reqIdRef.current || (e instanceof DOMException && e.name === 'AbortError')) return;
      const msg = e instanceof Error ? e.message : String(e);
      setLoadError(msg); onNotify(msg, true);
    } finally {
      if (!effSignal?.aborted && reqId === reqIdRef.current) setLoading(false);
    }
  }, [onNotify]);

  useEffect(() => {
    const ac = new AbortController();
    void load(ac.signal);
    const onTopic = (e: Event) => {
      const topic = (e as CustomEvent<string>).detail;
      if (topic === 'diagnostics' || topic === 'facility' || topic === 'security' || topic === 'team' || topic === 'edge_ops' || topic === 'reconnect') void load();
    };
    window.addEventListener('statera:live-topic', onTopic);
    return () => { reqIdRef.current += 1; probeReqIdRef.current += 1; ac.abort(); ctrlRef.current?.abort(); probeCtrlRef.current?.abort(); window.removeEventListener('statera:live-topic', onTopic); };
  }, [load]);
  useEffect(() => { setOutVenue(defaultVenue); }, [defaultVenue]);
  useEffect(() => {
    const first = data?.overview.external_health[0]?.key;
    if (first && !data?.overview.external_health.some((s) => s.key === outSys)) setOutSys(first);
  }, [data?.overview.external_health, outSys]);
  useEffect(() => {
    const avail = new Set((data?.diagnostic_scopes ?? []).map((s) => s.key));
    if (avail.size > 0) setGScopes((prev) => { const kept = prev.filter((k) => avail.has(k)); return kept.length > 0 ? kept : [data!.diagnostic_scopes[0].key]; });
  }, [data?.diagnostic_scopes]);
  useEffect(() => {
    if (!visibleRoles.some((r) => r.v === lRole)) setLRole('temp_worker');
    if (tRole === 'lab_technician' && !hasLab) setTRole('technician');
  }, [hasLab, hasPos, enabledModules, lRole, tRole]);

  if (loadError && !data) {
    return (
      <div role="alert" className="card card-pad" style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', gap: 12, flexWrap: 'wrap' }}>
        <span style={{ fontSize: 13, color: 'var(--danger)' }}>Could not load diagnostics overview: {loadError}</span>
        <button type="button" className="btn btn-sm btn-primary" onClick={() => { setLoading(true); void load(); }}>Retry</button>
      </div>
    );
  }
  if (loading && !data) return <div className="skeleton" style={{ height: 220 }} />;
  if (!data) return null;
  const ov = data.overview;

  const toggleScope = (k: string) =>
    setGScopes((prev) => (prev.includes(k) ? prev.filter((x) => x !== k) : [...prev, k]));

  const reportOutage = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!outSum.trim()) return;
    try {
      await postJson('/api/v3/diagnostics/outages', {
        system_key: outSys, venue_name: outVenue, severity: 'degraded',
        summary: outSum.trim(), fallback_mode_active: true,
      });
      setOutSum(''); onNotify(`External outage logged for ${humanizeEnum(outSys)} — offline fallback guidance active`); await load();
    } catch (err) { onNotify(String(err), true); }
  };

  const resolveOutage = async (id: number) => {
    try { await postJson(`/api/v3/diagnostics/outages/${id}/resolve`, {}); onNotify(`Outage #${id} resolved`); await load(); }
    catch (err) { onNotify(String(err), true); }
  };

  const mintDiagGrant = async (e: React.FormEvent) => {
    e.preventDefault();
    try {
      await postJson('/api/v3/diagnostics/grants', {
        grantee_email: gEmail.trim(), scopes: gScopes, outage_reason: gReason.trim(),
        external_system: outSys, duration_minutes: gMins,
      });
      setGReason(''); onNotify(`Scoped break-glass diagnostic grant issued (${gMins}m, zero video/secrets/PII)`); await load();
    } catch (err) { onNotify(String(err), true); }
  };

  const revokeGrant = async (id: number) => {
    try { await postJson(`/api/v3/diagnostics/grants/${id}/revoke`, {}); onNotify(`Diagnostic grant #${id} revoked immediately`); await load(); }
    catch (err) { onNotify(String(err), true); }
  };

  const runProbe = async (scope: string) => {
    const pid = ++probeReqIdRef.current; probeCtrlRef.current?.abort();
    const ac = new AbortController(); probeCtrlRef.current = ac;
    try {
      const res = await getJson<{ probe: unknown }>(`/api/v3/diagnostics/probe/${scope}`, { signal: ac.signal });
      if (ac.signal.aborted || pid !== probeReqIdRef.current) return;
      setProbeOut(JSON.stringify(res.probe, null, 2)); onNotify(`Audited sanitized probe '${humanizeEnum(scope)}' completed`); await load();
    } catch (err) {
      if (!ac.signal.aborted && pid === probeReqIdRef.current && !(err instanceof DOMException && err.name === 'AbortError')) onNotify(String(err), true);
    }
  };

  const mintLease = async (e: React.FormEvent) => {
    e.preventDefault();
    const targetEmail = lEmail.trim();
    try {
      const res = await postJson<{ passkey_invite?: { enroll_url: string; qr_svg: string; expires_at: string } | null }>('/api/v3/staff/leases', {
        user_email: targetEmail, display_name: lName.trim(), role: lRole,
        employment_kind: lKind, zone_scope: lZone.trim(), duration_hours: lHrs,
      });
      setLEmail(''); setLName('');
      if (res.passkey_invite?.enroll_url) {
        setLeaseInvite({ email: targetEmail, ...res.passkey_invite });
        onNotify(`Auto-expiring ${lHrs}h ${humanizeEnum(lRole)} lease + Passkey QR invite ready`);
      } else { onNotify(`Auto-expiring ${lHrs}h ${humanizeEnum(lRole)} lease issued`); }
      await load();
    } catch (err) { onNotify(String(err), true); }
  };

  const revokeLease = async (id: number) => {
    try { await postJson(`/api/v3/staff/leases/${id}/revoke`, {}); onNotify(`Lease #${id} & active sessions revoked immediately`); await load(); }
    catch (err) { onNotify(String(err), true); }
  };

  const addTask = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!tTitle.trim()) return;
    try {
      await postJson('/api/v3/facility/tasks', { venue_name: outVenue, zone_name: tZone.trim(), task_kind: tKind, title: tTitle.trim(), assigned_role: tRole });
      setTTitle(''); onNotify('Facility turnaround task added'); await load();
    } catch (err) { onNotify(String(err), true); }
  };

  const completeTask = async (id: number) => {
    try {
      await postJson(`/api/v3/facility/tasks/${id}/complete`, {});
      onNotify(`Facility task #${id} completed`);
      await load();
    } catch (err) { onNotify(String(err), true); }
  };

  const boxes: ReorderableBox[] = [
    {
      id: 'ext-health',
      title: 'External Systems Outage Console & Offline Fallbacks',
      badge: `${ov.outage_incidents.filter((o) => o.status === 'open').length} open · ${ov.external_health.length} systems`,
      span: 'full',
      render: () => (
        <div style={{ display: 'flex', flexDirection: 'column', gap: 12 }}>
          <div style={{ display: 'grid', gridTemplateColumns: 'repeat(auto-fill, minmax(270px, 1fr))', gap: 10 }}>
            {ov.external_health.map((sys) => {
              const down = sys.open_outages > 0;
              return (
                <div key={sys.key} style={{ padding: 10, borderRadius: 10, border: `1px solid ${down ? 'var(--danger)' : 'var(--border)'}`, background: down ? 'rgba(220,38,38,.05)' : 'var(--surface-2)' }}>
                  <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', gap: 6 }}>
                    <strong style={{ fontSize: 12.5 }}>{sys.label}</strong>
                    <span className={`badge ${down ? 'badge-danger' : 'badge-ok'}`} style={{ fontSize: 10.5 }}>
                      {down ? 'OUTAGE · FALLBACK' : 'HEALTHY'}
                    </span>
                  </div>
                  <div style={{ fontSize: 11.5, color: 'var(--ink-muted)', marginTop: 4 }}>{sys.offline_fallback}</div>
                  <div style={{ marginTop: 6, display: 'flex', justifyContent: 'space-between', alignItems: 'center' }}>
                    <span style={{ fontSize: 11, color: 'var(--ink-muted)' }}>{humanizeEnum(sys.diag_scope)}</span>
                    {canProbe && (
                      <button type="button" className="btn btn-sm" onClick={() => void runProbe(sys.diag_scope)}>
                        <Terminal size={11} /> Sanitized Probe
                      </button>
                    )}
                  </div>
                </div>
              );
            })}
          </div>
          {ov.outage_incidents.filter((o) => o.status === 'open').map((o) => (
            <div key={o.id} style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', gap: 10, padding: '8px 12px', borderRadius: 8, background: 'rgba(220,38,38,.08)', border: '1px solid var(--danger)' }}>
              <div style={{ fontSize: 12 }}>
                <AlertTriangle size={13} style={{ display: 'inline', marginInlineEnd: 6, color: 'var(--danger)' }} />
                <strong>{humanizeEnum(o.system_key)}</strong> ({o.venue_name}): {o.summary}
              </div>
              {canResolveOutage && (
                <button type="button" className="btn btn-sm btn-primary" onClick={() => void resolveOutage(o.id)}>
                  <CheckCircle2 size={11} /> Mark Recovered
                </button>
              )}
            </div>
          ))}
          {ov.external_health.length > 0 && (
            <form onSubmit={(e) => void reportOutage(e)} style={{ display: 'flex', gap: 8, flexWrap: 'wrap' }}>
              <select className="select" aria-label="External system" value={outSys} onChange={(e) => setOutSys(e.target.value)} style={{ width: 200 }}>
                {ov.external_health.map((s) => <option key={s.key} value={s.key}>{s.label}</option>)}
              </select>
              <input className="input" value={outVenue} onChange={(e) => setOutVenue(e.target.value)} style={{ width: 170 }} aria-label="Location / Site" placeholder="Location / Site" />
              <input className="input" value={outSum} onChange={(e) => setOutSum(e.target.value)} style={{ flex: 1, minWidth: 220 }} aria-label="Describe external failure (e.g. ISP fiber down, hardware timeout)" placeholder="Describe external failure (e.g. ISP fiber down, hardware timeout)..." />
              <button type="submit" className="btn btn-primary btn-sm"><Activity size={12} /> Log External Outage</button>
            </form>
          )}
          {leaseInvite && (
            <div style={{ padding: 10, borderRadius: 8, border: '1px solid var(--brand)', background: 'var(--surface-2)', display: 'flex', alignItems: 'center', gap: 12, flexWrap: 'wrap' }}>
              {leaseInvite.qr_svg && (
                <div style={{ background: '#fff', padding: 6, borderRadius: 6 }}>
                  <img
                    src={`data:image/svg+xml;utf8,${encodeURIComponent(leaseInvite.qr_svg)}`}
                    alt={`Temporary lease passkey QR code for ${leaseInvite.email}`}
                    width={160}
                    height={160}
                    style={{ display: 'block' }}
                  />
                </div>
              )}
              <div style={{ flex: 1, minWidth: 200, fontSize: 12 }}>
                <strong>Passkey QR Invite for {leaseInvite.email}</strong>
                <div className="mono" style={{ fontSize: 11, wordBreak: 'break-all', marginTop: 4 }}>{leaseInvite.enroll_url}</div>
                <div style={{ marginTop: 6, display: 'flex', gap: 6 }}>
                  <button type="button" className="btn btn-sm" onClick={() => { void navigator.clipboard?.writeText(leaseInvite.enroll_url); onNotify('Copied lease passkey invite URL'); }}>Copy Link</button>
                  <button type="button" className="btn btn-sm" onClick={() => setLeaseInvite(null)}>Dismiss</button>
                </div>
              </div>
            </div>
          )}
          {probeOut && (
            <pre className="mono" style={{ fontSize: 11, padding: 10, borderRadius: 8, background: 'var(--surface-2)', overflowX: 'auto', margin: 0 }}>{probeOut}</pre>
          )}
        </div>
      ),
    },
    {
      id: 'diag-grants',
      title: 'Opt-In Time-Boxed Diagnostic Grants (Default OFF)',
      badge: `${ov.diagnostic_grants.filter((g) => g.active_now).length} active`,
      span: 'half',
      render: () => (
        <div style={{ display: 'flex', flexDirection: 'column', gap: 10 }}>
          {ov.diagnostic_grants.map((g) => (
            <div key={g.id} style={{ padding: 10, borderRadius: 8, border: '1px solid var(--border)', background: 'var(--surface-2)' }}>
              <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', gap: 6 }}>
                <strong className="mono" style={{ fontSize: 12 }}>{g.grantee_email}</strong>
                <span className={`badge ${g.active_now ? 'badge-ok' : 'badge-neutral'}`} style={{ fontSize: 10.5 }}>
                  {g.revoked ? 'REVOKED' : g.active_now ? 'ACTIVE' : 'EXPIRED'}
                </span>
              </div>
              <div style={{ fontSize: 11.5, marginTop: 4 }}>{g.outage_reason}</div>
              <div style={{ display: 'flex', gap: 4, flexWrap: 'wrap', marginTop: 6 }}>
                {g.scopes.map((s) => <span key={s} className="badge badge-info" style={{ fontSize: 10 }}>{humanizeEnum(s)}</span>)}
              </div>
              <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', marginTop: 6, fontSize: 11, color: 'var(--ink-muted)' }}>
                <span className="mono">Digest {g.grant_sha3_256.slice(0, 12)} · until {g.valid_until_utc.slice(0, 16)}</span>
                {isAdmin && g.active_now && (
                  <button type="button" className="btn btn-sm" style={{ color: 'var(--danger)' }} onClick={() => void revokeGrant(g.id)}>
                    <Trash2 size={11} /> Revoke
                  </button>
                )}
              </div>
            </div>
          ))}
          {isAdmin && (
            <form onSubmit={(e) => void mintDiagGrant(e)} style={{ display: 'flex', flexDirection: 'column', gap: 8, borderTop: '1px solid var(--border)', paddingTop: 10 }}>
              <div style={{ display: 'flex', gap: 6 }}>
                <input className="input" value={gEmail} onChange={(e) => setGEmail(e.target.value)} aria-label="Grantee technician email" placeholder="technician@company.de" style={{ flex: 1 }} />
                <select className="select" aria-label="Diagnostic grant duration" value={gMins} onChange={(e) => setGMins(Number(e.target.value))} style={{ width: 110 }}>
                  <option value={30}>30 min</option>
                  <option value={120}>2 hours</option>
                  <option value={240}>4 hours</option>
                  <option value={480}>8 hours</option>
                  <option value={1440}>24 hours</option>
                </select>
              </div>
              <input className="input" value={gReason} onChange={(e) => setGReason(e.target.value)} aria-label="Mandatory outage reason (e.g. Router/gateway troubleshooting)" placeholder="Mandatory outage reason (e.g. Router/gateway troubleshooting)" required />
              <div style={{ display: 'flex', flexDirection: 'column', gap: 4 }}>
                {data.diagnostic_scopes.map((sc) => (
                  <label key={sc.key} style={{ display: 'flex', alignItems: 'center', gap: 6, fontSize: 11.5, cursor: 'pointer' }}>
                    <input type="checkbox" checked={gScopes.includes(sc.key)} onChange={() => toggleScope(sc.key)} />
                    <span>{sc.label}</span>
                  </label>
                ))}
              </div>
              <button type="submit" className="btn btn-primary btn-sm"><ShieldAlert size={12} /> Grant Opt-In Break-Glass Diagnostics</button>
            </form>
          )}
        </div>
      ),
    },
    ...(hasHr ? [{
      id: 'temp-leases',
      title: 'Granular Employee & Auto-Expiring Temp / Contractor Leases',
      badge: `${ov.leases.filter((l) => l.active_now).length} active`,
      span: 'half' as const,
      render: () => (
        <div style={{ display: 'flex', flexDirection: 'column', gap: 10 }}>
          {ov.leases.map((l) => (
            <div key={l.id} style={{ padding: 10, borderRadius: 8, border: '1px solid var(--border)', background: 'var(--surface-2)' }}>
              <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', gap: 6 }}>
                <div>
                  <strong style={{ fontSize: 12.5 }}>{l.display_name}</strong>
                  <div style={{ fontSize: 11, color: 'var(--ink-muted)' }}><span className="mono">{l.user_email}</span> · {humanizeEnum(l.role)} ({humanizeEnum(l.employment_kind)})</div>
                </div>
                <span className={`badge ${l.active_now ? 'badge-ok' : 'badge-neutral'}`} style={{ fontSize: 10.5 }}>
                  {l.revoked ? 'REVOKED' : l.active_now ? 'ACTIVE' : 'EXPIRED'}
                </span>
              </div>
              <div style={{ fontSize: 11, color: 'var(--ink-muted)', marginTop: 4 }}>
                <Clock size={11} style={{ display: 'inline', marginInlineEnd: 4 }} />
                Zone: {l.zone_scope || 'All'}, Expires: {l.valid_until_utc.slice(0, 16)}, Sponsor: {l.sponsored_by_email}
              </div>
              {isAdmin && l.active_now && (
                <div style={{ marginTop: 6, textAlign: 'end' }}>
                  <button type="button" className="btn btn-sm" style={{ color: 'var(--danger)' }} onClick={() => void revokeLease(l.id)}><Trash2 size={11} /> Instant Revoke</button>
                </div>
              )}
            </div>
          ))}
          {isAdmin && (
            <form onSubmit={(e) => void mintLease(e)} style={{ display: 'flex', flexDirection: 'column', gap: 6, borderTop: '1px solid var(--border)', paddingTop: 10 }}>
              <div style={{ display: 'grid', gridTemplateColumns: '1fr 1fr', gap: 6 }}>
                <input className="input" value={lName} onChange={(e) => setLName(e.target.value)} aria-label="Name (e.g. Amir Temp)" placeholder="Name (e.g. Amir Temp)" required />
                <input className="input" type="email" value={lEmail} onChange={(e) => setLEmail(e.target.value)} aria-label="Temporary staff email" placeholder="amir@temp.de" required />
              </div>
              <div style={{ display: 'grid', gridTemplateColumns: '1.3fr 1fr 0.8fr', gap: 6 }}>
                <select className="select" aria-label="Temporary lease role" value={lRole} onChange={(e) => setLRole(e.target.value)}>
                  {visibleRoles.map((r) => <option key={r.v} value={r.v}>{r.l}</option>)}
                </select>
                <select className="select" aria-label="Employment kind" value={lKind} onChange={(e) => setLKind(e.target.value)}>
                  <option value="temp_agency">Temp Agency</option><option value="external_contractor">External Tech</option><option value="seasonal">Seasonal</option><option value="permanent">Permanent</option>
                </select>
                <select className="select" aria-label="Lease duration" value={lHrs} onChange={(e) => setLHrs(Number(e.target.value))}>
                  <option value={4}>4h</option><option value={8}>8h</option><option value={24}>24h</option><option value={48}>48h</option><option value={168}>7d</option><option value={720}>30d</option>
                </select>
              </div>
              <input className="input" value={lZone} onChange={(e) => setLZone(e.target.value)} aria-label="Zone / Room Lock (e.g. Main Floor, Server Rack)" placeholder="Zone / Room Lock (e.g. Main Floor, Server Rack)" />
              <button type="submit" className="btn btn-primary btn-sm"><KeyRound size={12} /> Issue Auto-Expiring Access Lease</button>
            </form>
          )}
        </div>
      ),
    }] : []),
    ...(hasEdge ? [{
      id: 'facility-tasks',
      title: 'Sweeper / Housekeeping & Facility Technician Turnaround Board',
      badge: `${ov.facility_tasks.filter((t) => t.status === 'open').length} open`,
      span: 'full' as const,
      render: () => (
        <div style={{ display: 'flex', flexDirection: 'column', gap: 10 }}>
          <div style={{ display: 'grid', gridTemplateColumns: 'repeat(auto-fill, minmax(300px, 1fr))', gap: 8 }}>
            {ov.facility_tasks.map((t) => (
              <div key={t.id} style={{ padding: 10, borderRadius: 8, border: '1px solid var(--border)', background: 'var(--surface-2)', display: 'flex', justifyContent: 'space-between', alignItems: 'center', gap: 8 }}>
                <div>
                  <div style={{ fontWeight: 700, fontSize: 12.5 }}>{t.title}</div>
                  <div style={{ fontSize: 11, color: 'var(--ink-muted)' }}>{t.venue_name} · {t.zone_name} · {humanizeEnum(t.assigned_role)} ({humanizeEnum(t.task_kind)})</div>
                </div>
                {t.status === 'open' ? (
                  <button type="button" className="btn btn-sm btn-primary" onClick={() => void completeTask(t.id)}><ClipboardCheck size={11} /> Done</button>
                ) : (
                  <span className="badge badge-ok" style={{ fontSize: 10.5 }}>DONE</span>
                )}
              </div>
            ))}
          </div>
          <form onSubmit={(e) => void addTask(e)} style={{ display: 'flex', gap: 6, flexWrap: 'wrap' }}>
            <input className="input" value={tTitle} onChange={(e) => setTTitle(e.target.value)} aria-label="New cleaning / maintenance / outage task" placeholder="New cleaning / maintenance / outage task..." style={{ flex: 1, minWidth: 220 }} />
            <input className="input" value={tZone} onChange={(e) => setTZone(e.target.value)} aria-label="Zone" placeholder="Zone" style={{ width: 140 }} />
            <select className="select" aria-label="Facility task kind" value={tKind} onChange={(e) => setTKind(e.target.value)} style={{ width: 130 }}>
              <option value="cleaning">Cleaning</option><option value="maintenance">Maintenance</option><option value="outage_fix">Outage Fix</option><option value="safety_check">Safety Check</option>
            </select>
            <select className="select" aria-label="Facility task assigned role" value={tRole} onChange={(e) => setTRole(e.target.value)} style={{ width: 140 }}>
              <option value="cleaner">Sweeper / Cleaner</option><option value="technician">Technician</option>{hasLab && <option value="lab_technician">Lab Tech</option>}<option value="temp_worker">Temp Worker</option>
            </select>
            <button type="submit" className="btn btn-primary btn-sm"><Wrench size={12} /> Assign Task</button>
          </form>
        </div>
      ),
    }] : []),
  ];

  return (
    <div style={{ display: 'flex', flexDirection: 'column', gap: 12 }}>
      {loadError && (
        <div role="alert" className="card card-pad" style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', gap: 10 }}>
          <span style={{ fontSize: 13, color: 'var(--danger)' }}>Diagnostics refresh failed: {loadError}</span>
          <button type="button" className="btn btn-sm btn-primary" onClick={() => void load()}>Retry</button>
        </div>
      )}
      <ReorderableSectionGrid scopeKey="trust_staff_diagnostics_v1" boxes={boxes} reorganiseMode={reorganiseMode} />
    </div>
  );
}
