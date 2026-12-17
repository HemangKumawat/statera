import { useEffect, useState } from 'react';
import { GitBranch, Search, ShieldCheck } from 'lucide-react';
import type { IntroPathResolved, MeetingAskHit, MeetingContactChoice } from '../../types';
import { getJson, postJson } from '../../api';

interface Props {
  contacts: MeetingContactChoice[];
  onOpenMeeting: (id: number) => void;
  onNotify: (msg: string, isError?: boolean) => void;
}

const SUGGESTED_QUESTIONS = [
  'What pricing or budget was discussed?',
  'What concerns or hesitations came up?',
  'What did we promise to send next?',
];

export function MeetingAskGraphTab({ contacts, onOpenMeeting, onNotify }: Props) {
  const [question, setQuestion] = useState('');
  const [asking, setAsking] = useState(false);
  const [answer, setAnswer] = useState('');
  const [provider, setProvider] = useState('');
  const [citations, setCitations] = useState<MeetingAskHit[]>([]);

  const [fromId, setFromId] = useState<string>(contacts[0] ? String(contacts[0].id) : '');
  const [toId, setToId] = useState<string>(contacts.length >= 2 ? String(contacts[contacts.length - 1].id) : '');
  const [findingPath, setFindingPath] = useState(false);

  useEffect(() => {
    if (!fromId && contacts[0]) setFromId(String(contacts[0].id));
    if (!toId && contacts.length >= 2) setToId(String(contacts[contacts.length - 1].id));
  }, [contacts, fromId, toId]);
  const [pathResult, setPathResult] = useState<{ searched: boolean; path: IntroPathResolved | null }>({
    searched: false,
    path: null,
  });

  const runAsk = async (qText?: string) => {
    const q = (qText ?? question).trim();
    if (!q) return;
    setQuestion(q);
    setAsking(true);
    try {
      const res = await postJson<{ answer: string; provider: string; citations: MeetingAskHit[] }>(
        '/api/v3/meetings/ask',
        { question: q, limit: 8 }
      );
      setAnswer(res.answer);
      setProvider(res.provider);
      setCitations(res.citations ?? []);
    } catch (e) {
      onNotify(e instanceof Error ? e.message : String(e), true);
    } finally {
      setAsking(false);
    }
  };

  const findIntro = async () => {
    if (!fromId || !toId || fromId === toId) {
      onNotify('Pick two different contacts to compute a warm intro path', true);
      return;
    }
    setFindingPath(true);
    try {
      const res = await getJson<{ found: boolean; path: IntroPathResolved | null }>(
        `/api/v3/meetings/intro-path?from_contact_id=${encodeURIComponent(fromId)}&to_contact_id=${encodeURIComponent(toId)}`
      );
      setPathResult({ searched: true, path: res.path });
    } catch (e) {
      onNotify(e instanceof Error ? e.message : String(e), true);
    } finally {
      setFindingPath(false);
    }
  };

  return (
    <div style={{ display: 'flex', flexDirection: 'column', gap: 16 }}>
      <div className="card card-pad" style={{ display: 'flex', flexDirection: 'column', gap: 12 }}>
        <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', flexWrap: 'wrap', gap: 8 }}>
          <div>
            <h2 style={{ margin: 0, fontSize: 15 }}>Ask Your Meetings</h2>
            <p style={{ margin: '4px 0 0', fontSize: 12.5, color: 'var(--ink-muted)' }}>
              Grounded SQLite FTS5 search with optional local BYO-AI synthesis. Private meetings are strictly excluded.
            </p>
          </div>
          <span className="badge badge-ok">
            <ShieldCheck size={12} /> Non-private index only
          </span>
        </div>

        <form
          onSubmit={(e) => {
            e.preventDefault();
            void runAsk();
          }}
          style={{ display: 'flex', gap: 8, flexWrap: 'wrap' }}
        >
          <input
            aria-label="Ask a question across your non-private meetings"
            className="input"
            style={{ flex: 1, minWidth: 240 }}
            value={question}
            onChange={(e) => setQuestion(e.target.value)}
            placeholder="Ask about pricing, promises, acoustics, or next steps..."
          />
          <button type="submit" className="btn btn-primary" disabled={asking || !question.trim()}>
            <Search size={14} /> {asking ? 'Searching' : 'Ask Meetings'}
          </button>
        </form>

        <div style={{ display: 'flex', gap: 6, flexWrap: 'wrap' }}>
          {SUGGESTED_QUESTIONS.map((sq) => (
            <button key={sq} type="button" className="btn btn-sm" onClick={() => void runAsk(sq)}>
              {sq}
            </button>
          ))}
        </div>

        {answer && (
          <div
            style={{
              padding: 12,
              borderRadius: 12,
              background: 'var(--surface-2)',
              border: '1px solid var(--border)',
              display: 'flex',
              flexDirection: 'column',
              gap: 10,
            }}
          >
            <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center' }}>
              <strong style={{ fontSize: 13 }}>Grounded Answer</strong>
              {provider && <span className="badge">{provider}</span>}
            </div>
            <div style={{ whiteSpace: 'pre-wrap', fontSize: 13.5, lineHeight: 1.55 }}>{answer}</div>
            {citations.length > 0 && (
              <div style={{ display: 'flex', flexDirection: 'column', gap: 6 }}>
                <strong style={{ fontSize: 12.5, color: 'var(--ink-muted)' }}>
                  Citations ({citations.length})
                </strong>
                {citations.map((c, idx) => (
                  <button
                    key={`${c.meeting_id}-${c.chunk_index}-${idx}`}
                    type="button"
                    className="btn"
                    style={{
                      flexDirection: 'column',
                      alignItems: 'flex-start',
                      textAlign: 'left',
                      height: 'auto',
                      padding: '8px 10px',
                      gap: 4,
                    }}
                    onClick={() => onOpenMeeting(c.meeting_id)}
                  >
                    <strong style={{ fontSize: 12.5 }}>
                      Meeting #{c.meeting_id}: {c.meeting_title} ({c.occurred_at.slice(0, 10)})
                    </strong>
                    <span style={{ fontSize: 12, color: 'var(--ink-muted)', fontWeight: 400 }}>
                      {c.snippet.slice(0, 180)}
                    </span>
                  </button>
                ))}
              </div>
            )}
          </div>
        )}
      </div>

      <div className="card card-pad" style={{ display: 'flex', flexDirection: 'column', gap: 12 }}>
        <div>
          <h2 style={{ margin: 0, fontSize: 15 }}>Warmest Intro Path</h2>
          <p style={{ margin: '4px 0 0', fontSize: 12.5, color: 'var(--ink-muted)' }}>
            Finds the strongest chain of shared non-private meetings connecting any two CRM contacts.
          </p>
        </div>

        <div style={{ display: 'grid', gridTemplateColumns: 'repeat(auto-fit, minmax(200px, 1fr))', gap: 10, alignItems: 'end' }}>
          <div>
            <label htmlFor="intro-from" style={{ display: 'block', fontSize: 12, color: 'var(--ink-muted)', marginBottom: 4 }}>
              From contact
            </label>
            <select id="intro-from" className="input" value={fromId} onChange={(e) => setFromId(e.target.value)}>
              <option value="">Select contact</option>
              {contacts.map((c) => (
                <option key={c.id} value={String(c.id)}>
                  {c.name}
                </option>
              ))}
            </select>
          </div>
          <div>
            <label htmlFor="intro-to" style={{ display: 'block', fontSize: 12, color: 'var(--ink-muted)', marginBottom: 4 }}>
              To contact
            </label>
            <select id="intro-to" className="input" value={toId} onChange={(e) => setToId(e.target.value)}>
              <option value="">Select target contact</option>
              {contacts.map((c) => (
                <option key={c.id} value={String(c.id)}>
                  {c.name}
                </option>
              ))}
            </select>
          </div>
          <button type="button" className="btn btn-primary" disabled={findingPath || !fromId || !toId} onClick={() => void findIntro()}>
            <GitBranch size={14} /> {findingPath ? 'Computing path' : 'Find Warmest Path'}
          </button>
        </div>

        {pathResult.searched && !pathResult.path && (
          <p style={{ margin: 0, fontSize: 13, color: 'var(--ink-muted)' }}>
            No co-attendance path exists yet between these two contacts across non-private meetings.
          </p>
        )}

        {pathResult.path && (
          <div
            style={{
              padding: 12,
              borderRadius: 12,
              background: 'var(--surface-2)',
              border: '1px solid var(--border)',
              display: 'flex',
              flexDirection: 'column',
              gap: 8,
            }}
          >
            <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center' }}>
              <strong style={{ fontSize: 13.5 }}>
                {pathResult.path.from_name} to {pathResult.path.to_name}
              </strong>
              <span className="badge badge-ok">
                Warmth {Math.round(pathResult.path.total_warmth * 100)}% ({pathResult.path.hops.length} hops)
              </span>
            </div>
            {pathResult.path.hops.map((hop, idx) => (
              <div
                key={`${hop.from_contact_id}-${hop.to_contact_id}-${idx}`}
                style={{
                  padding: '8px 10px',
                  borderRadius: 8,
                  background: 'var(--surface)',
                  border: '1px solid var(--border)',
                  fontSize: 13,
                }}
              >
                <strong>
                  Step {idx + 1}: {hop.from_name} knows {hop.to_name}
                </strong>
                <div style={{ fontSize: 12, color: 'var(--ink-muted)', marginTop: 2 }}>
                  Shared {hop.shared_meetings} call(s), e.g. &ldquo;{hop.sample_meeting_title}&rdquo; (strength{' '}
                  {Math.round(hop.strength * 100)}%)
                </div>
              </div>
            ))}
          </div>
        )}
      </div>
    </div>
  );
}
