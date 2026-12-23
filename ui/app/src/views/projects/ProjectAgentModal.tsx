import { useState } from 'react';
import { Copy, ExternalLink, GitPullRequest, Lock, Send, Terminal } from 'lucide-react';
import type { ProjectTask, RepoVisibility, UpgradeProposalItem, UpgradesOverviewPayload } from '../../types';
import { humanizeEnum, postJson, safeExternalHref } from '../../api';
import { useEscapeKey } from '../../hooks/useEscapeKey';

interface Props {
  task: ProjectTask;
  upgrades: UpgradesOverviewPayload | null;
  linkedProposals: UpgradeProposalItem[];
  onClose: () => void;
  onCreated: () => Promise<void>;
  onNotify: (msg: string, isError?: boolean) => void;
}

export function ProjectAgentModal({
  task, upgrades, linkedProposals, onClose, onCreated, onNotify,
}: Props) {
  const origin = typeof window !== 'undefined' ? window.location.origin : 'https://statera.example.org';
  const reviewer = upgrades?.org_policy.reviewer_github_handle || 'ORG_REVIEWER';
  const myHandle = upgrades?.my_link.github_handle || 'YOUR_GITHUB_HANDLE';

  const [repoUrl, setRepoUrl] = useState(upgrades?.my_link.default_repo_url || '');
  const [branchOrPr, setBranchOrPr] = useState('main');
  const [visibility, setVisibility] = useState<RepoVisibility>(
    upgrades?.my_link.default_visibility || 'private_collaborator'
  );
  const [upgradeKind, setUpgradeKind] = useState('cartridge_plugin');
  const [summary, setSummary] = useState('');
  const [privateShareReady, setPrivateShareReady] = useState(false);
  const [submitting, setSubmitting] = useState(false);
  useEscapeKey(true, onClose);

  const agentPrompt = [
    `You are helping me build or improve project card #${task.id}: "${task.title}" (${task.project_name}).`,
    task.description ? `Project details: ${task.description}` : '',
    ``,
    `1. Read the developer build guide FIRST: ${origin}/agent-build-guide.md (and ${origin}/llms.txt)`,
    `2. Connect to Workspace Remote MCP (82 tools): ${origin}/api/v3/mcp (Authorization: Bearer $STATERA_TOKEN).`,
    `3. Build this cleanly as an installable plugin (\`statera agent make cartridge\`), custom workflow (\`.toml\`), or mini-app.`,
    `4. Keep our work in a private GitHub repo under @${myHandle} and share read-only access with the workspace reviewer:`,
    `   gh api -X PUT repos/${myHandle}/<repo>/collaborators/${reviewer} -f permission=pull`,
    `5. Push the upgrade linked directly to this project card (raises an Admin review card in Decision Inbox):`,
    `   statera upgrades propose --server ${origin} --token "$STATERA_TOKEN" \\`,
    `     --project-task-id ${task.id} --title "${task.title}" \\`,
    `     --summary "<what changed>" --repo-url "https://github.com/${myHandle}/<repo>" \\`,
    `     --visibility private_collaborator`,
  ]
    .filter((line) => line !== undefined)
    .join('\n');

  function copy(text: string, label: string) {
    void navigator.clipboard.writeText(text).then(
      () => onNotify(`${label} copied for your AI agent.`),
      () => onNotify('Could not copy automatically — select text manually.', true)
    );
  }

  async function handlePush(e: React.FormEvent) {
    e.preventDefault();
    if (!repoUrl.trim() || !summary.trim()) {
      onNotify('Provide your repository URL and a brief summary of your modification.', true);
      return;
    }
    setSubmitting(true);
    try {
      await postJson('/api/v3/upgrades/propose', {
        title: `${task.title} — Upgrade`,
        summary: summary.trim(),
        upgrade_kind: upgradeKind,
        repo_url: repoUrl.trim(),
        branch_or_pr: branchOrPr.trim() || 'main',
        visibility,
        private_share_ready: visibility === 'public' || visibility === 'forgejo_internal' ? true : privateShareReady,
        project_task_id: task.id,
        migration_ts: Math.floor(Date.now() / 1000),
      });
      setSummary('');
      setPrivateShareReady(false);
      onNotify('Private-repo upgrade attached to this project card & sent to Admin Decision Inbox.');
      await onCreated();
    } catch (err) {
      onNotify(err instanceof Error ? err.message : 'Could not push upgrade', true);
    } finally {
      setSubmitting(false);
    }
  }

  return (
    <div className="modal-backdrop" role="dialog" aria-modal="true" aria-label={`Build with AI Agent for ${task.title}`}>
      <button type="button" className="modal-scrim" aria-label="Close dialog" onClick={onClose} tabIndex={-1} />
      <div className="modal-card" style={{ maxWidth: 740, maxHeight: '88vh', overflowY: 'auto' }}>
        <div className="card-head">
          <div style={{ display: 'flex', alignItems: 'center', gap: 8 }}>
            <Terminal size={16} />
            <h3 className="card-title" style={{ margin: 0 }}>Build &amp; Push Modification: {task.title}</h3>
          </div>
          <button type="button" className="btn btn-sm" onClick={onClose}>Close</button>
        </div>

        <div className="card-pad" style={{ display: 'flex', flexDirection: 'column', gap: 16 }}>
          <div style={{ display: 'flex', flexDirection: 'column', gap: 8 }}>
            <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', gap: 8, flexWrap: 'wrap' }}>
              <strong style={{ fontSize: 13.5, color: 'var(--ink)' }}>
                1. Hand this prompt to your AI agent (Claude Code, Antigravity, Cursor, Grok, Codex)
              </strong>
              <button type="button" className="btn btn-sm btn-primary" onClick={() => copy(agentPrompt, 'Agent builder prompt')}>
                <Copy size={13} /> Copy Prompt for My Agent
              </button>
            </div>
            <pre
              style={{
                margin: 0,
                padding: 12,
                borderRadius: 10,
                background: 'var(--surface-2)',
                border: '1px solid var(--border)',
                fontSize: 12,
                lineHeight: 1.5,
                whiteSpace: 'pre-wrap',
                color: 'var(--ink)',
              }}
            >
              {agentPrompt}
            </pre>
          </div>

          {linkedProposals.length > 0 && (
            <div style={{ display: 'flex', flexDirection: 'column', gap: 8 }}>
              <strong style={{ fontSize: 13.5, color: 'var(--ink)' }}>
                Linked Upgrades &amp; Private Repos ({linkedProposals.length})
              </strong>
              {linkedProposals.map((p) => (
                <div
                  key={p.id}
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
                    <div style={{ display: 'flex', alignItems: 'center', gap: 6, flexWrap: 'wrap' }}>
                      <strong style={{ fontSize: 13 }}>{p.title}</strong>
                      <span className={`badge ${p.stage === 'stable' ? 'badge-ok' : p.stage === 'rc' ? 'badge-warn' : ''}`}>
                        {humanizeEnum(p.stage)}
                      </span>
                      {p.visibility !== 'public' && (
                        <span className="badge"><Lock size={11} /> {humanizeEnum(p.visibility)}</span>
                      )}
                    </div>
                    {(() => {
                      const safeRepo = safeExternalHref(p.repo_url, ['https:', 'http:']);
                      return safeRepo ? (
                        <a href={safeRepo} target="_blank" rel="noreferrer" className="btn btn-sm">
                          <ExternalLink size={12} /> Repo ({p.branch_or_pr})
                        </a>
                      ) : null;
                    })()}
                  </div>
                  {(p.visibility === 'private_collaborator' || p.visibility === 'private_deploy_key') && (
                    <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', gap: 8, flexWrap: 'wrap' }}>
                      <code style={{ fontSize: 11.5, wordBreak: 'break-all' }}>{p.share_grant_cmd}</code>
                      <button type="button" className="btn btn-sm" onClick={() => copy(p.share_grant_cmd, 'Private share command')}>
                        <Copy size={12} /> Copy Share Cmd
                      </button>
                    </div>
                  )}
                </div>
              ))}
            </div>
          )}

          <form onSubmit={(e) => void handlePush(e)} style={{ display: 'flex', flexDirection: 'column', gap: 10, borderTop: '1px solid var(--border)', paddingTop: 12 }}>
            <div style={{ display: 'flex', alignItems: 'center', gap: 6 }}>
              <GitPullRequest size={15} />
              <strong style={{ fontSize: 13.5, color: 'var(--ink)' }}>
                2. Push a Private-Repo Modification Linked to This Project Card
              </strong>
            </div>

            {!upgrades?.my_link.github_handle && visibility !== 'forgejo_internal' && (
              <p style={{ margin: 0, fontSize: 12.5, color: 'var(--ink-secondary)' }}>
                Link your GitHub username once in the <strong>Upgrades</strong> tab (or pick Internal Forgejo below).
              </p>
            )}

            <div style={{ display: 'grid', gridTemplateColumns: 'repeat(auto-fit, minmax(200px, 1fr))', gap: 10 }}>
              <label style={{ display: 'flex', flexDirection: 'column', gap: 4, fontSize: 12, color: 'var(--ink-secondary)' }}>
                Private or Public Repo URL
                <input
                  type="url"
                  className="input"
                  placeholder={`https://github.com/${myHandle}/my-statera-plugin`}
                  value={repoUrl}
                  onChange={(e) => setRepoUrl(e.target.value)}
                  required
                />
              </label>
              <label style={{ display: 'flex', flexDirection: 'column', gap: 4, fontSize: 12, color: 'var(--ink-secondary)' }}>
                Branch or PR
                <input
                  type="text"
                  className="input"
                  value={branchOrPr}
                  onChange={(e) => setBranchOrPr(e.target.value)}
                />
              </label>
            </div>

            <div style={{ display: 'grid', gridTemplateColumns: 'repeat(auto-fit, minmax(200px, 1fr))', gap: 10 }}>
              <label style={{ display: 'flex', flexDirection: 'column', gap: 4, fontSize: 12, color: 'var(--ink-secondary)' }}>
                Upgrade Type
                <select className="input" value={upgradeKind} onChange={(e) => setUpgradeKind(e.target.value)}>
                  <option value="cartridge_plugin">Installable Plugin / Extension</option>
                  <option value="workflow_toml">Omarchy Workflow (.toml)</option>
                  <option value="mini_app">Standalone Mini-App</option>
                  <option value="core_pr">Core Statera Patch</option>
                </select>
              </label>
              <label style={{ display: 'flex', flexDirection: 'column', gap: 4, fontSize: 12, color: 'var(--ink-secondary)' }}>
                Sharing Mode
                <select className="input" value={visibility} onChange={(e) => setVisibility(e.target.value as RepoVisibility)}>
                  <option value="private_collaborator">Private GitHub (Agent adds @{reviewer} read-only)</option>
                  <option value="private_deploy_key">Private GitHub (Read-only Deploy Key)</option>
                  <option value="public">Public GitHub Repo</option>
                  <option value="forgejo_internal">Self-Hosted Git Server</option>
                </select>
              </label>
            </div>

            <label style={{ display: 'flex', flexDirection: 'column', gap: 4, fontSize: 12, color: 'var(--ink-secondary)' }}>
              What does your modification add or improve?
              <textarea
                rows={2}
                className="input"
                placeholder="Short summary for Workspace Admins reviewing this upgrade..."
                value={summary}
                onChange={(e) => setSummary(e.target.value)}
                required
              />
            </label>

            {(visibility === 'private_collaborator' || visibility === 'private_deploy_key') && (
              <label style={{ display: 'flex', alignItems: 'center', gap: 6, fontSize: 12, color: 'var(--ink-secondary)', cursor: 'pointer' }}>
                <input type="checkbox" checked={privateShareReady} onChange={(e) => setPrivateShareReady(e.target.checked)} />
                I confirmed read-only access for @{reviewer} is configured on this private repository
              </label>
            )}

            <div style={{ display: 'flex', justifyContent: 'flex-end', gap: 8 }}>
              <button type="button" className="btn btn-sm" onClick={onClose}>Cancel</button>
              <button
                type="submit"
                className="btn btn-sm btn-primary"
                disabled={submitting || ((visibility === 'private_collaborator' || visibility === 'private_deploy_key') && !privateShareReady)}
              >
                <Send size={13} /> {submitting ? 'Submitting...' : 'Push Upgrade for Review'}
              </button>
            </div>
          </form>
        </div>
      </div>
    </div>
  );
}
