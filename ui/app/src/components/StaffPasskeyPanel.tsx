import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { CalendarClock, Copy, Fingerprint, KeyRound, QrCode, ShieldCheck, Trash2, UserPlus } from 'lucide-react';
import type { BootstrapPayload } from '../types';
import { getJson, humanizeEnum, postJson } from '../api';
import { requestPasskeyStepupToken } from '../webauthn';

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
  access_expires_at?: string;
}

const TODAY_ISO = new Intl.DateTimeFormat('en-CA', { timeZone: 'Europe/Berlin' }).format(new Date());

interface InviteResult {
  enroll_url: string;
  enroll_path: string;
  enroll_token: string;
  qr_svg: string;
  invite: { user_email: string; display_name: string; role: string; expires_at: string };
}

const ROLE_OPTIONS = [
  { value: 'cleaner', label: 'Sweeper / Cleaner (Housekeeping)', desc: 'Cleaning & turnaround checklists + hazard reporting ONLY. Zero pricing, ledger, CRM, PII, CCTV, or ELN.' },
  { value: 'technician', label: 'Facility / IT / HVAC Technician', desc: 'Maintenance tickets, equipment status & opt-in break-glass outage diagnostics ONLY. Zero accounting, payroll, or contact PII.' },
  { value: 'lab_technician', label: 'Lab Technician / Safety Officer', desc: 'GefStoffV chemical register, Cryo freezers, equipment calibration & opt-in lab diagnostics. Zero books or payroll.' },
  { value: 'temp_worker', label: 'Temporary / Seasonal / Zeitarbeit Worker', desc: 'Auto-expiring time-bounded access lease for facility/setup tasks (automatically revoked on expiry). Zero books/PII.' },
  { value: 'order_taker', label: 'Order Taker (Mobile / Runner)', desc: 'Seat guests, enter per-person dishes & fire KDS. Cannot checkout, void, or see books/CRM.' },
  { value: 'waiter_pos', label: 'Waiter POS (Service & Cashier)', desc: 'Full tables, orders, split-bill Card/Cash checkout, vouchers, Storno voids & KDS. No books/CRM.' },
  { value: 'kitchen_kds', label: 'Kitchen / Bar KDS', desc: 'Kitchen Display tickets & Auto-86 sold-out dish lock only.' },
  { value: 'host_desk', label: 'Host Desk (Table Reservations)', desc: 'Reservations, waitlist auto-fill, floor check-in & guestbook only.' },
  { value: 'manager', label: 'Operations Manager', desc: 'Operations, CRM, shifts, diagnostic leases & staff invites.' },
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
  const enabledIds = data.modules?.enabled_ids;
  const hasPos = Boolean(enabledIds?.includes('hospitality-pos'));
  const hasReservations = Boolean(enabledIds?.includes('reservations-host'));
  const hasLab = Boolean(enabledIds?.includes('science-lab-ops'));
  const isHospitality = hasPos || hasReservations || Boolean(enabledIds?.includes('banquet-events'));
  const visibleRoles = useMemo(() => {
    const base = isOwner ? ROLE_OPTIONS : ROLE_OPTIONS.filter((r) => FLOOR_ROLES.has(r.value));
    return base.filter((r) => {
      if ((r.value === 'order_taker' || r.value === 'waiter_pos' || r.value === 'kitchen_kds') && !hasPos) return false;
      if (r.value === 'host_desk' && !hasReservations) return false;
      if (r.value === 'lab_technician' && !hasLab) return false;
      return true;
    });
  }, [isOwner, hasPos, hasReservations, hasLab]);
  const [staff, setStaff] = useState<StaffAccount[]>([]);
  const [loading, setLoading] = useState(true);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [passkeyOnly, setPasskeyOnly] = useState(true);
  const reqIdRef = useRef(0);
  const [email, setEmail] = useState('');
  const [displayName, setDisplayName] = useState('');
  const [role, setRole] = useState(() => {
    const preferred = hasPos ? 'order_taker' : 'manager';
    return visibleRoles.some((r) => r.value === preferred) ? preferred : (visibleRoles[0]?.value ?? 'cleaner');
  });
  useEffect(() => {
    if (visibleRoles.length > 0 && !visibleRoles.some((r) => r.value === role)) {
      setRole(visibleRoles[0].value);
    }
  }, [visibleRoles, role]);
  const [venueLock, setVenueLock] = useState('');
  const [accessExpiresAt, setAccessExpiresAt] = useState('');
  const [editingExpiryEmail, setEditingExpiryEmail] = useState<string | null>(null);
  const [expiryDraft, setExpiryDraft] = useState('');
  const [busy, setBusy] = useState(false);
  const [lastInvite, setLastInvite] = useState<InviteResult | null>(null);

  const venueOptions = useMemo(
    () => Array.from(new Set((data.venues ?? []).map((v) => v.venue_name).filter(Boolean))),
    [data.venues]
  );

  const ctrlRef = useRef<AbortController | null>(null);
  const loadStaff = useCallback(async (signal?: AbortSignal) => {
    const reqId = ++reqIdRef.current;
    let ac: AbortController | null = null;
    if (!signal) { ctrlRef.current?.abort(); ac = new AbortController(); ctrlRef.current = ac; }
    const effSignal = signal ?? ac?.signal;
    try {
      const d = await getJson<{ staff?: StaffAccount[]; policy?: { passkey_only: boolean } }>('/api/v3/auth/staff', { signal: effSignal });
      if (effSignal?.aborted || reqId !== reqIdRef.current) return;
      setStaff(d.staff ?? []);
      setLoadError(null);
      if (d.policy) setPasskeyOnly(d.policy.passkey_only);
    } catch (err) {
      if (effSignal?.aborted || reqId !== reqIdRef.current || (err instanceof DOMException && err.name === 'AbortError')) return;
      setLoadError(err instanceof Error ? err.message : 'Could not load staff accounts');
    } finally {
      if (!effSignal?.aborted && reqId === reqIdRef.current) setLoading(false);
    }
  }, []);

  useEffect(() => {
    setStaff([]);
    setLastInvite(null);
    setLoading(true);
    setLoadError(null);
    const ac = new AbortController();
    void loadStaff(ac.signal);
    const onTopic = (e: Event) => {
      const topic = (e as CustomEvent<string>).detail;
      if (topic === 'security' || topic === 'auth' || topic === 'reconnect') void loadStaff();
    };
    window.addEventListener('statera:live-topic', onTopic);
    return () => { reqIdRef.current += 1; ac.abort(); ctrlRef.current?.abort(); window.removeEventListener('statera:live-topic', onTopic); };
  }, [loadStaff, data.company.id]);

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
        ...(accessExpiresAt.trim() ? { access_expires_at: accessExpiresAt.trim() } : {}),
      });
      setLastInvite(res);
      setEmail('');
      setDisplayName('');
      setAccessExpiresAt('');
      onNotify(`Passkey QR invite ready for ${res.invite.display_name} (${humanizeEnum(res.invite.role)})`);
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

  const handleSaveExpiry = async (targetEmail: string, nextExpiry: string) => {
    try {
      await postJson('/api/v3/auth/staff/expiry', {
        email: targetEmail,
        access_expires_at: nextExpiry.trim(),
      });
      setEditingExpiryEmail(null);
      onNotify(
        nextExpiry.trim()
          ? `Access expiry set to ${nextExpiry.trim()} for ${targetEmail}`
          : `Cleared temporary access expiry for ${targetEmail}`
      );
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
              {isHospitality
                ? 'Zero passwords · Waiters, Order Takers, Kitchen KDS & Host Desk sign in with FaceID / TouchID / YubiKey'
                : 'Zero passwords · Team members, Coordinators & Auditors sign in with FaceID / TouchID / YubiKey'}
            </div>
          </div>
        </div>
        <div style={{ display: 'flex', gap: 6, alignItems: 'center', flexWrap: 'wrap' }}>
          <span className="badge badge-ok">
            <ShieldCheck size={12} /> {passkeyOnly ? 'Passkey-Only Enforced' : 'Password + Passkeys'}
          </span>
          {isOwner && (
            <button
              type="button"
              className="btn btn-sm"
              onClick={async () => {
                try {
                  const next = !passkeyOnly;
                  const stepupToken = await requestPasskeyStepupToken({
                    action: 'auth_policy',
                    passkey_only: next,
                    allow_synced_passkeys: true,
                  });
                  await postJson('/api/v3/auth/policy', { passkey_only: next, stepup_token: stepupToken });
                  setPasskeyOnly(next);
                  onNotify(
                    next
                      ? 'Auth policy sealed to Passkey-Only'
                      : 'Switched to Passkeys + Password Fallback'
                  );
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
                <input className="input" required aria-label="Staff name" placeholder={isHospitality ? 'e.g. Lukas Kellner' : 'e.g. Alex Meyer'} value={displayName} onChange={(e) => setDisplayName(e.target.value)} />
              </div>
              <div>
                <label className="field-label">Email / Login ID</label>
                <input className="input" required type="email" aria-label="Staff email" placeholder={isHospitality ? 'staff@restaurant.de' : 'member@organization.org'} value={email} onChange={(e) => setEmail(e.target.value)} />
              </div>
            </div>
            <div style={{ display: 'grid', gridTemplateColumns: '1.3fr 1fr', gap: 8 }}>
              <div>
                <label className="field-label">Software Access Role</label>
                <select className="select" aria-label="Software access role" value={role} onChange={(e) => setRole(e.target.value)}>
                  {visibleRoles.map((opt) => (
                    <option key={opt.value} value={opt.value}>{opt.label}</option>
                  ))}
                </select>
              </div>
              <div>
                <label className="field-label">{isHospitality ? 'Venue Scope Lock' : 'Location Scope Lock'}</label>
                <select className="select" aria-label={isHospitality ? 'Venue scope lock' : 'Location scope lock'} value={venueLock} onChange={(e) => setVenueLock(e.target.value)}>
                  <option value="">{isHospitality ? 'All Venues' : 'All Locations'}</option>
                  {venueOptions.map((v) => (
                    <option key={v} value={v}>{v}</option>
                  ))}
                </select>
              </div>
            </div>
            <div>
              <label htmlFor="staff-access-expires" className="field-label">Temporary Access Expires (optional)</label>
              <input
                id="staff-access-expires"
                type="date"
                className="input num"
                aria-label="Temporary access expires date"
                value={accessExpiresAt}
                onChange={(e) => setAccessExpiresAt(e.target.value)}
              />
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
                  Scan on {lastInvite.invite.display_name}&apos;s Phone / Tablet ({humanizeEnum(lastInvite.invite.role)})
                </div>
                {lastInvite.qr_svg && (
                  <div style={{ background: '#fff', padding: 10, borderRadius: 10, border: '1px solid var(--border)' }}>
                    <img
                      src={`data:image/svg+xml;utf8,${encodeURIComponent(lastInvite.qr_svg)}`}
                      alt={`Passkey invite QR code for ${lastInvite.invite.display_name}`}
                      width={180}
                      height={180}
                      style={{ display: 'block' }}
                    />
                  </div>
                )}
                <div style={{ display: 'flex', gap: 6, width: '100%' }}>
                  <input className="input mono" aria-label="Passkey enrollment URL" readOnly value={lastInvite.enroll_url} style={{ fontSize: 11 }} />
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

        {loadError && (
          <div role="alert" style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', gap: 10, padding: '8px 12px', borderRadius: 'var(--radius-sm)', border: '1px solid var(--danger)', color: 'var(--danger)', fontSize: 12.5 }}>
            <span>{loadError}</span>
            <button type="button" className="btn btn-sm" onClick={() => { setLoading(true); void loadStaff(); }}>Retry</button>
          </div>
        )}

        {loading ? (
          <div className="skeleton" style={{ height: 120 }} />
        ) : (
          <div className="table-wrap">
            <table className="data-table">
              <thead>
                <tr>
                  <th>Staff Account</th>
                  <th>Access Tier</th>
                  <th>{isHospitality ? 'Venue Scope' : 'Location Scope'}</th>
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
                      {acc.access_expires_at && (
                        <span
                          className={`badge ${acc.access_expires_at.slice(0, 10) < TODAY_ISO ? 'badge-danger' : 'badge-warn'} num`}
                          style={{ marginTop: 4, fontSize: 10.5 }}
                        >
                          <CalendarClock size={10} />{' '}
                          {acc.access_expires_at.slice(0, 10) < TODAY_ISO
                            ? `Expired ${acc.access_expires_at.slice(0, 10)}`
                            : `Expires ${acc.access_expires_at.slice(0, 10)}`}
                        </span>
                      )}
                    </td>
                    <td><span className="badge badge-info">{humanizeEnum(acc.role)}</span></td>
                    <td style={{ fontSize: 12 }}>
                      {acc.allowed_venues.length > 0 ? acc.allowed_venues.join(', ') : (isHospitality ? 'All Venues' : 'All Locations')}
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
                        <div style={{ display: 'flex', flexDirection: 'column', gap: 6, alignItems: 'flex-start' }}>
                          <div style={{ display: 'flex', gap: 6, flexWrap: 'wrap' }}>
                            <button
                              type="button"
                              className="btn btn-sm"
                              onClick={() => {
                                setEmail(acc.email);
                                setDisplayName(acc.display_name);
                                setRole(acc.role);
                                setVenueLock(acc.allowed_venues[0] ?? '');
                                setAccessExpiresAt((acc.access_expires_at ?? '').slice(0, 10));
                              }}
                            >
                              <QrCode size={12} /> Re-Invite
                            </button>
                            <button
                              type="button"
                              className="btn btn-sm"
                              onClick={() => {
                                if (editingExpiryEmail === acc.email) {
                                  setEditingExpiryEmail(null);
                                } else {
                                  setEditingExpiryEmail(acc.email);
                                  setExpiryDraft((acc.access_expires_at ?? '').slice(0, 10));
                                }
                              }}
                            >
                              <CalendarClock size={12} /> Expiry
                            </button>
                          </div>
                          {editingExpiryEmail === acc.email && (
                            <div style={{ display: 'flex', gap: 4, alignItems: 'center', flexWrap: 'wrap' }}>
                              <input
                                type="date"
                                className="input num"
                                style={{ width: 136, padding: '3px 6px', fontSize: 11.5 }}
                                aria-label={`Access expiry date for ${acc.display_name}`}
                                value={expiryDraft}
                                onChange={(e) => setExpiryDraft(e.target.value)}
                              />
                              <button
                                type="button"
                                className="btn btn-sm btn-primary"
                                onClick={() => void handleSaveExpiry(acc.email, expiryDraft)}
                              >
                                Save
                              </button>
                              {acc.access_expires_at && (
                                <button
                                  type="button"
                                  className="btn btn-sm"
                                  onClick={() => void handleSaveExpiry(acc.email, '')}
                                >
                                  Clear
                                </button>
                              )}
                            </div>
                          )}
                        </div>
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
