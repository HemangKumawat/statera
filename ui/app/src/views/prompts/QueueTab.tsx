import { useMemo, useState } from 'react';
import { CheckCircle2, Copy, Play, RotateCcw, Send } from 'lucide-react';
import type { PromptCommonsOverview, PromptTaskItem } from '../../types';
import { postJson } from '../../api';

type FilterKey = 'all' | 'open' | 'assigned' | 'completed' | 'mine' | 'assigned_me';

interface Props {
  data: PromptCommonsOverview;
  isOwner: boolean;
  onChanged: () => Promise<void>;
  onNotify: (msg: string, isError?: boolean) => void;
}

export function QueueTab({ data, isOwner, onChanged, onNotify }: Props) {
  const [filter, setFilter] = useState<FilterKey>('all');
  const [title, setTitle] = useState('');
  const [promptBody, setPromptBody] = useState('');
  const [expectedOutput, setExpectedOutput] = useState('');
  const [preferredTools, setPreferredTools] = useState('');
  const [isHeavy, setIsHeavy] = useState(true);
  const [internalOnly, setInternalOnly] = useState(false);
  const [submitting, setSubmitting] = useState(false);
  const [busyId, setBusyId] = useState<number | null>(null);
  const [draftResults, setDraftResults] = useState<Record<number, string>>({});

  const visible = useMemo(() => {
    return data.tasks.filter((t) => {
      if (filter === 'open') return t.status === 'open';
      if (filter === 'assigned') return t.status === 'assigned';
      if (filter === 'completed') return t.status === 'completed';
      if (filter === 'mine') return t.requester_id === data.my_user_id;
      if (filter === 'assigned_me') return t.status === 'assigned' && t.assigned_donor_id === data.my_user_id;
      return true;
    });
  }, [data.tasks, data.my_user_id, filter]);

  async function handleSubmit(e: React.FormEvent) {
    e.preventDefault();
    if (!title.trim() || !promptBody.trim()) {
      onNotify('Enter a short title and your mega-prompt text.', true);
      return;
    }
    setSubmitting(true);
    try {
      await postJson('/api/v3/prompts/submit', {
        title: title.trim(),
        prompt_body: promptBody,
        expected_output: expectedOutput.trim(),
        sensitivity: internalOnly ? 'internal_team' : 'public_community',
        is_heavy: isHeavy,
        preferred_tools: preferredTools.trim(),
        tags: '',
      });
      setTitle('');
      setPromptBody('');
      setExpectedOutput('');
      setPreferredTools('');
      onNotify('Mega-prompt added to AI Commons verbatim.');
      await onChanged();
    } catch (err) {
      onNotify(err instanceof Error ? err.message : 'Submit failed', true);
    } finally {
      setSubmitting(false);
    }
  }

  async function runAction(id: number, endpoint: string, body: Record<string, unknown>, okMsg: string) {
    setBusyId(id);
    try {
      await postJson(`/api/v3/prompts/${id}/${endpoint}`, body);
      onNotify(okMsg);
      await onChanged();
    } catch (err) {
      onNotify(err instanceof Error ? err.message : 'Action failed', true);
    } finally {
      setBusyId(null);
    }
  }

  function copyText(text: string, label: string) {
    void navigator.clipboard.writeText(text).then(
      () => onNotify(`${label} copied to clipboard.`),
      () => onNotify('Could not copy automatically — select and copy manually.', true)
    );
  }

  function renderCard(t: PromptTaskItem) {
    const isMineAssigned = t.status === 'assigned' && t.assigned_donor_id === data.my_user_id;
    const canComplete = (t.status === 'assigned' && (isMineAssigned || isOwner)) || (t.status === 'open' && (data.my_donor.opted_in || isOwner));
    const resultDraft = draftResults[t.id] ?? '';

    return (
      <article
        key={t.id}
        className="card card-pad"
        style={{ display: 'flex', flexDirection: 'column', gap: 10 }}
        data-testid={`prompt-card-${t.id}`}
      >
        <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'flex-start', gap: 8, flexWrap: 'wrap' }}>
          <div style={{ display: 'flex', flexDirection: 'column', gap: 4 }}>
            <strong style={{ fontSize: 15, color: 'var(--ink)' }}>{t.title}</strong>
            <div style={{ display: 'flex', gap: 6, flexWrap: 'wrap', alignItems: 'center' }}>
              <span className={`badge ${t.status === 'completed' ? 'badge-ok' : t.status === 'assigned' ? 'badge-warn' : ''}`}>
                {t.status === 'open' ? 'Open' : t.status === 'assigned' ? 'Assigned' : 'Completed'}
              </span>
              {t.is_heavy && <span className="badge">Heavy Mega-Prompt</span>}
              {t.sensitivity === 'internal_team' && <span className="badge">Internal Team</span>}
              {t.preferred_tools && <span className="badge">{t.preferred_tools}</span>}
              <span style={{ fontSize: 12, color: 'var(--ink-muted)' }}>From {t.requester_email || `User #${t.requester_id}`}</span>
              {t.assigned_donor_email && t.status === 'assigned' && (
                <span style={{ fontSize: 12, color: 'var(--ink-secondary)' }}>Picked up by {t.assigned_donor_email}</span>
              )}
            </div>
          </div>
          <button
            type="button"
            className="btn btn-sm"
            onClick={() => copyText(t.prompt_body, 'Prompt')}
          >
            <Copy size={13} /> Copy Prompt
          </button>
        </div>

        <pre
          style={{
            margin: 0,
            padding: 12,
            borderRadius: 10,
            background: 'var(--surface-2)',
            border: '1px solid var(--border)',
            whiteSpace: 'pre-wrap',
            fontFamily: 'inherit',
            fontSize: 13,
            lineHeight: 1.5,
            maxHeight: 220,
            overflowY: 'auto',
            color: 'var(--ink)',
          }}
        >
          {t.prompt_body}
        </pre>

        {t.expected_output && (
          <div style={{ fontSize: 12.5, color: 'var(--ink-secondary)' }}>
            <strong>Expected format:</strong> {t.expected_output}
          </div>
        )}

        {t.status === 'completed' && t.result_md && (
          <div style={{ display: 'flex', flexDirection: 'column', gap: 6 }}>
            <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', gap: 8 }}>
              <span style={{ fontSize: 12.5, fontWeight: 600, color: 'var(--ink)' }}>
                Finished Result {t.completed_by_email ? `from ${t.completed_by_email}` : ''}
              </span>
              <button type="button" className="btn btn-sm" onClick={() => copyText(t.result_md, 'Result')}>
                <Copy size={13} /> Copy Result
              </button>
            </div>
            <pre
              style={{
                margin: 0,
                padding: 12,
                borderRadius: 10,
                background: 'var(--surface-2)',
                border: '1px solid var(--border)',
                whiteSpace: 'pre-wrap',
                fontFamily: 'inherit',
                fontSize: 13,
                lineHeight: 1.55,
                maxHeight: 280,
                overflowY: 'auto',
                color: 'var(--ink)',
              }}
            >
              {t.result_md}
            </pre>
          </div>
        )}

        {t.status !== 'completed' && (
          <div style={{ display: 'flex', flexDirection: 'column', gap: 8 }}>
            <div style={{ display: 'flex', gap: 8, flexWrap: 'wrap' }}>
              {t.status === 'open' && (
                <button
                  type="button"
                  className="btn btn-sm btn-primary"
                  disabled={busyId === t.id}
                  onClick={() => void runAction(t.id, 'claim', {}, 'Prompt claimed for 6 hours.')}
                >
                  <Play size={13} /> Claim &amp; Run on My AI
                </button>
              )}
              {t.status === 'assigned' && (isMineAssigned || isOwner) && (
                <button
                  type="button"
                  className="btn btn-sm"
                  disabled={busyId === t.id}
                  onClick={() => void runAction(t.id, 'release', {}, 'Prompt returned to open queue.')}
                >
                  <RotateCcw size={13} /> Release Back to Queue
                </button>
              )}
            </div>

            {canComplete && (
              <div style={{ display: 'flex', flexDirection: 'column', gap: 6 }}>
                <label style={{ display: 'flex', flexDirection: 'column', gap: 4, fontSize: 12.5, color: 'var(--ink-secondary)' }}>
                  Finished AI Output
                  <textarea
                    rows={3}
                    className="input"
                    placeholder="Paste the AI output here to finish this request..."
                    value={resultDraft}
                    onChange={(e) => setDraftResults((prev) => ({ ...prev, [t.id]: e.target.value }))}
                  />
                </label>
                <div>
                  <button
                    type="button"
                    className="btn btn-sm btn-primary"
                    disabled={busyId === t.id || !resultDraft.trim()}
                    onClick={() =>
                      void runAction(t.id, 'complete', { result_md: resultDraft }, 'Result delivered and requester notified.')
                    }
                  >
                    <CheckCircle2 size={13} /> Submit Finished Result
                  </button>
                </div>
              </div>
            )}
          </div>
        )}
      </article>
    );
  }

  return (
    <div style={{ display: 'flex', flexDirection: 'column', gap: 16 }}>
      <form
        onSubmit={(e) => void handleSubmit(e)}
        className="card card-pad"
        style={{ display: 'flex', flexDirection: 'column', gap: 10 }}
      >
        <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', gap: 8, flexWrap: 'wrap' }}>
          <h3 style={{ margin: 0, fontSize: 16, color: 'var(--ink)' }}>Send a Mega-Prompt Request</h3>
          <span style={{ fontSize: 12, color: 'var(--ink-muted)' }}>
            Delivered verbatim. Safe, non-sensitive wording is the sender&rsquo;s responsibility.
          </span>
        </div>

        <div style={{ display: 'grid', gridTemplateColumns: 'repeat(auto-fit, minmax(220px, 1fr))', gap: 10 }}>
          <label style={{ display: 'flex', flexDirection: 'column', gap: 4, fontSize: 12.5, color: 'var(--ink-secondary)' }}>
            Request Title
            <input
              type="text"
              className="input"
              placeholder="e.g. Quarterly client outreach brief"
              value={title}
              onChange={(e) => setTitle(e.target.value)}
              required
            />
          </label>
          <label style={{ display: 'flex', flexDirection: 'column', gap: 4, fontSize: 12.5, color: 'var(--ink-secondary)' }}>
            Preferred AI Tool (optional)
            <input
              type="text"
              className="input"
              placeholder="e.g. Claude Opus, Gemini Deep Research"
              value={preferredTools}
              onChange={(e) => setPreferredTools(e.target.value)}
            />
          </label>
        </div>

        <label style={{ display: 'flex', flexDirection: 'column', gap: 4, fontSize: 12.5, color: 'var(--ink-secondary)' }}>
          Mega-Prompt (delivered verbatim)
          <textarea
            rows={5}
            className="input"
            placeholder="Paste your exact mega-prompt here — delivered byte-for-byte without modification..."
            value={promptBody}
            onChange={(e) => setPromptBody(e.target.value)}
            required
          />
        </label>

        <label style={{ display: 'flex', flexDirection: 'column', gap: 4, fontSize: 12.5, color: 'var(--ink-secondary)' }}>
          Expected Output Format (optional)
          <input
            type="text"
            className="input"
            placeholder="e.g. Markdown table + German copy"
            value={expectedOutput}
            onChange={(e) => setExpectedOutput(e.target.value)}
          />
        </label>

        <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', gap: 12, flexWrap: 'wrap' }}>
          <div style={{ display: 'flex', gap: 16, flexWrap: 'wrap', fontSize: 13, color: 'var(--ink-secondary)' }}>
            <label style={{ display: 'flex', alignItems: 'center', gap: 6, cursor: 'pointer' }}>
              <input type="checkbox" checked={isHeavy} onChange={(e) => setIsHeavy(e.target.checked)} />
              Heavy mega-prompt (prioritize for T-24h reset windows)
            </label>
            <label style={{ display: 'flex', alignItems: 'center', gap: 6, cursor: 'pointer' }}>
              <input type="checkbox" checked={internalOnly} onChange={(e) => setInternalOnly(e.target.checked)} />
              Internal team only
            </label>
          </div>
          <button type="submit" className="btn btn-primary" disabled={submitting}>
            <Send size={14} /> {submitting ? 'Sending...' : 'Add to Queue'}
          </button>
        </div>
      </form>

      <div style={{ display: 'flex', gap: 6, flexWrap: 'wrap' }}>
        {(
          [
            ['all', `All (${data.tasks.length})`],
            ['open', `Open (${data.counts.open})`],
            ['assigned', `Assigned (${data.counts.assigned})`],
            ['completed', `Completed (${data.counts.completed})`],
            ['mine', `My Requests (${data.counts.mine_requested})`],
            ['assigned_me', `Assigned to Me (${data.counts.mine_assigned})`],
          ] as const
        ).map(([k, label]) => (
          <button
            key={k}
            type="button"
            aria-pressed={filter === k}
            className={`btn btn-sm ${filter === k ? 'btn-primary' : ''}`}
            onClick={() => setFilter(k)}
          >
            {label}
          </button>
        ))}
      </div>

      {visible.length === 0 ? (
        <section className="card card-pad" style={{ color: 'var(--ink-secondary)', fontSize: 13.5 }}>
          No prompt requests match this filter yet.
        </section>
      ) : (
        <div style={{ display: 'flex', flexDirection: 'column', gap: 12 }}>
          {visible.map(renderCard)}
        </div>
      )}
    </div>
  );
}
