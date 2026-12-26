import { Copy, ExternalLink, GitPullRequest, Terminal } from 'lucide-react';
import type { AppRoute } from '../types';

interface Props {
  isOwner: boolean;
  canUpgrades?: boolean;
  onNavigate: (route: AppRoute) => void;
  onNotify: (msg: string, isError?: boolean) => void;
}

export function AgentPluginBuilderBanner({ isOwner, canUpgrades = true, onNavigate, onNotify }: Props) {
  const origin = typeof window !== 'undefined' ? window.location.origin : 'https://statera.example.org';

  const starterPrompt = [
    `Build or customize an optional plugin or workflow for this Statera workspace.`,
    `1. Read the developer build guide FIRST: ${origin}/agent-build-guide.md (and ${origin}/llms.txt)`,
    `2. Connect Remote MCP (82 tools): ${origin}/api/v3/mcp (Authorization: Bearer $STATERA_TOKEN)`,
    `3. Inspect existing plugins: GET ${origin}/api/v3/modules/registry or scaffold a new one via \`statera agent make cartridge --slug my-custom-plugin\`.`,
    `4. Keep your plugin in a private GitHub repo, grant read-only review access via \`gh api -X PUT repos/<owner>/<repo>/collaborators/<reviewer> -f permission=pull\`, and push it with \`statera upgrades propose --server ${origin} --visibility private_collaborator\`.`,
  ].join('\n');

  function copyStarter() {
    void navigator.clipboard.writeText(starterPrompt).then(
      () => onNotify('Agent plugin-builder prompt copied.'),
      () => onNotify('Could not copy automatically.', true)
    );
  }

  return (
    <section
      className="card card-pad calm-touch"
      style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', gap: 12, flexWrap: 'wrap' }}
    >
      <div style={{ display: 'flex', flexDirection: 'column', gap: 4, maxWidth: 680 }}>
        <div style={{ display: 'flex', alignItems: 'center', gap: 8, flexWrap: 'wrap' }}>
          <Terminal size={15} />
          <strong style={{ fontSize: 14, color: 'var(--ink)' }}>
            Build or Customize Any Plugin with Your AI Agent
          </strong>
          <span className="badge badge-ok">Agent-Extensible</span>
        </div>
        <p style={{ margin: 0, fontSize: 12.5, color: 'var(--ink-secondary)', lineHeight: 1.45 }}>
          {isOwner
            ? 'Team members and their AI agents can fork, customize, or build new plugins in private GitHub repos and push them for your review in Upgrades & Decision Inbox.'
            : 'Browse every optional plugin below, hand any plugin to your AI agent (Claude Code, Antigravity, Cursor, Grok) to customize in a private GitHub repo, and submit it for Workspace Admin approval.'}
        </p>
      </div>
      <div style={{ display: 'flex', gap: 8, flexWrap: 'wrap' }}>
        <button type="button" className="btn btn-sm btn-primary" onClick={copyStarter}>
          <Copy size={13} /> Copy Prompt for My Agent
        </button>
        <a href="/llms.txt" target="_blank" rel="noreferrer" className="btn btn-sm">
          <ExternalLink size={13} /> Agent /llms.txt
        </a>
        {canUpgrades && (
          <button type="button" className="btn btn-sm" onClick={() => onNavigate('upgrades')}>
            <GitPullRequest size={13} /> Push Private Repo Upgrade
          </button>
        )}
      </div>
    </section>
  );
}
