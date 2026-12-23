import { useEffect, useState } from 'react';
import { CalendarDays, CheckCircle2, Clock, Star, Users, XCircle } from 'lucide-react';
import { PublicLegalFooter } from '../components/PublicLegalFooter';
import { postPublicJson } from '../api';

interface ManagedReservation {
  id: number;
  venue_name: string;
  table_label: string;
  guest_name: string;
  party_size: number;
  res_date: string;
  start_time: string;
  end_time: string;
  status: string;
  dining_stage: string;
  dietary_tags: string;
  notes: string;
  manage_token?: string;
}

const formatDiningStage = (stage: string) =>
  ({
    requested: 'Requested',
    confirmed: 'Confirmed',
    seated: 'Seated',
    mains_served: 'Mains Served',
    dessert: 'Dessert',
    check_requested: 'Check Requested',
    completed: 'Completed',
    cancelled: 'Cancelled',
    no_show: 'No-Show',
  }[stage] ?? stage.replaceAll('_', ' ').replace(/\b\w/g, (c) => c.toUpperCase()));

export function PublicBookingManageView({ token }: { token: string }) {
  const [activeToken, setActiveToken] = useState(token);
  const [resv, setResv] = useState<ManagedReservation | null>(null);
  const [companyId, setCompanyId] = useState<number | null>(null);
  const [loading, setLoading] = useState(true);
  const [busy, setBusy] = useState(false);
  const [msg, setMsg] = useState('');
  const [error, setError] = useState('');

  const [rating, setRating] = useState(5);
  const [comment, setComment] = useState('');
  const [reviewed, setReviewed] = useState(false);
  const [showModify, setShowModify] = useState(false);
  const [modDate, setModDate] = useState('');
  const [modTime, setModTime] = useState('');
  const [modParty, setModParty] = useState('2');
  const [availSlots, setAvailSlots] = useState<string[]>([]);

  useEffect(() => {
    setActiveToken(token);
  }, [token]);

  useEffect(() => {
    if (!showModify || !resv || !modDate) return;
    const controller = new AbortController();
    setAvailSlots([]);
    setError('');
    const qs = new URLSearchParams({ venue: resv.venue_name, date: modDate, party_size: modParty || '2' });
    void fetch(`/api/v3/public/reservations/availability?${qs.toString()}`, { signal: controller.signal })
      .then((r) => {
        if (!r.ok) throw new Error(`HTTP ${r.status}`);
        return r.json();
      })
      .then((d: { slots?: Array<{ start: string; available: boolean }> }) => {
        if (controller.signal.aborted) return;
        const list = Array.from(new Set((d.slots ?? []).filter((s) => s.available || s.start === resv.start_time).map((s) => s.start)));
        setAvailSlots(list);
        if (list.length > 0 && !list.includes(modTime)) setModTime(list[0]);
      })
      .catch((err) => {
        if (!controller.signal.aborted && !(err instanceof DOMException && err.name === 'AbortError')) {
          setAvailSlots([]);
          setError(`Could not load available times: ${err instanceof Error ? err.message : String(err)}`);
        }
      });
    return () => controller.abort();
  }, [showModify, resv, modDate, modParty]);

  useEffect(() => {
    const controller = new AbortController();
    setLoading(true);
    setResv(null);
    setCompanyId(null);
    setError('');
    void fetch(`/api/v3/public/booking/${encodeURIComponent(activeToken)}`, { signal: controller.signal })
      .then(async (r) => {
        const d = (await r.json().catch(() => ({}))) as { ok?: boolean; error?: string; company_id?: number; reservation?: ManagedReservation };
        if (controller.signal.aborted) return;
        if (!r.ok || d.ok === false || !d.reservation) {
          throw new Error(d.error ?? 'Reservation link not found.');
        }
        setResv(d.reservation);
        setCompanyId(d.company_id ?? null);
        setModDate(d.reservation.res_date);
        setModTime(d.reservation.start_time);
        setModParty(String(d.reservation.party_size));
      })
      .catch((err: unknown) => {
        if (!controller.signal.aborted) setError(err instanceof Error ? err.message : String(err));
      })
      .finally(() => {
        if (!controller.signal.aborted) setLoading(false);
      });
    return () => controller.abort();
  }, [activeToken]);

  const runAction = async (action: 'confirm' | 'cancel') => {
    setBusy(true);
    setError('');
    try {
      const out = await postPublicJson<{ reservation: ManagedReservation }>(
        `/api/v3/public/booking/${encodeURIComponent(activeToken)}/action`,
        { action }
      );
      setResv(out.reservation);
      setMsg(
        action === 'confirm'
          ? 'Thank you! Your attendance is confirmed on the host desk.'
          : 'Reservation cancelled — your table has been released immediately.'
      );
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setBusy(false);
    }
  };

  const submitModify = async (e: React.FormEvent) => {
    e.preventDefault();
    setBusy(true);
    setError('');
    try {
      const out = await postPublicJson<{ reservation: ManagedReservation; manage_path?: string }>(
        `/api/v3/public/booking/${encodeURIComponent(activeToken)}/modify`,
        { res_date: modDate, start_time: modTime, party_size: Number(modParty) || 2 }
      );
      setResv(out.reservation);
      const nextToken = out.reservation.manage_token || out.manage_path?.split('/booking/')[1];
      if (nextToken) setActiveToken(nextToken);
      setShowModify(false);
      setMsg(`Updated reservation to ${out.reservation.res_date} ${out.reservation.start_time} (${out.reservation.party_size}p · ${out.reservation.table_label}).`);
      if (out.manage_path && out.manage_path !== window.location.pathname) {
        window.history.replaceState(null, '', out.manage_path);
      }
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setBusy(false);
    }
  };

  const submitReview = async (e: React.FormEvent) => {
    e.preventDefault();
    setBusy(true);
    setError('');
    try {
      await postPublicJson(`/api/v3/public/booking/${encodeURIComponent(activeToken)}/review`, {
        rating,
        food_rating: rating,
        service_rating: rating,
        ambiance_rating: rating,
        comment: comment.trim(),
      });
      setReviewed(true);
      setMsg('Thank you for your verified guest review!');
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setBusy(false);
    }
  };

  return (
    <main style={{ maxWidth: 560, margin: '36px auto', padding: '0 16px 48px' }}>
      <div className="card">
        <div className="card-head" style={{ background: 'var(--surface-2)' }}>
          <div>
            <h1 style={{ margin: 0, fontSize: 17, fontWeight: 800 }}>Manage Your Table Reservation</h1>
            <div style={{ fontSize: 12, color: 'var(--ink-muted)' }}>
              Direct zero-commission booking · Live synced with restaurant floor
            </div>
          </div>
          <a className="btn btn-sm" href="/book">Book Another</a>
        </div>

        <div className="card-pad" style={{ display: 'flex', flexDirection: 'column', gap: 14 }}>
          {loading ? (
            <div className="skeleton" style={{ height: 180 }} />
          ) : !resv ? (
            <div role="alert" style={{ color: 'var(--danger)', fontSize: 13 }}>{error || 'Booking not found.'}</div>
          ) : (
            <>
              <div style={{ padding: 14, borderRadius: 'var(--radius-sm)', background: 'var(--surface-2)', border: '1px solid var(--border)' }}>
                <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', gap: 8 }}>
                  <strong style={{ fontSize: 16 }}>{resv.venue_name}</strong>
                  <span className={`badge ${resv.status === 'cancelled' ? 'badge-danger' : resv.dining_stage === 'confirmed' || resv.status === 'seated' ? 'badge-ok' : 'badge-warn'}`}>
                    {formatDiningStage(resv.dining_stage)}
                  </span>
                </div>
                <div style={{ display: 'flex', gap: 14, flexWrap: 'wrap', marginTop: 8, fontSize: 13 }}>
                  <span style={{ display: 'flex', alignItems: 'center', gap: 4 }}>
                    <CalendarDays size={14} /> {resv.res_date}
                  </span>
                  <span style={{ display: 'flex', alignItems: 'center', gap: 4 }}>
                    <Clock size={14} /> {resv.start_time}–{resv.end_time}
                  </span>
                  <span style={{ display: 'flex', alignItems: 'center', gap: 4 }}>
                    <Users size={14} /> {resv.party_size} guests · {resv.table_label}
                  </span>
                </div>
                <div style={{ fontSize: 12.5, color: 'var(--ink-muted)', marginTop: 6 }}>
                  Guest: <strong>{resv.guest_name}</strong>
                  {resv.dietary_tags && <> · Notes: {resv.dietary_tags}</>}
                </div>
              </div>

              {msg && (
                <div style={{ padding: 10, borderRadius: 'var(--radius-sm)', background: 'var(--surface-2)', border: '1px solid var(--ok)', color: 'var(--ok)', fontSize: 13, fontWeight: 600 }}>
                  {msg}
                </div>
              )}
              {error && (
                <div role="alert" style={{ padding: 10, borderRadius: 'var(--radius-sm)', background: 'var(--danger-soft)', color: 'var(--danger)', fontSize: 13 }}>
                  {error}
                </div>
              )}

              {resv.status === 'seated' && (
                <div style={{ padding: 10, borderRadius: 'var(--radius-sm)', background: 'var(--surface-2)', border: '1px solid var(--border)', fontSize: 13 }}>
                  You are currently seated at <strong>{resv.table_label}</strong>. Please speak with your host or server for any changes.
                </div>
              )}

              {resv.status === 'booked' && (
                <>
                  <div style={{ display: 'grid', gridTemplateColumns: '1fr 1fr 1fr', gap: 8 }}>
                    <button
                      type="button"
                      className="btn btn-primary"
                      disabled={busy || resv.dining_stage === 'confirmed'}
                      onClick={() => void runAction('confirm')}
                    >
                      <CheckCircle2 size={15} /> {resv.dining_stage === 'confirmed' ? 'Confirmed' : 'Confirm'}
                    </button>
                    <button type="button" className="btn" disabled={busy} onClick={() => setShowModify((v) => !v)}>
                      <Clock size={15} /> {showModify ? 'Close' : 'Modify'}
                    </button>
                    <button
                      type="button"
                      className="btn"
                      style={{ color: 'var(--danger)', borderColor: 'var(--danger)' }}
                      disabled={busy}
                      onClick={() => void runAction('cancel')}
                    >
                      <XCircle size={15} /> Cancel
                    </button>
                  </div>
                  {showModify && (
                    <form onSubmit={(e) => void submitModify(e)} style={{ display: 'grid', gridTemplateColumns: '1fr 100px 80px auto', gap: 8, padding: 10, borderRadius: 'var(--radius-sm)', background: 'var(--surface-2)', border: '1px solid var(--border)', alignItems: 'end' }}>
                      <div><label htmlFor="mod-resv-date" className="field-label">Date</label><input id="mod-resv-date" type="date" className="input num" value={modDate} onChange={(e) => setModDate(e.target.value)} required /></div>
                      <div>
                        <label htmlFor="mod-resv-time" className="field-label">Time</label>
                        {availSlots.length > 0 ? (
                          <select id="mod-resv-time" aria-label="Reservation time slot" className="select num" value={availSlots.includes(modTime) ? modTime : availSlots[0]} onChange={(e) => setModTime(e.target.value)}>
                            {availSlots.map((s) => <option key={s} value={s}>{s}</option>)}
                          </select>
                        ) : (
                          <input id="mod-resv-time" type="time" className="input num" value={modTime} onChange={(e) => setModTime(e.target.value)} required />
                        )}
                      </div>
                      <div><label htmlFor="mod-resv-party" className="field-label">Guests</label><input id="mod-resv-party" type="number" min={1} max={24} className="input num" value={modParty} onChange={(e) => setModParty(e.target.value)} required /></div>
                      <button type="submit" className="btn btn-primary btn-sm" disabled={busy}>Save</button>
                    </form>
                  )}
                </>
              )}

              {!reviewed && resv.status !== 'cancelled' && (
                <form
                  onSubmit={(e) => void submitReview(e)}
                  style={{ paddingTop: 14, borderTop: '1px solid var(--border)', display: 'flex', flexDirection: 'column', gap: 10 }}
                >
                  <div style={{ fontWeight: 700, fontSize: 13.5 }}>Share a Verified Dining Review</div>
                  <div style={{ display: 'flex', gap: 6 }}>
                    {[1, 2, 3, 4, 5].map((n) => (
                      <button
                        key={n}
                        type="button"
                        aria-pressed={rating === n}
                        className={`btn btn-sm ${rating >= n ? 'btn-primary' : ''}`}
                        onClick={() => setRating(n)}
                      >
                        <Star size={13} /> {n}
                      </button>
                    ))}
                  </div>
                  <textarea
                    className="input"
                    rows={3}
                    aria-label="How were the food, service, and ambiance?" placeholder="How were the food, service, and ambiance?"
                    value={comment}
                    onChange={(e) => setComment(e.target.value)}
                  />
                  <button type="submit" className="btn btn-primary" disabled={busy}>
                    Submit Verified Review
                  </button>
                </form>
              )}
            </>
          )}
        </div>
        <PublicLegalFooter companyId={companyId} />
      </div>
    </main>
  );
}
