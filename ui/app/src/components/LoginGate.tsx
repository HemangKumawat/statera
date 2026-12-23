import { useEffect, useState } from 'react';
import { Fingerprint, KeyRound, QrCode, ShieldCheck, UserCheck, Users } from 'lucide-react';
import type { AuthSession, RoleKey } from '../types';
import { type LocaleCode, type MessageKey, SUPPORTED_LOCALES, t } from '../i18n';
import { PublicLegalFooter } from './PublicLegalFooter';
import {
  type AuthPolicyResponse,
  browserSupportsWebAuthn,
  fetchAuthPolicy,
  signInWithPasskey,
  signInWithPassword,
  signInWithSandboxPasskey,
} from '../webauthn';

interface Props {
  locale?: LocaleCode;
  onLocaleChange?: (loc: LocaleCode) => void;
  onSignedIn: (session: AuthSession, fiscalMode: string) => void;
}

const ROLE_TONES: Record<RoleKey, string> = {
  owner: 'badge-brand',
  manager: 'badge-info',
  waiter_pos: 'badge-ok',
  order_taker: 'badge-warn',
  kitchen_kds: 'badge-warn',
  host_desk: 'badge-info',
  cleaner: 'badge-neutral',
  technician: 'badge-info',
  lab_technician: 'badge-info',
  temp_worker: 'badge-warn',
  tax_advisor: 'badge-neutral',
  betriebspruefer: 'badge-neutral',
  ai_agent: 'badge-neutral',
};

function roleMeta(locale: LocaleCode, role: RoleKey): { badge: string; scope: string; tone: string } {
  const safe: RoleKey = role in ROLE_TONES ? role : 'order_taker';
  return {
    badge: t(locale, `role.${safe}.badge` as MessageKey),
    scope: t(locale, `role.${safe}.scope` as MessageKey),
    tone: ROLE_TONES[safe],
  };
}

export function LoginGate({ locale = 'en', onLocaleChange, onSignedIn }: Props) {
  const [policy, setPolicy] = useState<AuthPolicyResponse | null>(null);
  const [emailHint, setEmailHint] = useState('');
  const [password, setPassword] = useState('');
  const [inviteCode, setInviteCode] = useState('');
  const [showInvite, setShowInvite] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState('');
  const [serverOffline, setServerOffline] = useState(false);
  const [bootstrapHint, setBootstrapHint] = useState('');
  const secureCtx = browserSupportsWebAuthn();
  const ssoErrCode = typeof window !== 'undefined' ? new URLSearchParams(window.location.search).get('sso_error') : null;
  const ssoErrText = ssoErrCode
    ? (({
        wrong_domain: t(locale, 'auth.ssoWrongDomain'),
        email_unverified: t(locale, 'auth.ssoEmailUnverified'),
        access_denied: t(locale, 'auth.ssoAccessDenied'),
        invalid_state: t(locale, 'auth.ssoInvalidState'),
      } as Record<string, string>)[ssoErrCode] ?? t(locale, 'auth.ssoGenericError', { code: ssoErrCode }))
    : '';

  const loadPolicy = () => {
    setServerOffline(false);
    void fetchAuthPolicy()
      .then((p) => { setPolicy(p); setServerOffline(false); })
      .catch(() => { setPolicy(null); setServerOffline(true); });
  };

  useEffect(() => {
    loadPolicy();
    void fetch('/api/v3/auth/bootstrap-status')
      .then((r) => (r.ok ? r.json() : null))
      .then((d: { needs_first_boot_setup?: boolean; setup_hint?: string } | null) => {
        if (d?.needs_first_boot_setup && d.setup_hint) setBootstrapHint(d.setup_hint);
      })
      .catch(() => {});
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
    <main className="auth-gate">
      <div className="auth-card" style={{ maxWidth: isSandbox ? 560 : 440, width: '100%' }}>
        <div style={{ display: 'flex', alignItems: 'flex-start', justifyContent: 'space-between', gap: 10, marginBottom: 16 }}>
          <div style={{ display: 'flex', alignItems: 'center', gap: 10 }}>
            <div className="brand-cube">{brandInitial}</div>
            <div>
              <h1 style={{ margin: 0, fontWeight: 700, fontSize: 18, letterSpacing: '-0.02em' }}>
                {policy?.rp_name || 'Statera'}
              </h1>
              <div style={{ fontSize: 12.5, color: 'var(--ink-muted)' }}>
                {serverOffline
                  ? t(locale, 'auth.waitingServer')
                  : !policyLoaded
                    ? t(locale, 'auth.checkingPolicy')
                    : googleSsoOnly
                      ? t(locale, 'auth.googleSub', { domain: googleDomain })
                      : isSandbox
                        ? t(locale, 'auth.sandboxSub')
                        : t(locale, 'auth.passkeySub')}
              </div>
            </div>
          </div>
          {onLocaleChange && (
            <div className="seg-toggle" role="group" aria-label={t(locale, 'auth.languageLabel')}>
              {SUPPORTED_LOCALES.map((loc) => (
                <button key={loc.code} type="button" aria-pressed={locale === loc.code} className={`seg-btn ${locale === loc.code ? 'active' : ''}`} onClick={() => onLocaleChange(loc.code)}>
                  {loc.label}
                </button>
              ))}
            </div>
          )}
        </div>

        {serverOffline && (
          <div role="alert" style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', gap: 8, padding: '10px 12px', borderRadius: 'var(--radius-sm)', background: 'var(--danger-soft)', border: '1px solid var(--danger)', color: 'var(--danger)', fontSize: 12.5, marginBottom: 14 }}>
            <span><strong>{t(locale, 'auth.serverUnreachableTitle')}</strong> {t(locale, 'auth.serverUnreachableBody')}</span>
            <button type="button" className="btn btn-sm" onClick={loadPolicy}>{t(locale, 'auth.retry')}</button>
          </div>
        )}

        {bootstrapHint && !serverOffline && (
          <div style={{ padding: '10px 12px', borderRadius: 'var(--radius-sm)', background: 'var(--warn-soft)', border: '1px solid var(--warn)', color: 'var(--ink)', fontSize: 12.5, marginBottom: 14, lineHeight: 1.5 }}>
            <strong>{t(locale, 'auth.firstTimeSetup')}</strong> {bootstrapHint}
          </div>
        )}

        {ssoErrText && (
          <div role="alert" style={{ padding: '10px 12px', borderRadius: 'var(--radius-sm)', background: 'var(--danger-soft)', border: '1px solid var(--danger)', color: 'var(--danger)', fontSize: 12.5, marginBottom: 14 }}>
            {ssoErrText}
          </div>
        )}

        {hasGoogleSso && (
          <div style={{ display: 'flex', flexDirection: 'column', gap: 12, marginBottom: googleSsoOnly ? 4 : 16 }}>
            <div style={{ display: 'flex', alignItems: 'center', gap: 8, padding: '10px 12px', borderRadius: 'var(--radius-sm)', background: 'var(--surface-2)', border: '1px solid var(--border)', fontSize: 12.5 }}>
              <ShieldCheck size={16} style={{ color: 'var(--ok)', flexShrink: 0 }} />
              <span>
                <strong>{t(locale, 'auth.googleVerifiedTitle', { domain: googleDomain })}</strong> {t(locale, 'auth.googleVerifiedBody')}
              </span>
            </div>
            <a
              className="btn btn-primary btn-lg"
              href={policy?.google_sso_start_url || '/auth/google/start'}
              style={{ textDecoration: 'none', justifyContent: 'center', minHeight: 46 }}
            >
              <span>{t(locale, 'auth.googleSignInBtn', { domain: googleDomain })}</span>
            </a>
          </div>
        )}

        {isSandbox && isOpenKitchen && (
          <div data-testid="sandbox-quick-roles-primary" style={{ marginBottom: 16, paddingBottom: 14, borderBottom: '1px solid var(--border)' }}>
            <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', marginBottom: 8 }}>
              <div style={{ display: 'flex', alignItems: 'center', gap: 6, fontSize: 12.5, fontWeight: 700 }}>
                <Users size={14} style={{ color: 'var(--brand)' }} />
                <span>{t(locale, 'auth.quickPreview')}</span>
              </div>
              <span className="badge badge-brand">{t(locale, 'sidebar.preview')}</span>
            </div>
            <div style={{ display: 'grid', gridTemplateColumns: 'repeat(auto-fill, minmax(235px, 1fr))', gap: 8 }}>
              {policy.sandbox_accounts.map((acc) => {
                const rm = roleMeta(locale, acc.role);
                return (
                  <button
                    key={acc.email}
                    type="button"
                    disabled={busy}
                    onClick={() => void handleSandboxSignIn(acc.email)}
                    className="btn"
                    style={{ height: 'auto', flexDirection: 'column', alignItems: 'flex-start', textAlign: 'start', padding: '9px 11px', gap: 4 }}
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
                        {t(locale, 'auth.scopePrefix')} {acc.allowed_venues.join(', ')}
                      </div>
                    )}
                  </button>
                );
              })}
            </div>
          </div>
        )}

        {error && (
          <div role="alert" style={{ padding: '8px 10px', borderRadius: 'var(--radius-sm)', background: 'var(--danger-soft)', color: 'var(--danger)', fontSize: 12.5, marginBottom: 14 }}>
            {error}
          </div>
        )}

        {!policyLoaded && !serverOffline && (
          <div className="skeleton" data-testid="auth-policy-skeleton" style={{ height: 42, borderRadius: 'var(--radius-sm)', marginBottom: 14 }} />
        )}

        {policyLoaded && !serverOffline && !googleSsoOnly && (
        <>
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
          <ShieldCheck size={15} style={{ color: isSandbox ? 'var(--warn)' : 'var(--ok)', flexShrink: 0 }} />
          <span>
            {isSandbox ? (
              <>
                <strong>{t(locale, 'auth.sandboxBannerTitle')}</strong> {t(locale, 'auth.sandboxBannerBody')}
              </>
            ) : isPasskeyOnly ? (
              <>
                <strong>{t(locale, 'auth.passkeyBannerTitle')}</strong> {t(locale, 'auth.passkeyBannerBody')}
              </>
            ) : (
              <>
                <strong>{t(locale, 'auth.firstTimeSetup')}</strong> {t(locale, 'auth.firstTimeBody')}
              </>
            )}
          </span>
        </div>

        <form
          onSubmit={(e) => void (isOpenKitchen && password ? handlePasswordSignIn(e) : handlePasskeySignIn(e))}
          style={{ display: 'flex', flexDirection: 'column', gap: 10 }}
        >
          <div>
            <label className="field-label" htmlFor="statera-email-hint">
              {isOpenKitchen ? t(locale, 'auth.emailLabelOpen') : t(locale, 'auth.emailLabelPasskey')}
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
                {t(locale, 'auth.passwordLabel')}
              </label>
              <input
                id="statera-open-kitchen-pw"
                className="input"
                type="password"
                autoComplete="current-password"
                placeholder={isSandbox ? t(locale, 'auth.passwordPlaceholderSandbox') : t(locale, 'auth.passwordPlaceholderSetup')}
                value={password}
                onChange={(e) => setPassword(e.target.value)}
              />
            </div>
          )}

          {isOpenKitchen && password ? (
            <button className="btn btn-primary btn-lg" type="submit" disabled={busy || !emailHint.trim()}>
              <KeyRound size={17} />
              <span>{busy ? t(locale, 'auth.signingIn') : t(locale, 'auth.signInPassword')}</span>
            </button>
          ) : (
            <button className="btn btn-primary btn-lg" type="submit" disabled={busy || !secureCtx}>
              <Fingerprint size={17} />
              <span>
                {busy
                  ? t(locale, 'auth.waitingPasskey')
                  : secureCtx
                    ? t(locale, 'auth.signInPasskey')
                    : isSandbox
                      ? (isOpenKitchen ? t(locale, 'auth.webauthnHttpsAbove') : t(locale, 'auth.webauthnHttpsBelow'))
                      : t(locale, 'auth.webauthnHttps')}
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
            <QrCode size={13} /> {showInvite ? t(locale, 'auth.hideInvite') : t(locale, 'auth.haveInvite')}
          </button>
          {Boolean(policy?.sandbox_accounts?.some((a) => a.role === 'host_desk')) && (
            <a
              href="/book"
              style={{ color: 'var(--brand)', fontWeight: 600, textDecoration: 'none', display: 'inline-flex', alignItems: 'center', minHeight: 28, padding: '2px 4px' }}
            >
              {t(locale, 'auth.publicBookingLink')}
            </a>
          )}
        </div>

        {showInvite && (
          <form onSubmit={openInvite} style={{ marginTop: 10, display: 'flex', gap: 6 }}>
            <input
              className="input mono"
              aria-label={t(locale, 'auth.inviteInputLabel')}
              placeholder={t(locale, 'auth.invitePlaceholder')}
              value={inviteCode}
              onChange={(e) => setInviteCode(e.target.value)}
              required
            />
            <button type="submit" className="btn btn-sm btn-primary">
              <KeyRound size={13} /> {t(locale, 'auth.enroll')}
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
                <span>{t(locale, 'auth.quickPreview')}</span>
              </div>
              <span className="badge badge-brand">{t(locale, 'sidebar.preview')}</span>
            </div>
            <div style={{ fontSize: 12, color: 'var(--ink-muted)', marginBottom: 10 }}>
              {t(locale, 'auth.quickPreviewDesc')}
            </div>
            <div style={{ display: 'grid', gridTemplateColumns: 'repeat(auto-fill, minmax(235px, 1fr))', gap: 8 }}>
              {policy.sandbox_accounts.map((acc) => {
                const rm = roleMeta(locale, acc.role);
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
                      textAlign: 'start',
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
                        {t(locale, 'auth.scopePrefix')} {acc.allowed_venues.join(', ')}
                      </div>
                    )}
                  </button>
                );
              })}
            </div>
          </div>
        )}
      </div>
      <div style={{ width: '100%', maxWidth: isSandbox ? 560 : 440, marginTop: 14 }}>
        <PublicLegalFooter locale={locale} />
      </div>
    </main>
  );
}
