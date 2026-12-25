import { useEffect, useRef, useState } from 'react';
import { createPortal } from 'react-dom';
import { AlertCircle, CheckCircle2, ChevronDown, ChevronRight, Lock, Mail, RefreshCw, ShieldCheck, Wifi, X } from 'lucide-react';
import { getJson, postJson } from '../api';
import { MailboxOAuthSection, type OAuthProvidersInfo } from './MailboxOAuthSection';

interface Props {
  open: boolean;
  onClose: () => void;
  onRefresh: () => Promise<void>;
  onNotify: (msg: string, isError?: boolean) => void;
}

interface PresetSpec {
  id: string;
  label: string;
  imapHost: string;
  imapPort: number;
  smtpHost: string;
  smtpPort: number;
  tip: string;
}

const PRESETS: PresetSpec[] = [
  { id: 'ionos', label: 'IONOS', imapHost: 'imap.ionos.de', imapPort: 993, smtpHost: 'smtp.ionos.de', smtpPort: 587, tip: 'Enter your IONOS email and password — server settings are handled automatically.' },
  { id: 'gmail', label: 'Gmail', imapHost: 'imap.gmail.com', imapPort: 993, smtpHost: 'smtp.gmail.com', smtpPort: 587, tip: 'Sign in with Google OAuth2 (recommended), or use a 16-character App Password for personal Gmail.' },
  { id: 'strato', label: 'Strato', imapHost: 'imap.strato.de', imapPort: 993, smtpHost: 'smtp.strato.de', smtpPort: 587, tip: 'Enter your Strato email and password — IMAP/SMTP servers are preconfigured.' },
  { id: 'allinkl', label: 'All-Inkl', imapHost: 'kasserver.com', imapPort: 993, smtpHost: 'kasserver.com', smtpPort: 587, tip: 'Enter your All-Inkl credentials and set your w0xxxx.kasserver.com host under Advanced if needed.' },
  { id: 'm365', label: 'Microsoft 365', imapHost: 'outlook.office365.com', imapPort: 993, smtpHost: 'smtp.office365.com', smtpPort: 587, tip: 'Sign in with Microsoft OAuth2 — no server ports or app passwords needed.' },
  { id: 'custom', label: 'Custom IMAP', imapHost: '', imapPort: 993, smtpHost: '', smtpPort: 587, tip: 'Works with Posteo, mailbox.org, Fastmail, or self-hosted Dovecot.' },
];

interface MailStatusResp {
  ok: boolean;
  configured?: boolean;
  provider_preset?: string;
  email_address?: string;
  username?: string;
  imap_host?: string;
  imap_port?: number;
  imap_tls?: boolean;
  smtp_host?: string;
  smtp_port?: number;
  smtp_tls_mode?: string;
  live_send?: boolean;
  auto_sync?: boolean;
  backfill_days?: number;
  has_password?: boolean;
  auth_mode?: 'password' | 'xoauth2';
  oauth_providers?: OAuthProvidersInfo;
}

interface TestResp {
  ok: boolean;
  error?: string | null;
  imap?: { ok: boolean; detail?: string; error?: string };
  smtp?: { ok?: boolean; skipped?: boolean; detail?: string; error?: string };
}

function inferSmtpTlsMode(port: number, current: string): string {
  if (port === 465) return 'implicit';
  if (port === 25) return 'none';
  if (port === 587) return 'starttls';
  return current || 'starttls';
}

export function MailboxSetupModal({ open, onClose, onRefresh, onNotify }: Props) {
  const [preset, setPreset] = useState<string>('ionos');
  const [emailAddress, setEmailAddress] = useState('');
  const [username, setUsername] = useState('');
  const [password, setPassword] = useState('');
  const [hasSavedPassword, setHasSavedPassword] = useState(false);
  const [imapHost, setImapHost] = useState('imap.ionos.de');
  const [imapPort, setImapPort] = useState(993);
  const [imapTls, setImapTls] = useState(true);
  const [smtpHost, setSmtpHost] = useState('smtp.ionos.de');
  const [smtpPort, setSmtpPort] = useState(587);
  const [smtpTlsMode, setSmtpTlsMode] = useState('starttls');
  const [liveSend, setLiveSend] = useState(false);
  const [autoSync, setAutoSync] = useState(true);
  const [backfillDays, setBackfillDays] = useState(30);
  const [testing, setTesting] = useState(false);
  const [saving, setSaving] = useState(false);
  const [loading, setLoading] = useState(false);
  const [testResult, setTestResult] = useState<TestResp | null>(null);
  const [testError, setTestError] = useState('');
  const [loadErr, setLoadErr] = useState('');
  const [loadSeq, setLoadSeq] = useState(0);
  const [authMode, setAuthMode] = useState<'password' | 'xoauth2'>('password');
  const [oauthProviders, setOauthProviders] = useState<OAuthProvidersInfo | undefined>(undefined);
  const [showAdvanced, setShowAdvanced] = useState(false);
  const [showGmailAppPw, setShowGmailAppPw] = useState(false);
  const userPickedPresetRef = useRef(false);

  useEffect(() => {
    if (!open) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key === 'Escape') onClose();
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [open, onClose]);

  useEffect(() => {
    if (!open) return;
    userPickedPresetRef.current = false;
    const ac = new AbortController();
    setLoading(true);
    setLoadErr('');
    setTestResult(null);
    setTestError('');
    setPassword('');
    setPreset('ionos');
    setEmailAddress('');
    setUsername('');
    setHasSavedPassword(false);
    setImapHost('imap.ionos.de');
    setImapPort(993);
    setImapTls(true);
    setSmtpHost('smtp.ionos.de');
    setSmtpPort(587);
    setSmtpTlsMode('starttls');
    setLiveSend(false);
    setAutoSync(true);
    setBackfillDays(30);
    getJson<MailStatusResp>('/api/v3/transports/email/status', { signal: ac.signal })
      .then((res) => {
        if (ac.signal.aborted || !res.ok) return;
        setHasSavedPassword(Boolean(res.has_password));
        setAuthMode(res.auth_mode === 'xoauth2' ? 'xoauth2' : 'password');
        setOauthProviders(res.oauth_providers);
        if (!userPickedPresetRef.current) {
          setPreset(res.provider_preset || 'ionos');
          setEmailAddress(res.email_address ?? '');
          setUsername(res.username ?? '');
          setImapHost(res.configured ? (res.imap_host ?? '') : (res.imap_host || 'imap.ionos.de'));
          setImapPort(res.imap_port || 993);
          setImapTls(typeof res.imap_tls === 'boolean' ? res.imap_tls : true);
          setSmtpHost(res.configured ? (res.smtp_host ?? '') : (res.smtp_host || 'smtp.ionos.de'));
          setSmtpPort(res.smtp_port || 587);
          setSmtpTlsMode(res.smtp_tls_mode || 'starttls');
          setLiveSend(Boolean(res.live_send));
          setAutoSync(typeof res.auto_sync === 'boolean' ? res.auto_sync : true);
          setBackfillDays(res.backfill_days || 30);
          setShowAdvanced((res.provider_preset || 'ionos') === 'custom' || (res.provider_preset || '') === 'allinkl');
          setShowGmailAppPw((res.provider_preset || '') === 'gmail' && res.auth_mode !== 'xoauth2' && Boolean(res.configured));
        }
      })
      .catch((e) => {
        if (ac.signal.aborted || (e instanceof DOMException && e.name === 'AbortError')) return;
        setLoadErr(e instanceof Error ? e.message : 'Failed to load current mailbox configuration');
      })
      .finally(() => {
        if (!ac.signal.aborted) setLoading(false);
      });
    return () => ac.abort();
  }, [open, loadSeq]);

  if (!open) return null;

  const activePreset = PRESETS.find((p) => p.id === preset) ?? PRESETS[0];

  const selectPreset = (p: PresetSpec) => {
    userPickedPresetRef.current = true;
    setPreset(p.id);
    if (p.imapHost) setImapHost(p.imapHost);
    setImapPort(p.imapPort);
    setImapTls(p.imapPort !== 143);
    if (p.smtpHost) setSmtpHost(p.smtpHost);
    setSmtpPort(p.smtpPort);
    setSmtpTlsMode(inferSmtpTlsMode(p.smtpPort, 'starttls'));
    setTestResult(null);
    setTestError('');
    setShowAdvanced(p.id === 'custom' || p.id === 'allinkl');
    setShowGmailAppPw(false);
  };

  const payload = () => {
    const ip = Number(imapPort) || 993;
    const sp = Number(smtpPort) || 587;
    return {
      provider_preset: preset,
      email_address: emailAddress.trim(),
      username: username.trim() || emailAddress.trim(),
      password: password || undefined,
      imap_host: imapHost.trim(),
      imap_port: ip,
      imap_tls: imapTls,
      smtp_host: smtpHost.trim(),
      smtp_port: sp,
      smtp_tls_mode: inferSmtpTlsMode(sp, smtpTlsMode),
      live_send: liveSend,
      auto_sync: autoSync,
      backfill_days: backfillDays,
    };
  };

  const handleTest = async () => {
    setTesting(true);
    setTestError('');
    setTestResult(null);
    try {
      const body = await postJson<TestResp>('/api/v3/transports/email/test', payload());
      setTestResult(body);
    } catch (err) {
      setTestError(err instanceof Error ? err.message : String(err));
    } finally {
      setTesting(false);
    }
  };

  const handleSaveAndSync = async (e: React.FormEvent) => {
    e.preventDefault();
    if (loading || loadErr || !emailAddress.trim() || !imapHost.trim()) return;
    setSaving(true);
    try {
      await postJson('/api/v3/transports/email/setup', payload());
      try {
        const sync = await postJson<{ imported?: number; attachments_archived?: number }>(
          '/api/v3/transports/imap/sync',
          { backfill_days: backfillDays }
        );
        onNotify(
          `Mailbox connected — synced ${sync.imported ?? 0} emails & ${sync.attachments_archived ?? 0} attachments`
        );
      } catch (syncErr) {
        onNotify(`Mailbox saved, initial sync paused: ${syncErr instanceof Error ? syncErr.message : String(syncErr)}`, true);
      }
      await onRefresh();
      onClose();
    } catch (err) {
      onNotify(err instanceof Error ? err.message : String(err), true);
    } finally {
      setSaving(false);
    }
  };

  const smtpSummary = testResult?.smtp?.skipped
    ? 'SMTP skipped (not configured)'
    : testResult?.smtp?.ok
      ? testResult.smtp.detail || 'Ready'
      : testResult?.smtp?.error || 'Failed';

  return createPortal(
    <div className="modal-backdrop" role="dialog" aria-modal="true" aria-label="Connect Mailbox">
      <button type="button" className="modal-scrim" aria-label="Close dialog" onClick={onClose} tabIndex={-1} />
      <div className="modal-card organic-sheet" style={{ maxWidth: 560 }} data-testid="mailbox-setup-modal">
        <div className="card-head">
          <div style={{ display: 'flex', alignItems: 'center', gap: 9 }}>
            <Mail size={18} style={{ color: 'var(--brand)' }} />
            <div>
              <h3 className="card-title">Connect Business Mailbox</h3>
              <div style={{ fontSize: 11.5, color: 'var(--ink-muted)' }}>
                Pulls guest emails into Inbox and auto-files PDF invoices into Documents
              </div>
            </div>
          </div>
          <button type="button" className="btn btn-icon" onClick={onClose} aria-label="Close mailbox setup">
            <X size={16} />
          </button>
        </div>

        <form onSubmit={(e) => void handleSaveAndSync(e)} className="card-pad" style={{ display: 'flex', flexDirection: 'column', gap: 14 }}>
          <div>
            <div className="field-label">Email provider</div>
            <div style={{ display: 'flex', gap: 6, flexWrap: 'wrap' }}>
              {PRESETS.map((p) => (
                <button
                  key={p.id}
                  type="button"
                  translate="no"
                  aria-pressed={preset === p.id}
                  data-testid={`mail-preset-${p.id}`}
                  className={`btn btn-sm ${preset === p.id ? 'btn-primary' : ''}`}
                  onClick={() => selectPreset(p)}
                >
                  {p.label}
                </button>
              ))}
            </div>
            <div style={{ fontSize: 11.5, color: 'var(--ink-muted)', marginTop: 6 }}>{activePreset.tip}</div>
          </div>

          {(preset === 'gmail' || preset === 'm365') && (
            <MailboxOAuthSection
              provider={preset}
              liveSend={liveSend}
              connectedEmail={emailAddress}
              isConnectedOAuth={authMode === 'xoauth2'}
              info={oauthProviders}
              onAppSaved={() => setLoadSeq((n) => n + 1)}
              onNotify={onNotify}
            />
          )}

          {preset === 'gmail' && (
            <button
              type="button"
              className="btn btn-sm"
              style={{ alignSelf: 'flex-start' }}
              onClick={() => setShowGmailAppPw((v) => !v)}
              data-testid="mail-gmail-app-pw-toggle"
            >
              {showGmailAppPw ? <ChevronDown size={13} /> : <ChevronRight size={13} />}
              Or use a 16-character Google App Password (personal Gmail)
            </button>
          )}

          {(preset !== 'm365' && (preset !== 'gmail' || showGmailAppPw)) && (
            <div style={{ display: 'grid', gridTemplateColumns: '1fr 1fr', gap: 10 }}>
              <div>
                <label className="field-label" htmlFor="mb-email">Email address</label>
                <input
                  id="mb-email"
                  className="input"
                  type="email"
                  required
                  placeholder={preset === 'gmail' ? 'you@gmail.com' : 'info@your-venue.de'}
                  value={emailAddress}
                  onChange={(e) => setEmailAddress(e.target.value)}
                />
              </div>
              <div>
                <label className="field-label" htmlFor="mb-pass">{preset === 'gmail' ? '16-char Google App Password' : 'Mailbox Password'}</label>
                <input
                  id="mb-pass"
                  className="input"
                  type="password"
                  autoComplete="new-password"
                  placeholder={hasSavedPassword ? 'Saved in encrypted vault (enter to change)' : 'Sealed in encrypted vault'}
                  value={password}
                  onChange={(e) => setPassword(e.target.value)}
                />
              </div>
            </div>
          )}

          {preset !== 'custom' && (
            <button
              type="button"
              className="btn btn-sm"
              style={{ alignSelf: 'flex-start' }}
              onClick={() => setShowAdvanced((v) => !v)}
              data-testid="mail-advanced-toggle"
            >
              {showAdvanced ? <ChevronDown size={13} /> : <ChevronRight size={13} />}
              Advanced server settings ({imapHost || 'custom'}:{imapPort})
            </button>
          )}

          {(showAdvanced || preset === 'custom') && (
            <>
              <div style={{ display: 'grid', gridTemplateColumns: '1.3fr 0.7fr 1.3fr 0.7fr', gap: 8 }}>
                <div>
                  <label className="field-label" htmlFor="mb-ih">IMAP Server</label>
                  <input id="mb-ih" className="input" value={imapHost} onChange={(e) => setImapHost(e.target.value)} required />
                </div>
                <div>
                  <label className="field-label" htmlFor="mb-ip">Port</label>
                  <input
                    id="mb-ip"
                    className="input num"
                    type="number"
                    value={imapPort}
                    onChange={(e) => {
                      const p = Number(e.target.value);
                      setImapPort(p);
                      if (p === 993) setImapTls(true);
                      if (p === 143) setImapTls(false);
                    }}
                  />
                </div>
                <div>
                  <label className="field-label" htmlFor="mb-sh">SMTP Server</label>
                  <input id="mb-sh" className="input" value={smtpHost} onChange={(e) => setSmtpHost(e.target.value)} />
                </div>
                <div>
                  <label className="field-label" htmlFor="mb-sp">Port</label>
                  <input
                    id="mb-sp"
                    className="input num"
                    type="number"
                    value={smtpPort}
                    onChange={(e) => {
                      const p = Number(e.target.value);
                      setSmtpPort(p);
                      setSmtpTlsMode(inferSmtpTlsMode(p, smtpTlsMode));
                    }}
                  />
                </div>
              </div>

              <div style={{ display: 'grid', gridTemplateColumns: '1fr 1fr', gap: 10 }}>
                <div>
                  <label className="field-label" htmlFor="mb-user">Login username (optional if same)</label>
                  <input id="mb-user" className="input" placeholder={emailAddress || 'Same as email'} value={username} onChange={(e) => setUsername(e.target.value)} />
                </div>
                <div>
                  <label className="field-label" htmlFor="mb-days">Initial history to sync</label>
                  <select id="mb-days" className="select" value={backfillDays} onChange={(e) => setBackfillDays(Number(e.target.value))}>
                    <option value={7}>Last 7 days</option>
                    <option value={30}>Last 30 days (recommended)</option>
                    <option value={90}>Last 90 days</option>
                    <option value={180}>Last 180 days</option>
                  </select>
                </div>
              </div>
            </>
          )}

          <div style={{ display: 'flex', flexDirection: 'column', gap: 8, padding: 12, borderRadius: 'var(--radius-md)', background: 'var(--surface-2)', border: '1px solid var(--border)' }}>
            <label style={{ display: 'flex', alignItems: 'center', gap: 8, cursor: 'pointer', fontSize: 13, fontWeight: 600 }}>
              <input type="checkbox" checked={autoSync} onChange={(e) => setAutoSync(e.target.checked)} />
              <span>Keep syncing new emails &amp; PDF attachments automatically in the background</span>
            </label>
            <label style={{ display: 'flex', alignItems: 'center', gap: 8, cursor: 'pointer', fontSize: 13, fontWeight: 600 }}>
              <input
                type="checkbox"
                data-testid="mail-live-send-toggle"
                checked={liveSend}
                onChange={(e) => setLiveSend(e.target.checked)}
              />
              <span>Allow sending emails externally from Inbox</span>
            </label>
            <div className={`consequence-strip ${liveSend ? 'warn' : 'draft'}`} data-testid="mail-mode-consequence">
              <ShieldCheck size={15} style={{ flexShrink: 0, color: liveSend ? 'var(--warn)' : 'var(--draft)' }} />
              <span>
                {liveSend
                  ? `Live Send Active — clicking Send in Inbox will deliver real emails from ${emailAddress || 'this mailbox'}.`
                  : 'Safe Read & Draft Mode — incoming mail & PDF invoices sync automatically; replies stay saved locally and nothing leaves your server.'}
              </span>
            </div>
          </div>

          {loadErr && (
            <div role="alert" className="consequence-strip blocked" style={{ justifyContent: 'space-between' }}>
              <span>Could not load saved mailbox settings: {loadErr}</span>
              <button type="button" className="btn btn-sm" onClick={() => setLoadSeq((n) => n + 1)}>Retry</button>
            </div>
          )}
          {testError && (
            <div role="alert" className="consequence-strip blocked">{testError}</div>
          )}
          {testResult && (
            <div role={testResult.ok ? 'status' : 'alert'} className={`consequence-strip ${testResult.ok ? 'live' : 'blocked'}`} data-testid="mail-test-result">
              {testResult.ok ? <CheckCircle2 size={15} style={{ flexShrink: 0 }} /> : <AlertCircle size={15} style={{ flexShrink: 0 }} />}
              <span>
                IMAP: {testResult.imap?.ok ? (testResult.imap.detail || 'Connected') : (testResult.imap?.error || 'Failed')}
                {testResult.smtp ? ` · ${smtpSummary}` : ''}
              </span>
            </div>
          )}

          <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', gap: 8, flexWrap: 'wrap', paddingTop: 4 }}>
            <span style={{ display: 'inline-flex', alignItems: 'center', gap: 5, fontSize: 11.5, color: 'var(--ink-muted)' }}>
              <Lock size={12} /> Password stored in local owner-only encrypted vault
            </span>
            <div style={{ display: 'flex', gap: 8 }}>
              <button type="button" className="btn" disabled={testing || !imapHost.trim()} onClick={() => void handleTest()} data-testid="mail-test-btn">
                <Wifi size={14} /> {testing ? 'Testing…' : 'Test Connection'}
              </button>
              <button type="submit" className={`btn ${liveSend ? 'btn-primary' : 'btn-draft'}`} disabled={saving || loading || Boolean(loadErr) || !emailAddress.trim()} data-testid="mail-save-btn">
                <RefreshCw size={14} /> {saving ? 'Connecting…' : 'Save & Sync Now'}
              </button>
            </div>
          </div>
        </form>
      </div>
    </div>,
    document.body
  );
}
