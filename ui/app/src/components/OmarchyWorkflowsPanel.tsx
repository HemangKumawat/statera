import { useCallback, useEffect, useRef, useState } from 'react';
import {
  CheckCircle2,
  Code2,
  Copy,
  Download,
  Play,
  Plus,
  Power,
  ShieldCheck,
  SlidersHorizontal,
  Trash2,
} from 'lucide-react';
import { getJson, humanizeEnum, postJson } from '../api';

interface WorkflowSpec {
  slug: string;
  name: string;
  version: string;
  author: string;
  category: string;
  trigger: string;
  required_module: string;
  enabled: boolean;
  description: string;
}

interface WorkflowRow {
  id: number;
  slug: string;
  name: string;
  version: string;
  author: string;
  category: string;
  trigger_event: string;
  required_module: string;
  enabled: boolean;
  description: string;
  source_origin: string;
  toml_source: string;
  run_count: number;
  last_run_at: string;
}

interface ActionLog {
  kind: string;
  target: string;
  rendered: string;
  status: string;
}

interface WorkflowRun {
  id: number;
  workflow_slug: string;
  trigger_event: string;
  dry_run: boolean;
  outcome: string;
  conditions_matched: boolean;
  actions_executed: ActionLog[];
  created_at: string;
}

interface StarterTemplate {
  spec: WorkflowSpec;
  toml: string;
}

interface WorkflowsRes {
  workflows: WorkflowRow[];
  runs: WorkflowRun[];
  templates: StarterTemplate[];
  enabled_modules: string[];
  safe_actions: string[];
  triggers: string[];
}

interface Props {
  onRefresh: () => Promise<void>;
  onNotify: (msg: string, isError?: boolean) => void;
}

const STARTER_CUSTOM_TOML = `# Statera Custom Workflow Recipe
slug = "my-custom-workflow"
name = "My Custom Workspace Rule"
version = "1.0.0"
author = "Workspace Admin"
category = "custom"
trigger = "invoice.posted"
required_module = "core-ledger"
enabled = true
description = "Runs automatically whenever an invoice is posted: edit freely or share on GitHub."

[[conditions]]
field = "order_id"
op = "gte"
value = "1"

[[actions]]
kind = "notify_staff"
target = "ops"
template = "Custom rule fired for order #{{order_id}} (period {{period_id}})"
`;

export function OmarchyWorkflowsPanel({ onRefresh, onNotify }: Props) {
  const [data, setData] = useState<WorkflowsRes | null>(null);
  const [loadErr, setLoadErr] = useState('');
  const [toml, setToml] = useState(STARTER_CUSTOM_TOML);
  const [githubUrl, setGithubUrl] = useState('');
  const [saving, setSaving] = useState(false);
  const [installingUrl, setInstallingUrl] = useState(false);
  const [lastDryRun, setLastDryRun] = useState<WorkflowRun | null>(null);
  const reqIdRef = useRef(0);
  const ctrlRef = useRef<AbortController | null>(null);

  const load = useCallback(async (externalSignal?: AbortSignal) => {
    ctrlRef.current?.abort();
    const localCtrl = externalSignal ? null : new AbortController();
    ctrlRef.current = localCtrl;
    const signal = externalSignal ?? localCtrl?.signal;
    const reqId = ++reqIdRef.current;
    try {
      const body = await getJson<WorkflowsRes>('/api/v3/omarchy/workflows', { signal });
      if (signal?.aborted || reqId !== reqIdRef.current) return;
      setData(body);
      setLoadErr('');
    } catch (e) {
      if (signal?.aborted || reqId !== reqIdRef.current || (e instanceof DOMException && e.name === 'AbortError')) return;
      const msg = e instanceof Error ? e.message : String(e);
      setLoadErr(msg);
      onNotify(msg, true);
    }
  }, [onNotify]);

  useEffect(() => {
    const ac = new AbortController();
    void load(ac.signal);
    return () => {
      reqIdRef.current += 1;
      ac.abort();
      ctrlRef.current?.abort();
    };
  }, [load]);

  const saveToml = async (e: React.FormEvent) => {
    e.preventDefault();
    setSaving(true);
    try {
      const res = await postJson<{ workflow: WorkflowRow }>('/api/v3/omarchy/workflows', {
        toml_source: toml,
        source_origin: 'omarchy-studio',
      });
      onNotify(`Saved Omarchy workflow '${res.workflow.slug}'`);
      await Promise.all([load(), onRefresh()]);
    } catch (err) {
      onNotify(err instanceof Error ? err.message : String(err), true);
    } finally {
      setSaving(false);
    }
  };

  const toggleWf = async (wf: WorkflowRow) => {
    try {
      await postJson(`/api/v3/omarchy/workflows/${wf.slug}/toggle`, { enabled: !wf.enabled });
      onNotify(`${wf.slug} ${wf.enabled ? 'disabled' : 'enabled'}`);
      await load();
    } catch (err) {
      onNotify(err instanceof Error ? err.message : String(err), true);
    }
  };

  const testWf = async (slug: string, dryRun: boolean) => {
    try {
      const res = await postJson<{ run: WorkflowRun }>(`/api/v3/omarchy/workflows/${slug}/test`, {
        dry_run: dryRun,
      });
      setLastDryRun(res.run);
      onNotify(`${slug}: ${humanizeEnum(res.run.outcome)} (${res.run.actions_executed.length} actions)`);
      await load();
    } catch (err) {
      onNotify(err instanceof Error ? err.message : String(err), true);
    }
  };

  const installFromUrl = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!githubUrl.trim()) return;
    setInstallingUrl(true);
    try {
      const res = await postJson<{ workflow: WorkflowRow }>('/api/v3/omarchy/workflows/install-url', {
        url: githubUrl.trim(),
      });
      setGithubUrl('');
      onNotify(`Installed '${res.workflow.slug}' from GitHub over HTTPS`);
      await Promise.all([load(), onRefresh()]);
    } catch (err) {
      onNotify(err instanceof Error ? err.message : String(err), true);
    } finally {
      setInstallingUrl(false);
    }
  };

  const deleteWf = async (slug: string) => {
    try {
      await postJson(`/api/v3/omarchy/workflows/${slug}/delete`, {});
      onNotify(`Removed custom workflow '${slug}' (core ledger unaffected)`);
      await load();
    } catch (err) {
      onNotify(err instanceof Error ? err.message : String(err), true);
    }
  };

  if (loadErr && !data) {
    return (
      <div role="alert" className="card card-pad" style={{ borderColor: 'var(--danger)', color: 'var(--danger)', display: 'flex', justifyContent: 'space-between', alignItems: 'center', gap: 10 }}>
        <span><strong>Omarchy Workflows error:</strong> {loadErr}</span>
        <button type="button" className="btn btn-sm" onClick={() => void load()}>Retry</button>
      </div>
    );
  }
  if (!data) {
    return (
      <div className="kpi-grid">
        <div className="skeleton col-12" style={{ height: 110 }} />
        <div className="skeleton col-6" style={{ height: 280 }} />
        <div className="skeleton col-6" style={{ height: 280 }} />
      </div>
    );
  }

  return (
    <div style={{ display: 'flex', flexDirection: 'column', gap: 16 }}>
      {loadErr && (
        <div role="alert" className="card card-pad" style={{ borderColor: 'var(--danger)', color: 'var(--danger)', display: 'flex', justifyContent: 'space-between', alignItems: 'center', gap: 10 }}>
          <span><strong>Omarchy Workflows error:</strong> {loadErr}</span>
          <button type="button" className="btn btn-sm" onClick={() => void load()}>Retry</button>
        </div>
      )}
      <div className="card card-pad" style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', flexWrap: 'wrap', gap: 10 }}>
        <div>
          <div style={{ display: 'flex', alignItems: 'center', gap: 8 }}>
            <Code2 size={18} style={{ color: 'var(--brand)' }} />
            <strong style={{ fontSize: 15 }}>Omarchy-Style Custom Workflows &amp; Business Overlays (*.toml)</strong>
            <span className="badge badge-ok"><ShieldCheck size={12} /> Verified Workflow Guardrails</span>
          </div>
          <div style={{ fontSize: 12.5, color: 'var(--ink-muted)', marginTop: 4 }}>
            Build, fork, share on GitHub, or drop plain-text <code>workflow.toml</code> automations on top of Statera. Core accounting, fiscal, and audit records stay strictly protected.
          </div>
        </div>
        <span className="badge badge-info">{data.workflows.length} installed · {data.runs.length} recent runs</span>
      </div>

      <div className="kpi-grid" style={{ alignItems: 'start' }}>
        {/* Left: Installed Overlays + Starter Templates */}
        <div className="col-6" style={{ display: 'flex', flexDirection: 'column', gap: 14 }}>
          <div className="card card-pad">
            <h3 className="card-title" style={{ marginBottom: 10 }}>Installed Company Workflows ({data.workflows.length})</h3>
            <div style={{ display: 'flex', flexDirection: 'column', gap: 10 }}>
              {data.workflows.map((wf) => {
                const modOn = data.enabled_modules.includes(wf.required_module);
                return (
                  <div key={wf.id} style={{ padding: 10, borderRadius: 8, border: '1px solid var(--border)', background: 'var(--surface-2)' }}>
                    <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', gap: 6, flexWrap: 'wrap' }}>
                      <div>
                        <strong style={{ fontSize: 13 }}>{wf.name}</strong>
                        <div className="mono" style={{ fontSize: 11, color: 'var(--ink-muted)' }}>
                          {wf.slug} · on <strong>{wf.trigger_event}</strong> · requires {wf.required_module}
                        </div>
                      </div>
                      <div style={{ display: 'flex', gap: 4 }}>
                        {!modOn && <span className="badge badge-warn">Module Off</span>}
                        <span className={`badge ${wf.enabled ? 'badge-ok' : 'badge-info'}`}>
                          {wf.enabled ? 'Active' : 'Paused'}
                        </span>
                      </div>
                    </div>
                    {wf.description && <div style={{ fontSize: 12, color: 'var(--ink-muted)', marginTop: 4 }}>{wf.description}</div>}
                    <div style={{ display: 'flex', gap: 6, flexWrap: 'wrap', marginTop: 8 }}>
                      <button type="button" className="btn btn-sm" onClick={() => void toggleWf(wf)}>
                        <Power size={12} /> {wf.enabled ? 'Disable' : 'Enable'}
                      </button>
                      <button type="button" className="btn btn-sm btn-primary" onClick={() => void testWf(wf.slug, true)}>
                        <Play size={12} /> Dry-Run
                      </button>
                      <button type="button" className="btn btn-sm" onClick={() => { setToml(wf.toml_source); onNotify(`Loaded ${wf.slug} into TOML Studio`); }}>
                        <Code2 size={12} /> Fork / Edit
                      </button>
                      <a className="btn btn-sm" href={`/api/v3/omarchy/workflows/${wf.slug}/export.toml`} target="_blank" rel="noreferrer">
                        <Download size={12} /> .toml
                      </a>
                      <button type="button" className="btn btn-sm" aria-label={`Delete workflow ${wf.slug}`} onClick={() => void deleteWf(wf.slug)}>
                        <Trash2 size={12} />
                      </button>
                    </div>
                  </div>
                );
              })}
            </div>
          </div>

          <div className="card card-pad">
            <h3 className="card-title" style={{ marginBottom: 8 }}>Cross-Industry Omarchy Starter Recipes</h3>
            <div style={{ display: 'flex', flexWrap: 'wrap', gap: 6, marginBottom: 10 }}>
              {data.templates.map((t) => (
                <button
                  key={t.spec.slug}
                  type="button"
                  className="btn btn-sm"
                  onClick={() => { setToml(t.toml); onNotify(`Loaded template '${t.spec.slug}' into editor`); }}
                >
                  <SlidersHorizontal size={12} /> {t.spec.category}: {t.spec.slug}
                </button>
              ))}
            </div>
            <details style={{ fontSize: 12 }}>
              <summary style={{ cursor: 'pointer', color: 'var(--ink-muted)' }}>Advanced: install workflow from custom GitHub URL</summary>
              <form onSubmit={(e) => void installFromUrl(e)} style={{ display: 'flex', gap: 6, marginTop: 8, marginBottom: 6 }}>
                <input
                  className="input mono"
                  style={{ fontSize: 11.5 }}
                  aria-label="GitHub workflow TOML URL" placeholder="https://github.com/owner/repo/blob/main/cartridges/workflows/my-rule.toml"
                  value={githubUrl}
                  onChange={(e) => setGithubUrl(e.target.value)}
                />
                <button type="submit" className="btn btn-sm btn-primary" disabled={installingUrl || !githubUrl.trim()}>
                  {installingUrl ? 'Fetching…' : 'Install URL'}
                </button>
              </form>
              <div style={{ fontSize: 11.5, color: 'var(--ink-muted)' }}>
                CLI equivalent: <code>statera workflow install &lt;github-url&gt;</code> · <code>statera workflow load-dir ./workflows</code>
              </div>
            </details>
          </div>
        </div>

        {/* Right: TOML Overlay Authoring Studio & Live Execution Log */}
        <div className="col-6" style={{ display: 'flex', flexDirection: 'column', gap: 14 }}>
          <form className="card card-pad" onSubmit={(e) => void saveToml(e)} style={{ display: 'flex', flexDirection: 'column', gap: 10 }}>
            <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', gap: 8 }}>
              <h3 className="card-title" style={{ margin: 0 }}>Omarchy TOML Overlay Editor</h3>
              <button
                type="button"
                className="btn btn-sm"
                onClick={() => { void navigator.clipboard?.writeText(toml); onNotify('Copied workflow.toml'); }}
              >
                <Copy size={12} /> Copy TOML
              </button>
            </div>
            <div style={{ fontSize: 11.5, color: 'var(--ink-muted)' }}>
              Triggers: <span className="mono">{data.triggers.join(' · ')}</span>
            </div>
            <div style={{ fontSize: 11.5, color: 'var(--ink-muted)' }}>
              Safe Actions: <span className="mono">{data.safe_actions.join(' · ')}</span>
            </div>
            <details>
              <summary style={{ cursor: 'pointer', fontSize: 12, fontWeight: 600, color: 'var(--ink-secondary)', marginBottom: 6 }}>
                Advanced: Edit workflow rule definition
              </summary>
              <textarea
                className="input mono"
                aria-label="Workflow TOML source"
                rows={12}
                value={toml}
                onChange={(e) => setToml(e.target.value)}
                style={{ fontSize: 11.5, lineHeight: 1.45, fontFamily: 'monospace', marginTop: 6 }}
              />
            </details>
            <div style={{ display: 'flex', gap: 8 }}>
              <button type="submit" className="btn btn-primary" disabled={saving}>
                <Plus size={14} /> {saving ? 'Validating & Saving…' : 'Validate & Install Workflow Overlay'}
              </button>
            </div>
          </form>

          {lastDryRun && (
            <div className="card card-pad" style={{ borderInlineStart: '4px solid var(--brand)' }}>
              <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', marginBottom: 6 }}>
                <strong><CheckCircle2 size={14} /> Dry-Run Preview: {lastDryRun.workflow_slug}</strong>
                <span className="badge badge-info">{humanizeEnum(lastDryRun.outcome)}</span>
              </div>
              {lastDryRun.actions_executed.map((a, i) => (
                <div key={i} className="mono" style={{ fontSize: 11.5, padding: '4px 0' }}>
                  [{humanizeEnum(a.kind)} → {a.target}] {a.rendered}
                </div>
              ))}
            </div>
          )}

          <div className="card card-pad">
            <h3 className="card-title" style={{ marginBottom: 8 }}>Live Workflow Execution Log ({data.runs.length})</h3>
            <div style={{ display: 'flex', flexDirection: 'column', gap: 6 }}>
              {data.runs.slice(0, 10).map((r) => (
                <div key={r.id} style={{ padding: 8, borderRadius: 6, border: '1px solid var(--border)', fontSize: 12 }}>
                  <div style={{ display: 'flex', justifyContent: 'space-between', gap: 6 }}>
                    <strong>{r.workflow_slug}</strong>
                    <span className={`badge ${r.outcome === 'executed' || r.outcome === 'dry_run_ok' ? 'badge-ok' : 'badge-warn'}`}>
                      {r.dry_run ? `Dry Run · ${humanizeEnum(r.outcome)}` : humanizeEnum(r.outcome)}
                    </span>
                  </div>
                  <div className="mono" style={{ fontSize: 10.5, color: 'var(--ink-muted)' }}>
                    {r.trigger_event} · {r.actions_executed.length} action(s)
                  </div>
                </div>
              ))}
            </div>
          </div>
        </div>
      </div>
    </div>
  );
}
