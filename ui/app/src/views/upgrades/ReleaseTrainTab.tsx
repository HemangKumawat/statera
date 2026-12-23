import { useState } from 'react';
import { Copy, Play, Terminal } from 'lucide-react';
import type { UpgradesOverviewPayload } from '../../types';
import { postJson } from '../../api';

interface Props {
  data: UpgradesOverviewPayload;
  onChanged: () => Promise<void>;
  onNotify: (msg: string, isError?: boolean) => void;
}

export function ReleaseTrainTab({ data, onChanged, onNotify }: Props) {
  const origin = typeof window !== 'undefined' ? window.location.origin : 'https://statera.example.org';
  const [migTitle, setMigTitle] = useState('');
  const [snapshotRef, setSnapshotRef] = useState('');
  const [snapshotReady, setSnapshotReady] = useState(false);
  const [idempotent, setIdempotent] = useState(false);
  const [busy, setBusy] = useState(false);
  const todayStamp = new Date().toISOString().slice(0, 10).replace(/-/g, '');

  const cliSnippet = [
    `# 1. Link your GitHub handle once (zero tokens stored)\nstatera upgrades link-github --server ${origin} --token "$STATERA_TOKEN" \\\n  --handle YOUR_GITHUB_HANDLE --visibility private_collaborator`,
    `# 2. Push a private GitHub repo upgrade (prints exact read-only gh collaborator command)\nstatera upgrades propose --server ${origin} --token "$STATERA_TOKEN" \\\n  --title "Custom Flyer Plugin" --summary "Bilingual DE/EN flyers" \\\n  --repo-url "https://github.com/YOUR_GITHUB_HANDLE/custom-flyers" --visibility private_collaborator`,
    `# 3. Admin promotes Proposal -> RC -> Stable (verified checks)\nstatera upgrades promote --server ${origin} --token "$STATERA_TOKEN" \\\n  --id 1 --target rc --ci-passed --proofs-passed --visual-passed --migration-idempotent`,
  ].join('\n\n');

  async function applyMig(e: React.FormEvent) {
    e.preventDefault();
    if (!migTitle.trim()) {
      onNotify('Enter a migration title.', true);
      return;
    }
    setBusy(true);
    try {
      const nextTs = Math.max(Math.floor(Date.now() / 1000), data.last_migration_ts + 1);
      await postJson('/api/v3/upgrades/migrations/apply', {
        proposal_id: 0,
        migration_ts: nextTs,
        title: migTitle.trim(),
        snapshot_ready: snapshotReady,
        idempotent,
        snapshot_ref: snapshotRef.trim() || `encrypted-snap-${nextTs}`,
      });
      setMigTitle('');
      setSnapshotRef('');
      setSnapshotReady(false);
      setIdempotent(false);
      onNotify(`Monotonic migration ${nextTs} recorded.`);
      await onChanged();
    } catch (err) {
      onNotify(err instanceof Error ? err.message : 'Migration blocked', true);
    } finally {
      setBusy(false);
    }
  }

  return (
    <div style={{ display: 'flex', flexDirection: 'column', gap: 16, maxWidth: 820 }}>
      <section className="card card-pad" style={{ display: 'flex', flexDirection: 'column', gap: 10 }}>
        <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', gap: 8, flexWrap: 'wrap' }}>
          <h3 style={{ margin: 0, fontSize: 16, color: 'var(--ink)' }}>Omarchy Monotonic Migrations Ledger</h3>
          <span className="badge">Watermark: {data.last_migration_ts || 'None yet'}</span>
        </div>
        <p style={{ margin: 0, fontSize: 13, color: 'var(--ink-secondary)', lineHeight: 1.5 }}>
          Each consolidated migration carries a strictly increasing Unix timestamp and requires both an encrypted rollback
          snapshot and idempotency — replaying an older migration is refused automatically.
        </p>

        {data.is_admin && (
          <form onSubmit={(e) => void applyMig(e)} style={{ display: 'flex', flexDirection: 'column', gap: 10, paddingTop: 4 }}>
            <div style={{ display: 'grid', gridTemplateColumns: 'repeat(auto-fit, minmax(220px, 1fr))', gap: 10 }}>
              <label style={{ display: 'flex', flexDirection: 'column', gap: 4, fontSize: 12.5, color: 'var(--ink-secondary)' }}>
                Migration Title
                <input
                  type="text"
                  className="input"
                  placeholder="e.g. Enable city-flyer cartridge defaults"
                  value={migTitle}
                  onChange={(e) => setMigTitle(e.target.value)}
                  required
                />
              </label>
              <label style={{ display: 'flex', flexDirection: 'column', gap: 4, fontSize: 12.5, color: 'var(--ink-secondary)' }}>
                Rollback Snapshot Reference
                <input
                  type="text"
                  className="input"
                  placeholder={`e.g. backup-snap-${todayStamp}.bak`}
                  value={snapshotRef}
                  onChange={(e) => setSnapshotRef(e.target.value)}
                />
              </label>
            </div>
            <div style={{ display: 'flex', gap: 16, flexWrap: 'wrap', fontSize: 13, color: 'var(--ink-secondary)' }}>
              <label style={{ display: 'flex', alignItems: 'center', gap: 6, cursor: 'pointer' }}>
                <input type="checkbox" checked={snapshotReady} onChange={(e) => setSnapshotReady(e.target.checked)} />
                Encrypted rollback snapshot verified
              </label>
              <label style={{ display: 'flex', alignItems: 'center', gap: 6, cursor: 'pointer' }}>
                <input type="checkbox" checked={idempotent} onChange={(e) => setIdempotent(e.target.checked)} />
                Migration is safe to re-run (idempotent)
              </label>
            </div>
            <div>
              <button type="submit" className="btn btn-sm btn-primary" disabled={busy}>
                <Play size={13} /> {busy ? 'Recording...' : 'Record & Apply Migration'}
              </button>
            </div>
          </form>
        )}

        {data.applied_migrations.length > 0 && (
          <div style={{ display: 'flex', flexDirection: 'column', gap: 6, paddingTop: 6 }}>
            {data.applied_migrations.map((m) => (
              <div
                key={m.migration_ts}
                style={{
                  background: 'var(--surface-2)',
                  border: '1px solid var(--border)',
                  borderRadius: 8,
                  padding: '8px 12px',
                  display: 'flex',
                  justifyContent: 'space-between',
                  gap: 8,
                  flexWrap: 'wrap',
                  fontSize: 12.5,
                }}
              >
                <strong style={{ color: 'var(--ink)' }}>{m.migration_ts} — {m.title}</strong>
                <span style={{ color: 'var(--ink-muted)' }}>{m.applied_by_email}</span>
              </div>
            ))}
          </div>
        )}
      </section>

      <section className="card card-pad" style={{ display: 'flex', flexDirection: 'column', gap: 10 }}>
        <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', gap: 8, flexWrap: 'wrap' }}>
          <div style={{ display: 'flex', alignItems: 'center', gap: 8 }}>
            <Terminal size={16} />
            <h3 style={{ margin: 0, fontSize: 16, color: 'var(--ink)' }}>Agent CLI &amp; Remote MCP (82 Tools)</h3>
          </div>
          <button
            type="button"
            className="btn btn-sm"
            onClick={() => void navigator.clipboard.writeText(cliSnippet).then(() => onNotify('CLI snippets copied.'))}
          >
            <Copy size={13} /> Copy CLI Commands
          </button>
        </div>
        <p style={{ margin: 0, fontSize: 13, color: 'var(--ink-secondary)', lineHeight: 1.5 }}>
          Remote MCP at <code>{origin}/api/v3/mcp</code> exposes <code>statera_upgrades_list</code>,
          <code> statera_upgrades_link_github</code>, <code>statera_upgrades_propose</code>,
          <code> statera_upgrades_promote</code>, <code>statera_upgrades_apply_migration</code>,
          <code> statera_upgrades_poll_create</code>, and <code>statera_upgrades_poll_vote</code>, plus full Rust-only
          build rules at <code>{origin}/agent-build-guide.md</code>.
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
          {cliSnippet}
        </pre>
      </section>
    </div>
  );
}
