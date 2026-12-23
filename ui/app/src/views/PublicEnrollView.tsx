import { useEffect, useState } from 'react';
import { CheckCircle2, Fingerprint, ShieldAlert, ShieldCheck } from 'lucide-react';
import { PublicLegalFooter } from '../components/PublicLegalFooter';
import { browserSupportsWebAuthn, enrollPasskeyWithInvite, signInWithSandboxPasskey } from '../webauthn';

interface InviteDetail {
  user_email: string;
  display_name: string;
  role: string;
  allowed_venues: string[];
  expires_at: string;
}

const ROLE_SUMMARIES: Record<string, string> = {
  owner: 'Full Executive Control (Ledger, Legal Entities, Passkeys, SEPA, POS & CRM)',
  manager: 'Venue Manager (Operations, Reservations, Shifts, POS, CRM & Staff QR Invites)',
  waiter_pos: 'Waiter POS (Tables, Seat-Tagged Orders, KDS, Split-Bill Checkout & Vouchers — No Accounting/CRM)',
  order_taker: 'Order Taker (Mobile Table Ordering, Per-Seat Dishes & Send-to-Kitchen — No Checkout/Void/Accounting)',
  kitchen_kds: 'Kitchen / Bar KDS (Kitchen Pass Tickets & Auto-86 Sold-Out Dish Lock Only)',
  host_desk: 'Host Desk (Table Reservations, Waitlist, Floor Seating & Guestbook Only)',
  tax_advisor: 'Steuerberater (Read-Only GoBD Ledger, Trial Balance & DATEV Exports)',
};

export function PublicEnrollView({ token }: { token: string }) {
  const [invite, setInvite] = useState<InviteDetail | null>(null);
  const [companyId, setCompanyId] = useState<number | null>(null);
  const [rpName, setRpName] = useState('Statera');
  const [fiscalMode, setFiscalMode] = useState<'de_prod' | 'dev_sandbox'>('de_prod');
  const [deviceLabel, setDeviceLabel] = useState('My Phone / Tablet Passkey');
  const [loading, setLoading] = useState(true);
  const [busy, setBusy] = useState(false);
  const [done, setDone] = useState(false);
  const [error, setError] = useState('');
  const secureCtx = browserSupportsWebAuthn();

  useEffect(() => {
    const controller = new AbortController();
    setLoading(true);
    setInvite(null);
    setCompanyId(null);
    setError('');
    void fetch(`/api/v3/auth/enroll/${encodeURIComponent(token)}`, { signal: controller.signal })
      .then(async (r) => {
        const d = (await r.json().catch(() => ({}))) as {
          ok?: boolean;
          error?: string;
          company_id?: number;
          invite?: InviteDetail;
          rp_name?: string;
          fiscal_mode?: string;
        };
        if (controller.signal.aborted) return;
        if (!r.ok || d.ok === false || !d.invite) {
          throw new Error(d.error ?? 'This passkey invite link is invalid, expired, or already used.');
        }
        setInvite(d.invite);
        setCompanyId(d.company_id ?? null);
        if (d.rp_name) setRpName(d.rp_name);
        setFiscalMode(d.fiscal_mode === 'dev_sandbox' ? 'dev_sandbox' : 'de_prod');
      })
      .catch((err: unknown) => {
        if (!controller.signal.aborted) setError(err instanceof Error ? err.message : String(err));
      })
      .finally(() => {
        if (!controller.signal.aborted) setLoading(false);
      });
    return () => controller.abort();
  }, [token]);

  const handleEnroll = async () => {
    setBusy(true);
    setError('');
    try {
      await enrollPasskeyWithInvite(token, deviceLabel);
      setDone(true);
      window.setTimeout(() => {
        window.location.href = '/';
      }, 900);
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setBusy(false);
    }
  };

  const handleSandboxPreview = async () => {
    if (!invite) return;
    setBusy(true);
    setError('');
    try {
      await signInWithSandboxPasskey(invite.user_email);
      setDone(true);
      window.location.href = '/';
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setBusy(false);
    }
  };

  return (
    <main className="auth-gate">
      <div className="auth-card" style={{ maxWidth: 460, width: '100%' }}>
        <div style={{ display: 'flex', alignItems: 'center', gap: 10, marginBottom: 16 }}>
          <div className="brand-cube">S</div>
          <div>
            <h1 style={{ margin: 0, fontWeight: 800, fontSize: 16 }}>{rpName} · Passkey Onboarding</h1>
            <div style={{ fontSize: 12, color: 'var(--ink-muted)' }}>
              Single-Use QR Invite · Zero Passwords
            </div>
          </div>
        </div>

        {loading ? (
          <div className="skeleton" style={{ height: 180 }} />
        ) : done ? (
          <div style={{ textAlign: 'center', padding: 24 }}>
            <CheckCircle2 size={42} style={{ color: 'var(--ok)', marginBottom: 10 }} />
            <h2 style={{ margin: '0 0 6px' }}>Passkey Activated!</h2>
            <p style={{ color: 'var(--ink-muted)', fontSize: 13 }}>
              Opening your role-scoped workspace…
            </p>
          </div>
        ) : !invite ? (
          <div role="alert" style={{ padding: 14, borderRadius: 'var(--radius-sm)', background: 'var(--danger-soft)', color: 'var(--danger)', fontSize: 13 }}>
            <ShieldAlert size={16} style={{ verticalAlign: 'middle', marginInlineEnd: 6 }} />
            {error || 'Invite link unavailable.'}
          </div>
        ) : (
          <div style={{ display: 'flex', flexDirection: 'column', gap: 14 }}>
            <div style={{ padding: 12, borderRadius: 'var(--radius-sm)', background: 'var(--surface-2)', border: '1px solid var(--border)' }}>
              <div style={{ fontSize: 12, color: 'var(--ink-muted)' }}>Invited Account</div>
              <div style={{ fontWeight: 800, fontSize: 16, marginTop: 2 }}>{invite.display_name}</div>
              <div className="mono" style={{ fontSize: 12, color: 'var(--ink-muted)' }}>{invite.user_email}</div>
              <div style={{ display: 'flex', gap: 6, flexWrap: 'wrap', marginTop: 8 }}>
                <span className="badge badge-brand">{invite.role.replaceAll('_', ' ').replace(/\b\w/g, (c) => c.toUpperCase())}</span>
                {invite.allowed_venues.length > 0 ? (
                  invite.allowed_venues.map((v) => (
                    <span key={v} className="badge badge-info">{v}</span>
                  ))
                ) : (
                  <span className="badge badge-neutral">All Company Venues</span>
                )}
              </div>
              <div style={{ fontSize: 12, color: 'var(--ink-muted)', marginTop: 8 }}>
                {ROLE_SUMMARIES[invite.role] ?? 'Role-scoped Statera workspace'}
              </div>
            </div>

            <div>
              <label htmlFor="enroll-device-name" className="field-label">Device Name (shown in security log)</label>
              <input
                id="enroll-device-name"
                className="input"
                value={deviceLabel}
                onChange={(e) => setDeviceLabel(e.target.value)}
                placeholder="e.g. Jonas iPhone 16 · Service Pad 2"
              />
            </div>

            {error && (
              <div role="alert" style={{ padding: '8px 10px', borderRadius: 'var(--radius-sm)', background: 'var(--danger-soft)', color: 'var(--danger)', fontSize: 12.5 }}>
                {error}
              </div>
            )}

            <button
              type="button"
              className="btn btn-primary btn-lg"
              disabled={busy || !secureCtx}
              onClick={() => void handleEnroll()}
            >
              <Fingerprint size={17} />
              <span>{busy ? 'Creating Passkey…' : 'Create Passkey (FaceID / TouchID / Security Key)'}</span>
            </button>

            {!secureCtx && (
              <div style={{ padding: 10, borderRadius: 'var(--radius-sm)', border: '1px solid var(--warn)', background: 'var(--surface-2)', fontSize: 12 }}>
                <div style={{ fontWeight: 700, marginBottom: 6 }}>
                  HTTPS Required for Passkey Enrollment
                </div>
                <div style={{ color: 'var(--ink-muted)', marginBottom: fiscalMode === 'dev_sandbox' ? 8 : 0 }}>
                  {fiscalMode === 'dev_sandbox'
                    ? 'Browsers require HTTPS for hardware/biometric passkey registration. In sandbox mode you can preview this invited staff tier immediately:'
                    : 'Open this invite link over HTTPS (or localhost) so your browser can create a hardware or biometric passkey.'}
                </div>
                {fiscalMode === 'dev_sandbox' && (
                  <button type="button" className="btn btn-sm btn-primary" disabled={busy} onClick={() => void handleSandboxPreview()}>
                    Test Invited Role in Sandbox
                  </button>
                )}
              </div>
            )}

            <div style={{ display: 'flex', alignItems: 'center', gap: 6, fontSize: 11.5, color: 'var(--ink-muted)' }}>
              <ShieldCheck size={14} style={{ color: 'var(--ok)', flexShrink: 0 }} />
              <span>Single-use invite · Automatically invalidated after enrollment · Audited</span>
            </div>
          </div>
        )}
        <PublicLegalFooter companyId={companyId} />
      </div>
    </main>
  );
}
