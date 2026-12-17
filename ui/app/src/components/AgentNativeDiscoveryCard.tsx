import { useEffect, useState } from 'react';
import { Bot, Copy, ExternalLink, SlidersHorizontal, Terminal } from 'lucide-react';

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
    lanyon_verified_specs?: number;
  };
}

interface Props {
  onNotify: (msg: string, isError?: boolean) => void;
}

export function AgentNativeDiscoveryCard({ onNotify }: Props) {
  const [manifest, setManifest] = useState<ManifestSummary | null>(null);
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    void fetch('/api/v1/agent/manifest.json', { credentials: 'same-origin' })
      .then((r) => (r.ok ? r.json() : null))
      .then((m: ManifestSummary | null) => setManifest(m))
      .catch(() => {});
  }, []);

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
        fetch('/api/v1/agent/manifest.json', { credentials: 'same-origin' }).then((r) => r.json()),
        fetch('/api/v3/agent/doctor', { credentials: 'same-origin' }).then((r) => r.json()),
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
          <h3 className="card-title">DHH × Omarchy AI-Native Control Plane (MCP, Manifest, Runtime Skills)</h3>
        </div>
        <div style={{ display: 'flex', gap: 6, flexWrap: 'wrap' }}>
          <span className="badge badge-ok">{manifest?.mcp_tools?.length ?? 38} MCP Tools · 4 Resources</span>
          <span className="badge badge-info">
            {manifest?.http_surfaces?.length ?? 0} Active Routes, {manifest?.json2_models?.length ?? 22} Models, {manifest?.verification?.lean_theorems ?? 357} Lean Proofs
          </span>
        </div>
      </div>

      <p style={{ margin: '0 0 10px', fontSize: 12, color: 'var(--ink-muted)' }}>
        Connect Claude Code, Antigravity, Codex, Cursor, OpenCode, or Pi directly to your live Statera instance — with embedded runtime skills, self-describing CLI commands, remote HTTP MCP (<code>POST /api/v3/mcp</code>), and Lean-proved <code>AgentGate</code> ceilings.
      </p>

      <div style={{ display: 'grid', gridTemplateColumns: 'repeat(auto-fit, minmax(240px, 1fr))', gap: 8, marginBottom: 10 }}>
        <div style={{ padding: 10, borderRadius: 'var(--radius-sm)', background: 'var(--surface-2)', border: '1px solid var(--border)' }}>
          <div style={{ fontSize: 11, color: 'var(--ink-muted)', marginBottom: 4 }}>1. Link Embedded Runtime Skills (All Harnesses)</div>
          <div style={{ display: 'flex', alignItems: 'center', gap: 6 }}>
            <code className="mono" style={{ fontSize: 11.5, flex: 1 }}>{skillsCmd}</code>
            <button type="button" className="btn btn-sm" onClick={() => void copyText('skills-link command', skillsCmd)}>
              <Copy size={11} />
            </button>
          </div>
        </div>

        <div style={{ padding: 10, borderRadius: 'var(--radius-sm)', background: 'var(--surface-2)', border: '1px solid var(--border)' }}>
          <div style={{ fontSize: 11, color: 'var(--ink-muted)', marginBottom: 4 }}>2. Generate MCP Config (Stdio + Remote HTTP)</div>
          <div style={{ display: 'flex', alignItems: 'center', gap: 6 }}>
            <code className="mono" style={{ fontSize: 11, flex: 1, overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }}>{mcpCmd}</code>
            <button type="button" className="btn btn-sm" onClick={() => void copyText('mcp-config command', mcpCmd)}>
              <Copy size={11} />
            </button>
          </div>
        </div>
      </div>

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
        <span className="mono" style={{ fontSize: 11, color: 'var(--ink-muted)', marginLeft: 'auto' }}>
          POST /api/v3/mcp · statera commands --json
        </span>
      </div>
    </div>
  );
}
