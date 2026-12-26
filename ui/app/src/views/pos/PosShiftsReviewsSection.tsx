import { Plus, Star } from 'lucide-react';

export interface ServiceShift {
  id: number; venue_name: string; name: string; start_time: string; end_time: string;
  slot_interval_mins: number; turn_duration_mins: number; max_covers_per_slot: number;
  min_party_size: number; max_party_size: number; no_show_fee_minor: number;
}

export interface DiningReview {
  id: number; venue_name: string; guest_name: string; rating: number;
  comment: string; owner_reply: string; created_at: string;
}

interface Props {
  shifts: ServiceShift[];
  reviews: DiningReview[];
  canEditShifts: boolean;
  showShiftForm: boolean;
  onToggleShiftForm: () => void;
  shName: string;
  onShName: (v: string) => void;
  shStart: string;
  onShStart: (v: string) => void;
  shEnd: string;
  onShEnd: (v: string) => void;
  shCap: string;
  onShCap: (v: string) => void;
  shFeeEur: string;
  onShFeeEur: (v: string) => void;
  onSaveShift: (e: React.FormEvent) => void;
  replyDrafts: Record<number, string>;
  onReplyDraft: (id: number, text: string) => void;
  onSendReply: (id: number) => void;
}

export function PosShiftsReviewsSection({
  shifts, reviews, canEditShifts, showShiftForm, onToggleShiftForm,
  shName, onShName, shStart, onShStart, shEnd, onShEnd, shCap, onShCap, shFeeEur, onShFeeEur,
  onSaveShift, replyDrafts, onReplyDraft, onSendReply,
}: Props) {
  return (
    <div className="kpi-grid">
      <div className="card card-pad col-6">
        <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', marginBottom: 10 }}>
          <h3 className="card-title">Service Shifts &amp; Kitchen Pacing ({shifts.length})</h3>
          {canEditShifts && (
            <button type="button" className="btn btn-sm" onClick={onToggleShiftForm}>
              <Plus size={12} /> {showShiftForm ? 'Close' : 'Edit / Add Shift'}
            </button>
          )}
        </div>
        {showShiftForm && canEditShifts && (
          <form onSubmit={onSaveShift} className="form-grid-3" style={{ marginBottom: 10, padding: 8, borderRadius: 'var(--radius-sm)', background: 'var(--surface-2)', border: '1px solid var(--border)', alignItems: 'center' }}>
            <input className="input" value={shName} onChange={(e) => onShName(e.target.value)} aria-label="Shift" placeholder="Shift" required />
            <input className="input num" type="time" aria-label="Shift start time" value={shStart} onChange={(e) => onShStart(e.target.value)} required />
            <input className="input num" type="time" aria-label="Shift end time" value={shEnd} onChange={(e) => onShEnd(e.target.value)} required />
            <input className="input num" type="number" min={1} aria-label="Max covers per slot" value={shCap} onChange={(e) => onShCap(e.target.value)} title="Max covers/slot" />
            <input className="input num" type="number" min={0} aria-label="No-show fee EUR" value={shFeeEur} onChange={(e) => onShFeeEur(e.target.value)} title="No-show €" />
            <button type="submit" className="btn btn-sm btn-primary">Save</button>
          </form>
        )}
        <div style={{ display: 'flex', flexDirection: 'column', gap: 8 }}>
          {shifts.map((s) => (
            <div key={s.id} style={{ padding: 10, borderRadius: 'var(--radius-sm)', border: '1px solid var(--border)', background: 'var(--surface-2)', display: 'flex', justifyContent: 'space-between', alignItems: 'center', flexWrap: 'wrap', gap: 8 }}>
              <div>
                <strong style={{ fontSize: 13 }}>{s.venue_name} · {s.name}</strong>
                <div className="num" style={{ fontSize: 11.5, color: 'var(--ink-muted)' }}>
                  {s.start_time}-{s.end_time}, every {s.slot_interval_mins}m, {s.turn_duration_mins}m turn, party {s.min_party_size}-{s.max_party_size}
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
                    aria-label={`Owner reply to ${rv.guest_name}`}
                    placeholder="Write owner reply…"
                    value={replyDrafts[rv.id] ?? ''}
                    onChange={(e) => onReplyDraft(rv.id, e.target.value)}
                  />
                  <button type="button" className="btn btn-sm btn-primary" onClick={() => onSendReply(rv.id)}>
                    Reply
                  </button>
                </div>
              ) : null}
            </div>
          ))}
        </div>
      </div>
    </div>
  );
}
