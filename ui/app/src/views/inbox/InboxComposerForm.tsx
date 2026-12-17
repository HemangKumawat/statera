import { BookMarked, Lock, MessageCircle, PenLine, Send, ShieldCheck, StickyNote } from 'lucide-react';
import type { InboxSnippet, TransportsStatus } from '../../types';

interface Props {
  replyChannel: string;
  isInternalNote: boolean;
  draft: string;
  sending: boolean;
  aiDrafting: boolean;
  aiSuggestions: string[];
  showSnippets: boolean;
  snippets: InboxSnippet[];
  transports?: TransportsStatus | null;
  contactName?: string;
  contactEmail?: string;
  contactDnd?: boolean;
  onChannelChange: (ch: string) => void;
  onInternalNoteChange: (internal: boolean) => void;
  onDraftChange: (text: string) => void;
  onSubmit: (e: React.FormEvent) => void;
  onAiAssist: (mode: 'draft_reply' | 'suggest_replies' | 'internal_note') => void;
  onPickSuggestion: (text: string) => void;
  onToggleSnippets: () => void;
  onPickSnippet: (body: string) => void;
}

export function InboxComposerForm({
  replyChannel,
  isInternalNote,
  draft,
  sending,
  aiDrafting,
  aiSuggestions,
  showSnippets,
  snippets,
  transports,
  contactName,
  contactEmail,
  contactDnd = false,
  onChannelChange,
  onInternalNoteChange,
  onDraftChange,
  onSubmit,
  onAiAssist,
  onPickSuggestion,
  onToggleSnippets,
  onPickSnippet,
}: Props) {
  const emailLiveSend = transports?.send_mode === 'live_send' && Boolean(transports?.smtp_configured);
  const isDraftEmail = !isInternalNote && replyChannel === 'email' && !emailLiveSend;

  let stripTone: 'draft' | 'live' | 'blocked' | '' = '';
  let stripText = '';
  let submitLabel = 'Send';
  let submitClass = 'btn btn-primary';

  if (isInternalNote) {
    stripTone = 'draft';
    stripText = 'Private team note: saved inside Statera only, never sent to the guest.';
    submitLabel = 'Save Note';
    submitClass = 'btn btn-draft';
  } else if (contactDnd) {
    stripTone = 'blocked';
    stripText = `Do-Not-Disturb is active for ${contactName || 'this contact'}: outbound delivery is paused until unlocked.`;
    submitLabel = 'Paused (DND)';
    submitClass = 'btn';
  } else if (isDraftEmail) {
    stripTone = 'draft';
    stripText = 'Safe Draft Mode: saves your reply locally without sending externally. Enable Live Send in Mailbox Settings whenever ready.';
    submitLabel = 'Save Draft';
    submitClass = 'btn btn-draft';
  } else if (replyChannel === 'email') {
    stripTone = 'live';
    stripText = `Sends live email to ${contactEmail || contactName || 'recipient'} via ${transports?.email_address || 'your connected mailbox'}.`;
    submitLabel = 'Send Email';
    submitClass = 'btn btn-primary';
  } else {
    stripTone = '';
    stripText = `Queues ${replyChannel.toUpperCase()} reply for ${contactName || 'contact'} through your configured channel.`;
    submitLabel = 'Send Reply';
    submitClass = 'btn btn-primary';
  }

  return (
    <form
      onSubmit={onSubmit}
      style={{
        padding: 14,
        borderTop: '1px solid var(--border)',
        background: 'var(--surface)',
        display: 'flex',
        flexDirection: 'column',
        gap: 10,
      }}
    >
      <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', flexWrap: 'wrap', gap: 8 }}>
        <div className="seg-toggle">
          <button
            type="button"
            className={`seg-btn ${!isInternalNote ? 'active' : ''}`}
            onClick={() => onInternalNoteChange(false)}
          >
            <MessageCircle size={12} style={{ marginRight: 4 }} />
            Guest reply
          </button>
          <button
            type="button"
            className={`seg-btn ${isInternalNote ? 'active' : ''}`}
            onClick={() => onInternalNoteChange(true)}
          >
            <StickyNote size={12} style={{ marginRight: 4 }} />
            Team note
          </button>
        </div>

        <div style={{ display: 'flex', alignItems: 'center', gap: 6, flexWrap: 'wrap' }}>
          {!isInternalNote && (
            <select
              className="select"
              aria-label="Reply channel"
              style={{ width: 150, minHeight: 30, padding: '4px 8px', fontSize: 12 }}
              value={replyChannel}
              onChange={(e) => onChannelChange(e.target.value)}
            >
              <option value="email">Email</option>
              <option value="whatsapp">WhatsApp</option>
              <option value="sms">SMS</option>
              <option value="fb">Facebook / IG</option>
              <option value="gmb">Google Review Reply</option>
            </select>
          )}
          <button
            type="button"
            className="btn btn-sm"
            disabled={aiDrafting}
            onClick={() => onAiAssist('draft_reply')}
            title="Drafts text into the box below, sends nothing automatically"
          >
            <PenLine size={13} /> {aiDrafting ? 'Drafting…' : 'AI Draft'}
          </button>
          <button type="button" className="btn btn-sm" disabled={aiDrafting} onClick={() => onAiAssist('suggest_replies')}>
            3 Ideas
          </button>
          <button type="button" className="btn btn-sm" onClick={onToggleSnippets}>
            <BookMarked size={13} /> Snippets ({snippets.length})
          </button>
        </div>
      </div>

      {aiSuggestions.length > 0 && (
        <div style={{ display: 'flex', gap: 6, flexWrap: 'wrap', padding: 8, background: 'var(--brand-soft)', borderRadius: 'var(--radius-sm)' }}>
          {aiSuggestions.map((sg, idx) => (
            <button key={idx} type="button" className="btn btn-sm" onClick={() => onPickSuggestion(sg)}>
              {sg.slice(0, 72)}…
            </button>
          ))}
        </div>
      )}

      {showSnippets && (
        <div style={{ display: 'flex', gap: 6, flexWrap: 'wrap', padding: 8, background: 'var(--surface-2)', borderRadius: 'var(--radius-sm)' }}>
          {snippets.map((sn) => (
            <button key={sn.id} type="button" className="btn btn-sm" onClick={() => onPickSnippet(sn.body)}>
              {sn.title}
            </button>
          ))}
        </div>
      )}

      <div className={`consequence-strip ${stripTone}`} data-testid="inbox-consequence-strip">
        {contactDnd && !isInternalNote ? (
          <Lock size={14} style={{ color: 'var(--danger)', flexShrink: 0 }} />
        ) : (
          <ShieldCheck size={14} style={{ color: stripTone === 'live' ? 'var(--brand)' : 'var(--draft)', flexShrink: 0 }} />
        )}
        <span>{stripText}</span>
      </div>

      <div style={{ display: 'flex', gap: 8 }}>
        <input
          className="input"
          aria-label={isInternalNote ? 'Internal team note' : 'Reply message'}
          placeholder={
            isInternalNote
              ? 'Write a private note for your team…'
              : `Write a ${replyChannel.toUpperCase()} reply for ${contactName || 'this contact'}…`
          }
          value={draft}
          onChange={(e) => onDraftChange(e.target.value)}
        />
        <button
          type="submit"
          className={submitClass}
          disabled={sending || !draft.trim() || (contactDnd && !isInternalNote)}
          data-testid="inbox-submit-btn"
        >
          <Send size={14} />
          {submitLabel}
        </button>
      </div>
    </form>
  );
}
