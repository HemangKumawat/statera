import { useMemo, useState } from 'react';
import { CheckCircle2, Copy, ExternalLink, Lock, Send } from 'lucide-react';
import type { RepoVisibility, UpgradeProposalItem, UpgradeStage, UpgradesOverviewPayload } from '../../types';
import { humanizeEnum, postJson, safeExternalHref } from '../../api';

interface Props {
  data: UpgradesOverviewPayload;
  onChanged: () => Promise<void>;
  onOpenGithubTab: () => void;
  onNotify: (msg: string, isError?: boolean) => void;
}

const STAGE_LABEL: Record<UpgradeStage, string> = {
  proposal: 'Proposal',
  rc: 'Release Candidate',
  stable: 'Stable',
  retired: 'Retired',
};

export function ProposalsTab({ data, onChanged, onOpenGithubTab, onNotify }: Props) {
  const [stageFilter, setStageFilter] = useState<'all' | UpgradeStage>('all');
  const [title, setTitle] = useState('');
  const [summary, setSummary] = useState('');
  const [upgradeKind, setUpgradeKind] = useState('cartridge_plugin');
  const [repoUrl, setRepoUrl] = useState(data.my_link.default_repo_url || '');
  const [branchOrPr, setBranchOrPr] = useState('main');
  const [visibility, setVisibility] = useState<RepoVisibility>(data.my_link.default_visibility || 'private_collaborator');
  const [shareScope, setShareScope] = useState<'merge_request' | 'share_with_volunteers'>('merge_request');
  const [privateReady, setPrivateReady] = useState(false);
  const [submitting, setSubmitting] = useState(false);
  const [busyId, setBusyId] = useState<number | null>(null);
  const [notes, setNotes] = useState<Record<number, string>>({});
  const [gateChecks, setGateChecks] = useState<Record<number, Partial<UpgradeProposalItem['gates']>>>({});

  const visible = useMemo(() => {
    if (stageFilter === 'all') return data.proposals;
    return data.proposals.filter((p) => p.stage === stageFilter);
  }, [data.proposals, stageFilter]);

  async function submitProposal(e: React.FormEvent) {
    e.preventDefault();
    if (!title.trim() || !summary.trim() || !repoUrl.trim()) {
      onNotify('Fill in the upgrade title, summary, and repository or PR URL.', true);
      return;
    }
    setSubmitting(true);
    try {
      await postJson('/api/v3/upgrades/propose', {
        title: title.trim(),
        summary: summary.trim(),
        upgrade_kind: upgradeKind,
        repo_url: repoUrl.trim(),
        branch_or_pr: branchOrPr.trim() || 'main',
        visibility,
        share_scope: shareScope,
        private_share_ready: privateReady,
        migration_ts: Math.floor(Date.now() / 1000),
      });
      setTitle('');
      setSummary('');
      onNotify('Upgrade proposal submitted and sent to the Admin Decision Inbox.');
      await onChanged();
    } catch (err) {
      onNotify(err instanceof Error ? err.message : 'Proposal failed', true);
    } finally {
      setSubmitting(false);
    }
  }

  function gateVal(p: UpgradeProposalItem, key: keyof UpgradeProposalItem['gates']): boolean {
    const ov = gateChecks[p.id];
    if (ov && key in ov) return Boolean(ov[key]);
    return Boolean(p.gates[key]);
  }

  function setGateVal(id: number, key: keyof UpgradeProposalItem['gates'], val: boolean) {
    setGateChecks((prev) => ({ ...prev, [id]: { ...prev[id], [key]: val } }));
  }

  async function promote(p: UpgradeProposalItem, target: UpgradeStage) {
    setBusyId(p.id);
    try {
      await postJson(`/api/v3/upgrades/${p.id}/promote`, {
        target_stage: target,
        ci_passed: gateVal(p, 'ci_passed'),
        lean_passed: gateVal(p, 'lean_passed'),
        visual_passed: gateVal(p, 'visual_passed'),
        migration_idempotent: gateVal(p, 'migration_idempotent'),
        rc_soak_passed: gateVal(p, 'rc_soak_passed'),
        pq_signature_valid: gateVal(p, 'pq_signature_valid'),
        rollback_snapshot_ready: gateVal(p, 'rollback_snapshot_ready'),
        review_note: notes[p.id] ?? '',
      });
      onNotify(`Upgrade #${p.id} moved to ${STAGE_LABEL[target]}.`);
      await onChanged();
    } catch (err) {
      onNotify(err instanceof Error ? err.message : 'Promotion blocked', true);
    } finally {
      setBusyId(null);
    }
  }

  async function approveShare(p: UpgradeProposalItem, decision: 'approved_for_sharing' | 'approved_for_merge' | 'rejected') {
    setBusyId(p.id);
    try {
      await postJson(`/api/v3/upgrades/${p.id}/approve-share`, {
        decision,
        note: notes[p.id] ?? '',
      });
      onNotify(`Upgrade #${p.id} updated to ${decision.replace(/_/g, ' ')}.`);
      await onChanged();
    } catch (err) {
      onNotify(err instanceof Error ? err.message : 'Approval failed', true);
    } finally {
      setBusyId(null);
    }
  }

  function copy(text: string, label: string) {
    void navigator.clipboard.writeText(text).then(
      () => onNotify(`${label} copied.`),
      () => onNotify('Could not copy automatically — select manually.', true)
    );
  }

  const needsLink = !data.my_link.github_handle && visibility !== 'forgejo_internal';

  return (
    <div style={{ display: 'flex', flexDirection: 'column', gap: 16 }}>
      <form
        onSubmit={(e) => void submitProposal(e)}
        className="card card-pad"
        style={{ display: 'flex', flexDirection: 'column', gap: 10 }}
      >
        <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', gap: 8, flexWrap: 'wrap' }}>
          <h3 style={{ margin: 0, fontSize: 16, color: 'var(--ink)' }}>Push an Upgrade for Consolidation</h3>
          {needsLink && (
            <button type="button" className="btn btn-sm" onClick={onOpenGithubTab}>
              Link your GitHub handle first
            </button>
          )}
        </div>

        <div style={{ display: 'grid', gridTemplateColumns: 'repeat(auto-fit, minmax(220px, 1fr))', gap: 10 }}>
          <label style={{ display: 'flex', flexDirection: 'column', gap: 4, fontSize: 12.5, color: 'var(--ink-secondary)' }}>
            Upgrade Title
            <input
              type="text"
              className="input"
              placeholder="e.g. City Flyer Pack or Workshop Registration Mini-App"
              value={title}
              onChange={(e) => setTitle(e.target.value)}
              required
            />
          </label>
          <label style={{ display: 'flex', flexDirection: 'column', gap: 4, fontSize: 12.5, color: 'var(--ink-secondary)' }}>
            Upgrade Type
            <select className="input" value={upgradeKind} onChange={(e) => setUpgradeKind(e.target.value)}>
              <option value="cartridge_plugin">Installable Plugin (.toml)</option>
              <option value="workflow_toml">Omarchy Automation Workflow (.toml)</option>
              <option value="mini_app">Web Mini-App</option>
              <option value="migration_script">Timestamped Migration</option>
              <option value="core_pr">Core Statera Pull Request</option>
            </select>
          </label>
        </div>

        <div style={{ display: 'grid', gridTemplateColumns: 'repeat(auto-fit, minmax(220px, 1fr))', gap: 10 }}>
          <label style={{ display: 'flex', flexDirection: 'column', gap: 4, fontSize: 12.5, color: 'var(--ink-secondary)' }}>
            GitHub or Forgejo Repo / PR URL
            <input
              type="url"
              className="input"
              placeholder="https://github.com/your-handle/your-upgrade"
              value={repoUrl}
              onChange={(e) => setRepoUrl(e.target.value)}
              required
            />
          </label>
          <label style={{ display: 'flex', flexDirection: 'column', gap: 4, fontSize: 12.5, color: 'var(--ink-secondary)' }}>
            Branch or PR Reference
            <input
              type="text"
              className="input"
              placeholder="main or pr/42"
              value={branchOrPr}
              onChange={(e) => setBranchOrPr(e.target.value)}
            />
          </label>
          <label style={{ display: 'flex', flexDirection: 'column', gap: 4, fontSize: 12.5, color: 'var(--ink-secondary)' }}>
            Repository Visibility &amp; Private Sharing
            <select
              className="input"
              value={visibility}
              onChange={(e) => setVisibility(e.target.value as RepoVisibility)}
            >
              <option value="private_collaborator">Private GitHub (Agent adds read-only reviewer)</option>
              <option value="private_deploy_key">Private GitHub (Read-only Deploy Key)</option>
              <option value="public">Public GitHub Repo</option>
              <option value="forgejo_internal">Internal Self-Hosted Forgejo / Gitea</option>
            </select>
          </label>
          <label style={{ display: 'flex', flexDirection: 'column', gap: 4, fontSize: 12.5, color: 'var(--ink-secondary)' }}>
            Approval Requested From Admins
            <select
              className="input"
              value={shareScope}
              onChange={(e) => setShareScope(e.target.value as 'merge_request' | 'share_with_volunteers')}
            >
              <option value="merge_request">Review &amp; Merge Into Hub</option>
              <option value="share_with_volunteers">Approve Sharing Private Repo with Team</option>
            </select>
          </label>
        </div>

        <label style={{ display: 'flex', flexDirection: 'column', gap: 4, fontSize: 12.5, color: 'var(--ink-secondary)' }}>
          What does this upgrade improve for the workspace?
          <textarea
            rows={3}
            className="input"
            placeholder="Describe what you built and how people will benefit once consolidated..."
            value={summary}
            onChange={(e) => setSummary(e.target.value)}
            required
          />
        </label>

        <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', gap: 10, flexWrap: 'wrap' }}>
          {(visibility === 'private_collaborator' || visibility === 'private_deploy_key') ? (
            <label style={{ display: 'flex', alignItems: 'center', gap: 6, fontSize: 13, color: 'var(--ink-secondary)', cursor: 'pointer' }}>
              <input
                type="checkbox"
                checked={privateReady}
                onChange={(e) => setPrivateReady(e.target.checked)}
              />
              My agent or I will grant read-only review access to @{data.org_policy.reviewer_github_handle}
            </label>
          ) : (
            <span style={{ fontSize: 12.5, color: 'var(--ink-muted)' }}>
              Zero passwords or OAuth tokens are ever requested.
            </span>
          )}
          <button type="submit" className="btn btn-primary" disabled={submitting || needsLink}>
            <Send size={14} /> {submitting ? 'Submitting...' : 'Submit Upgrade Proposal'}
          </button>
        </div>
      </form>

      <div style={{ display: 'flex', gap: 6, flexWrap: 'wrap' }}>
        {(
          [
            ['all', `All (${data.proposals.length})`],
            ['proposal', `Proposals (${data.counts.proposal})`],
            ['rc', `Release Candidates (${data.counts.rc})`],
            ['stable', `Stable (${data.counts.stable})`],
            ['retired', `Retired (${data.counts.retired})`],
          ] as const
        ).map(([k, lbl]) => (
          <button
            key={k}
            type="button"
            aria-pressed={stageFilter === k}
            className={`btn btn-sm ${stageFilter === k ? 'btn-primary' : ''}`}
            onClick={() => setStageFilter(k)}
          >
            {lbl}
          </button>
        ))}
      </div>

      {visible.length === 0 ? (
        <section className="card card-pad" style={{ color: 'var(--ink-secondary)', fontSize: 13.5 }}>
          No upgrade proposals in this stage yet.
        </section>
      ) : (
        <div style={{ display: 'flex', flexDirection: 'column', gap: 12 }}>
          {visible.map((p) => (
            <article key={p.id} className="card card-pad" style={{ display: 'flex', flexDirection: 'column', gap: 10 }}>
              <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'flex-start', gap: 8, flexWrap: 'wrap' }}>
                <div style={{ display: 'flex', flexDirection: 'column', gap: 4 }}>
                  <strong style={{ fontSize: 15, color: 'var(--ink)' }}>{p.title}</strong>
                  <div style={{ display: 'flex', gap: 6, flexWrap: 'wrap', alignItems: 'center' }}>
                    <span className={`badge ${p.stage === 'stable' ? 'badge-ok' : p.stage === 'rc' ? 'badge-warn' : ''}`}>
                      {STAGE_LABEL[p.stage]}
                    </span>
                    <span className="badge">{humanizeEnum(p.upgrade_kind)}</span>
                    <span className={`badge ${p.share_approval_status.startsWith('approved') ? 'badge-ok' : p.share_approval_status === 'rejected' ? 'badge-danger' : ''}`}>
                      {humanizeEnum(p.share_approval_status)}
                    </span>
                    {p.project_task_id > 0 && <span className="badge">Project #{p.project_task_id}</span>}
                    {p.visibility !== 'public' && (
                      <span className="badge">
                        <Lock size={11} /> {humanizeEnum(p.visibility)}
                      </span>
                    )}
                    <span style={{ fontSize: 12, color: 'var(--ink-muted)' }}>
                      By {p.author_github ? `@${p.author_github}` : p.author_email}
                    </span>
                  </div>
                </div>
                {(() => {
                  const safeRepo = safeExternalHref(p.repo_url, ['https:', 'http:']);
                  return safeRepo ? (
                    <a href={safeRepo} target="_blank" rel="noreferrer" className="btn btn-sm">
                      <ExternalLink size={13} /> Open Repo ({p.branch_or_pr})
                    </a>
                  ) : null;
                })()}
              </div>

              <p style={{ margin: 0, fontSize: 13.5, color: 'var(--ink-secondary)', lineHeight: 1.5 }}>{p.summary}</p>

              {(p.visibility === 'private_collaborator' || p.visibility === 'private_deploy_key') && (
                <div
                  style={{
                    background: 'var(--surface-2)',
                    border: '1px solid var(--border)',
                    borderRadius: 10,
                    padding: '10px 12px',
                    display: 'flex',
                    flexDirection: 'column',
                    gap: 6,
                  }}
                >
                  <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', gap: 8, flexWrap: 'wrap' }}>
                    <span style={{ fontSize: 12, fontWeight: 600, color: 'var(--ink)' }}>
                      Zero-Secret Private Sharing Command (Run via your AI agent or terminal)
                    </span>
                    <button type="button" className="btn btn-sm" onClick={() => copy(p.share_grant_cmd, 'Grant command')}>
                      <Copy size={12} /> Copy Grant Command
                    </button>
                  </div>
                  <code style={{ fontSize: 12, wordBreak: 'break-all', color: 'var(--ink)' }}>{p.share_grant_cmd}</code>
                  <span style={{ fontSize: 11.5, color: 'var(--ink-muted)' }}>
                    Revoke after merge: <code>{p.share_revoke_cmd}</code>
                  </span>
                </div>
              )}

              {p.review_note && (
                <div style={{ fontSize: 12.5, color: 'var(--ink-secondary)' }}>
                  <strong>Admin Review Note:</strong> {p.review_note}
                </div>
              )}

              {data.is_admin && p.stage !== 'retired' && (
                <div style={{ display: 'flex', flexDirection: 'column', gap: 8, borderTop: '1px solid var(--border)', paddingTop: 10 }}>
                  <label style={{ display: 'flex', flexDirection: 'column', gap: 4, fontSize: 12, color: 'var(--ink-secondary)' }}>
                    Admin Consolidation Note
                    <input
                      type="text"
                      className="input"
                      placeholder="Short note on tests, review checks, or staging verification..."
                      value={notes[p.id] ?? ''}
                      onChange={(e) => setNotes((prev) => ({ ...prev, [p.id]: e.target.value }))}
                    />
                  </label>
                  {(p.stage === 'proposal' || p.stage === 'rc') && (
                    <div style={{ display: 'flex', gap: 12, flexWrap: 'wrap', fontSize: 12, color: 'var(--ink-secondary)' }}>
                      <label style={{ display: 'inline-flex', alignItems: 'center', gap: 5, cursor: 'pointer' }}>
                        <input type="checkbox" checked={gateVal(p, 'ci_passed')} onChange={(e) => setGateVal(p.id, 'ci_passed', e.target.checked)} /> CI tests green
                      </label>
                      <label style={{ display: 'inline-flex', alignItems: 'center', gap: 5, cursor: 'pointer' }}>
                        <input type="checkbox" checked={gateVal(p, 'lean_passed')} onChange={(e) => setGateVal(p.id, 'lean_passed', e.target.checked)} /> Safety proofs verified
                      </label>
                      <label style={{ display: 'inline-flex', alignItems: 'center', gap: 5, cursor: 'pointer' }}>
                        <input type="checkbox" checked={gateVal(p, 'visual_passed')} onChange={(e) => setGateVal(p.id, 'visual_passed', e.target.checked)} /> Visual review passed
                      </label>
                      <label style={{ display: 'inline-flex', alignItems: 'center', gap: 5, cursor: 'pointer' }}>
                        <input type="checkbox" checked={gateVal(p, 'migration_idempotent')} onChange={(e) => setGateVal(p.id, 'migration_idempotent', e.target.checked)} /> Migration idempotent
                      </label>
                      {p.stage === 'rc' && (
                        <>
                          <label style={{ display: 'inline-flex', alignItems: 'center', gap: 5, cursor: 'pointer' }}>
                            <input type="checkbox" checked={gateVal(p, 'rc_soak_passed')} onChange={(e) => setGateVal(p.id, 'rc_soak_passed', e.target.checked)} /> RC soak passed
                          </label>
                          <label style={{ display: 'inline-flex', alignItems: 'center', gap: 5, cursor: 'pointer' }}>
                            <input type="checkbox" checked={gateVal(p, 'pq_signature_valid')} onChange={(e) => setGateVal(p.id, 'pq_signature_valid', e.target.checked)} /> Release signature verified
                          </label>
                          <label style={{ display: 'inline-flex', alignItems: 'center', gap: 5, cursor: 'pointer' }}>
                            <input type="checkbox" checked={gateVal(p, 'rollback_snapshot_ready')} onChange={(e) => setGateVal(p.id, 'rollback_snapshot_ready', e.target.checked)} /> Rollback snapshot ready
                          </label>
                        </>
                      )}
                    </div>
                  )}
                  <div style={{ display: 'flex', gap: 8, flexWrap: 'wrap' }}>
                    {p.share_approval_status === 'pending_admin' && (
                      <>
                        <button
                          type="button"
                          className="btn btn-sm"
                          disabled={busyId === p.id}
                          onClick={() => void approveShare(p, 'approved_for_sharing')}
                        >
                          <CheckCircle2 size={13} /> Approve Private Share
                        </button>
                        <button
                          type="button"
                          className="btn btn-sm"
                          disabled={busyId === p.id}
                          onClick={() => void approveShare(p, 'approved_for_merge')}
                        >
                          <CheckCircle2 size={13} /> Approve for Merge
                        </button>
                      </>
                    )}
                    {p.stage === 'proposal' && (
                      <button
                        type="button"
                        className="btn btn-sm btn-primary"
                        disabled={busyId === p.id}
                        onClick={() => void promote(p, 'rc')}
                      >
                        <CheckCircle2 size={13} /> Approve &amp; Promote to RC
                      </button>
                    )}
                    {p.stage === 'rc' && (
                      <button
                        type="button"
                        className="btn btn-sm btn-primary"
                        disabled={busyId === p.id}
                        onClick={() => void promote(p, 'stable')}
                      >
                        <CheckCircle2 size={13} /> Ship RC to Stable
                      </button>
                    )}
                    <button
                      type="button"
                      className="btn btn-sm"
                      disabled={busyId === p.id}
                      onClick={() => void promote(p, 'retired')}
                    >
                      Retire
                    </button>
                  </div>
                </div>
              )}
            </article>
          ))}
        </div>
      )}
    </div>
  );
}
