import { useCallback, useEffect, useMemo, useState } from 'react';
import { Copy, Fingerprint, KeyRound, QrCode, ShieldCheck, Trash2, UserPlus } from 'lucide-react';
import type { BootstrapPayload } from '../types';
import { postJson } from '../api';

interface PasskeyCred {
  id: number;
  credential_id: string;
  label: string;
  alg: string;
  sign_count: number;
  device_hint: string;
  last_used_at: string;
  revoked: boolean;
}

interface StaffAccount {
  id: number;
  email: string;
  display_name: string;
  role: string;
  allowed_venues: string[];
  active: boolean;
  passkey_count: number;
  passkeys: PasskeyCred[];
  pending_invite_expires_at?: string | null;
}

interface InviteResult {
  enroll_url: string;
  enroll_path: string;
  enroll_token: string;
  qr_svg: string;
  invite: { user_email: string; display_name: string; role: string; expires_at: string };
}

const ROLE_OPTIONS = [
  { value: 'cleaner', label: 'Sweeper / Cleaner (Housekeeping)', desc: 'Cleaning & room-turnaround checklists + hazard reporting ONLY. Zero POS prices, ledger, CRM, PII, CCTV, or ELN.' },
  { value: 'technician', label: 'Facility / IT / HVAC Technician', desc: 'Maintenance tickets, equipment status & opt-in break-glass outage diagnostics ONLY. Zero accounting, payroll, or guest PII.' },
  { value: 'lab_technician', label: 'Lab Technician / Safety Officer', desc: 'GefStoffV chemical register, Cryo freezers, equipment calibration & opt-in lab diagnostics. Zero books or payroll.' },
  { value: 'temp_worker', label: 'Temporary / Seasonal / Zeitarbeit Worker', desc: 'Auto-expiring time-bounded access lease for facility/setup tasks (fail-closed auto-revoke on expiry). Zero books/PII.' },
  { value: 'order_taker', label: 'Order Taker (Mobile / Runner)', desc: 'Seat guests, enter per-person dishes & fire KDS. Cannot checkout, void, or see books/CRM.' },
  { value: 'waiter_pos', label: 'Waiter POS (Service & Cashier)', desc: 'Full tables, orders, split-bill Card/Cash checkout, vouchers, Storno voids & KDS. No books/CRM.' },
  { value: 'kitchen_kds', label: 'Kitchen / Bar KDS', desc: 'Kitchen Display tickets & Auto-86 sold-out dish lock only.' },
  { value: 'host_desk', label: 'Host Desk (Zenchef Reservations)', desc: 'Reservations, waitlist auto-fill, floor check-in & guestbook only.' },
  { value: 'manager', label: 'Venue Manager', desc: 'Operations, CRM, Zenchef shifts, POS, break-glass diagnostics & floor/facility invites.' },
  { value: 'tax_advisor', label: 'Steuerberater (Read-Only GoBD)', desc: 'Read-only ledger, trial balance & DATEV exports.' },
  { value: 'betriebspruefer', label: 'Betriebsprüfer (GoBD Z1 Tax Auditor)', desc: 'Isolated German Finanzamt GoBD Z1 read-only fiscal export scope (zero CRM/HR/PII).' },
  { value: 'owner', label: 'Owner (Full Access)', desc: 'Full executive control, legal entities, passkey policy & SEPA.' },
];

interface Props {
  data: BootstrapPayload;
  activeRole?: string;
  onNotify: (msg: string, isError?: boolean) => void;
}

const FLOOR_ROLES = new Set([
  'order_taker', 'waiter_pos', 'kitchen_kds', 'host_desk',
  'cleaner', 'technician', 'lab_technician', 'temp_worker',
]);

export function StaffPasskeyPanel({ data, activeRole = 'owner', onNotify }: Props) {
  const isOwner = activeRole === 'owner';
  const visibleRoles = useMemo(
    () => (isOwner ? ROLE_OPTIONS : ROLE_OPTIONS.filter((r) => FLOOR_ROLES.has(r.value))),
    [isOwner]
  );
  const [staff, setStaff] = useState<StaffAccount[]>([]);
  const [loading, setLoading] = useState(true);
  const [passkeyOnly, setPasskeyOnly] = useState(true);
  const [email, setEmail] = useState('');
  const [displayName, setDisplayName] = useState('');
  const [role, setRole] = useState('order_taker');
  const [venueLock, setVenueLock] = useState('');
  const [busy, setBusy] = useState(false);
  const [lastInvite, setLastInvite] = useState<InviteResult | null>(null);

  const venueOptions = useMemo(
    () => Array.from(new Set((data.venues ?? []).map((v) => v.venue_name).filter(Boolean))),
    [data.venues]
  );

  const loadStaff = useCallback(async () => {
    try {
      const res = await fetch('/api/v3/auth/staff', { credentials: 'same-origin' });
      if (!res.ok) return;
      const d = (await res.json()) as { staff?: StaffAccount[]; policy?: { passkey_only: boolean } };
      setStaff(d.staff ?? []);
      if (d.policy) setPasskeyOnly(d.policy.passkey_only);
    } finally {
      setLoading(false);
    }
  }, []);

  useEffect(() => {
    void loadStaff();
  }, [loadStaff]);

  const handleInvite = async (e: React.FormEvent) => {
    e.preventDefault();
    setBusy(true);
    try {
      const res = await postJson<InviteResult>('/api/v3/auth/staff/invite', {
        email: email.trim(),
        display_name: displayName.trim(),
        role,
        allowed_venues: venueLock ? [venueLock] : [],
        ttl_hours: 48,
      });
      setLastInvite(res);
      setEmail('');
      setDisplayName('');
      onNotify(`Passkey QR invite ready for ${res.invite.display_name} (${res.invite.role})`);
      await loadStaff();
    } catch (err) {
      onNotify(err instanceof Error ? err.message : String(err), true);
    } finally {
      setBusy(false);
    }
  };

  const handleRevoke = async (credId: number, label: string) => {
    try {
      await postJson(`/api/v3/auth/passkeys/${credId}/revoke`, {});
      onNotify(`Revoked passkey '${label}' & terminated active sessions`);
      await loadStaff();
    } catch (err) {
      onNotify(err instanceof Error ? err.message : String(err), true);
    }
  };

  const selectedRoleDesc = ROLE_OPTIONS.find((r) => r.value === role)?.desc ?? '';

  return (
    <div className="card">
      <div className="card-head" style={{ flexWrap: 'wrap', gap: 8 }}>
        <div style={{ display: 'flex', alignItems: 'center', gap: 8 }}>
          <Fingerprint size={17} style={{ color: 'var(--brand)' }} />
          <div>
            <h3 className="card-title">Staff Passkey Accounts &amp; QR Onboarding</h3>
            <div style={{ fontSize: 12, color: 'var(--ink-muted)' }}>
              Zero passwords · Waiters, Order Takers, Kitchen KDS &amp; Host Desk sign in with FaceID / TouchID / YubiKey
            </div>
          </div>
        </div>
        <div style={{ display: 'flex', gap: 6, alignItems: 'center', flexWrap: 'wrap' }}>
          <span className="badge badge-ok">
            <ShieldCheck size={12} /> {passkeyOnly ? 'Passkey-Only Enforced' : 'Open-Kitchen / Passkeys'}
          </span>
          {isOwner && (
            <button
              type="button"
              className="btn btn-sm"
              onClick={async () => {
                try {
                  const next = !passkeyOnly;
                  await postJson('/api/v3/auth/policy', { passkey_only: next });
                  setPasskeyOnly(next);
                  onNotify(next ? 'Auth policy sealed to Passkey-Only' : 'Switched to Passkeys + Open-Kitchen');
                } catch (err) {
                  onNotify(err instanceof Error ? err.message : String(err), true);
                }
              }}
            >
              {passkeyOnly ? 'Policy: Passkey-Only' : 'Enforce Passkey-Only'}
            </button>
          )}
        </div>
      </div>

      <div className="card-pad" style={{ display: 'flex', flexDirection: 'column', gap: 16 }}>
        <div className="kpi-grid">
          <form onSubmit={(e) => void handleInvite(e)} className="col-6" style={{ display: 'flex', flexDirection: 'column', gap: 10 }}>
            <div style={{ fontWeight: 700, fontSize: 13.5, display: 'flex', alignItems: 'center', gap: 6 }}>
              <UserPlus size={14} style={{ color: 'var(--brand)' }} />
              Create Staff Account &amp; Mint QR Passkey Invite
            </div>
            <div style={{ display: 'grid', gridTemplateColumns: '1fr 1fr', gap: 8 }}>
              <div>
                <label className="field-label">Staff Name</label>
                <input className="input" required aria-label="e.g. Lukas Kellner" placeholder="e.g. Lukas Kellner" value={displayName} onChange={(e) => setDisplayName(e.target.value)} />
              </div>
              <div>
                <label className="field-label">Email / Login ID</label>
                <input className="input" required type="email" aria-label="lukas@restaurant.de" placeholder="lukas@restaurant.de" value={email} onChange={(e) => setEmail(e.target.value)} />
              </div>
            </div>
            <div style={{ display: 'grid', gridTemplateColumns: '1.3fr 1fr', gap: 8 }}>
              <div>
                <label className="field-label">Software Access Tier (Lean-4 Cedar RBAC)</label>
                <select className="select" value={role} onChange={(e) => setRole(e.target.value)}>
                  {visibleRoles.map((opt) => (
                    <option key={opt.value} value={opt.value}>{opt.label}</option>
                  ))}
                </select>
              </div>
              <div>
                <label className="field-label">Venue Scope Lock</label>
                <select className="select" value={venueLock} onChange={(e) => setVenueLock(e.target.value)}>
                  <option value="">All Venues</option>
                  {venueOptions.map((v) => (
                    <option key={v} value={v}>{v}</option>
                  ))}
                </select>
              </div>
            </div>
            <div style={{ fontSize: 12, color: 'var(--ink-muted)', padding: '7px 10px', borderRadius: 'var(--radius-sm)', background: 'var(--surface-2)' }}>
              {selectedRoleDesc}
            </div>
            <button type="submit" className="btn btn-primary" disabled={busy}>
              <QrCode size={14} /> {busy ? 'Generating QR Invite…' : 'Generate 1-Time Passkey QR Code'}
            </button>
          </form>

          <div className="col-6" style={{ padding: 14, borderRadius: 'var(--radius-sm)', border: '1px solid var(--border)', background: 'var(--surface-2)', display: 'flex', flexDirection: 'column', justifyContent: 'center', alignItems: 'center', gap: 10 }}>
            {lastInvite ? (
              <>
                <div style={{ fontWeight: 700, fontSize: 13 }}>
                  Scan on {lastInvite.invite.display_name}&apos;s Phone / Tablet ({lastInvite.invite.role})
                </div>
                {lastInvite.qr_svg && (
                  <div
                    style={{ background: '#fff', padding: 10, borderRadius: 10, border: '1px solid var(--border)' }}
                    dangerouslySetInnerHTML={{ __html: lastInvite.qr_svg }}
                  />
                )}
                <div style={{ display: 'flex', gap: 6, width: '100%' }}>
                  <input className="input mono" readOnly value={lastInvite.enroll_url} style={{ fontSize: 11 }} />
                  <button
                    type="button"
                    className="btn btn-sm"
                    onClick={() => {
                      void navigator.clipboard?.writeText(lastInvite.enroll_url);
                      onNotify('Copied single-use passkey enrollment URL');
                    }}
                  >
                    <Copy size={12} /> Copy
                  </button>
                  <a className="btn btn-sm btn-primary" href={lastInvite.enroll_path} target="_blank" rel="noreferrer">
                    Open
                  </a>
                </div>
                <div style={{ fontSize: 11, color: 'var(--ink-muted)' }}>
                  Single-use, expires in 48h, automatically invalidated after FaceID/TouchID setup
                </div>
              </>
            ) : (
              <div style={{ textAlign: 'center', color: 'var(--ink-muted)', fontSize: 12.5, padding: 18 }}>
                <QrCode size={32} style={{ opacity: 0.4, marginBottom: 8 }} />
                <div>Generate an invite on the left to show a scannable QR code for instant zero-password staff onboarding.</div>
              </div>
            )}
          </div>
        </div>

        {loading ? (
          <div className="skeleton" style={{ height: 120 }} />
        ) : (
          <div className="table-wrap">
            <table className="data-table">
              <thead>
                <tr>
                  <th>Staff Account</th>
                  <th>Access Tier</th>
                  <th>Venue Scope</th>
                  <th>Enrolled Passkeys</th>
                  <th>Actions</th>
                </tr>
              </thead>
              <tbody>
                {staff.map((acc) => (
                  <tr key={acc.id}>
                    <td>
                      <div style={{ fontWeight: 700 }}>{acc.display_name}</div>
                      <div className="mono" style={{ fontSize: 11.5, color: 'var(--ink-muted)' }}>{acc.email}</div>
                    </td>
                    <td><span className="badge badge-info mono">{acc.role}</span></td>
                    <td style={{ fontSize: 12 }}>
                      {acc.allowed_venues.length > 0 ? acc.allowed_venues.join(', ') : 'All Venues'}
                    </td>
                    <td>
                      <div style={{ display: 'flex', flexDirection: 'column', gap: 4 }}>
                        {acc.passkeys.filter((p) => !p.revoked).map((pk) => (
                          <div key={pk.id} style={{ display: 'flex', alignItems: 'center', gap: 6, fontSize: 11.5 }}>
                            <KeyRound size={12} style={{ color: 'var(--ok)' }} />
                            <span>{pk.label}</span>
                            <span className="badge badge-neutral mono" style={{ fontSize: 10 }}>
                              {pk.alg} · #{pk.sign_count}
                            </span>
                            {(isOwner || FLOOR_ROLES.has(acc.role)) && (
                              <button
                                type="button"
                                className="btn btn-sm"
                                style={{ padding: '1px 6px', fontSize: 10.5, color: 'var(--danger)' }}
                                onClick={() => void handleRevoke(pk.id, pk.label)}
                                title="Revoke lost device immediately"
                              >
                                <Trash2 size={10} /> Revoke
                              </button>
                            )}
                          </div>
                        ))}
                        {acc.passkey_count === 0 && (
                          <span className="badge badge-warn" style={{ width: 'fit-content', fontSize: 11 }}>
                            {acc.pending_invite_expires_at ? 'QR Invite Pending' : 'No Passkey Yet'}
                          </span>
                        )}
                      </div>
                    </td>
                    <td>
                      {(isOwner || FLOOR_ROLES.has(acc.role)) && (
                        <button
                          type="button"
                          className="btn btn-sm"
                          onClick={() => {
                            setEmail(acc.email);
                            setDisplayName(acc.display_name);
                            setRole(acc.role);
                            setVenueLock(acc.allowed_venues[0] ?? '');
                          }}
                        >
                          <QrCode size={12} /> Re-Invite
                        </button>
                      )}
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        )}
      </div>
    </div>
  );
}
