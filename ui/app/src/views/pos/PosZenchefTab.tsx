import { useCallback, useEffect, useMemo, useState } from 'react';
import { AlertTriangle, CalendarCheck2, CheckCircle2, Clock, Code2, Copy, Plus, Star, UserCheck, Users, XCircle } from 'lucide-react';
import type { BootstrapPayload } from '../../types';
import { postJson } from '../../api';

interface ServiceShift {
  id: number; venue_name: string; name: string; start_time: string; end_time: string;
  slot_interval_mins: number; turn_duration_mins: number; max_covers_per_slot: number;
  min_party_size: number; max_party_size: number; no_show_fee_minor: number;
}
interface HostReservation {
  id: number; table_id: number; combined_table_ids: number[]; venue_name: string; table_label: string;
  guest_name: string; guest_email: string; guest_phone: string; party_size: number; res_date: string;
  start_time: string; end_time: string; status: string; dining_stage: string; dietary_tags: string;
  source: string; notes: string; manage_token: string; guest_no_show_count: number;
  guest_visit_count: number; guest_vip: boolean;
}
interface WaitlistItem {
  id: number; venue_name: string; res_date: string; desired_time: string;
  guest_name: string; guest_phone: string; party_size: number; notes: string; status: string;
}
interface DiningReview {
  id: number; venue_name: string; guest_name: string; rating: number;
  comment: string; owner_reply: string; created_at: string;
}
interface Props {
  data: BootstrapPayload; selectedVenue: string; canEditShifts: boolean;
  onOpenTable?: (tableId: number) => void; onRefresh: () => Promise<void>;
  onNotify: (msg: string, isError?: boolean) => void;
}

const TODAY = new Intl.DateTimeFormat('en-CA', { timeZone: 'Europe/Berlin' }).format(new Date());

export function PosZenchefTab({ data, selectedVenue, canEditShifts, onOpenTable, onRefresh, onNotify }: Props) {
  const [date, setDate] = useState(TODAY);
  const [shifts, setShifts] = useState<ServiceShift[]>([]);
  const [reservations, setReservations] = useState<HostReservation[]>([]);
  const [waitlist, setWaitlist] = useState<WaitlistItem[]>([]);
  const [reviews, setReviews] = useState<DiningReview[]>([]);
  const [loading, setLoading] = useState(true);

  const venueOptions = useMemo(() => {
    const names = Array.from(new Set(data.pos_tables.map((t) => t.venue_name).filter(Boolean)));
    return names.length > 0 ? names : ['Main Venue'];
  }, [data.pos_tables]);

  const [showNewBook, setShowNewBook] = useState(false);
  const [bVenue, setBVenue] = useState(venueOptions[0]);
  const [bTime, setBTime] = useState('19:00');
  const [bParty, setBParty] = useState('4');
  const [bName, setBName] = useState('');
  const [bPhone, setBPhone] = useState('');
  const [bEmail, setBEmail] = useState('');
  const [bTags, setBTags] = useState('');
  const [replyDrafts, setReplyDrafts] = useState<Record<number, string>>({});
  const [showShiftForm, setShowShiftForm] = useState(false);
  const [shName, setShName] = useState('Dinner');
  const [shStart, setShStart] = useState('17:30');
  const [shEnd, setShEnd] = useState('22:30');
  const [shCap, setShCap] = useState('24');
  const [shFeeEur, setShFeeEur] = useState('25');

  const loadOverview = useCallback(async () => {
    try {
      const qs = new URLSearchParams({ date });
      if (selectedVenue !== 'ALL') qs.set('venue', selectedVenue);
      const res = await fetch(`/api/v3/zenchef/overview?${qs.toString()}`, { credentials: 'same-origin' });
      if (!res.ok) return;
      const d = (await res.json()) as {
        shifts?: ServiceShift[];
        reservations?: HostReservation[];
        waitlist?: WaitlistItem[];
        reviews?: DiningReview[];
      };
      setShifts(d.shifts ?? []);
      setReservations(d.reservations ?? []);
      setWaitlist(d.waitlist ?? []);
      setReviews(d.reviews ?? []);
    } finally {
      setLoading(false);
    }
  }, [date, selectedVenue]);

  useEffect(() => {
    void loadOverview();
  }, [loadOverview]);

  const setStage = async (id: number, stage: string, guestName: string, openTableId?: number) => {
    try {
      await postJson(`/api/v3/zenchef/reservations/${id}/stage`, { stage });
      onNotify(`${guestName} → ${stage}`);
      await Promise.all([loadOverview(), onRefresh()]);
      if (openTableId && onOpenTable) onOpenTable(openTableId);
    } catch (err) {
      onNotify(err instanceof Error ? err.message : String(err), true);
    }
  };

  const handleSaveShift = async (e: React.FormEvent) => {
    e.preventDefault();
    try {
      await postJson('/api/v3/zenchef/shifts', {
        venue_name: selectedVenue === 'ALL' ? venueOptions[0] : selectedVenue,
        name: shName.trim() || 'Dinner',
        start_time: shStart,
        end_time: shEnd,
        max_covers_per_slot: Number(shCap) || 24,
        no_show_fee_minor: Math.round((Number(shFeeEur) || 0) * 100),
      });
      setShowShiftForm(false);
      onNotify(`Saved pacing shift '${shName.trim()}'`);
      await loadOverview();
    } catch (err) {
      onNotify(err instanceof Error ? err.message : String(err), true);
    }
  };

  const handleQuickBook = async (e: React.FormEvent) => {
    e.preventDefault();
    try {
      const res = await postJson<{ reservation: HostReservation }>('/api/v3/zenchef/reservations', {
        venue_name: bVenue,
        res_date: date,
        start_time: bTime,
        party_size: Number(bParty) || 2,
        guest_name: bName.trim(),
        guest_email: bEmail.trim(),
        guest_phone: bPhone.trim(),
        dietary_tags: bTags.trim(),
        source: 'phone',
      });
      setBName('');
      setBPhone('');
      setBEmail('');
      setBTags('');
      setShowNewBook(false);
      onNotify(`Booked ${res.reservation.guest_name} at ${res.reservation.table_label}`);
      await Promise.all([loadOverview(), onRefresh()]);
    } catch (err) {
      onNotify(err instanceof Error ? err.message : String(err), true);
    }
  };

  const promoteWaitlist = async (waitlistId: number, tableId: number) => {
    if (!tableId) return;
    try {
      const res = await postJson<{ reservation: HostReservation }>(
        `/api/v3/zenchef/waitlist/${waitlistId}/promote`,
        { table_id: tableId }
      );
      onNotify(`Seated waitlist guest ${res.reservation.guest_name} at ${res.reservation.table_label}`);
      await Promise.all([loadOverview(), onRefresh()]);
    } catch (err) {
      onNotify(err instanceof Error ? err.message : String(err), true);
    }
  };

  const sendReviewReply = async (reviewId: number) => {
    const reply = (replyDrafts[reviewId] ?? '').trim();
    if (!reply) return;
    try {
      await postJson(`/api/v3/zenchef/reviews/${reviewId}/reply`, { reply });
      onNotify('Published owner reply to guest review');
      await loadOverview();
    } catch (err) {
      onNotify(err instanceof Error ? err.message : String(err), true);
    }
  };

  const activeCovers = reservations
    .filter((r) => !['cancelled', 'no_show'].includes(r.status))
    .reduce((s, r) => s + r.party_size, 0);
  const freeTables = data.pos_tables.filter(
    (t) => t.status === 'free' && (selectedVenue === 'ALL' || t.venue_name === selectedVenue)
  );
  const embedSnippet = `<script src="${window.location.origin}/reserve.js" data-venue="${selectedVenue === 'ALL' ? venueOptions[0] : selectedVenue}"></script>`;
  const avgStars = reviews.length > 0
    ? (reviews.reduce((s, r) => s + r.rating, 0) / reviews.length).toFixed(1)
    : '—';

  return (
    <div style={{ display: 'flex', flexDirection: 'column', gap: 16 }}>
      {/* Top KPI & Date Bar */}
      <div className="card card-pad" style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', flexWrap: 'wrap', gap: 12 }}>
        <div style={{ display: 'flex', alignItems: 'center', gap: 10, flexWrap: 'wrap' }}>
          <CalendarCheck2 size={18} style={{ color: 'var(--brand)' }} />
          <strong>Host Desk &amp; Reservations (0%-Fee Zenchef Replacement)</strong>
          <input type="date" className="input num" style={{ width: 155 }} value={date} onChange={(e) => setDate(e.target.value)} />
          <span className="badge badge-brand">{activeCovers} Covers Booked</span>
          <span className="badge badge-warn">{waitlist.length} Waitlist</span>
          <span className="badge badge-ok">★ {avgStars} ({reviews.length} Verified)</span>
        </div>
        <div style={{ display: 'flex', gap: 8 }}>
          <button type="button" className="btn btn-sm btn-primary" onClick={() => setShowNewBook((v) => !v)}>
            <Plus size={13} /> Phone / Walk-In Booking
          </button>
          <a className="btn btn-sm" href="/book" target="_blank" rel="noreferrer">Open Public /book</a>
        </div>
      </div>

      {showNewBook && (
        <form onSubmit={(e) => void handleQuickBook(e)} className="card card-pad" style={{ display: 'flex', flexDirection: 'column', gap: 10, borderColor: 'var(--brand)' }}>
          <div style={{ fontWeight: 700, fontSize: 13.5 }}>Quick Phone / Walk-In Table Reservation (Auto Best-Fit &amp; Table Combo)</div>
          <div style={{ display: 'grid', gridTemplateColumns: 'repeat(auto-fit, minmax(150px, 1fr))', gap: 8 }}>
            <select className="select" value={bVenue} onChange={(e) => setBVenue(e.target.value)}>
              {venueOptions.map((v) => <option key={v} value={v}>{v}</option>)}
            </select>
            <input className="input num" type="time" value={bTime} onChange={(e) => setBTime(e.target.value)} required />
            <input className="input num" type="number" min={1} max={24} value={bParty} onChange={(e) => setBParty(e.target.value)} aria-label="Guests" placeholder="Guests" required />
            <input className="input" aria-label="Guest Name *" placeholder="Guest Name *" value={bName} onChange={(e) => setBName(e.target.value)} required />
            <input className="input" aria-label="Phone / WhatsApp" placeholder="Phone / WhatsApp" value={bPhone} onChange={(e) => setBPhone(e.target.value)} />
            <input className="input" aria-label="Email (optional)" placeholder="Email (optional)" value={bEmail} onChange={(e) => setBEmail(e.target.value)} />
            <input className="input" aria-label="Dietary / Occasion (e.g. Vegan, Birthday)" placeholder="Dietary / Occasion (e.g. Vegan, Birthday)" value={bTags} onChange={(e) => setBTags(e.target.value)} />
          </div>
          <div style={{ display: 'flex', justifyContent: 'flex-end', gap: 8 }}>
            <button type="button" className="btn btn-sm" onClick={() => setShowNewBook(false)}>Cancel</button>
            <button type="submit" className="btn btn-sm btn-primary">Auto-Assign Table &amp; Reserve</button>
          </div>
        </form>
      )}

      {loading ? (
        <div className="skeleton" style={{ height: 220 }} />
      ) : (
        <div className="kpi-grid">
          {/* Reservation Book */}
          <div className="card col-8">
            <div className="card-head">
              <h3 className="card-title">Live Reservation Book · {date} ({reservations.length})</h3>
              <span style={{ fontSize: 11.5, color: 'var(--ink-muted)' }}>
                Booked → Confirmed → Arrived → Seated → Completed (Auto on POS Pay)
              </span>
            </div>
            <div className="table-wrap">
              <table className="data-table">
                <thead>
                  <tr>
                    <th>Time</th>
                    <th>Guest &amp; Tags</th>
                    <th>Party / Table</th>
                    <th>Stage</th>
                    <th>Host Actions</th>
                  </tr>
                </thead>
                <tbody>
                  {reservations.map((r) => (
                    <tr key={r.id}>
                      <td className="num" style={{ fontWeight: 700, whiteSpace: 'nowrap' }}>
                        <Clock size={12} style={{ verticalAlign: 'middle', marginRight: 3 }} />
                        {r.start_time}
                        <div style={{ fontSize: 10.5, color: 'var(--ink-muted)', fontWeight: 400 }}>{r.source}</div>
                      </td>
                      <td>
                        <div style={{ display: 'flex', alignItems: 'center', gap: 5, flexWrap: 'wrap' }}>
                          <strong>{r.guest_name}</strong>
                          {r.guest_vip && <span className="badge badge-brand">VIP</span>}
                          {r.guest_no_show_count > 0 && (
                            <span className="badge badge-danger" title="Prior no-show history">
                              <AlertTriangle size={10} /> {r.guest_no_show_count} No-Show
                            </span>
                          )}
                        </div>
                        <div style={{ fontSize: 11.5, color: 'var(--ink-muted)' }}>
                          {r.guest_phone || r.guest_email || 'Walk-in / Direct'}
                          {r.dietary_tags && <span style={{ color: 'var(--warn)', fontWeight: 600 }}> · {r.dietary_tags}</span>}
                        </div>
                      </td>
                      <td>
                        <div style={{ fontWeight: 700 }}>
                          <Users size={12} style={{ verticalAlign: 'middle', marginRight: 3 }} />
                          {r.party_size}p · {r.table_label}
                        </div>
                        <div style={{ fontSize: 11, color: 'var(--ink-muted)' }}>{r.venue_name}</div>
                      </td>
                      <td>
                        <span className={`badge ${r.status === 'seated' ? 'badge-brand' : r.dining_stage === 'confirmed' || r.status === 'completed' ? 'badge-ok' : r.status === 'no_show' || r.status === 'cancelled' ? 'badge-danger' : 'badge-warn'}`}>
                          {r.dining_stage}
                        </span>
                      </td>
                      <td>
                        <div style={{ display: 'flex', gap: 4, flexWrap: 'wrap' }}>
                          {r.status === 'booked' && r.dining_stage !== 'confirmed' && (
                            <button type="button" className="btn btn-sm" onClick={() => void setStage(r.id, 'confirmed', r.guest_name)}>
                              <CheckCircle2 size={11} /> Confirm
                            </button>
                          )}
                          {r.status === 'booked' && (
                            <button type="button" className="btn btn-sm btn-primary" onClick={() => void setStage(r.id, 'seated', r.guest_name, r.table_id)}>
                              <UserCheck size={11} /> Seat &amp; POS
                            </button>
                          )}
                          {r.status === 'seated' && onOpenTable && (
                            <button type="button" className="btn btn-sm btn-primary" onClick={() => onOpenTable(r.table_id)}>
                              Open POS
                            </button>
                          )}
                          {r.status === 'booked' && (
                            <button type="button" className="btn btn-sm" style={{ color: 'var(--danger)' }} onClick={() => void setStage(r.id, 'no_show', r.guest_name)}>
                              <XCircle size={11} /> No-Show
                            </button>
                          )}
                          {r.manage_token && (
                            <a className="btn btn-sm" href={`/booking/${r.manage_token}`} target="_blank" rel="noreferrer" title="Guest self-service link">
                              Link
                            </a>
                          )}
                        </div>
                      </td>
                    </tr>
                  ))}
                  {reservations.length === 0 && (
                    <tr>
                      <td colSpan={5} style={{ textAlign: 'center', color: 'var(--ink-muted)', padding: 24 }}>
                        No dining reservations for {date} yet. Add one above or book via /book.
                      </td>
                    </tr>
                  )}
                </tbody>
              </table>
            </div>
          </div>

          {/* Waitlist Auto-Fill & Embed Widget */}
          <div className="col-4" style={{ display: 'flex', flexDirection: 'column', gap: 14 }}>
            <div className="card card-pad">
              <h3 className="card-title" style={{ marginBottom: 10 }}>Live Waitlist Queue ({waitlist.length})</h3>
              <div style={{ display: 'flex', flexDirection: 'column', gap: 8 }}>
                {waitlist.map((w) => {
                  const fitting = freeTables.filter((t) => t.seats >= w.party_size && (!w.venue_name || t.venue_name === w.venue_name));
                  return (
                    <div key={w.id} style={{ padding: 10, borderRadius: 'var(--radius-sm)', border: '1px solid var(--border)', background: 'var(--surface-2)', display: 'flex', flexDirection: 'column', gap: 6 }}>
                      <div style={{ display: 'flex', justifyContent: 'space-between', fontWeight: 700, fontSize: 13 }}>
                        <span>{w.guest_name} ({w.party_size}p)</span>
                        <span className="num">{w.desired_time}</span>
                      </div>
                      <div style={{ fontSize: 11.5, color: 'var(--ink-muted)' }}>
                        {w.venue_name} {w.notes ? `· ${w.notes}` : ''}
                      </div>
                      {fitting.length > 0 ? (
                        <select
                          className="select"
                          defaultValue=""
                          onChange={(e) => {
                            if (e.target.value) void promoteWaitlist(w.id, Number(e.target.value));
                          }}
                        >
                          <option value="">Seat Immediately on Free Table…</option>
                          {fitting.map((t) => (
                            <option key={t.id} value={t.id}>
                              {t.label} ({t.seats} seats · {t.venue_name})
                            </option>
                          ))}
                        </select>
                      ) : (
                        <span className="badge badge-neutral" style={{ width: 'fit-content' }}>
                          Waiting for ≥{w.party_size}-seat table to clear
                        </span>
                      )}
                    </div>
                  );
                })}
                {waitlist.length === 0 && (
                  <div style={{ fontSize: 12.5, color: 'var(--ink-muted)' }}>No guests waiting right now.</div>
                )}
              </div>
            </div>

            <div className="card card-pad">
              <div style={{ display: 'flex', alignItems: 'center', gap: 6, fontWeight: 700, fontSize: 13, marginBottom: 6 }}>
                <Code2 size={14} style={{ color: 'var(--brand)' }} />
                1-Line Zero-Commission Website Embed
              </div>
              <div style={{ fontSize: 11.5, color: 'var(--ink-muted)', marginBottom: 8 }}>
                Drop on your OWN domain: 0% booking fees, zero Zenchef domain lock-in.
              </div>
              <div style={{ display: 'flex', gap: 6 }}>
                <input className="input mono" readOnly value={embedSnippet} style={{ fontSize: 10.5 }} />
                <button
                  type="button"
                  className="btn btn-sm"
                  onClick={() => {
                    void navigator.clipboard?.writeText(embedSnippet);
                    onNotify('Copied /reserve.js embed snippet');
                  }}
                >
                  <Copy size={12} />
                </button>
              </div>
            </div>
          </div>
        </div>
      )}

      {/* Service Pacing Shifts & Verified Reviews */}
      <div className="kpi-grid">
        <div className="card card-pad col-6">
          <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', marginBottom: 10 }}>
            <h3 className="card-title">Service Shifts &amp; Kitchen Pacing ({shifts.length})</h3>
            {canEditShifts && (
              <button type="button" className="btn btn-sm" onClick={() => setShowShiftForm((v) => !v)}>
                <Plus size={12} /> {showShiftForm ? 'Close' : 'Edit / Add Shift'}
              </button>
            )}
          </div>
          {showShiftForm && canEditShifts && (
            <form onSubmit={(e) => void handleSaveShift(e)} style={{ display: 'grid', gridTemplateColumns: '1fr 82px 82px 68px 68px auto', gap: 6, marginBottom: 10, padding: 8, borderRadius: 'var(--radius-sm)', background: 'var(--surface-2)', border: '1px solid var(--border)' }}>
              <input className="input" value={shName} onChange={(e) => setShName(e.target.value)} aria-label="Shift" placeholder="Shift" required />
              <input className="input num" type="time" value={shStart} onChange={(e) => setShStart(e.target.value)} required />
              <input className="input num" type="time" value={shEnd} onChange={(e) => setShEnd(e.target.value)} required />
              <input className="input num" type="number" min={1} value={shCap} onChange={(e) => setShCap(e.target.value)} title="Max covers/slot" />
              <input className="input num" type="number" min={0} value={shFeeEur} onChange={(e) => setShFeeEur(e.target.value)} title="No-show €" />
              <button type="submit" className="btn btn-sm btn-primary">Save</button>
            </form>
          )}
          <div style={{ display: 'flex', flexDirection: 'column', gap: 8 }}>
            {shifts.map((s) => (
              <div key={s.id} style={{ padding: 10, borderRadius: 'var(--radius-sm)', border: '1px solid var(--border)', background: 'var(--surface-2)', display: 'flex', justifyContent: 'space-between', alignItems: 'center', flexWrap: 'wrap', gap: 8 }}>
                <div>
                  <strong style={{ fontSize: 13 }}>{s.venue_name} · {s.name}</strong>
                  <div className="num" style={{ fontSize: 11.5, color: 'var(--ink-muted)' }}>
                    {s.start_time}–{s.end_time}, every {s.slot_interval_mins}m, {s.turn_duration_mins}m turn, party {s.min_party_size}–{s.max_party_size}
                  </div>
                </div>
                <div style={{ display: 'flex', gap: 6 }}>
                  <span className="badge badge-info">Max {s.max_covers_per_slot} covers/slot</span>
                  {s.no_show_fee_minor > 0 && (
                    <span className="badge badge-warn">No-Show €{(s.no_show_fee_minor / 100).toFixed(0)}</span>
                  )}
                </div>
              </div>
            ))}
          </div>
        </div>

        <div className="card card-pad col-6">
          <h3 className="card-title" style={{ marginBottom: 10 }}>Verified Post-Dining Guest Reviews ({reviews.length})</h3>
          <div style={{ display: 'flex', flexDirection: 'column', gap: 10 }}>
            {reviews.slice(0, 5).map((rv) => (
              <div key={rv.id} style={{ padding: 10, borderRadius: 'var(--radius-sm)', border: '1px solid var(--border)', background: 'var(--surface-2)' }}>
                <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center' }}>
                  <strong style={{ fontSize: 13 }}>{rv.guest_name} · {rv.venue_name}</strong>
                  <span className="badge badge-ok"><Star size={11} /> {rv.rating}/5</span>
                </div>
                <div style={{ fontSize: 12.5, marginTop: 4 }}>{rv.comment}</div>
                {rv.owner_reply ? (
                  <div style={{ fontSize: 11.5, color: 'var(--brand)', marginTop: 6 }}>
                    <strong>Owner reply:</strong> {rv.owner_reply}
                  </div>
                ) : canEditShifts ? (
                  <div style={{ display: 'flex', gap: 6, marginTop: 6 }}>
                    <input
                      className="input"
                      placeholder="Write owner reply…"
                      value={replyDrafts[rv.id] ?? ''}
                      onChange={(e) => setReplyDrafts((d) => ({ ...d, [rv.id]: e.target.value }))}
                    />
                    <button type="button" className="btn btn-sm btn-primary" onClick={() => void sendReviewReply(rv.id)}>
                      Reply
                    </button>
                  </div>
                ) : null}
              </div>
            ))}
          </div>
        </div>
      </div>
    </div>
  );
}
