import { useState } from 'react';
import { CheckCircle2, ChevronDown, ChevronRight, ExternalLink, KeyRound, ShieldCheck } from 'lucide-react';
import { postJson, getJson } from '../api';

export interface OAuthProvidersInfo {
  redirect_uri?: string;
  gmail?: { configured: boolean; source: string };
  m365?: { configured: boolean; source: string; tenant?: string };
}

interface Props {
  provider: 'gmail' | 'm365';
  liveSend: boolean;
  connectedEmail: string;
  isConnectedOAuth: boolean;
  info?: OAuthProvidersInfo;
  onAppSaved: () => void;
  onNotify: (msg: string, isError?: boolean) => void;
}

export function MailboxOAuthSection({
  provider, liveSend, connectedEmail, isConnectedOAuth, info, onAppSaved, onNotify,
}: Props) {
  const isGoogle = provider === 'gmail';
  const label = isGoogle ? 'Google' : 'Microsoft';
  const configured = isGoogle ? Boolean(info?.gmail?.configured) : Boolean(info?.m365?.configured);
  const [setupOpen, setSetupOpen] = useState(false);
  const [clientId, setClientId] = useState('');
  const [clientSecret, setClientSecret] = useState('');
  const [tenant, setTenant] = useState(info?.m365?.tenant || 'common');
  const [busy, setBusy] = useState(false);

  const startOAuth = async () => {
    setBusy(true);
    try {
      const res = await getJson<{ ok: boolean; authorize_url?: string }>(
        `/api/v3/transports/email/oauth/start?provider=${provider}&live_send=${liveSend ? 'true' : 'false'}`
      );
      if (res.authorize_url) {
        window.location.assign(res.authorize_url);
      } else {
        onNotify(`Could not start ${label} sign-in`, true);
      }
    } catch (err) {
      onNotify(err instanceof Error ? err.message : String(err), true);
    } finally {
      setBusy(false);
    }
  };

  const saveApp = async () => {
    if (!clientId.trim()) return;
    setBusy(true);
    try {
      await postJson('/api/v3/transports/email/oauth/app', {
        provider,
        client_id: clientId.trim(),
        client_secret: clientSecret.trim(),
        tenant: isGoogle ? '' : tenant.trim(),
      });
      setClientId('');
      setClientSecret('');
      setSetupOpen(false);
      onNotify(`${label} OAuth app saved in local encrypted vault — click Sign in with ${label} to connect.`);
      onAppSaved();
    } catch (err) {
      onNotify(err instanceof Error ? err.message : String(err), true);
    } finally {
      setBusy(false);
    }
  };

  return (
    <div style={{ display: 'flex', flexDirection: 'column', gap: 10, padding: 12, borderRadius: 'var(--radius-md)', background: 'var(--surface-2)', border: '1px solid var(--border)' }} data-testid={`mail-oauth-card-${provider}`}>
      {isConnectedOAuth && (
        <div className="consequence-strip live" style={{ margin: 0 }}>
          <CheckCircle2 size={15} style={{ flexShrink: 0 }} />
          <span>Connected via {label} OAuth2 ({connectedEmail || 'active mailbox'}) — tokens refresh automatically.</span>
        </div>
      )}

      <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', gap: 10, flexWrap: 'wrap' }}>
        <div style={{ fontSize: 12.5, color: 'var(--ink-muted)', flex: '1 1 220px' }}>
          {isGoogle
            ? 'One-click Google sign-in (XOAUTH2) — no IMAP/SMTP servers or ports needed.'
            : 'Microsoft 365 requires OAuth2 sign-in (Microsoft retired IMAP passwords).'}
        </div>
        {configured ? (
          <button type="button" className="btn btn-primary" disabled={busy} onClick={() => void startOAuth()} data-testid={`mail-oauth-signin-${provider}`}>
            <ExternalLink size={14} /> {busy ? 'Opening…' : `Sign in with ${label}`}
          </button>
        ) : (
          <button type="button" className="btn btn-primary" onClick={() => setSetupOpen((v) => !v)} data-testid={`mail-oauth-configure-${provider}`}>
            <KeyRound size={14} /> Set up {label} Sign-in (1-time)
          </button>
        )}
      </div>

      {configured && (
        <button type="button" className="btn btn-sm" style={{ alignSelf: 'flex-start' }} onClick={() => setSetupOpen((v) => !v)}>
          {setupOpen ? <ChevronDown size={13} /> : <ChevronRight size={13} />} Update {label} OAuth App ID
        </button>
      )}

      {setupOpen && (
        <div style={{ display: 'flex', flexDirection: 'column', gap: 8, paddingTop: 8, borderTop: '1px solid var(--border)' }}>
          <div style={{ fontSize: 11.5, color: 'var(--ink-muted)' }}>
            Register a free {isGoogle ? 'Google Cloud OAuth' : 'Microsoft Entra ID'} app and add this redirect URI:
            <div className="mono" style={{ marginTop: 4, padding: '5px 8px', borderRadius: 6, background: 'var(--surface)', border: '1px solid var(--border)', fontSize: 11, userSelect: 'all', wordBreak: 'break-all' }}>
              {info?.redirect_uri || '/api/v3/transports/email/oauth/callback'}
            </div>
          </div>
          <div style={{ display: 'grid', gridTemplateColumns: isGoogle ? '1fr 1fr' : '1.4fr 0.8fr', gap: 8 }}>
            <div>
              <label className="field-label" htmlFor={`oauth-cid-${provider}`}>Client ID</label>
              <input id={`oauth-cid-${provider}`} className="input mono" placeholder={isGoogle ? '123456.apps.googleusercontent.com' : 'Application (client) ID UUID'} value={clientId} onChange={(e) => setClientId(e.target.value)} />
            </div>
            {isGoogle ? (
              <div>
                <label className="field-label" htmlFor={`oauth-sec-${provider}`}>Client Secret</label>
                <input id={`oauth-sec-${provider}`} className="input mono" type="password" placeholder="GOCSPX-..." value={clientSecret} onChange={(e) => setClientSecret(e.target.value)} />
              </div>
            ) : (
              <div>
                <label className="field-label" htmlFor={`oauth-ten-${provider}`}>Tenant (optional)</label>
                <input id={`oauth-ten-${provider}`} className="input mono" placeholder="common" value={tenant} onChange={(e) => setTenant(e.target.value)} />
              </div>
            )}
          </div>
          {!isGoogle && (
            <div>
              <label className="field-label" htmlFor={`oauth-sec-${provider}`}>Client Secret (optional for PKCE public apps)</label>
              <input id={`oauth-sec-${provider}`} className="input mono" type="password" placeholder="Optional for confidential web apps" value={clientSecret} onChange={(e) => setClientSecret(e.target.value)} />
            </div>
          )}
          <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', gap: 8 }}>
            <span style={{ fontSize: 11, color: 'var(--ink-muted)', display: 'inline-flex', alignItems: 'center', gap: 4 }}>
              <ShieldCheck size={12} /> Stored only in local owner vault
            </span>
            <button type="button" className="btn btn-sm btn-primary" disabled={busy || !clientId.trim() || (isGoogle && !clientSecret.trim())} onClick={() => void saveApp()}>
              Save {label} App
            </button>
          </div>
        </div>
      )}
    </div>
  );
}
