import { useEffect, useState } from 'react';
import { Fingerprint, KeyRound, QrCode, ShieldCheck, UserCheck, Users } from 'lucide-react';
import type { AuthSession, RoleKey } from '../types';
import {
  type AuthPolicyResponse,
  browserSupportsWebAuthn,
  fetchAuthPolicy,
  signInWithPasskey,
  signInWithPassword,
  signInWithSandboxPasskey,
} from '../webauthn';

interface Props {
  onSignedIn: (session: AuthSession, fiscalMode: string) => void;
}

const ROLE_META: Record<RoleKey, { badge: string; scope: string; tone: string }> = {
  owner: { badge: 'Owner', scope: 'Full ERP, Legal Entities, Passkey Policy & SEPA', tone: 'badge-brand' },
  manager: { badge: 'Manager', scope: 'Operations, CRM, Zenchef Shifts, POS & Staff Invites', tone: 'badge-info' },
  waiter_pos: { badge: 'Waiter POS', scope: 'Tables, Orders, Split-Bill Checkout, Vouchers & KDS (No Ledger/CRM)', tone: 'badge-ok' },
  order_taker: { badge: 'Order Taker', scope: 'Mobile Seat-Tagged Ordering & Fire to Kitchen (No Checkout/Void)', tone: 'badge-warn' },
  kitchen_kds: { badge: 'Kitchen KDS', scope: 'Kitchen Pass Display & Auto-86 Sold-Out Lock Only', tone: 'badge-warn' },
  host_desk: { badge: 'Host Desk', scope: 'Zenchef Reservations, Waitlist & Floor Seating Only', tone: 'badge-info' },
  cleaner: { badge: 'Cleaner / Sweeper', scope: 'Room Turnaround Checklists & Hazard Reports Only (Zero POS/PII)', tone: 'badge-neutral' },
  technician: { badge: 'Technician', scope: 'Maintenance Orders & Opt-In Scoped Outage Diagnostics Only', tone: 'badge-info' },
  lab_technician: { badge: 'Lab Tech', scope: 'GefStoffV Chemicals, Cryo Freezers & Lab Safety Checks Only', tone: 'badge-info' },
  temp_worker: { badge: 'Temp / Contractor', scope: 'Auto-Expiring Time-Bounded Access Lease (Fail-Closed)', tone: 'badge-warn' },
  tax_advisor: { badge: 'Steuerberater', scope: 'Read-Only GoBD Ledger, Trial Balance & DATEV Exports', tone: 'badge-neutral' },
  betriebspruefer: { badge: 'GoBD Z1', scope: 'Isolated Tax Auditor Read-Only Ledger', tone: 'badge-neutral' },
  ai_agent: { badge: 'AI Agent', scope: 'Bounded Agent Capabilities', tone: 'badge-neutral' },
};

export function LoginGate({ onSignedIn }: Props) {
  const [policy, setPolicy] = useState<AuthPolicyResponse | null>(null);
  const [emailHint, setEmailHint] = useState('');
  const [password, setPassword] = useState('');
  const [inviteCode, setInviteCode] = useState('');
  const [showInvite, setShowInvite] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState('');
  const [serverOffline, setServerOffline] = useState(false);
  const secureCtx = browserSupportsWebAuthn();
  const ssoErrCode = typeof window !== 'undefined' ? new URLSearchParams(window.location.search).get('sso_error') : null;
  const ssoErrText = ssoErrCode
    ? (({
        wrong_domain: 'Please sign in using your organization Google Workspace account.',
        email_unverified: 'Your Google account email must be verified to enter.',
        access_denied: 'Google sign-in was cancelled. Click below to try again.',
        invalid_state: 'Sign-in session timed out. Click below to start fresh.',
      } as Record<string, string>)[ssoErrCode] ?? `Sign-in could not complete (${ssoErrCode}). Please try again.`)
    : '';

  const loadPolicy = () => {
    setServerOffline(false);
    void fetchAuthPolicy()
      .then((p) => { setPolicy(p); setServerOffline(false); })
      .catch(() => { setPolicy(null); setServerOffline(true); });
  };

  useEffect(() => {
    loadPolicy();
  }, []);

  const handlePasskeySignIn = async (e: React.FormEvent) => {
    e.preventDefault();
    setBusy(true);
    setError('');
    try {
      const { session, fiscal_mode } = await signInWithPasskey(emailHint || undefined);
      onSignedIn(session, fiscal_mode);
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setBusy(false);
    }
  };

  const handleSandboxSignIn = async (email: string) => {
    setBusy(true);
    setError('');
    try {
      const { session, fiscal_mode } = await signInWithSandboxPasskey(email);
      onSignedIn(session, fiscal_mode);
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setBusy(false);
    }
  };

  const handlePasswordSignIn = async (e: React.FormEvent) => {
    e.preventDefault();
    setBusy(true);
    setError('');
    try {
      const { session, fiscal_mode } = await signInWithPassword(emailHint, password);
      onSignedIn(session, fiscal_mode);
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setBusy(false);
    }
  };

  const openInvite = (e: React.FormEvent) => {
    e.preventDefault();
    const raw = inviteCode.trim();
    if (!raw) return;
    const token = raw.includes('/enroll/') ? raw.split('/enroll/').pop() ?? raw : raw;
    window.location.href = `/enroll/${encodeURIComponent(token.replace(/\/+$/, ''))}`;
  };

  const policyLoaded = policy !== null;
  const isSandbox = policy?.fiscal_mode === 'dev_sandbox' && (policy.sandbox_accounts?.length ?? 0) > 0;
  const isOpenKitchen = policy !== null && policy.passkey_only === false;
  const isPasskeyOnly = policy !== null && policy.passkey_only === true;
  const hasGoogleSso = Boolean(policy?.google_sso_enabled);
  const googleSsoOnly = Boolean(policy?.google_sso_enabled && policy?.google_sso_only);
  const googleDomain = policy?.google_sso_domain || 'your-org.org';
  const brandInitial = (policy?.rp_name || 'Statera').trim().slice(0, 1).toUpperCase() || 'S';

  return (
    <div className="auth-gate">
      <div className="auth-card" style={{ maxWidth: isSandbox ? 560 : 440, width: '100%' }}>
        <div style={{ display: 'flex', alignItems: 'center', gap: 10, marginBottom: 16 }}>
          <div className="brand-cube">{brandInitial}</div>
          <div>
            <h1 style={{ margin: 0, fontWeight: 700, fontSize: 18, letterSpacing: '-0.02em' }}>
              {policy?.rp_name || 'Statera'}
            </h1>
            <div style={{ fontSize: 12.5, color: 'var(--ink-muted)' }}>
              {!policyLoaded
                ? 'Checking workspace sign-in policy…'
                : googleSsoOnly
                  ? `Sign in with your @${googleDomain} Google account`
                  : isOpenKitchen
                    ? 'Evaluation workspace, auto-locks when your first Master Passkey is enrolled'
                    : 'Passkey-protected workspace hosted on your own server'}
            </div>
          </div>
        </div>

        {serverOffline && (
          <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', gap: 8, padding: '10px 12px', borderRadius: 'var(--radius-sm)', background: 'var(--danger-soft)', border: '1px solid var(--danger)', color: 'var(--danger)', fontSize: 12.5, marginBottom: 14 }}>
            <span><strong>Server Unreachable:</strong> Cannot connect to your Statera server computer. Check LAN or Tailscale before signing in.</span>
            <button type="button" className="btn btn-sm" onClick={loadPolicy}>Retry</button>
          </div>
        )}

        {ssoErrText && (
          <div style={{ padding: '10px 12px', borderRadius: 'var(--radius-sm)', background: 'var(--danger-soft)', border: '1px solid var(--danger)', color: 'var(--danger)', fontSize: 12.5, marginBottom: 14 }}>
            {ssoErrText}
          </div>
        )}

        {hasGoogleSso && (
          <div style={{ display: 'flex', flexDirection: 'column', gap: 12, marginBottom: googleSsoOnly ? 4 : 16 }}>
            <div style={{ display: 'flex', alignItems: 'center', gap: 8, padding: '10px 12px', borderRadius: 'var(--radius-sm)', background: 'var(--surface-2)', border: '1px solid var(--border)', fontSize: 12.5 }}>
              <ShieldCheck size={16} style={{ color: 'var(--ok)', flexShrink: 0 }} />
              <span>
                <strong>Verified @{googleDomain} access:</strong> One click with your existing Google account. No extra password needed.
              </span>
            </div>
            <a
              className="btn btn-primary btn-lg"
              href={policy?.google_sso_start_url || '/auth/google/start'}
              style={{ textDecoration: 'none', justifyContent: 'center', minHeight: 46 }}
            >
              <span>Sign in with Google (@{googleDomain})</span>
            </a>
          </div>
        )}

        {isSandbox && isOpenKitchen && (
          <div data-testid="sandbox-quick-roles-primary" style={{ marginBottom: 16, paddingBottom: 14, borderBottom: '1px solid var(--border)' }}>
            <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', marginBottom: 8 }}>
              <div style={{ display: 'flex', alignItems: 'center', gap: 6, fontSize: 12.5, fontWeight: 700 }}>
                <Users size={14} style={{ color: 'var(--brand)' }} />
                <span>Quick Role Preview (1-Click Sign In)</span>
              </div>
              <span className="badge badge-brand">Open Kitchen</span>
            </div>
            <div style={{ display: 'grid', gridTemplateColumns: 'repeat(auto-fill, minmax(235px, 1fr))', gap: 8 }}>
              {policy.sandbox_accounts.map((acc) => {
                const rm = ROLE_META[acc.role] ?? ROLE_META.order_taker;
                return (
                  <button
                    key={acc.email}
                    type="button"
                    disabled={busy}
                    onClick={() => void handleSandboxSignIn(acc.email)}
                    className="btn"
                    style={{ height: 'auto', flexDirection: 'column', alignItems: 'flex-start', textAlign: 'left', padding: '9px 11px', gap: 4 }}
                  >
                    <div style={{ display: 'flex', justifyContent: 'space-between', width: '100%', alignItems: 'center', gap: 6 }}>
                      <strong style={{ fontSize: 12.5, display: 'flex', alignItems: 'center', gap: 5 }}>
                        <UserCheck size={13} style={{ color: 'var(--brand)' }} />
                        {acc.display_name.split('·')[0].trim()}
                      </strong>
                      <span className={`badge ${rm.tone}`} style={{ fontSize: 10.5 }}>{rm.badge}</span>
                    </div>
                    <div style={{ fontSize: 11, color: 'var(--ink-muted)', lineHeight: 1.3 }}>{rm.scope}</div>
                    {acc.allowed_venues.length > 0 && (
                      <div className="mono" style={{ fontSize: 10, color: 'var(--brand)' }}>
                        Venues: {acc.allowed_venues.join(', ')}
                      </div>
                    )}
                  </button>
                );
              })}
            </div>
          </div>
        )}

        {!googleSsoOnly && (
        <>
        {!policyLoaded ? (
          <div className="skeleton" data-testid="auth-policy-skeleton" style={{ height: 42, borderRadius: 'var(--radius-sm)', marginBottom: 14 }} />
        ) : (
        <div
          style={{
            display: 'flex',
            alignItems: 'center',
            gap: 8,
            padding: '8px 10px',
            borderRadius: 'var(--radius-sm)',
            background: 'var(--surface-2)',
            border: `1px solid ${isOpenKitchen ? 'var(--warn)' : 'var(--border)'}`,
            fontSize: 12,
            marginBottom: 14,
          }}
        >
          <ShieldCheck size={15} style={{ color: isOpenKitchen ? 'var(--warn)' : 'var(--ok)', flexShrink: 0 }} />
          <span>
            {isOpenKitchen ? (
              <>
                <strong>Open-Kitchen Mode Active:</strong> Evaluate freely with Quick Role Preview above or password below.
                Enrolling your first Owner Passkey automatically locks password login permanently.
              </>
            ) : isPasskeyOnly ? (
              <>
                <strong>Passkey-Only Policy Active:</strong> Password login is disabled for every account.
                Sign in with FaceID, TouchID, YubiKey, or Bitwarden Passkey.
              </>
            ) : null}
          </span>
        </div>
        )}

        <form
          onSubmit={(e) => void (isOpenKitchen && password ? handlePasswordSignIn(e) : handlePasskeySignIn(e))}
          style={{ display: 'flex', flexDirection: 'column', gap: 10 }}
        >
          <div>
            <label className="field-label" htmlFor="statera-email-hint">
              Email {isOpenKitchen ? '(Open-Kitchen password or passkey hint)' : '(optional — leave blank for instant passkey picker)'}
            </label>
            <input
              id="statera-email-hint"
              className="input"
              type="email"
              autoComplete="username webauthn"
              placeholder="owner@statera.local"
              value={emailHint}
              onChange={(e) => setEmailHint(e.target.value)}
            />
          </div>

          {isOpenKitchen && (
            <div>
              <label className="field-label" htmlFor="statera-open-kitchen-pw">
                Password (Open-Kitchen evaluation only: disabled once Master Passkey enrolls)
              </label>
              <input
                id="statera-open-kitchen-pw"
                className="input"
                type="password"
                autoComplete="current-password"
                placeholder="Enter password or pick a Sandbox Role below"
                value={password}
                onChange={(e) => setPassword(e.target.value)}
              />
            </div>
          )}

          {error && (
            <div style={{ padding: '8px 10px', borderRadius: 'var(--radius-sm)', background: 'var(--danger-soft)', color: 'var(--danger)', fontSize: 12.5 }}>
              {error}
            </div>
          )}

          {isOpenKitchen && password ? (
            <button className="btn btn-primary btn-lg" type="submit" disabled={busy || !emailHint.trim()}>
              <KeyRound size={17} />
              <span>{busy ? 'Signing in…' : 'Sign in (Open-Kitchen Mode)'}</span>
            </button>
          ) : (
            <button className="btn btn-primary btn-lg" type="submit" disabled={busy || !secureCtx}>
              <Fingerprint size={17} />
              <span>
                {busy
                  ? 'Waiting for Passkey…'
                  : secureCtx
                    ? 'Sign in with Passkey'
                    : 'Native WebAuthn Requires HTTPS (Use Sandbox Roles Below)'}
              </span>
            </button>
          )}
        </form>

        <div style={{ marginTop: 12, display: 'flex', justifyContent: 'space-between', alignItems: 'center', fontSize: 12 }}>
          <button
            type="button"
            className="btn btn-sm"
            onClick={() => setShowInvite((v) => !v)}
          >
            <QrCode size={13} /> {showInvite ? 'Hide Invite Code' : 'Have a Staff QR / Invite Code?'}
          </button>
          <a
            href="/book"
            style={{ color: 'var(--brand)', fontWeight: 600, textDecoration: 'none', display: 'inline-flex', alignItems: 'center', minHeight: 28, padding: '2px 4px' }}
          >
            Guest Table Booking (/book)
          </a>
        </div>

        {showInvite && (
          <form onSubmit={openInvite} style={{ marginTop: 10, display: 'flex', gap: 6 }}>
            <input
              className="input mono"
              aria-label="Staff invite token or enrollment link"
              placeholder="Paste invite token or /enroll/… link"
              value={inviteCode}
              onChange={(e) => setInviteCode(e.target.value)}
              required
            />
            <button type="submit" className="btn btn-sm btn-primary">
              <KeyRound size={13} /> Enroll
            </button>
          </form>
        )}
        </>
        )}

        {isSandbox && !isOpenKitchen && (
          <div style={{ marginTop: 16, paddingTop: 14, borderTop: '1px solid var(--border)' }}>
            <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', marginBottom: 8 }}>
              <div style={{ display: 'flex', alignItems: 'center', gap: 6, fontSize: 12.5, fontWeight: 700 }}>
                <Users size={14} style={{ color: 'var(--brand)' }} />
                <span>Quick Role Preview (Try Any Staff Desk)</span>
              </div>
              <span className="badge badge-brand">Preview</span>
            </div>
            <div style={{ fontSize: 12, color: 'var(--ink-muted)', marginBottom: 10 }}>
              Step into any role in one tap to explore permissions and workspaces. Automatically disabled in production.
            </div>
            <div style={{ display: 'grid', gridTemplateColumns: 'repeat(auto-fill, minmax(235px, 1fr))', gap: 8 }}>
              {policy.sandbox_accounts.map((acc) => {
                const rm = ROLE_META[acc.role] ?? ROLE_META.order_taker;
                return (
                  <button
                    key={acc.email}
                    type="button"
                    disabled={busy}
                    onClick={() => void handleSandboxSignIn(acc.email)}
                    className="btn"
                    style={{
                      height: 'auto',
                      flexDirection: 'column',
                      alignItems: 'flex-start',
                      textAlign: 'left',
                      padding: '9px 11px',
                      gap: 4,
                    }}
                  >
                    <div style={{ display: 'flex', justifyContent: 'space-between', width: '100%', alignItems: 'center', gap: 6 }}>
                      <strong style={{ fontSize: 12.5, display: 'flex', alignItems: 'center', gap: 5 }}>
                        <UserCheck size={13} style={{ color: 'var(--brand)' }} />
                        {acc.display_name.split('·')[0].trim()}
                      </strong>
                      <span className={`badge ${rm.tone}`} style={{ fontSize: 10.5 }}>{rm.badge}</span>
                    </div>
                    <div style={{ fontSize: 11, color: 'var(--ink-muted)', lineHeight: 1.3 }}>{rm.scope}</div>
                    {acc.allowed_venues.length > 0 && (
                      <div className="mono" style={{ fontSize: 10, color: 'var(--brand)' }}>
                        Venues: {acc.allowed_venues.join(', ')}
                      </div>
                    )}
                  </button>
                );
              })}
            </div>
          </div>
        )}
      </div>
    </div>
  );
}
