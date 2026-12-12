import { BookMarked, MessageCircle, Send, Sparkles, StickyNote } from 'lucide-react';
import type { InboxSnippet } from '../../types';

interface Props {
  replyChannel: string;
  isInternalNote: boolean;
  draft: string;
  sending: boolean;
  aiDrafting: boolean;
  aiSuggestions: string[];
  showSnippets: boolean;
  snippets: InboxSnippet[];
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
  onChannelChange,
  onInternalNoteChange,
  onDraftChange,
  onSubmit,
  onAiAssist,
  onPickSuggestion,
  onToggleSnippets,
  onPickSnippet,
}: Props) {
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
            Internal note
          </button>
        </div>

        <div style={{ display: 'flex', alignItems: 'center', gap: 6 }}>
          {!isInternalNote && (
            <select
              className="select"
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
          <button type="button" className="btn btn-sm" disabled={aiDrafting} onClick={() => onAiAssist('draft_reply')}>
            <Sparkles size={13} /> {aiDrafting ? 'Working…' : 'AI Draft'}
          </button>
          <button type="button" className="btn btn-sm" disabled={aiDrafting} onClick={() => onAiAssist('suggest_replies')}>
            3 Replies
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

      <div style={{ display: 'flex', gap: 8 }}>
        <input
          className="input"
          placeholder={
            isInternalNote
              ? 'Internal note for your team (never sent to guest)...'
              : `Reply via ${replyChannel.toUpperCase()}...`
          }
          value={draft}
          onChange={(e) => onDraftChange(e.target.value)}
        />
        <button type="submit" className="btn btn-primary" disabled={sending || !draft.trim()}>
          <Send size={14} />
          {isInternalNote ? 'Log note' : 'Send'}
        </button>
      </div>
    </form>
  );
}
