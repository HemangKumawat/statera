import { useState } from 'react';
import { Send } from 'lucide-react';
import { postJson } from '../../api';

interface Props {
  meetingId: number;
  initialEmail: string;
  initialSubject: string;
  willSendLive: boolean;
  onSaved: () => Promise<void>;
  onNotify: (msg: string, isError?: boolean) => void;
}

export function MeetingRecapComposer({
  meetingId,
  initialEmail,
  initialSubject,
  willSendLive,
  onSaved,
  onNotify,
}: Props) {
  const [recapEmail, setRecapEmail] = useState(initialEmail);
  const [recapSubject, setRecapSubject] = useState(initialSubject);
  const [recapPreview, setRecapPreview] = useState('');
  const [busy, setBusy] = useState(false);

  const submitRecap = async (sendNow: boolean) => {
    setBusy(true);
    try {
      const res = await postJson<{ safe_draft: boolean; body: string; recipient_email: string }>(
        `/api/v3/meetings/${meetingId}/recap-draft`,
        {
          recipient_email: recapEmail.trim(),
          subject: recapSubject.trim(),
          send_now: sendNow,
        }
      );
      setRecapPreview(res.body);
      onNotify(
        res.safe_draft
          ? `Safe Draft saved locally for ${res.recipient_email}`
          : `Queued live recap email to ${res.recipient_email}`
      );
      await onSaved();
    } catch (e) {
      onNotify(e instanceof Error ? e.message : String(e), true);
    } finally {
      setBusy(false);
    }
  };

  return (
    <div
      style={{
        padding: 12,
        borderRadius: 12,
        border: '1px solid var(--border)',
        background: 'var(--surface-2)',
        display: 'flex',
        flexDirection: 'column',
        gap: 10,
      }}
    >
      <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', flexWrap: 'wrap', gap: 8 }}>
        <strong style={{ fontSize: 13.5 }}>Call Recap Email Composer</strong>
        <span
          className={`badge ${willSendLive ? 'badge-warn' : 'badge-ok'}`}
          style={{ whiteSpace: 'normal', textAlign: 'start', lineHeight: 1.35 }}
        >
          {willSendLive
            ? 'Live SMTP unlocked: clicking queues outbound delivery'
            : 'Safe Draft Mode: saves locally, zero emails sent'}
        </span>
      </div>
      <div style={{ display: 'grid', gridTemplateColumns: 'repeat(auto-fit, minmax(200px, 1fr))', gap: 8 }}>
        <div>
          <label htmlFor="recap-to" style={{ display: 'block', fontSize: 12, color: 'var(--ink-muted)', marginBottom: 4 }}>
            Recipient email
          </label>
          <input
            id="recap-to"
            type="email"
            className="input"
            value={recapEmail}
            onChange={(e) => setRecapEmail(e.target.value)}
            placeholder="name@company.de"
          />
        </div>
        <div>
          <label htmlFor="recap-subj" style={{ display: 'block', fontSize: 12, color: 'var(--ink-muted)', marginBottom: 4 }}>
            Subject
          </label>
          <input
            id="recap-subj"
            className="input"
            value={recapSubject}
            onChange={(e) => setRecapSubject(e.target.value)}
          />
        </div>
      </div>
      <div style={{ display: 'flex', gap: 8, flexWrap: 'wrap' }}>
        <button
          type="button"
          className="btn btn-sm btn-primary"
          disabled={busy || !recapEmail.trim()}
          onClick={() => void submitRecap(willSendLive)}
        >
          <Send size={13} /> {willSendLive ? 'Queue Recap Email' : 'Save Safe Recap Draft'}
        </button>
      </div>
      {recapPreview && (
        <pre
          style={{
            margin: 0,
            padding: 10,
            borderRadius: 8,
            background: 'var(--surface)',
            border: '1px solid var(--border)',
            fontSize: 12,
            whiteSpace: 'pre-wrap',
            fontFamily: 'inherit',
          }}
        >
          {recapPreview}
        </pre>
      )}
    </div>
  );
}
