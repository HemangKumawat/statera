import { useCallback, useEffect, useRef, useState } from 'react';
import { createPortal } from 'react-dom';
import { AlertTriangle, Check, Copy, Download, Laptop, Lock, QrCode, RefreshCw, Wifi, X } from 'lucide-react';
import { getSyncSnapshot, setStrictSyncLock } from '../sync/syncGuard';
import { getJson, humanizeEnum } from '../api';
import { useEscapeKey } from '../hooks/useEscapeKey';

interface ConnectedPeer {
  peer_id: string;
  user_email: string;
  role: string;
  device_label: string;
  connected_at: string;
}

interface SyncStatusResponse {
  ok: boolean;
  company_id: number;
  user_email: string;
  sync_seq: number;
  ledger_tip_ok: boolean;
  ledger_entries: number;
  connected_peers: ConnectedPeer[];
  connected_peer_count: number;
  origin_url: string;
  lan_urls: string[];
  hostname_urls?: string[];
  passkey_origin_hint?: string;
  lan_qr_svg?: string;
  bind_warning?: string | null;
  pwa_installable: boolean;
  auto_sync_transport: string;
}

function safeSvgDataUri(raw?: string | null): string | null {
  const trimmed = (raw ?? '').trim();
  if (!trimmed || !/^<(?:svg|\?xml)\b/i.test(trimmed)) return null;
  if (/<script\b|on[a-z]+\s*=/i.test(trimmed)) return null;
  return `data:image/svg+xml;charset=utf-8,${encodeURIComponent(trimmed)}`;
}

interface BeforeInstallPromptEvent extends Event {
  prompt: () => Promise<void>;
  userChoice: Promise<{ outcome: 'accepted' | 'dismissed' }>;
}

interface Props {
  open: boolean;
  connected: boolean;
  hideTrigger?: boolean;
  onClose: () => void;
  onOpen: () => void;
  onNotify: (msg: string, isError?: boolean) => void;
}

export function LiveSyncControls({ open, connected, hideTrigger = false, onClose, onOpen, onNotify }: Props) {
  const [status, setStatus] = useState<SyncStatusResponse | null>(null);
  const [statusErr, setStatusErr] = useState<string>('');
  const [copiedUrl, setCopiedUrl] = useState<string>('');
  const [installPrompt, setInstallPrompt] = useState<BeforeInstallPromptEvent | null>(null);
  const [isStandalone, setIsStandalone] = useState(false);
  const [strictLock, setStrictLock] = useState<boolean>(() => getSyncSnapshot().strictLock);
  useEscapeKey(open, onClose);

  const statusReqRef = useRef(0);
  const statusCtrlRef = useRef<AbortController | null>(null);
  const loadStatus = useCallback(async () => {
    const reqId = ++statusReqRef.current;
    statusCtrlRef.current?.abort();
    const ac = new AbortController();
    statusCtrlRef.current = ac;
    try {
      const j = await getJson<SyncStatusResponse>('/api/v3/sync/status', { signal: ac.signal });
      if (ac.signal.aborted || reqId !== statusReqRef.current) return;
      let merged = j;
      if (j.lan_qr_svg === undefined && j.bind_warning === undefined) {
        const info = await getJson<{ lan_qr_svg?: string; bind_warning?: string | null }>(
          '/api/v3/sync/info',
          { signal: ac.signal }
        ).catch(() => null);
        if (ac.signal.aborted || reqId !== statusReqRef.current) return;
        if (info) {
          merged = {
            ...j,
            lan_qr_svg: info.lan_qr_svg ?? j.lan_qr_svg,
            bind_warning: info.bind_warning ?? j.bind_warning,
          };
        }
      }
      setStatus(merged);
      setStatusErr('');
    } catch (e) {
      if (ac.signal.aborted || reqId !== statusReqRef.current || (e instanceof DOMException && e.name === 'AbortError')) return;
      setStatusErr(e instanceof Error ? e.message : 'Unable to reach sync status endpoint');
    }
  }, []);

  useEffect(() => {
    void loadStatus();
    const timer = window.setInterval(() => { void loadStatus(); }, 30_000);
    const onTopic = (e: Event) => {
      if ((e as CustomEvent<string>).detail === 'reconnect') void loadStatus();
    };
    window.addEventListener('statera:live-topic', onTopic);
    return () => {
      statusReqRef.current += 1;
      statusCtrlRef.current?.abort();
      window.clearInterval(timer);
      window.removeEventListener('statera:live-topic', onTopic);
    };
  }, [loadStatus]);

  useEffect(() => {
    if (open) {
      setStrictLock(getSyncSnapshot().strictLock);
      void loadStatus();
    }
  }, [open, loadStatus]);

  useEffect(() => {
    const standalone =
      window.matchMedia?.('(display-mode: standalone)').matches ||
      (window.navigator as Navigator & { standalone?: boolean }).standalone === true;
    setIsStandalone(Boolean(standalone));
    const onPrompt = (e: Event) => {
      e.preventDefault();
      setInstallPrompt(e as BeforeInstallPromptEvent);
    };
    window.addEventListener('beforeinstallprompt', onPrompt);
    return () => window.removeEventListener('beforeinstallprompt', onPrompt);
  }, []);

  const copyUrl = async (url: string) => {
    try {
      await navigator.clipboard.writeText(url);
      setCopiedUrl(url);
      onNotify(`Copied LAN URL: ${url}`);
      window.setTimeout(() => setCopiedUrl(''), 2200);
    } catch {
      onNotify(url);
    }
  };

  const triggerInstall = async () => {
    if (installPrompt) {
      await installPrompt.prompt();
      const choice = await installPrompt.userChoice;
      if (choice.outcome === 'accepted') {
        onNotify('Statera Desktop/Mobile App installed!');
        setInstallPrompt(null);
      }
      return;
    }
    onNotify('Use your browser address bar "Install App" / "Add to Home Screen" icon to pin Statera as a standalone app.');
  };

  const peerCount = Math.max(1, status?.connected_peer_count ?? 1);
  const lanQrDataUri = safeSvgDataUri(status?.lan_qr_svg);

  return (
    <>
      {!hideTrigger && (
      <button
        type="button"
        className="sync-pill"
        onClick={onOpen}
        title="Multi-computer LAN sync & standalone desktop/mobile app install"
        data-testid="live-sync-pill"
      >
        <span className={`sync-dot ${connected ? '' : 'reconnecting'}`} />
        <Wifi size={12} />
        <span>{connected ? `Synced · ${peerCount}` : 'Reconnecting…'}</span>
      </button>
      )}

      {open && createPortal(
        <div className="modal-backdrop" role="dialog" aria-modal="true" aria-label="Multi-Computer LAN Auto-Sync and Native App">
          <button type="button" className="modal-scrim" aria-label="Close dialog" onClick={onClose} tabIndex={-1} />
          <div className="modal-card" style={{ padding: 20 }}>
            <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', marginBottom: 14 }}>
              <div style={{ display: 'flex', alignItems: 'center', gap: 10 }}>
                <Laptop size={18} style={{ color: 'var(--brand)' }} />
                <div>
                  <h3 style={{ margin: 0, fontSize: 16 }}>Multi-Computer LAN Auto-Sync &amp; Native App</h3>
                  <div style={{ fontSize: 12, color: 'var(--ink-muted)' }}>
                    All computers &amp; phones sync live to this single server computer: zero duplicate databases, automatic write lock if disconnected.
                  </div>
                </div>
              </div>
              <button type="button" className="btn btn-icon" onClick={onClose} aria-label="Close sync dialog">
                <X size={16} />
              </button>
            </div>

            <div style={{ display: 'flex', flexDirection: 'column', gap: 14 }}>
              {statusErr && (
                <div role="alert" style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', gap: 10, padding: '8px 12px', borderRadius: 'var(--radius-sm)', background: 'var(--danger-soft)', border: '1px solid var(--danger)', color: 'var(--danger)', fontSize: 12.5 }}>
                  <span>{statusErr}</span>
                  <button type="button" className="btn btn-sm" onClick={() => void loadStatus()}>Retry</button>
                </div>
              )}
              <div className="card card-pad" style={{ background: 'var(--surface-2)', display: 'flex', justifyContent: 'space-between', alignItems: 'center', flexWrap: 'wrap', gap: 10 }}>
                <div>
                  <div style={{ fontWeight: 700, fontSize: 13 }}>
                    {connected ? 'Live Real-Time Sync Active' : 'Reconnecting to Server…'}
                  </div>
                  <div className="mono" style={{ fontSize: 11.5, color: 'var(--ink-muted)' }}>
                    Seq #{status?.sync_seq ?? 0}, {peerCount} device(s) online, audit trail {status?.ledger_tip_ok ? 'verified' : 'checking'} ({status?.ledger_entries ?? 0})
                  </div>
                </div>
                <div style={{ display: 'flex', gap: 8 }}>
                  <button type="button" className="btn btn-sm" onClick={() => void loadStatus()}>
                    <RefreshCw size={12} /> Refresh
                  </button>
                  {!isStandalone && (
                    <button type="button" className="btn btn-sm btn-primary" onClick={() => void triggerInstall()}>
                      <Download size={12} /> Install Desktop App
                    </button>
                  )}
                </div>
              </div>

              {status?.bind_warning && (
                <div role="status" className="consequence-strip warn" data-testid="sync-bind-warning">
                  <AlertTriangle size={15} style={{ color: 'var(--warn)', flexShrink: 0 }} />
                  <span>{status.bind_warning}</span>
                </div>
              )}

              <div>
                <div style={{ fontSize: 12, fontWeight: 700, marginBottom: 6 }}>
                  Open on another computer, tablet, or team device (same LAN / Tailscale)
                </div>
                <div style={{ display: 'flex', gap: 14, alignItems: 'flex-start', flexWrap: 'wrap' }}>
                  <div style={{ display: 'flex', flexDirection: 'column', gap: 6, flex: '1 1 260px', minWidth: 0 }}>
                    {Array.from(new Set([status?.origin_url, ...(status?.hostname_urls ?? []), ...(status?.lan_urls ?? [])].filter(Boolean) as string[])).map((url) => (
                      <div
                        key={url}
                        style={{
                          display: 'flex',
                          alignItems: 'center',
                          justifyContent: 'space-between',
                          gap: 8,
                          padding: '8px 10px',
                          border: '1px solid var(--border)',
                          borderRadius: 'var(--radius-sm)',
                          background: 'var(--surface)',
                        }}
                      >
                        <code className="mono" style={{ overflow: 'hidden', textOverflow: 'ellipsis' }}>{url}</code>
                        <button type="button" className="btn btn-sm" onClick={() => void copyUrl(url)}>
                          {copiedUrl === url ? <Check size={12} /> : <Copy size={12} />}
                          {copiedUrl === url ? 'Copied' : 'Copy'}
                        </button>
                      </div>
                    ))}
                  </div>
                  {lanQrDataUri && (
                    <div
                      style={{
                        display: 'flex',
                        flexDirection: 'column',
                        alignItems: 'center',
                        gap: 6,
                        padding: 10,
                        borderRadius: 'var(--radius-sm)',
                        border: '1px solid var(--border)',
                        background: '#ffffff',
                        color: '#1b1a17',
                        flexShrink: 0,
                      }}
                      data-testid="sync-lan-qr"
                    >
                      <img
                        src={lanQrDataUri}
                        alt="Scan QR code to open Statera on phone or tablet"
                        style={{ width: 136, height: 136, display: 'block' }}
                      />
                      <span style={{ display: 'inline-flex', alignItems: 'center', gap: 4, fontSize: 11, fontWeight: 700 }}>
                        <QrCode size={11} /> Scan on Phone / Tablet
                      </span>
                    </div>
                  )}
                </div>
                {status?.passkey_origin_hint && (
                  <div style={{ fontSize: 11.5, color: 'var(--ink-muted)', marginTop: 6, lineHeight: 1.45 }}>
                    {status.passkey_origin_hint}
                  </div>
                )}
              </div>

              <label
                style={{
                  display: 'flex',
                  alignItems: 'flex-start',
                  gap: 10,
                  padding: '10px 12px',
                  borderRadius: 'var(--radius-sm)',
                  border: '1px solid var(--border)',
                  background: 'var(--surface-2)',
                  cursor: 'pointer',
                  fontSize: 12.5,
                }}
              >
                <input
                  type="checkbox"
                  checked={strictLock}
                  onChange={(e) => {
                    const next = e.target.checked;
                    setStrictLock(next);
                    setStrictSyncLock(next);
                    onNotify(
                      next
                        ? 'Strict Lock enabled: full-screen lock if server disconnects'
                        : 'Read-Only Safe Mode active: edits blocked, screen stays readable if server disconnects'
                    );
                  }}
                  style={{ marginTop: 2 }}
                  data-testid="strict-lock-checkbox"
                />
                <span>
                  <strong>
                    <Lock size={12} style={{ marginInlineEnd: 4, verticalAlign: '-1px' }} />
                    Strict Full-Screen Lock on Disconnect (accounting/cashier terminals)
                  </strong>
                  <div style={{ fontSize: 11.5, color: 'var(--ink-muted)', marginTop: 2 }}>
                    Default is Read-Only Safe Mode (blocks all edits while letting staff read bookings/tables). Turn this ON to block reading stale screens too.
                  </div>
                </span>
              </label>

              <div>
                <div style={{ fontSize: 12, fontWeight: 700, marginBottom: 6 }}>
                  Connected Computers &amp; Devices (RAM-only presence · 0 SSD wear)
                </div>
                {(status?.connected_peers?.length ?? 0) === 0 ? (
                  <div style={{ fontSize: 12.5, color: 'var(--ink-muted)' }}>This browser/app session is active.</div>
                ) : (
                  <div style={{ display: 'flex', flexDirection: 'column', gap: 6 }}>
                    {(status?.connected_peers ?? []).map((p) => (
                      <div
                        key={p.peer_id}
                        style={{
                          display: 'flex',
                          justifyContent: 'space-between',
                          alignItems: 'center',
                          padding: '6px 10px',
                          borderRadius: 'var(--radius-sm)',
                          background: 'var(--surface-2)',
                          fontSize: 12,
                        }}
                      >
                        <div>
                          <strong>{p.user_email}</strong> <span className="badge">{humanizeEnum(p.role)}</span>
                        </div>
                        <span className="mono" style={{ fontSize: 11, color: 'var(--ink-muted)' }}>
                          connected {new Date(p.connected_at).toLocaleTimeString()}
                        </span>
                      </div>
                    ))}
                  </div>
                )}
              </div>
            </div>
          </div>
        </div>,
        document.body
      )}
    </>
  );
}
