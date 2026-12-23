import { useEffect, useRef, useState } from 'react';
import { Copy, Save } from 'lucide-react';
import type { RepoVisibility, UpgradesOverviewPayload } from '../../types';
import { postJson } from '../../api';

interface Props {
  data: UpgradesOverviewPayload;
  onChanged: () => Promise<void>;
  onNotify: (msg: string, isError?: boolean) => void;
}

export function GithubLinkTab({ data, onChanged, onNotify }: Props) {
  const [handle, setHandle] = useState(data.my_link.github_handle);
  const [defaultRepo, setDefaultRepo] = useState(data.my_link.default_repo_url);
  const [visibility, setVisibility] = useState<RepoVisibility>(data.my_link.default_visibility || 'private_collaborator');
  const [agentLane, setAgentLane] = useState(data.my_link.agent_lane || 'Claude Code / Antigravity');
  const [savingLink, setSavingLink] = useState(false);

  const [reviewerHandle, setReviewerHandle] = useState(data.org_policy.reviewer_github_handle);
  const [forgejoUrl, setForgejoUrl] = useState(data.org_policy.forgejo_base_url);
  const [deployHint, setDeployHint] = useState(data.org_policy.deploy_pubkey_hint);
  const [savingPolicy, setSavingPolicy] = useState(false);

  const hydratedKeyRef = useRef<string>('');
  const serverKey = `${data.my_link.github_handle}|${data.my_link.default_repo_url}|${data.my_link.default_visibility}|${data.my_link.agent_lane}|${data.org_policy.reviewer_github_handle}|${data.org_policy.forgejo_base_url}|${data.org_policy.deploy_pubkey_hint}`;
  useEffect(() => {
    if (hydratedKeyRef.current === serverKey) return;
    hydratedKeyRef.current = serverKey;
    setHandle(data.my_link.github_handle);
    setDefaultRepo(data.my_link.default_repo_url);
    setVisibility(data.my_link.default_visibility || 'private_collaborator');
    setAgentLane(data.my_link.agent_lane || 'Claude Code / Antigravity');
    setReviewerHandle(data.org_policy.reviewer_github_handle);
    setForgejoUrl(data.org_policy.forgejo_base_url);
    setDeployHint(data.org_policy.deploy_pubkey_hint);
  }, [serverKey]);

  async function saveMyLink(e: React.FormEvent) {
    e.preventDefault();
    if (!handle.trim()) {
      onNotify('Enter your GitHub username.', true);
      return;
    }
    setSavingLink(true);
    try {
      await postJson('/api/v3/upgrades/github-link', {
        github_handle: handle.trim(),
        default_repo_url: defaultRepo.trim(),
        default_visibility: visibility,
        agent_lane: agentLane.trim(),
      });
      onNotify('GitHub handle linked cleanly (zero passwords or OAuth tokens stored).');
      await onChanged();
    } catch (err) {
      onNotify(err instanceof Error ? err.message : 'Could not link GitHub handle', true);
    } finally {
      setSavingLink(false);
    }
  }

  async function saveOrgPolicy(e: React.FormEvent) {
    e.preventDefault();
    setSavingPolicy(true);
    try {
      await postJson('/api/v3/upgrades/org-policy', {
        reviewer_github_handle: reviewerHandle.trim(),
        forgejo_base_url: forgejoUrl.trim(),
        deploy_pubkey_hint: deployHint.trim(),
      });
      onNotify('Organization reviewer GitHub settings updated.');
      await onChanged();
    } catch (err) {
      onNotify(err instanceof Error ? err.message : 'Could not save org policy', true);
    } finally {
      setSavingPolicy(false);
    }
  }

  const exampleCmd = `gh api -X PUT repos/${handle.trim() || 'YOUR_HANDLE'}/YOUR_PRIVATE_REPO/collaborators/${reviewerHandle.trim() || 'ORG_REVIEWER'} -f permission=pull`;

  return (
    <div style={{ display: 'flex', flexDirection: 'column', gap: 16, maxWidth: 780 }}>
      <form
        onSubmit={(e) => void saveMyLink(e)}
        className="card card-pad"
        style={{ display: 'flex', flexDirection: 'column', gap: 12 }}
      >
        <div style={{ display: 'flex', flexDirection: 'column', gap: 4 }}>
          <h3 style={{ margin: 0, fontSize: 16, color: 'var(--ink)' }}>My GitHub Profile Link</h3>
          <p style={{ margin: 0, fontSize: 13, color: 'var(--ink-secondary)', lineHeight: 1.5 }}>
            Link your GitHub username once so your upgrades and private repo invites match your verified organization account.
            We never ask for or store your GitHub password or broad access tokens.
          </p>
        </div>

        <div style={{ display: 'grid', gridTemplateColumns: 'repeat(auto-fit, minmax(220px, 1fr))', gap: 10 }}>
          <label style={{ display: 'flex', flexDirection: 'column', gap: 4, fontSize: 12.5, color: 'var(--ink-secondary)' }}>
            GitHub Username
            <input
              type="text"
              className="input"
              placeholder="e.g. org-maintainer"
              value={handle}
              onChange={(e) => setHandle(e.target.value)}
              required
            />
          </label>
          <label style={{ display: 'flex', flexDirection: 'column', gap: 4, fontSize: 12.5, color: 'var(--ink-secondary)' }}>
            Default Sharing Style
            <select
              className="input"
              value={visibility}
              onChange={(e) => setVisibility(e.target.value as RepoVisibility)}
            >
              <option value="private_collaborator">Private Repo (Read-Only Collaborator Invite)</option>
              <option value="private_deploy_key">Private Repo (Read-Only Deploy Key)</option>
              <option value="public">Public GitHub Repo</option>
              <option value="forgejo_internal">Internal Org Git (Forgejo)</option>
            </select>
          </label>
        </div>

        <div style={{ display: 'grid', gridTemplateColumns: 'repeat(auto-fit, minmax(220px, 1fr))', gap: 10 }}>
          <label style={{ display: 'flex', flexDirection: 'column', gap: 4, fontSize: 12.5, color: 'var(--ink-secondary)' }}>
            Default Repo URL (optional)
            <input
              type="url"
              className="input"
              placeholder="https://github.com/your-handle/statera-plugins"
              value={defaultRepo}
              onChange={(e) => setDefaultRepo(e.target.value)}
            />
          </label>
          <label style={{ display: 'flex', flexDirection: 'column', gap: 4, fontSize: 12.5, color: 'var(--ink-secondary)' }}>
            Preferred AI Coding Agent
            <input
              type="text"
              className="input"
              placeholder="Claude Code, Antigravity, Cursor, Grok"
              value={agentLane}
              onChange={(e) => setAgentLane(e.target.value)}
            />
          </label>
        </div>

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
              How your AI agent shares a private repo read-only
            </span>
            <button
              type="button"
              className="btn btn-sm"
              onClick={() => void navigator.clipboard.writeText(exampleCmd).then(() => onNotify('Command copied.'))}
            >
              <Copy size={12} /> Copy
            </button>
          </div>
          <code style={{ fontSize: 12, wordBreak: 'break-all', color: 'var(--ink)' }}>{exampleCmd}</code>
        </div>

        <div>
          <button type="submit" className="btn btn-primary" disabled={savingLink}>
            <Save size={14} /> {savingLink ? 'Saving...' : 'Save GitHub Link'}
          </button>
        </div>
      </form>

      {data.is_admin && (
        <form
          onSubmit={(e) => void saveOrgPolicy(e)}
          className="card card-pad"
          style={{ display: 'flex', flexDirection: 'column', gap: 12 }}
        >
          <h3 style={{ margin: 0, fontSize: 16, color: 'var(--ink)' }}>Workspace Admin Reviewer Settings</h3>
          <div style={{ display: 'grid', gridTemplateColumns: 'repeat(auto-fit, minmax(220px, 1fr))', gap: 10 }}>
            <label style={{ display: 'flex', flexDirection: 'column', gap: 4, fontSize: 12.5, color: 'var(--ink-secondary)' }}>
              Designated Read-Only Reviewer GitHub Handle
              <input
                type="text"
                className="input"
                value={reviewerHandle}
                onChange={(e) => setReviewerHandle(e.target.value)}
                required
              />
            </label>
            <label style={{ display: 'flex', flexDirection: 'column', gap: 4, fontSize: 12.5, color: 'var(--ink-secondary)' }}>
              Internal Forgejo Mirror URL
              <input
                type="url"
                className="input"
                value={forgejoUrl}
                onChange={(e) => setForgejoUrl(e.target.value)}
              />
            </label>
          </div>
          <label style={{ display: 'flex', flexDirection: 'column', gap: 4, fontSize: 12.5, color: 'var(--ink-secondary)' }}>
            Read-Only Deploy Key Hint
            <input
              type="text"
              className="input"
              value={deployHint}
              onChange={(e) => setDeployHint(e.target.value)}
            />
          </label>
          <div>
            <button type="submit" className="btn btn-primary" disabled={savingPolicy}>
              <Save size={14} /> {savingPolicy ? 'Saving...' : 'Update Reviewer Settings'}
            </button>
          </div>
        </form>
      )}
    </div>
  );
}
