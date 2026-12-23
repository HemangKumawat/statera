import { useState } from 'react';
import { BarChart3, CheckCircle2, Lock, Plus } from 'lucide-react';
import type { FeaturePollItem, UpgradesOverviewPayload } from '../../types';
import { postJson } from '../../api';

interface Props {
  data: UpgradesOverviewPayload;
  onChanged: () => Promise<void>;
  onNotify: (msg: string, isError?: boolean) => void;
}

export function FeaturePollsTab({ data, onChanged, onNotify }: Props) {
  const [title, setTitle] = useState('');
  const [description, setDescription] = useState('');
  const [optionsText, setOptionsText] = useState(
    'Custom Invoice Templates\nShared Inbox Summary Helper\nAutomated Shift Scheduler\nVoice Meeting Recap Sync'
  );
  const [creating, setCreating] = useState(false);
  const [busyPollId, setBusyPollId] = useState<number | null>(null);

  async function createPoll(e: React.FormEvent) {
    e.preventDefault();
    const options = optionsText
      .split('\n')
      .map((s) => s.trim())
      .filter(Boolean);
    if (!title.trim() || options.length < 2) {
      onNotify('Enter a poll title and at least 2 options (one per line).', true);
      return;
    }
    setCreating(true);
    try {
      await postJson('/api/v3/upgrades/polls', {
        title: title.trim(),
        description: description.trim(),
        options,
      });
      setTitle('');
      setDescription('');
      onNotify('Feature priority poll published for the workspace.');
      await onChanged();
    } catch (err) {
      onNotify(err instanceof Error ? err.message : 'Could not publish poll', true);
    } finally {
      setCreating(false);
    }
  }

  async function vote(pollId: number, optionIdx: number) {
    setBusyPollId(pollId);
    try {
      await postJson(`/api/v3/upgrades/polls/${pollId}/vote`, { option_idx: optionIdx });
      onNotify('Your vote was recorded.');
      await onChanged();
    } catch (err) {
      onNotify(err instanceof Error ? err.message : 'Vote failed', true);
    } finally {
      setBusyPollId(null);
    }
  }

  async function closePoll(pollId: number) {
    setBusyPollId(pollId);
    try {
      await postJson(`/api/v3/upgrades/polls/${pollId}/close`, {});
      onNotify('Poll closed.');
      await onChanged();
    } catch (err) {
      onNotify(err instanceof Error ? err.message : 'Could not close poll', true);
    } finally {
      setBusyPollId(null);
    }
  }

  function renderPoll(poll: FeaturePollItem) {
    return (
      <article
        key={poll.id}
        className="card card-pad"
        style={{ display: 'flex', flexDirection: 'column', gap: 12 }}
        data-testid={`feature-poll-${poll.id}`}
      >
        <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'flex-start', gap: 8, flexWrap: 'wrap' }}>
          <div style={{ display: 'flex', flexDirection: 'column', gap: 4 }}>
            <div style={{ display: 'flex', alignItems: 'center', gap: 8, flexWrap: 'wrap' }}>
              <BarChart3 size={15} />
              <strong style={{ fontSize: 15.5, color: 'var(--ink)' }}>{poll.title}</strong>
              <span className={`badge ${poll.status === 'open' ? 'badge-ok' : ''}`}>
                {poll.status === 'open' ? 'Open for Votes' : 'Closed'}
              </span>
              <span className="badge">{poll.total_votes} votes</span>
            </div>
            {poll.description && (
              <p style={{ margin: 0, fontSize: 13, color: 'var(--ink-secondary)', lineHeight: 1.5 }}>
                {poll.description}
              </p>
            )}
          </div>
          {data.is_admin && poll.status === 'open' && (
            <button
              type="button"
              className="btn btn-sm"
              disabled={busyPollId === poll.id}
              onClick={() => void closePoll(poll.id)}
            >
              <Lock size={12} /> Close Poll
            </button>
          )}
        </div>

        <div style={{ display: 'flex', flexDirection: 'column', gap: 8 }}>
          {poll.options.map((opt) => {
            const pct = poll.total_votes > 0 ? Math.round((opt.votes / poll.total_votes) * 100) : 0;
            const picked = poll.my_vote === opt.index;
            return (
              <div
                key={opt.index}
                style={{
                  background: 'var(--surface-2)',
                  border: picked ? '1px solid var(--accent)' : '1px solid var(--border)',
                  borderRadius: 10,
                  padding: '10px 12px',
                  display: 'flex',
                  flexDirection: 'column',
                  gap: 6,
                }}
              >
                <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', gap: 8, flexWrap: 'wrap' }}>
                  <div style={{ display: 'flex', alignItems: 'center', gap: 6, flexWrap: 'wrap' }}>
                    <strong style={{ fontSize: 13.5, color: 'var(--ink)' }}>{opt.label}</strong>
                    {picked && <span className="badge badge-ok">Your Vote</span>}
                  </div>
                  <div style={{ display: 'flex', alignItems: 'center', gap: 8 }}>
                    <span style={{ fontSize: 12.5, color: 'var(--ink-secondary)' }}>
                      {opt.votes} ({pct}%)
                    </span>
                    {poll.status === 'open' && (
                      <button
                        key={opt.index}
                        type="button"
                        aria-pressed={picked}
                        className={`btn btn-sm ${picked ? 'btn-primary' : ''}`}
                        disabled={busyPollId === poll.id}
                        onClick={() => void vote(poll.id, opt.index)}
                      >
                        <CheckCircle2 size={12} /> {picked ? 'Voted' : 'Vote'}
                      </button>
                    )}
                  </div>
                </div>
                <div style={{ height: 6, borderRadius: 999, background: 'var(--border)', overflow: 'hidden' }}>
                  <div style={{ width: `${pct}%`, height: '100%', background: 'var(--accent)', transition: 'width 0.25s ease' }} />
                </div>
              </div>
            );
          })}
        </div>
      </article>
    );
  }

  return (
    <div style={{ display: 'flex', flexDirection: 'column', gap: 16, maxWidth: 820 }}>
      {data.is_admin && (
        <form
          onSubmit={(e) => void createPoll(e)}
          className="card card-pad"
          style={{ display: 'flex', flexDirection: 'column', gap: 10 }}
        >
          <h3 style={{ margin: 0, fontSize: 16, color: 'var(--ink)' }}>
            Publish a Feature &amp; Improvement Poll (Admins)
          </h3>
          <p style={{ margin: 0, fontSize: 13, color: 'var(--ink-secondary)', lineHeight: 1.45 }}>
            Let workspace members vote on which suggested upgrades, plugins, or improvements should be prioritized and approved next.
          </p>
          <label style={{ display: 'flex', flexDirection: 'column', gap: 4, fontSize: 12.5, color: 'var(--ink-secondary)' }}>
            Poll Question
            <input
              type="text"
              className="input"
              placeholder="e.g. Which team upgrade should we consolidate next?"
              value={title}
              onChange={(e) => setTitle(e.target.value)}
              required
            />
          </label>
          <label style={{ display: 'flex', flexDirection: 'column', gap: 4, fontSize: 12.5, color: 'var(--ink-secondary)' }}>
            Context (optional)
            <input
              type="text"
              className="input"
              placeholder="Short note on scope or timeline..."
              value={description}
              onChange={(e) => setDescription(e.target.value)}
            />
          </label>
          <label style={{ display: 'flex', flexDirection: 'column', gap: 4, fontSize: 12.5, color: 'var(--ink-secondary)' }}>
            Candidate Features (one per line, 2 to 10 options)
            <textarea
              rows={4}
              className="input"
              value={optionsText}
              onChange={(e) => setOptionsText(e.target.value)}
              required
            />
          </label>
          <div>
            <button type="submit" className="btn btn-primary" disabled={creating}>
              <Plus size={14} /> {creating ? 'Publishing...' : 'Publish Poll'}
            </button>
          </div>
        </form>
      )}

      {data.polls.length === 0 ? (
        <section className="card card-pad" style={{ color: 'var(--ink-secondary)', fontSize: 13.5 }}>
          No feature polls are open yet. Workspace Admins can publish improvement polls here so everyone can vote on what gets approved next.
        </section>
      ) : (
        <div style={{ display: 'flex', flexDirection: 'column', gap: 12 }}>
          {data.polls.map(renderPoll)}
        </div>
      )}
    </div>
  );
}
