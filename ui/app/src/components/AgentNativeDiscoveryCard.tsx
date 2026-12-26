import { useEffect, useState } from 'react';
import { Bot, Copy, ExternalLink, SlidersHorizontal, Terminal } from 'lucide-react';
import { getJson } from '../api';

interface ManifestSummary {
  version?: string;
  active_profile?: string | null;
  enabled_modules?: string[];
  installed_cartridges?: Array<{ slug: string; provides_model: string }>;
  http_surfaces?: Array<{ method: string; path: string }>;
  mcp_tools?: Array<{ name: string }>;
  json2_models?: string[];
  verification?: {
    lean_theorems?: number;
    verified_spec_kernels?: number;
  };
}

interface Props {
  onNotify: (msg: string, isError?: boolean) => void;
}

export function AgentNativeDiscoveryCard({ onNotify }: Props) {
  const [manifest, setManifest] = useState<ManifestSummary | null>(null);
  const [loadErr, setLoadErr] = useState('');
  const [reloadSeq, setReloadSeq] = useState(0);
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    let active = true;
    setLoadErr('');
    void getJson<ManifestSummary>('/api/v1/agent/manifest.json')
      .then((m) => {
        if (active) setManifest(m);
      })
      .catch((err) => {
        if (active) setLoadErr(err instanceof Error ? err.message : String(err));
      });
    return () => { active = false; };
  }, [reloadSeq]);

  const copyText = async (label: string, text: string) => {
    try {
      await navigator.clipboard.writeText(text);
      onNotify(`Copied ${label} to clipboard`);
    } catch {
      onNotify(`${label}: ${text}`);
    }
  };

  const copyHandoffPacket = async () => {
    setBusy(true);
    try {
      const [man, doc] = await Promise.all([
        getJson<ManifestSummary>('/api/v1/agent/manifest.json'),
        getJson<unknown>('/api/v3/agent/doctor'),
      ]);
      const packet = [
        `# Statera AI-Native Handoff Packet (${window.location.origin})`,
        `Follow the Statera runtime skill (\`statera agent skills-link\` or MCP resource \`statera://skills/statera\`).`,
        `Remote MCP: POST ${window.location.origin}/api/v3/mcp`,
        `Live Manifest: GET ${window.location.origin}/api/v1/agent/manifest.json`,
        '',
        '## Live Doctor Snapshot',
        '```json',
        JSON.stringify(doc, null, 2),
        '```',
        '',
        '## Active Company Capabilities',
        '```json',
        JSON.stringify(
          {
            active_profile: man.active_profile,
            enabled_modules: man.enabled_modules,
            installed_cartridges: man.installed_cartridges,
            verification: man.verification,
          },
          null,
          2
        ),
        '```',
      ].join('\n');
      await copyText('AI-Native Agent Handoff Packet', packet);
    } catch (err) {
      onNotify(String(err), true);
    } finally {
      setBusy(false);
    }
  };

  const origin = typeof window !== 'undefined' ? window.location.origin : 'http://127.0.0.1:18432';
  const skillsCmd = 'statera agent skills-link';
  const mcpCmd = `statera agent mcp-config --url ${origin}`;

  return (
    <div className="card card-pad" style={{ border: '1px solid var(--brand)' }}>
      <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', flexWrap: 'wrap', gap: 8, marginBottom: 10 }}>
        <div style={{ display: 'flex', alignItems: 'center', gap: 8 }}>
          <Bot size={16} style={{ color: 'var(--brand)' }} />
          <h3 className="card-title">AI Assistant Connections &amp; Runtime Guides</h3>
        </div>
        <div style={{ display: 'flex', gap: 6, flexWrap: 'wrap' }}>
          <span className="badge badge-ok">{manifest?.mcp_tools?.length ?? 82} Assistant Actions · 8 Guides</span>
          <span className="badge badge-info">
            {manifest?.http_surfaces?.length ?? 0} Active Routes · {manifest?.json2_models?.length ?? 22} Modules · {manifest?.verification?.lean_theorems ?? 527} Safety Rules
          </span>
        </div>
      </div>

      <p style={{ margin: '0 0 10px', fontSize: 12, color: 'var(--ink-muted)' }}>
        Connect Claude Code, Antigravity, Codex, Cursor, OpenCode, or Pi directly to your live Statera workspace — with built-in guides, self-describing commands, a remote tool endpoint (<code>POST /api/v3/mcp</code>), and verified spend &amp; action limits.
      </p>
      {loadErr && (
        <div role="alert" style={{ marginBottom: 10, padding: '8px 10px', borderRadius: 'var(--radius-sm)', background: 'var(--danger-soft)', border: '1px solid var(--danger)', color: 'var(--danger)', fontSize: 12, display: 'flex', justifyContent: 'space-between', alignItems: 'center', gap: 8 }}>
          <span>Could not load live assistant manifest: {loadErr}</span>
          <button type="button" className="btn btn-sm" onClick={() => setReloadSeq((n) => n + 1)}>Retry</button>
        </div>
      )}

      <details style={{ marginBottom: 10 }}>
        <summary style={{ cursor: 'pointer', fontSize: 12, fontWeight: 600, color: 'var(--ink-secondary)', marginBottom: 8 }}>
          Advanced: CLI &amp; MCP setup commands for external assistants
        </summary>
      <div style={{ display: 'grid', gridTemplateColumns: 'repeat(auto-fit, minmax(240px, 1fr))', gap: 8, marginTop: 8 }}>
        <div style={{ padding: 10, borderRadius: 'var(--radius-sm)', background: 'var(--surface-2)', border: '1px solid var(--border)' }}>
          <div style={{ fontSize: 11, color: 'var(--ink-muted)', marginBottom: 4 }}>1. Link Built-in Assistant Guides</div>
          <div style={{ display: 'flex', alignItems: 'center', gap: 6 }}>
            <code className="mono" style={{ fontSize: 11.5, flex: 1 }}>{skillsCmd}</code>
            <button type="button" className="btn btn-sm" aria-label="Copy assistant guide link command" onClick={() => void copyText('skills-link command', skillsCmd)}>
              <Copy size={11} />
            </button>
          </div>
        </div>

        <div style={{ padding: 10, borderRadius: 'var(--radius-sm)', background: 'var(--surface-2)', border: '1px solid var(--border)' }}>
          <div style={{ fontSize: 11, color: 'var(--ink-muted)', marginBottom: 4 }}>2. Generate Assistant Config (Local + Remote)</div>
          <div style={{ display: 'flex', alignItems: 'center', gap: 6 }}>
            <code className="mono" style={{ fontSize: 11, flex: 1, overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }}>{mcpCmd}</code>
            <button type="button" className="btn btn-sm" aria-label="Copy assistant config command" onClick={() => void copyText('mcp-config command', mcpCmd)}>
              <Copy size={11} />
            </button>
          </div>
        </div>
      </div>
      </details>

      <div style={{ display: 'flex', gap: 8, flexWrap: 'wrap', alignItems: 'center' }}>
        <button type="button" className="btn btn-primary btn-sm" disabled={busy} onClick={() => void copyHandoffPacket()}>
          <SlidersHorizontal size={12} /> Copy Agent Handoff Packet
        </button>
        <a className="btn btn-sm" href="/llms.txt" target="_blank" rel="noreferrer">
          <ExternalLink size={12} /> /llms.txt
        </a>
        <a className="btn btn-sm" href="/api/v1/agent/manifest.json" target="_blank" rel="noreferrer">
          <Terminal size={12} /> /api/v1/agent/manifest.json
        </a>
        <span className="mono" style={{ fontSize: 11, color: 'var(--ink-muted)', marginInlineStart: 'auto' }}>
          POST /api/v3/mcp · statera commands --json
        </span>
      </div>
    </div>
  );
}
