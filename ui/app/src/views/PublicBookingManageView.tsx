import { useEffect, useState } from 'react';
import { CalendarDays, CheckCircle2, Clock, Star, Users, XCircle } from 'lucide-react';
import { postJson } from '../api';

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
}

export function PublicBookingManageView({ token }: { token: string }) {
  const [resv, setResv] = useState<ManagedReservation | null>(null);
  const [loading, setLoading] = useState(true);
  const [busy, setBusy] = useState(false);
  const [msg, setMsg] = useState('');
  const [error, setError] = useState('');

  const [rating, setRating] = useState(5);
  const [comment, setComment] = useState('');
  const [reviewed, setReviewed] = useState(false);

  useEffect(() => {
    void fetch(`/api/v3/public/booking/${encodeURIComponent(token)}`)
      .then(async (r) => {
        const d = (await r.json().catch(() => ({}))) as { ok?: boolean; error?: string; reservation?: ManagedReservation };
        if (!r.ok || d.ok === false || !d.reservation) {
          throw new Error(d.error ?? 'Reservation link not found.');
        }
        setResv(d.reservation);
      })
      .catch((err: unknown) => setError(err instanceof Error ? err.message : String(err)))
      .finally(() => setLoading(false));
  }, [token]);

  const runAction = async (action: 'confirm' | 'cancel') => {
    setBusy(true);
    setError('');
    try {
      const out = await postJson<{ reservation: ManagedReservation }>(
        `/api/v3/public/booking/${encodeURIComponent(token)}/action`,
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

  const submitReview = async (e: React.FormEvent) => {
    e.preventDefault();
    setBusy(true);
    setError('');
    try {
      await postJson(`/api/v3/public/booking/${encodeURIComponent(token)}/review`, {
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
            <div style={{ color: 'var(--danger)', fontSize: 13 }}>{error || 'Booking not found.'}</div>
          ) : (
            <>
              <div style={{ padding: 14, borderRadius: 'var(--radius-sm)', background: 'var(--surface-2)', border: '1px solid var(--border)' }}>
                <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', gap: 8 }}>
                  <strong style={{ fontSize: 16 }}>{resv.venue_name}</strong>
                  <span className={`badge ${resv.status === 'cancelled' ? 'badge-danger' : resv.dining_stage === 'confirmed' || resv.status === 'seated' ? 'badge-ok' : 'badge-warn'}`}>
                    {resv.dining_stage}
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
                <div style={{ padding: 10, borderRadius: 'var(--radius-sm)', background: 'var(--danger-soft)', color: 'var(--danger)', fontSize: 13 }}>
                  {error}
                </div>
              )}

              {resv.status !== 'cancelled' && resv.status !== 'completed' && (
                <div style={{ display: 'grid', gridTemplateColumns: '1fr 1fr', gap: 10 }}>
                  <button
                    type="button"
                    className="btn btn-primary btn-lg"
                    disabled={busy || resv.dining_stage === 'confirmed'}
                    onClick={() => void runAction('confirm')}
                  >
                    <CheckCircle2 size={15} /> {resv.dining_stage === 'confirmed' ? 'Confirmed' : 'Confirm Attendance'}
                  </button>
                  <button
                    type="button"
                    className="btn btn-lg"
                    style={{ color: 'var(--danger)', borderColor: 'var(--danger)' }}
                    disabled={busy}
                    onClick={() => void runAction('cancel')}
                  >
                    <XCircle size={15} /> Cancel Table
                  </button>
                </div>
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
                    placeholder="How were the food, service, and ambiance?"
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
      </div>
    </main>
  );
}
