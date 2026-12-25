import { useCallback, useEffect, useRef, useState } from 'react';
import {
  Cpu,
  Download,
  ExternalLink,
  HardDrive,
  Monitor,
  Power,
  ShieldCheck,
  Terminal,
} from 'lucide-react';
import { getJson, humanizeEnum, postJson, safeExternalHref } from '../api';
import { browserSupportsWebAuthn, requestPasskeyStepupToken } from '../webauthn';

interface RemoteAdapterSpec {
  slug: string;
  name: string;
  tier: string;
  upstream_repo: string;
  license: string;
  default_port: number;
  supports_hdr10: boolean;
  supports_yuv444: boolean;
  supports_av1: boolean;
  supports_virtual_display: boolean;
  supports_out_of_band_kvm: boolean;
  max_refresh_hz: number;
  audio_channels: string;
  summary: string;
}

interface RemoteHost {
  id: number;
  venue_name: string;
  name: string;
  adapter_kind: string;
  transport_mode: string;
  endpoint_address: string;
  tailscale_dns: string;
  supports_hdr10: boolean;
  supports_yuv444: boolean;
  supports_av1: boolean;
  supports_virtual_display: boolean;
  supports_out_of_band_kvm: boolean;
  max_width: number;
  max_height: number;
  max_refresh_hz: number;
  audio_channels: string;
  enabled: boolean;
  notes: string;
}

interface RemoteSession {
  id: number;
  host_id: number;
  actor_email: string;
  actor_role: string;
  action_kind: string;
  passkey_verified: boolean;
  status: string;
  reason: string;
  started_at: string;
  ended_at: string;
}

interface RemoteOverview {
  hosts: RemoteHost[];
  sessions: RemoteSession[];
  adapters: RemoteAdapterSpec[];
  total_hosts: number;
  hdr10_240hz_hosts: number;
  ip_kvm_hosts: number;
  active_sessions: number;
}

interface Props {
  venues: string[];
  activeRole?: string;
  onNotify: (msg: string, isError?: boolean) => void;
}

export function RemoteDeskKvmPanel({ venues, activeRole, onNotify }: Props) {
  const isAdmin = !activeRole || activeRole === 'owner' || activeRole === 'manager';
  const [ov, setOv] = useState<RemoteOverview | null>(null);
  const [loading, setLoading] = useState(true);
  const [loadErr, setLoadErr] = useState('');
  const reqIdRef = useRef(0);
  const [exportedCfg, setExportedCfg] = useState<{ filename: string; content: string } | null>(null);
  const [lastLaunch, setLastLaunch] = useState<{ uri: string; token: string } | null>(null);

  const [hostVenue, setHostVenue] = useState(venues[0] || 'Main Site');
  const [hostName, setHostName] = useState('');
  const [adapterKind, setAdapterKind] = useState('tailremote');
  const [endpoint, setEndpoint] = useState('');
  const [transport, setTransport] = useState('tailscale_p2p');
  const [notes, setNotes] = useState('');
  const [discoveredPeers, setDiscoveredPeers] = useState<Array<{ name: string; os: string; online: boolean; suggested_endpoint: string }>>([]);
  const [discovering, setDiscovering] = useState(false);

  const [reqHz, setReqHz] = useState(240);
  const [reqHdr10, setReqHdr10] = useState(true);
  const [reqYuv444, setReqYuv444] = useState(true);
  const [reqCodec, setReqCodec] = useState('av1');
  const [stepupInput, setStepupInput] = useState('');
  const [preferPasskeyStepup, setPreferPasskeyStepup] = useState(() => browserSupportsWebAuthn());

  useEffect(() => {
    if (venues.length > 0 && !venues.includes(hostVenue)) setHostVenue(venues[0]);
  }, [venues, hostVenue]);

  useEffect(() => {
    const adapters = ov?.adapters ?? [];
    if (adapters.length > 0 && !adapters.some((a) => a.slug === adapterKind)) {
      setAdapterKind(adapters[0].slug);
    }
  }, [ov?.adapters, adapterKind]);

  const resolveStepupToken = async (hostId: number, remoteAction: string): Promise<string | null> => {
    const raw = stepupInput.trim();
    if (!raw && preferPasskeyStepup) {
      return requestPasskeyStepupToken({
        action: 'remote_kvm',
        remote_host_id: hostId,
        remote_action: remoteAction,
      });
    }
    if (!raw) {
      onNotify('Enter your 6-digit authenticator code or enable Passkey Step-Up before authorizing remote access', true);
      return null;
    }
    if (raw.length > 12) return raw;
    const res = await postJson<{ stepup_token?: string }>('/api/v3/auth/totp/stepup', {
      code: raw,
      action: 'remote_kvm',
      remote_host_id: hostId,
      remote_action: remoteAction,
    });
    if (!res.stepup_token) {
      onNotify('Could not verify step-up authenticator code', true);
      return null;
    }
    setStepupInput('');
    return res.stepup_token;
  };

  const load = useCallback(async (signal?: AbortSignal) => {
    const reqId = ++reqIdRef.current;
    setLoading(true); setLoadErr('');
    try {
      const res = await getJson<{ remote: RemoteOverview }>('/api/v3/edge/remote/overview', { signal });
      if (signal?.aborted || reqId !== reqIdRef.current) return;
      setOv(res.remote);
    } catch (e) {
      if (signal?.aborted || reqId !== reqIdRef.current || (e instanceof DOMException && e.name === 'AbortError')) return;
      setLoadErr(String(e)); onNotify(String(e), true);
    } finally { if (!signal?.aborted && reqId === reqIdRef.current) setLoading(false); }
  }, [onNotify]);

  useEffect(() => {
    const ac = new AbortController();
    void load(ac.signal);
    return () => ac.abort();
  }, [load]);

  const registerHost = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!hostName.trim() || !endpoint.trim()) return;
    try {
      await postJson('/api/v3/edge/remote/hosts', {
        venue_name: hostVenue,
        name: hostName.trim(),
        adapter_kind: adapterKind,
        transport_mode: transport,
        endpoint_address: endpoint.trim(),
        notes: notes.trim(),
      });
      setHostName('');
      setEndpoint('');
      setNotes('');
      onNotify(`Registered ${humanizeEnum(adapterKind)} host`);
      await load();
    } catch (err) {
      onNotify(String(err), true);
    }
  };

  const launchDesktop = async (host: RemoteHost) => {
    const useHdr = reqHdr10 && host.supports_hdr10;
    const use444 = reqYuv444 && host.supports_yuv444;
    const hz = Math.min(reqHz, host.max_refresh_hz);
    try {
      const stepupToken = await resolveStepupToken(host.id, 'control_input');
      if (!stepupToken) return;
      const res = await postJson<{
        executed_on_hardware?: boolean;
        launch: { launch_uri?: string; one_time_launch_token?: string };
      }>(`/api/v3/edge/remote/hosts/${host.id}/session`, {
        action: 'control_input',
        reason: 'Passkey-verified Statera Remote Desk launch',
        stepup_token: stepupToken,
        profile: {
          width: host.max_width,
          height: host.max_height,
          refresh_hz: hz,
          bit_depth: useHdr ? 10 : 8,
          hdr10_rec2020: useHdr,
          yuv_444: use444,
          codec: host.supports_av1 ? reqCodec : host.adapter_kind === 'tailremote' ? (reqCodec === 'h264' ? 'h264' : 'hevc') : 'h264',
          audio_channels: host.audio_channels,
          virtual_display: host.supports_virtual_display,
          stylus_passthrough: true,
          gamepad_passthrough: true,
          clipboard_sync: true,
        },
      });
      if (res.launch.launch_uri && res.launch.one_time_launch_token) {
        setLastLaunch({
          uri: res.launch.launch_uri,
          token: res.launch.one_time_launch_token,
        });
      }
      onNotify(
        res.executed_on_hardware
          ? `Launched passkey-verified session to ${host.name}`
          : `Authorized passkey-verified session for ${host.name} (open local viewer/bridge to connect)`
      );
      await load();
    } catch (err) {
      onNotify(String(err), true);
    }
  };

  const runKvmAction = async (host: RemoteHost, action: 'power_atx' | 'mount_virtual_iso' | 'serial_console') => {
    try {
      const stepupToken = await resolveStepupToken(host.id, action);
      if (!stepupToken) return;
      await postJson(`/api/v3/edge/remote/hosts/${host.id}/power`, {
        action,
        reason: `Out-of-band ${action} on ${host.name}`,
        stepup_token: stepupToken,
      });
      onNotify(`Authorized ${humanizeEnum(action)} for ${host.name} in audit log (local hardware bridge required to execute)`);
      await load();
    } catch (err) {
      onNotify(String(err), true);
    }
  };

  const exportConfig = async (hostId: number) => {
    try {
      const res = await getJson<{ filename: string; content: string }>(
        `/api/v3/edge/remote/hosts/${hostId}/export-config`
      );
      setExportedCfg({ filename: res.filename, content: res.content });
      onNotify(`Generated declarative sidecar config ${res.filename}`);
    } catch (err) {
      onNotify(String(err), true);
    }
  };

  const endSession = async (sessionId: number) => {
    try {
      await postJson(`/api/v3/edge/remote/sessions/${sessionId}/end`, {});
      onNotify(`Ended remote session #${sessionId}`);
      await load();
    } catch (err) {
      onNotify(String(err), true);
    }
  };

  if (loading && !ov) {
    return (
      <div style={{ display: 'flex', flexDirection: 'column', gap: 12 }}>
        <div className="skeleton" style={{ height: 96 }} />
        <div className="skeleton" style={{ height: 260 }} />
      </div>
    );
  }
  if (!ov) {
    return (
      <div role="alert" className="card card-pad" style={{ display: 'flex', flexDirection: 'column', gap: 10 }}>
        <strong>Remote Desk &amp; IP-KVM unavailable</strong>
        <span style={{ fontSize: 12.5, color: 'var(--ink-muted)' }}>{loadErr || 'Could not load remote hosts.'}</span>
        <div><button type="button" className="btn btn-sm btn-primary" onClick={() => void load()}>Retry</button></div>
      </div>
    );
  }

  return (
    <div style={{ display: 'flex', flexDirection: 'column', gap: 14 }} data-testid="remote-desk-kvm-panel">
      <div className="card card-pad" style={{ display: 'flex', flexDirection: 'column', gap: 10 }}>
        <div style={{ display: 'flex', justifyContent: 'space-between', flexWrap: 'wrap', gap: 10, alignItems: 'center' }}>
          <div>
            <strong style={{ fontSize: 16 }}>Frontier Remote Desk &amp; Out-of-Band Hardware IP-KVM</strong>
            <div style={{ fontSize: 12.5, color: 'var(--ink-muted)' }}>
              Host registry, access policy &amp; launch helper for{' '}
              <a href="https://tailremote.com/" target="_blank" rel="noreferrer">TailRemote</a> (0.5 MB native C browser host over Tailscale/LAN), Apollo/Sunshine/Moonlight, Selkies WebRTC, RustDesk, or hardware IP-KVM bridges.
            </div>
          </div>
          <div style={{ display: 'flex', gap: 8, flexWrap: 'wrap' }}>
            <span className="pill ok">{ov.total_hosts} Hosts</span>
            <span className="pill">{ov.hdr10_240hz_hosts} HDR10 High-Hz</span>
            <span className="pill">{ov.ip_kvm_hosts} Hardware IP-KVM</span>
            <span className="pill">{ov.active_sessions} Active Sessions</span>
          </div>
        </div>

        <div style={{ padding: 10, borderRadius: 8, background: 'rgba(16,185,129,0.08)', border: '1px solid var(--ok)', fontSize: 12.5, display: 'flex', gap: 8, alignItems: 'center' }}>
          <ShieldCheck size={16} style={{ color: 'var(--ok)', flexShrink: 0 }} />
          <span>
            <strong>Access Control &amp; Audit Policy:</strong> Passkey session required | Technicians require a time-boxed diagnostic lease | Power &amp; BIOS actions require an attached hardware IP-KVM bridge | Every authorization is logged.
          </span>
        </div>

        <div style={{ display: 'flex', gap: 10, flexWrap: 'wrap', alignItems: 'center', fontSize: 12.5 }}>
          <span style={{ color: 'var(--ink-muted)' }}>Preferred Stream Profile:</span>
          <select className="select" style={{ width: 120 }} aria-label="Target refresh rate" value={reqHz} onChange={(e) => setReqHz(Number(e.target.value))}>
            <option value={240}>240 Hz</option>
            <option value={144}>144 Hz</option>
            <option value={120}>120 Hz</option>
            <option value={60}>60 Hz</option>
          </select>
          <select className="select" style={{ width: 110 }} aria-label="Preferred codec" value={reqCodec} onChange={(e) => setReqCodec(e.target.value)}>
            <option value="av1">AV1</option>
            <option value="hevc">HEVC</option>
            <option value="h264">H.264</option>
          </select>
          <label style={{ display: 'flex', alignItems: 'center', gap: 5 }}>
            <input type="checkbox" checked={reqHdr10} onChange={(e) => setReqHdr10(e.target.checked)} /> 10-bit HDR10 (Rec.2020)
          </label>
          <label style={{ display: 'flex', alignItems: 'center', gap: 5 }}>
            <input type="checkbox" checked={reqYuv444} onChange={(e) => setReqYuv444(e.target.checked)} /> YUV 4:4:4
          </label>
          <button
            type="button"
            aria-pressed={preferPasskeyStepup}
            className={`btn btn-sm ${preferPasskeyStepup ? 'btn-primary' : ''}`}
            style={{ marginInlineStart: 'auto' }}
            disabled={!browserSupportsWebAuthn()}
            title={browserSupportsWebAuthn() ? 'Prompt your hardware/browser Passkey on Launch or IP-KVM power actions' : 'Browser passkey step-up requires HTTPS or localhost'}
            onClick={() => setPreferPasskeyStepup((v) => !v)}
          >
            <ShieldCheck size={12} /> {preferPasskeyStepup ? 'Passkey Step-Up: ON' : 'Use Passkey Step-Up'}
          </button>
          <input
            className="input mono"
            style={{ width: 220 }}
            aria-label="Step-up 6-digit TOTP code or passkey token"
            placeholder="Step-up 6-digit code / passkey token"
            value={stepupInput}
            onChange={(e) => setStepupInput(e.target.value)}
          />
        </div>
      </div>

      {lastLaunch && (
        <div className="card card-pad" style={{ borderColor: 'var(--accent)', display: 'flex', justifyContent: 'space-between', flexWrap: 'wrap', gap: 10, alignItems: 'center' }}>
          <div>
            <strong>Passkey-Verified Launch Ready</strong>
            <div className="mono" style={{ fontSize: 12 }}>{lastLaunch.uri}</div>
            <div style={{ fontSize: 11.5, color: 'var(--ink-muted)' }}>One-time audit token (sealed in ledger): <code>{lastLaunch.token}</code></div>
          </div>
          {safeExternalHref(lastLaunch.uri, ['https:', 'http:', 'rdp:', 'vnc:', 'ssh:', 'rustdesk:', 'moonlight:']) && (
            <a className="btn btn-sm btn-primary" href={safeExternalHref(lastLaunch.uri, ['https:', 'http:', 'rdp:', 'vnc:', 'ssh:', 'rustdesk:', 'moonlight:'])!} target="_blank" rel="noreferrer">
              <ExternalLink size={13} /> Open Client / Console
            </a>
          )}
        </div>
      )}

      <div style={{ display: 'grid', gridTemplateColumns: 'repeat(auto-fit, minmax(310px, 1fr))', gap: 12 }}>
        {ov.hosts.map((h) => (
          <div key={h.id} className="card card-pad" style={{ display: 'flex', flexDirection: 'column', gap: 8 }}>
            <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', gap: 8 }}>
              <strong style={{ display: 'flex', alignItems: 'center', gap: 6 }}>
                {h.supports_out_of_band_kvm ? <Cpu size={15} /> : <Monitor size={15} />}
                {h.name}
              </strong>
              <span className="pill">{humanizeEnum(h.adapter_kind)}</span>
            </div>
            <div className="mono" style={{ fontSize: 12, color: 'var(--ink-muted)' }}>
              {h.venue_name} | {h.endpoint_address} ({humanizeEnum(h.transport_mode)})
            </div>
            <div style={{ display: 'flex', gap: 6, flexWrap: 'wrap' }}>
              <span className="pill">{h.max_width}x{h.max_height} @ {h.max_refresh_hz}Hz</span>
              {h.supports_hdr10 && <span className="pill ok">10-bit HDR10</span>}
              {h.supports_yuv444 && <span className="pill ok">YUV 4:4:4</span>}
              {h.supports_av1 && <span className="pill ok">AV1</span>}
              {h.supports_virtual_display && <span className="pill">Virtual Display</span>}
              {h.supports_out_of_band_kvm && <span className="pill ok">OOB BIOS IP-KVM</span>}
              <span className="pill">{h.audio_channels} Opus</span>
            </div>
            <div style={{ display: 'flex', gap: 6, flexWrap: 'wrap', marginTop: 4 }}>
              <button type="button" className="btn btn-sm btn-primary" onClick={() => launchDesktop(h)}><ExternalLink size={12} /> Launch</button>
              <button type="button" className="btn btn-sm" onClick={() => exportConfig(h.id)}><Download size={12} /> Export Config</button>
              {h.supports_out_of_band_kvm && (
                <>
                  <button type="button" className="btn btn-sm" onClick={() => runKvmAction(h, 'power_atx')}><Power size={12} /> ATX Power</button>
                  <button type="button" className="btn btn-sm" onClick={() => runKvmAction(h, 'mount_virtual_iso')}><HardDrive size={12} /> Mount ISO</button>
                  <button type="button" className="btn btn-sm" onClick={() => runKvmAction(h, 'serial_console')}><Terminal size={12} /> Serial</button>
                </>
              )}
            </div>
          </div>
        ))}
      </div>

      {exportedCfg && (
        <div className="card card-pad" style={{ display: 'flex', flexDirection: 'column', gap: 6 }}>
          <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center' }}>
            <strong className="mono">{exportedCfg.filename}</strong>
            <button type="button" className="btn btn-sm" onClick={() => setExportedCfg(null)}>Close</button>
          </div>
          <pre style={{ margin: 0, padding: 10, borderRadius: 8, background: 'var(--surface-2)', fontSize: 12, overflowX: 'auto' }}>
            {exportedCfg.content}
          </pre>
        </div>
      )}

      {isAdmin && (
        <div className="card card-pad" style={{ display: 'flex', flexDirection: 'column', gap: 10 }}>
          <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', gap: 8, flexWrap: 'wrap' }}>
            <strong style={{ fontSize: 14 }}>Register Remote Desk or Hardware IP-KVM Host</strong>
            <button
              type="button"
              className="btn btn-sm"
              disabled={discovering}
              onClick={async () => {
                setDiscovering(true);
                try {
                  const res = await getJson<{ ok: boolean; tailscale_available?: boolean; peers?: Array<{ name: string; os: string; online: boolean; suggested_endpoint: string }> }>('/api/v3/edge/remote/discover');
                  setDiscoveredPeers(res.peers ?? []);
                  onNotify(res.peers?.length ? `Found ${res.peers.length} Tailscale peer(s) — click one to autofill` : (res.tailscale_available ? 'No online Tailscale peers found' : 'Tailscale CLI not detected on this host; enter address manually'), !res.peers?.length);
                } catch (e) { onNotify(String(e), true); } finally { setDiscovering(false); }
              }}
            >
              {discovering ? 'Scanning Tailnet…' : 'Discover Tailscale Peers'}
            </button>
          </div>
          {discoveredPeers.length > 0 && (
            <div style={{ display: 'flex', gap: 6, flexWrap: 'wrap' }}>
              {discoveredPeers.map((p) => (
                <button key={p.suggested_endpoint} type="button" className="btn btn-sm" onClick={() => { setHostName(p.name); setEndpoint(p.suggested_endpoint); setAdapterKind('tailremote'); setTransport('tailscale_p2p'); }}>
                  {p.online ? '● ' : '○ '}{p.name} ({p.os || 'peer'})
                </button>
              ))}
            </div>
          )}
          <form onSubmit={registerHost} style={{ display: 'grid', gridTemplateColumns: 'repeat(auto-fit, minmax(160px, 1fr))', gap: 8 }}>
            <input className="input" aria-label="Site or venue" placeholder="Site / Venue" value={hostVenue} onChange={(e) => setHostVenue(e.target.value)} required />
            <input className="input" aria-label="Host name" placeholder="Host Name (e.g. Workstation-01)" value={hostName} onChange={(e) => setHostName(e.target.value)} required />
            <select className="select" aria-label="Open-source adapter" value={adapterKind} onChange={(e) => setAdapterKind(e.target.value)}>
              {ov.adapters.map((a) => (<option key={a.slug} value={a.slug}>{a.name}</option>))}
            </select>
            <input className="input mono" aria-label="LAN or Tailscale endpoint" placeholder="machine.ts.net:7443" value={endpoint} onChange={(e) => setEndpoint(e.target.value)} required />
            <button type="submit" className="btn btn-sm btn-primary">Register Host</button>
            <details style={{ gridColumn: '1 / -1', fontSize: 12 }}>
              <summary style={{ cursor: 'pointer', color: 'var(--ink-muted)' }}>Advanced network &amp; notes ({transport})</summary>
              <div style={{ display: 'grid', gridTemplateColumns: '1fr 1fr', gap: 8, marginTop: 6 }}>
                <select className="select" aria-label="Transport overlay" value={transport} onChange={(e) => setTransport(e.target.value)}>
                  <option value="tailscale_p2p">Tailscale P2P</option><option value="wireguard_lan">WireGuard / LAN</option><option value="mgmt_vlan">Mgmt VLAN (OOB)</option>
                </select>
                <input className="input" aria-label="Host notes" placeholder="Notes (optional)" value={notes} onChange={(e) => setNotes(e.target.value)} />
              </div>
            </details>
          </form>
        </div>
      )}

      <div className="card card-pad" style={{ display: 'flex', flexDirection: 'column', gap: 8 }}>
        <strong style={{ fontSize: 14 }}>Remote Session &amp; IP-KVM Audit Ledger ({ov.sessions.length})</strong>
        <div style={{ overflowX: 'auto' }}>
          <table className="table">
            <thead>
              <tr><th>ID</th><th>Host #</th><th>Actor</th><th>Action</th><th>Passkey</th><th>Status</th><th>Action</th></tr>
            </thead>
            <tbody>
              {ov.sessions.map((s) => (
                <tr key={s.id}>
                  <td className="mono">#{s.id}</td>
                  <td className="mono">#{s.host_id}</td>
                  <td>{s.actor_email} ({humanizeEnum(s.actor_role)})</td>
                  <td>{humanizeEnum(s.action_kind)}</td>
                  <td>{s.passkey_verified ? <span className="pill ok">Verified</span> : <span className="pill danger">No</span>}</td>
                  <td>{humanizeEnum(s.status)}</td>
                  <td>
                    {(s.status === 'session_authorized' || s.status === 'active') && (
                      <button type="button" className="btn btn-sm" onClick={() => endSession(s.id)}>End</button>
                    )}
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      </div>
    </div>
  );
}
