import { Copy, Terminal } from 'lucide-react';

interface Props {
  onNotify: (msg: string, isError?: boolean) => void;
}

export function PowerCliMcpTab({ onNotify }: Props) {
  const origin = typeof window !== 'undefined' ? window.location.origin : 'https://statera.example.org';

  const mcpJson = JSON.stringify(
    {
      mcpServers: {
        statera: {
          url: `${origin}/api/v3/mcp`,
          headers: {
            Authorization: 'Bearer ${STATERA_TOKEN}',
          },
        },
      },
    },
    null,
    2
  );

  const cliSnippets = [
    `# 1. List open mega-prompts and your reset countdown\nstatera prompts list --server ${origin} --token "$STATERA_TOKEN"`,
    `# 2. Enable T-24h spare-capacity auto-distribution from terminal\nstatera prompts donor-set --server ${origin} --token "$STATERA_TOKEN" \\\n  --opted-in --auto-distribute --reset-in-hours 24 --window-hours 24 --max-per-cycle 3 \\\n  --tools "Claude Code, Gemini Ultra, Grok"`,
    `# 3. Run the T-24h reset-window distributor\nstatera prompts distribute --server ${origin} --token "$STATERA_TOKEN"`,
    `# 4. Claim task #1, pipe verbatim into your local AI CLI, and upload result\nstatera prompts claim --server ${origin} --token "$STATERA_TOKEN" --id 1\nstatera prompts complete --server ${origin} --token "$STATERA_TOKEN" --id 1 --result-file ./result.md`,
  ].join('\n\n');

  function copy(text: string, label: string) {
    void navigator.clipboard.writeText(text).then(
      () => onNotify(`${label} copied.`),
      () => onNotify('Could not copy automatically — select the block to copy.', true)
    );
  }

  return (
    <div style={{ display: 'flex', flexDirection: 'column', gap: 16, maxWidth: 820 }}>
      <section className="card card-pad" style={{ display: 'flex', flexDirection: 'column', gap: 10 }}>
        <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', gap: 8, flexWrap: 'wrap' }}>
          <div style={{ display: 'flex', alignItems: 'center', gap: 8 }}>
            <Terminal size={16} />
            <h3 style={{ margin: 0, fontSize: 16, color: 'var(--ink)' }}>Remote HTTP MCP (82 Live Tools)</h3>
          </div>
          <button type="button" className="btn btn-sm" onClick={() => copy(mcpJson, 'MCP config')}>
            <Copy size={13} /> Copy MCP JSON
          </button>
        </div>
        <p style={{ margin: 0, fontSize: 13, color: 'var(--ink-secondary)', lineHeight: 1.5 }}>
          Connect Claude Code, Antigravity, Cursor, or Grok directly to this workspace. Includes five AI Commons tools:
          <code> statera_prompts_list</code>, <code>statera_prompts_submit</code>, <code>statera_prompts_donor_config</code>,
          <code> statera_prompts_distribute</code>, and <code>statera_prompts_complete</code>.
        </p>
        <pre
          style={{
            margin: 0,
            padding: 12,
            borderRadius: 10,
            background: 'var(--surface-2)',
            border: '1px solid var(--border)',
            fontSize: 12.5,
            overflowX: 'auto',
            color: 'var(--ink)',
          }}
        >
          {mcpJson}
        </pre>
      </section>

      <section className="card card-pad" style={{ display: 'flex', flexDirection: 'column', gap: 10 }}>
        <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', gap: 8, flexWrap: 'wrap' }}>
          <h3 style={{ margin: 0, fontSize: 16, color: 'var(--ink)' }}>Native statera prompts CLI</h3>
          <button type="button" className="btn btn-sm" onClick={() => copy(cliSnippets, 'CLI commands')}>
            <Copy size={13} /> Copy CLI Commands
          </button>
        </div>
        <p style={{ margin: 0, fontSize: 13, color: 'var(--ink-secondary)', lineHeight: 1.5 }}>
          Single-binary CLI built for scripting, scheduled checks, and piping verbatim prompts directly into local AI tools
          over encrypted TLS 1.3. Works against this live server or any local Statera workspace database.
        </p>
        <pre
          style={{
            margin: 0,
            padding: 12,
            borderRadius: 10,
            background: 'var(--surface-2)',
            border: '1px solid var(--border)',
            fontSize: 12.5,
            overflowX: 'auto',
            color: 'var(--ink)',
          }}
        >
          {cliSnippets}
        </pre>
      </section>
    </div>
  );
}
