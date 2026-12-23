import { useEffect, useState } from 'react';
import { CalendarDays, Check, Clock, ShieldCheck } from 'lucide-react';
import type { MeetingPromiseRow, MeetingsOverviewPayload } from '../../types';
import { fmtEur, postJson } from '../../api';

interface Props {
  overview: MeetingsOverviewPayload;
  onOpenMeeting: (id: number) => void;
  onReload: () => Promise<void>;
  onNotify: (msg: string, isError?: boolean) => void;
}

export function MeetingBriefTab({ overview, onOpenMeeting, onReload, onNotify }: Props) {
  const { daily_brief: brief, weekly_digest: digest, recap_settings: rs, smtp_live } = overview;
  const [reviewMode, setReviewMode] = useState(rs.review_mode);
  const [clientSending, setClientSending] = useState(rs.client_sending);
  const [senderName, setSenderName] = useState(rs.sender_name);
  const [templateText, setTemplateText] = useState(rs.template_text);
  const [saving, setSaving] = useState(false);
  const [busyId, setBusyId] = useState<number | null>(null);

  useEffect(() => {
    setReviewMode(rs.review_mode);
    setClientSending(rs.client_sending);
    setSenderName(rs.sender_name);
    setTemplateText(rs.template_text);
  }, [rs.review_mode, rs.client_sending, rs.sender_name, rs.template_text]);

  const savedLiveUnlocked = rs.client_sending && !rs.review_mode && smtp_live;
  const hasUnsavedRecapChanges =
    reviewMode !== rs.review_mode ||
    clientSending !== rs.client_sending ||
    senderName !== rs.sender_name ||
    templateText !== rs.template_text;

  const markDone = async (p: MeetingPromiseRow) => {
    setBusyId(p.id);
    try {
      await postJson(`/api/v3/meetings/promises/${p.id}`, { status: 'done' });
      onNotify('Marked promise complete');
      await onReload();
    } catch (e) {
      onNotify(e instanceof Error ? e.message : String(e), true);
    } finally {
      setBusyId(null);
    }
  };

  const saveSettings = async () => {
    setSaving(true);
    try {
      await postJson('/api/v3/meetings/recap-settings', {
        review_mode: reviewMode,
        client_sending: clientSending,
        sender_name: senderName,
        template_text: templateText,
      });
      onNotify('Recap safety settings saved');
      await onReload();
    } catch (e) {
      onNotify(e instanceof Error ? e.message : String(e), true);
    } finally {
      setSaving(false);
    }
  };

  return (
    <div style={{ display: 'flex', flexDirection: 'column', gap: 16 }}>
      <div className="kpi-grid">
        <div className="card card-pad col-6" style={{ display: 'flex', flexDirection: 'column', gap: 12 }}>
          <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', gap: 8 }}>
            <h2 style={{ margin: 0, fontSize: 15 }}>Overdue Promises I Owe</h2>
            <span className={`badge ${brief.overdue_i_owe.length > 0 ? 'badge-warn' : 'badge-ok'}`}>
              {brief.overdue_i_owe.length} overdue
            </span>
          </div>
          {brief.overdue_i_owe.length === 0 ? (
            <p style={{ margin: 0, fontSize: 13, color: 'var(--ink-muted)' }}>
              Nothing overdue on your side today. All commitments are on track.
            </p>
          ) : (
            <div style={{ display: 'flex', flexDirection: 'column', gap: 8 }}>
              {brief.overdue_i_owe.map((p) => (
                <div
                  key={p.id}
                  style={{
                    display: 'flex',
                    justifyContent: 'space-between',
                    alignItems: 'center',
                    gap: 10,
                    padding: '10px 12px',
                    borderRadius: 10,
                    background: 'var(--surface-2)',
                    border: '1px solid var(--border)',
                  }}
                >
                  <div style={{ minWidth: 0 }}>
                    <div style={{ fontSize: 13, fontWeight: 500 }}>{p.text}</div>
                    <div style={{ fontSize: 12, color: 'var(--ink-muted)', marginTop: 2 }}>
                      {p.days_overdue}d overdue
                      {p.due_date ? `, due ${p.due_date}` : ''}
                    </div>
                  </div>
                  <div style={{ display: 'flex', gap: 6, flexShrink: 0 }}>
                    {p.meeting_id && (
                      <button type="button" className="btn btn-sm" onClick={() => onOpenMeeting(p.meeting_id!)}>
                        Call
                      </button>
                    )}
                    <button
                      type="button"
                      className="btn btn-sm btn-primary"
                      disabled={busyId === p.id}
                      onClick={() => void markDone(p)}
                    >
                      <Check size={12} /> Done
                    </button>
                  </div>
                </div>
              ))}
            </div>
          )}
        </div>

        <div className="card card-pad col-6" style={{ display: 'flex', flexDirection: 'column', gap: 12 }}>
          <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', gap: 8 }}>
            <h2 style={{ margin: 0, fontSize: 15 }}>Waiting On Others</h2>
            <span className="badge">{brief.waiting_they_owe.length} pending</span>
          </div>
          {brief.waiting_they_owe.length === 0 ? (
            <p style={{ margin: 0, fontSize: 13, color: 'var(--ink-muted)' }}>
              No external commitments have been waiting more than 3 days.
            </p>
          ) : (
            <div style={{ display: 'flex', flexDirection: 'column', gap: 8 }}>
              {brief.waiting_they_owe.map((p) => (
                <div
                  key={p.id}
                  style={{
                    display: 'flex',
                    justifyContent: 'space-between',
                    alignItems: 'center',
                    gap: 10,
                    padding: '10px 12px',
                    borderRadius: 10,
                    background: 'var(--surface-2)',
                    border: '1px solid var(--border)',
                  }}
                >
                  <div style={{ minWidth: 0 }}>
                    <div style={{ fontSize: 13, fontWeight: 500 }}>{p.text}</div>
                    <div style={{ fontSize: 12, color: 'var(--ink-muted)', marginTop: 2 }}>
                      {p.contact_name || p.owner_name || 'Attendee'}, open {p.days_open}d
                    </div>
                  </div>
                  <button
                    type="button"
                    className="btn btn-sm"
                    disabled={busyId === p.id}
                    onClick={() => void markDone(p)}
                  >
                    <Check size={12} /> Received
                  </button>
                </div>
              ))}
            </div>
          )}
        </div>
      </div>

      <div className="kpi-grid">
        <div className="card card-pad col-6" style={{ display: 'flex', flexDirection: 'column', gap: 10 }}>
          <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center' }}>
            <h2 style={{ margin: 0, fontSize: 15 }}>Today&apos;s Meetings ({brief.today_iso})</h2>
            <span className="badge">
              <CalendarDays size={12} /> {brief.todays_meetings.length} today
            </span>
          </div>
          {brief.todays_meetings.length === 0 ? (
            <p style={{ margin: 0, fontSize: 13, color: 'var(--ink-muted)' }}>
              No calls logged for today yet. Import a transcript or sync Wispr Flow via MCP.
            </p>
          ) : (
            brief.todays_meetings.map((m) => (
              <button
                key={m.id}
                type="button"
                className="btn"
                style={{ justifyContent: 'space-between', textAlign: 'start', padding: '10px 12px', height: 'auto' }}
                onClick={() => onOpenMeeting(m.id)}
              >
                <span style={{ display: 'flex', flexDirection: 'column', gap: 2 }}>
                  <strong>{m.title}</strong>
                  <span style={{ fontSize: 12, color: 'var(--ink-muted)', fontWeight: 400 }}>
                    {m.summary.slice(0, 110)}
                  </span>
                </span>
                {m.overall_score !== null && <span className="badge badge-ok">{m.overall_score}/10</span>}
              </button>
            ))
          )}
          <div style={{ fontSize: 12.5, color: 'var(--ink-muted)', paddingTop: 6, borderTop: '1px solid var(--border)' }}>
            Open CRM deals: <strong>{brief.open_deals_count}</strong> ({fmtEur(brief.open_deals_value_minor)})
          </div>
        </div>

        <div className="card card-pad col-6" style={{ display: 'flex', flexDirection: 'column', gap: 10 }}>
          <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center' }}>
            <h2 style={{ margin: 0, fontSize: 15 }}>Weekly Digest (7 days)</h2>
            <span className="badge">
              <Clock size={12} /> {digest.unmatched_speakers_total} unmatched speakers
            </span>
          </div>
          {digest.top_topics.length > 0 && (
            <div style={{ display: 'flex', gap: 6, flexWrap: 'wrap' }}>
              {digest.top_topics.map((topic) => (
                <span key={topic} className="badge">
                  {topic}
                </span>
              ))}
            </div>
          )}
          {digest.recent_decisions.length === 0 ? (
            <p style={{ margin: 0, fontSize: 13, color: 'var(--ink-muted)' }}>
              Decisions extracted from non-private calls appear here automatically.
            </p>
          ) : (
            <ul style={{ margin: 0, paddingInlineStart: 18, display: 'flex', flexDirection: 'column', gap: 6, fontSize: 13 }}>
              {digest.recent_decisions.map((d, idx) => (
                <li key={idx}>{d}</li>
              ))}
            </ul>
          )}
        </div>
      </div>

      <div className="card card-pad" style={{ display: 'flex', flexDirection: 'column', gap: 12 }}>
        <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', flexWrap: 'wrap', gap: 8 }}>
          <div>
            <h2 style={{ margin: 0, fontSize: 15 }}>Call Recap Email Safety Controls</h2>
            <p style={{ margin: '4px 0 0', fontSize: 12.5, color: 'var(--ink-muted)' }}>
              Review Mode stays ON and Client Sending stays OFF by default. Private calls and Do-Not-Disturb contacts are automatically excluded.
            </p>
          </div>
          <div style={{ display: 'flex', gap: 6, alignItems: 'center', flexWrap: 'wrap' }}>
            {hasUnsavedRecapChanges && <span className="badge badge-warn">Unsaved changes</span>}
            <span className={`badge ${savedLiveUnlocked ? 'badge-warn' : 'badge-ok'}`}>
              <ShieldCheck size={12} />{' '}
              {savedLiveUnlocked ? 'Live SMTP Unlocked' : 'Safe Draft Mode Active'}
            </span>
          </div>
        </div>

        <div style={{ display: 'grid', gridTemplateColumns: 'repeat(auto-fit, minmax(220px, 1fr))', gap: 12 }}>
          <label style={{ display: 'flex', alignItems: 'center', gap: 8, fontSize: 13, cursor: 'pointer' }}>
            <input type="checkbox" checked={reviewMode} onChange={(e) => setReviewMode(e.target.checked)} />
            <span>Review Mode (always park recaps as local Safe Drafts)</span>
          </label>
          <label style={{ display: 'flex', alignItems: 'center', gap: 8, fontSize: 13, cursor: 'pointer' }}>
            <input type="checkbox" checked={clientSending} onChange={(e) => setClientSending(e.target.checked)} />
            <span>Allow live client sending when SMTP is live</span>
          </label>
          <div>
            <label htmlFor="recap-sender-name" style={{ display: 'block', fontSize: 12, color: 'var(--ink-muted)', marginBottom: 4 }}>
              Sender signature name
            </label>
            <input
              id="recap-sender-name"
              className="input"
              value={senderName}
              onChange={(e) => setSenderName(e.target.value)}
              placeholder="Your name"
            />
          </div>
        </div>

        <div>
          <label htmlFor="recap-template-text" style={{ display: 'block', fontSize: 12, color: 'var(--ink-muted)', marginBottom: 4 }}>
            Recap template placeholders: {'{name}'}, {'{meeting_title}'}, {'{summary}'}, {'{my_tasks}'}, {'{their_tasks}'}, {'{sender_name}'}
          </label>
          <textarea
            id="recap-template-text"
            className="input"
            rows={5}
            value={templateText}
            onChange={(e) => setTemplateText(e.target.value)}
          />
        </div>

        <div style={{ display: 'flex', justifyContent: 'flex-end' }}>
          <button type="button" className="btn btn-primary" disabled={saving} onClick={() => void saveSettings()}>
            {saving ? 'Saving settings' : 'Save Recap Settings'}
          </button>
        </div>
      </div>
    </div>
  );
}
