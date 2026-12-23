import { CalendarDays, CheckCircle2, Mail, Phone, Star, Tag } from 'lucide-react';
import type { AppRoute, BanquetBooking, Contact, Opportunity } from '../../types';
import { fmtDateTime, fmtEur, humanizeEnum, postJson } from '../../api';

interface Props {
  contact: Contact | undefined;
  deals: Opportunity[];
  bookings: BanquetBooking[];
  banquetEnabled?: boolean;
  marketingEnabled?: boolean;
  onNavigate: (route: AppRoute) => void;
  onNotify: (msg: string, isError?: boolean) => void;
}

export function ContactInspectorPane({
  contact,
  deals,
  bookings,
  banquetEnabled = false,
  marketingEnabled = false,
  onNavigate,
  onNotify,
}: Props) {
  return (
    <div className="inbox-pane" style={{ padding: 16, gap: 16, overflowY: 'auto' }}>
      {contact && (
        <>
          <div>
            <div style={{ fontSize: 11.5, fontWeight: 600, color: 'var(--ink-muted)', marginBottom: 4 }}>
              Contact 360°
            </div>
            <div style={{ fontSize: 16, fontWeight: 700 }}>{contact.name}</div>
            <div style={{ display: 'flex', gap: 6, marginTop: 8, flexWrap: 'wrap' }}>
              <span className="badge badge-brand">Score {contact.lead_score}/100</span>
              <span className="badge badge-neutral">{contact.segment}</span>
              {contact.global_dnd ? (
                <span className="badge badge-danger">DND Locked</span>
              ) : (
                <span className="badge badge-neutral" title="Not on global Do-Not-Disturb; marketing broadcasts still require explicit DSGVO opt-in consent">
                  <CheckCircle2 size={11} /> Not DND (Transactional)
                </span>
              )}
            </div>
          </div>

          <div style={{ display: 'flex', flexDirection: 'column', gap: 6, fontSize: 12.5, borderTop: '1px solid var(--border)', paddingTop: 12 }}>
            <div style={{ display: 'flex', alignItems: 'center', gap: 8 }}>
              <Mail size={14} style={{ color: 'var(--ink-muted)' }} />
              <span>{contact.email_lower || '—'}</span>
            </div>
            <div style={{ display: 'flex', alignItems: 'center', gap: 8 }}>
              <Phone size={14} style={{ color: 'var(--ink-muted)' }} />
              <span className="num">{contact.phone_e164 || '—'}</span>
            </div>
            <div style={{ display: 'flex', alignItems: 'center', gap: 8 }}>
              <Tag size={14} style={{ color: 'var(--ink-muted)' }} />
              <span>
                Source:{' '}
                {contact.source_utm
                  ? contact.source_utm.replace(/_/g, ' ').replace(/\b\w/g, (c) => c.toUpperCase())
                  : 'Direct'}
              </span>
            </div>
          </div>

          <div style={{ borderTop: '1px solid var(--border)', paddingTop: 12 }}>
            <div style={{ fontWeight: 700, fontSize: 12.5, marginBottom: 8 }}>
              Active Deals ({deals.length})
            </div>
            <div style={{ display: 'flex', flexDirection: 'column', gap: 6 }}>
              {deals.map((d) => (
                <button
                  key={d.id}
                  type="button"
                  style={{ padding: 8, borderRadius: 'var(--radius-sm)', border: 0, width: '100%', textAlign: 'start', color: 'inherit', background: 'var(--surface-2)', cursor: 'pointer' }}
                  onClick={() => onNavigate('pipeline')}
                >
                  <div style={{ fontWeight: 600, fontSize: 12.5 }}>{d.title}</div>
                  <div style={{ display: 'flex', justifyContent: 'space-between', fontSize: 11.5, color: 'var(--ink-muted)', marginTop: 2 }}>
                    <span>{d.stage_name}</span>
                    <strong className="num">{fmtEur(d.monetary_value_minor)}</strong>
                  </div>
                </button>
              ))}
              {deals.length === 0 && (
                <div style={{ fontSize: 12, color: 'var(--ink-muted)' }}>No deals linked.</div>
              )}
            </div>
          </div>

          {banquetEnabled && (
            <div style={{ borderTop: '1px solid var(--border)', paddingTop: 12 }}>
              <div style={{ fontWeight: 700, fontSize: 12.5, marginBottom: 8 }}>
                Banquet Bookings ({bookings.length})
              </div>
              {bookings.map((b) => (
                <button
                  key={b.id}
                  type="button"
                  style={{ padding: 8, borderRadius: 'var(--radius-sm)', border: 0, width: '100%', textAlign: 'start', color: 'inherit', background: 'var(--surface-2)', marginBottom: 6, cursor: 'pointer' }}
                  onClick={() => onNavigate('banquet')}
                >
                  <div style={{ display: 'flex', alignItems: 'center', gap: 6, fontWeight: 600, fontSize: 12.5 }}>
                    <CalendarDays size={13} />
                    {b.room_name}
                  </div>
                  <div style={{ fontSize: 11.5, color: 'var(--ink-muted)', marginTop: 2 }}>
                    {fmtDateTime(b.occ_from)}, {b.guests} guests ({humanizeEnum(b.state)})
                  </div>
                </button>
              ))}
            </div>
          )}

          {marketingEnabled && (
            <div style={{ borderTop: '1px solid var(--border)', paddingTop: 12, display: 'flex', flexDirection: 'column', gap: 6 }}>
              <button
                type="button"
                className="btn btn-sm"
                disabled={contact.global_dnd}
                title={contact.global_dnd ? 'Paused while Do-Not-Disturb is active for this contact' : 'Queue a Google review invite'}
                onClick={async () => {
                  try {
                    const res = await postJson<{ ok: boolean; result?: { created: boolean; reason: string } }>(
                      '/api/v2/reviews/request',
                      { contact_id: contact.id, channel: 'whatsapp', source_doc: `inbox-${contact.id}-${Date.now()}` }
                    );
                    const r = res.result?.reason ?? 'queued';
                    const msg = r === 'recorded_no_destination' ? 'Review request recorded (add phone/email to dispatch)'
                      : r === 'queued_safe_draft' ? 'Review request saved as safe draft (transport not live)'
                      : 'Review request queued for dispatch';
                    onNotify(res.ok ? msg : `Review blocked: ${humanizeEnum(r)}`, !res.ok);
                  } catch (err) {
                    onNotify(String(err), true);
                  }
                }}
              >
                <Star size={13} /> Queue Google Review Invite
              </button>
            </div>
          )}
        </>
      )}
    </div>
  );
}
