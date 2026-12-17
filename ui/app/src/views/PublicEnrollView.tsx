import { useEffect, useState } from 'react';
import { CheckCircle2, Fingerprint, ShieldAlert, ShieldCheck } from 'lucide-react';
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
  manager: 'Venue Manager (Operations, Zenchef Shifts, POS, CRM & Staff QR Invites)',
  waiter_pos: 'Waiter POS (Tables, Seat-Tagged Orders, KDS, Split-Bill Checkout & Vouchers — No Accounting/CRM)',
  order_taker: 'Order Taker (Mobile Table Ordering, Per-Seat Dishes & Send-to-Kitchen — No Checkout/Void/Accounting)',
  kitchen_kds: 'Kitchen / Bar KDS (Kitchen Pass Tickets & Auto-86 Sold-Out Dish Lock Only)',
  host_desk: 'Host Desk (Zenchef Reservations, Waitlist, Floor Seating & Guestbook Only)',
  tax_advisor: 'Steuerberater (Read-Only GoBD Ledger, Trial Balance & DATEV Exports)',
};

export function PublicEnrollView({ token }: { token: string }) {
  const [invite, setInvite] = useState<InviteDetail | null>(null);
  const [rpName, setRpName] = useState('Statera');
  const [deviceLabel, setDeviceLabel] = useState('My Phone / Tablet Passkey');
  const [loading, setLoading] = useState(true);
  const [busy, setBusy] = useState(false);
  const [done, setDone] = useState(false);
  const [error, setError] = useState('');
  const secureCtx = browserSupportsWebAuthn();

  useEffect(() => {
    void fetch(`/api/v3/auth/enroll/${encodeURIComponent(token)}`)
      .then(async (r) => {
        const d = (await r.json().catch(() => ({}))) as {
          ok?: boolean;
          error?: string;
          invite?: InviteDetail;
          rp_name?: string;
        };
        if (!r.ok || d.ok === false || !d.invite) {
          throw new Error(d.error ?? 'This passkey invite link is invalid, expired, or already used.');
        }
        setInvite(d.invite);
        if (d.rp_name) setRpName(d.rp_name);
      })
      .catch((err: unknown) => setError(err instanceof Error ? err.message : String(err)))
      .finally(() => setLoading(false));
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
    <div className="auth-gate">
      <div className="auth-card" style={{ maxWidth: 460, width: '100%' }}>
        <div style={{ display: 'flex', alignItems: 'center', gap: 10, marginBottom: 16 }}>
          <div className="brand-cube">S</div>
          <div>
            <div style={{ fontWeight: 800, fontSize: 16 }}>{rpName} · Passkey Onboarding</div>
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
          <div style={{ padding: 14, borderRadius: 'var(--radius-sm)', background: 'var(--danger-soft)', color: 'var(--danger)', fontSize: 13 }}>
            <ShieldAlert size={16} style={{ verticalAlign: 'middle', marginRight: 6 }} />
            {error || 'Invite link unavailable.'}
          </div>
        ) : (
          <div style={{ display: 'flex', flexDirection: 'column', gap: 14 }}>
            <div style={{ padding: 12, borderRadius: 'var(--radius-sm)', background: 'var(--surface-2)', border: '1px solid var(--border)' }}>
              <div style={{ fontSize: 12, color: 'var(--ink-muted)' }}>Invited Account</div>
              <div style={{ fontWeight: 800, fontSize: 16, marginTop: 2 }}>{invite.display_name}</div>
              <div className="mono" style={{ fontSize: 12, color: 'var(--ink-muted)' }}>{invite.user_email}</div>
              <div style={{ display: 'flex', gap: 6, flexWrap: 'wrap', marginTop: 8 }}>
                <span className="badge badge-brand mono">{invite.role}</span>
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
              <label className="field-label">Device Name (shown in security log)</label>
              <input
                className="input"
                value={deviceLabel}
                onChange={(e) => setDeviceLabel(e.target.value)}
                aria-label="e.g. Jonas iPhone 16 · Service Pad 2" placeholder="e.g. Jonas iPhone 16 · Service Pad 2"
              />
            </div>

            {error && (
              <div style={{ padding: '8px 10px', borderRadius: 'var(--radius-sm)', background: 'var(--danger-soft)', color: 'var(--danger)', fontSize: 12.5 }}>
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
                  Non-HTTPS Preview Detected
                </div>
                <div style={{ color: 'var(--ink-muted)', marginBottom: 8 }}>
                  Browsers require HTTPS for hardware/biometric <span className="mono">navigator.credentials.create()</span>. In Dev Sandbox you can test this invited staff tier immediately:
                </div>
                <button type="button" className="btn btn-sm btn-primary" disabled={busy} onClick={() => void handleSandboxPreview()}>
                  Test Invited Role in Dev Sandbox
                </button>
              </div>
            )}

            <div style={{ display: 'flex', alignItems: 'center', gap: 6, fontSize: 11.5, color: 'var(--ink-muted)' }}>
              <ShieldCheck size={14} style={{ color: 'var(--ok)', flexShrink: 0 }} />
              <span>Single-use invite · Automatically invalidated after enrollment · Audited in ML-DSA-65</span>
            </div>
          </div>
        )}
      </div>
    </div>
  );
}
