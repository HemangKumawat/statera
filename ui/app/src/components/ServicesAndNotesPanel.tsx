import { useEffect, useState } from 'react';
import { Activity, Bot, CheckCircle2, CloudDownload, KeyRound, Plus, SlidersHorizontal, Stethoscope, Terminal, Trash2, Wrench } from 'lucide-react';
import type { BootstrapPayload, ServiceConnectorStatusRow } from '../types';
import { getJson, postJson } from '../api';
import { humanizeEnum } from '../humanize';
import { AgentNativeDiscoveryCard } from './AgentNativeDiscoveryCard';

interface Props {
  data: BootstrapPayload;
  isOwner?: boolean;
  onRefresh: () => Promise<void>;
  onNotify: (msg: string, isError?: boolean) => void;
}

export function ServicesAndNotesPanel({ data, isOwner = false, onRefresh, onNotify }: Props) {
  const services = data.service_connectors ?? [];
  const notes = data.agent_notes ?? [];

  const [githubRepo, setGithubRepo] = useState('');
  const [preferGithub, setPreferGithub] = useState(false);
  const [selectedSvc, setSelectedSvc] = useState<ServiceConnectorStatusRow | null>(null);
  const [secretInput, setSecretInput] = useState('');
  const [modelOrUrl, setModelOrUrl] = useState('');
  const [busy, setBusy] = useState<string | null>(null);

  const [aiBrief, setAiBrief] = useState<{ provider: string; mode: string; draft: string; fallback_note?: string | null } | null>(null);
  const [agentNotes, setAgentNotes] = useState<Array<{ file: string; title: string; markdown: string }> | null>(null);
  const [openAgentNote, setOpenAgentNote] = useState('');
  const [doctorReport, setDoctorReport] = useState<Record<string, unknown> | null>(null);
  const [probeMap, setProbeMap] = useState<Record<string, { ok: boolean; summary: string; detail: string; latency_ms: number }>>({});

  const testService = async (slug: string) => {
    setBusy(`test:${slug}`);
    try {
      const res = await postJson<{ ok: boolean; probe: { ok: boolean; summary: string; detail: string; latency_ms: number } }>(
        `/api/v3/connectors/services/${slug}/test`,
        {}
      );
      setProbeMap((prev) => ({ ...prev, [slug]: res.probe }));
      onNotify(`${res.probe.summary} (${res.probe.latency_ms}ms)`, !res.probe.ok);
    } catch (err) {
      onNotify(String(err), true);
    } finally {
      setBusy(null);
    }
  };

  const hasPos = Boolean(data.modules?.enabled_ids?.includes('hospitality-pos'));
  const hasInbox = Boolean(data.modules?.enabled_ids?.includes('inbox-crm'));
  const [noteKind, setNoteKind] = useState('fix');
  const [noteArea, setNoteArea] = useState(hasPos ? 'pos' : 'general');
  useEffect(() => {
    if (!hasPos && noteArea === 'pos') setNoteArea('general');
  }, [hasPos, noteArea]);
  const [noteSeverity, setNoteSeverity] = useState('normal');
  const [noteTitle, setNoteTitle] = useState('');
  const [noteBody, setNoteBody] = useState('');

  const aiProviders = services.filter((s) => s.manifest.category.startsWith('ai_'));
  const extServices = services.filter((s) => !s.manifest.category.startsWith('ai_'));

  const installOrActivate = async (
    svc: ServiceConnectorStatusRow,
    opts?: { secret?: string; cfg?: Record<string, string>; setDefault?: boolean }
  ) => {
    setBusy(svc.manifest.slug);
    try {
      const res = await postJson<{ service?: ServiceConnectorStatusRow }>('/api/v3/connectors/services/install', {
        slug: svc.manifest.slug,
        prefer_github: preferGithub,
        github_repo: githubRepo.trim() || undefined,
        config_public_json: JSON.stringify(opts?.cfg ?? {}),
        secret_value: opts?.secret || undefined,
        set_as_ai_default: opts?.setDefault ?? svc.manifest.category.startsWith('ai_'),
      });
      onNotify(`Configured "${svc.manifest.name}" (${humanizeEnum(res.service?.source_kind ?? 'bundled')})`);
      setSelectedSvc(null);
      setSecretInput('');
      setModelOrUrl('');
      await onRefresh();
    } catch (err) {
      onNotify(String(err), true);
    } finally {
      setBusy(null);
    }
  };

  const removeService = async (slug: string) => {
    setBusy(`rm:${slug}`);
    try {
      await postJson(`/api/v3/connectors/services/${slug}/remove`);
      onNotify(`Removed "${slug}" and cleared its encrypted vault secret`);
      await onRefresh();
    } catch (err) {
      onNotify(String(err), true);
    } finally {
      setBusy(null);
    }
  };

  const runAiBrief = async () => {
    setBusy('ai-brief');
    try {
      const res = await postJson<{ provider: string; mode: string; draft: string; fallback_note?: string | null }>('/api/v3/ai/assist', {
        task: 'ops_brief',
        prompt: 'Give a crisp 5-bullet owner operational brief for today.',
      });
      setAiBrief(res);
      onNotify(`Drafted via ${res.provider}`);
    } catch (err) {
      onNotify(String(err), true);
    } finally {
      setBusy(null);
    }
  };

  const runDoctor = async () => {
    setBusy('doctor');
    try {
      const d = await getJson<{ doctor?: Record<string, unknown> }>('/api/v3/agent/doctor');
      setDoctorReport(d.doctor ?? (d as Record<string, unknown>));
      onNotify('Live system doctor report refreshed');
    } catch (err) {
      onNotify(String(err), true);
    } finally {
      setBusy(null);
    }
  };

  const addNote = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!noteTitle.trim()) return;
    setBusy('add-note');
    try {
      await postJson('/api/v3/agent/notes', {
        kind: noteKind,
        area: noteArea,
        severity: noteSeverity,
        title: noteTitle.trim(),
        body_md: noteBody.trim(),
      });
      setNoteTitle('');
      setNoteBody('');
      onNotify('Saved note to live Agent Fix Queue (visible in statera doctor)');
      await onRefresh();
    } catch (err) {
      onNotify(String(err), true);
    } finally {
      setBusy(null);
    }
  };

  const resolveNote = async (id: number) => {
    setBusy(`res:${id}`);
    try {
      await postJson(`/api/v3/agent/notes/${id}/resolve`, { resolved_commit: 'resolved-in-ui' });
      onNotify(`Marked agent note #${id} resolved`);
      await onRefresh();
    } catch (err) {
      onNotify(String(err), true);
    } finally {
      setBusy(null);
    }
  };

  return (
    <div style={{ display: 'flex', flexDirection: 'column', gap: 18 }}>
      {/* Section 1: BYO AI Providers (User's Own CLI Logins, Ollama, or API Keys) */}
      <div className="card card-pad">
        <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', flexWrap: 'wrap', gap: 8, marginBottom: 10 }}>
          <div style={{ display: 'flex', alignItems: 'center', gap: 8 }}>
            <Bot size={16} style={{ color: 'var(--brand)' }} />
            <h3 className="card-title">Bring Your Own AI (Your Signed-In CLI Subscription, Local Ollama, or API Key)</h3>
          </div>
          <div style={{ display: 'flex', gap: 8, alignItems: 'center', flexWrap: 'wrap' }}>
            {hasInbox && (
              <button type="button" className="btn btn-sm btn-primary" disabled={busy !== null} onClick={() => void runAiBrief()}>
                <SlidersHorizontal size={13} /> Test AI Owner Brief (Draft-Only)
              </button>
            )}
          </div>
        </div>
        <p style={{ margin: '0 0 12px', fontSize: 12.5, color: 'var(--ink-muted)' }}>
          Zero vendor markup: in-app AI buttons run on <strong>your own logged-in Claude / Gemini / Codex CLI subscription</strong>, local <strong>Ollama</strong> (100% DSGVO), or your own API key (stored in an encrypted local vault file, kept separate from your business database). Strictly draft-only by default.
        </p>

        <div style={{ display: 'grid', gridTemplateColumns: 'repeat(auto-fill, minmax(255px, 1fr))', gap: 10 }}>
          {aiProviders.map((s) => (
            <div
              key={s.manifest.slug}
              style={{
                padding: 12,
                borderRadius: 'var(--radius-sm)',
                border: `1px solid ${s.is_active_default ? 'var(--brand)' : 'var(--border)'}`,
                background: s.is_active_default ? 'var(--brand-soft)' : 'var(--surface-2)',
                display: 'flex',
                flexDirection: 'column',
                justifyContent: 'space-between',
                gap: 8,
              }}
            >
              <div>
                <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', gap: 6 }}>
                  <strong style={{ fontSize: 13 }}>{s.manifest.name}</strong>
                  {s.is_active_default && <span className="badge badge-brand">Active AI</span>}
                </div>
                <div style={{ display: 'flex', gap: 6, flexWrap: 'wrap', marginTop: 6 }}>
                  {s.manifest.cli_binary && (
                    <span className={`badge ${s.cli_detected_on_host ? 'badge-ok' : 'badge-neutral'}`}>
                      <Terminal size={10} /> {s.cli_detected_on_host ? `CLI '${s.manifest.cli_binary}' Detected` : `CLI '${s.manifest.cli_binary}' not in PATH`}
                    </span>
                  )}
                  {s.has_secret && <span className="badge badge-ok"><KeyRound size={10} /> Encrypted Key Saved</span>}
                </div>
                <div style={{ fontSize: 11.5, color: 'var(--ink-muted)', marginTop: 6 }}>{s.manifest.notes}</div>
                {probeMap[s.manifest.slug] && (
                  <div
                    style={{
                      marginTop: 6,
                      fontSize: 11,
                      padding: '4px 7px',
                      borderRadius: 4,
                      background: probeMap[s.manifest.slug].ok ? 'var(--ok-soft, rgba(20,108,67,0.1))' : 'var(--danger-soft, rgba(185,28,28,0.1))',
                      color: probeMap[s.manifest.slug].ok ? 'var(--ok)' : 'var(--danger)',
                    }}
                  >
                    <strong>{probeMap[s.manifest.slug].ok ? 'VERIFIED' : 'DRIFTED'} · {probeMap[s.manifest.slug].summary}</strong>
                    {probeMap[s.manifest.slug].detail ? ` — ${probeMap[s.manifest.slug].detail.slice(0, 72)}` : ''}
                  </div>
                )}
              </div>
              <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', gap: 6 }}>
                <span className="mono" style={{ fontSize: 10.5, color: 'var(--ink-muted)', overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }}>{s.manifest.default_model || humanizeEnum(s.manifest.auth_mode)}</span>
                <div style={{ display: 'flex', gap: 5, flexShrink: 0 }}>
                  <button
                    type="button"
                    className="btn btn-sm"
                    style={{ whiteSpace: 'nowrap' }}
                    disabled={busy !== null}
                    onClick={() => void testService(s.manifest.slug)}
                    title="Run live host CLI / local / encrypted vault health probe"
                  >
                    <Activity size={11} /> Test
                  </button>
                  {isOwner && (s.manifest.auth_mode === 'cli_login' || s.manifest.auth_mode === 'local_no_auth' ? (
                    <>
                      <button
                        type="button"
                        className={`btn btn-sm ${s.is_active_default ? '' : 'btn-primary'}`}
                        style={{ whiteSpace: 'nowrap' }}
                        disabled={busy !== null}
                        onClick={() => void installOrActivate(s, { setDefault: true })}
                      >
                        {s.is_active_default ? 'Active' : s.manifest.auth_mode === 'cli_login' ? 'Use CLI' : 'Use Local'}
                      </button>
                      {s.manifest.auth_mode === 'local_no_auth' && (
                        <button type="button" className="btn btn-sm" onClick={() => { setSelectedSvc(s); setModelOrUrl(s.manifest.default_model || s.manifest.endpoint_url); }}>
                          Configure
                        </button>
                      )}
                    </>
                  ) : (
                    <button
                      type="button"
                      className="btn btn-sm btn-primary"
                      style={{ whiteSpace: 'nowrap' }}
                      onClick={() => { setSelectedSvc(s); setModelOrUrl(s.manifest.default_model); }}
                    >
                      <KeyRound size={12} /> {s.has_secret ? 'Update Key' : 'Plug Key'}
                    </button>
                  ))}
                  {isOwner && s.installed && (
                    <button type="button" className="btn btn-sm" aria-label={`Remove ${s.manifest.name}`} disabled={busy !== null} onClick={() => void removeService(s.manifest.slug)}>
                      <Trash2 size={12} />
                    </button>
                  )}
                </div>
              </div>
            </div>
          ))}
        </div>

        {aiBrief && (
          <div style={{ marginTop: 12, padding: 12, borderRadius: 'var(--radius-sm)', border: '1px solid var(--brand)', background: 'var(--surface-2)' }}>
            <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', marginBottom: 6 }}>
              <strong style={{ fontSize: 12.5 }}>AI Owner Brief (Draft-Only)</strong>
              <span className="badge badge-info">{humanizeEnum(aiBrief.provider)} · {humanizeEnum(aiBrief.mode)}</span>
            </div>
            {aiBrief.fallback_note && (
              <div style={{ fontSize: 11.5, color: 'var(--warn)', marginBottom: 6 }}>Fallback reason: {aiBrief.fallback_note}</div>
            )}
            <pre style={{ margin: 0, whiteSpace: 'pre-wrap', fontFamily: 'inherit', fontSize: 12.5, lineHeight: 1.5 }}>{aiBrief.draft}</pre>
          </div>
        )}
      </div>

      {/* Section 2: Swappable External Services (Payments, TSE, Mail, WhatsApp, Telephony, CalDAV) */}
      <div className="card card-pad">
        <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', flexWrap: 'wrap', gap: 8, marginBottom: 10 }}>
          <div style={{ display: 'flex', alignItems: 'center', gap: 8 }}>
            <CloudDownload size={16} style={{ color: 'var(--brand)' }} />
            <h3 className="card-title">Swappable Service Connectors (GitHub-Syncable · Zero Vendor Lock-In)</h3>
          </div>
          <div style={{ display: 'flex', alignItems: 'center', gap: 8 }}>
            <label style={{ display: 'flex', alignItems: 'center', gap: 5, fontSize: 12 }}>
              <input type="checkbox" checked={preferGithub} onChange={(e) => setPreferGithub(e.target.checked)} />
              GitHub Sync
            </label>
            <input className="input mono" style={{ width: 195, fontSize: 11.5 }} value={githubRepo} onChange={(e) => setGithubRepo(e.target.value)} aria-label="GitHub connector repository" placeholder="owner/repo" />
          </div>
        </div>
        <div style={{ display: 'grid', gridTemplateColumns: 'repeat(auto-fill, minmax(255px, 1fr))', gap: 10 }}>
          {extServices.map((s) => (
            <div key={s.manifest.slug} style={{ padding: 12, borderRadius: 'var(--radius-sm)', border: `1px solid ${s.installed ? 'var(--brand)' : 'var(--border)'}`, background: 'var(--surface-2)', display: 'flex', flexDirection: 'column', justifyContent: 'space-between', gap: 8 }}>
              <div>
                <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', gap: 6 }}>
                  <strong style={{ fontSize: 13 }}>{s.manifest.name}</strong>
                  <span className={`badge ${s.installed ? 'badge-ok' : 'badge-neutral'}`}>{s.installed ? 'Connected' : humanizeEnum(s.manifest.category)}</span>
                </div>
                <div style={{ fontSize: 11.5, color: 'var(--ink-muted)', marginTop: 4 }}>{s.manifest.notes}</div>
                {probeMap[s.manifest.slug] && (
                  <div style={{ marginTop: 6, fontSize: 11, padding: '4px 7px', borderRadius: 4, background: probeMap[s.manifest.slug].ok ? 'var(--ok-soft, rgba(20,108,67,0.1))' : 'var(--danger-soft, rgba(185,28,28,0.1))', color: probeMap[s.manifest.slug].ok ? 'var(--ok)' : 'var(--danger)' }}>
                    <strong>{probeMap[s.manifest.slug].ok ? 'VERIFIED' : 'DRIFTED'} · {probeMap[s.manifest.slug].summary}</strong>
                  </div>
                )}
              </div>
              <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', gap: 6 }}>
                <span className="mono" style={{ fontSize: 10.5, color: 'var(--ink-muted)', overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }}>{s.manifest.slug}</span>
                <div style={{ display: 'flex', gap: 5, flexShrink: 0 }}>
                  <button type="button" className="btn btn-sm" disabled={busy !== null} onClick={() => void testService(s.manifest.slug)}>
                    <Activity size={11} /> Test
                  </button>
                  {isOwner && (
                    <button type="button" className="btn btn-sm" onClick={() => { setSelectedSvc(s); setModelOrUrl(s.manifest.endpoint_url); }}>
                      {s.installed ? 'Configure' : 'Plug In'}
                    </button>
                  )}
                  {isOwner && s.installed && (
                    <button type="button" className="btn btn-sm" aria-label={`Remove ${s.manifest.name}`} disabled={busy !== null} onClick={() => void removeService(s.manifest.slug)}>
                      <Trash2 size={12} />
                    </button>
                  )}
                </div>
              </div>
            </div>
          ))}
        </div>

        {selectedSvc && (
          <form
            onSubmit={(e) => {
              e.preventDefault();
              void installOrActivate(selectedSvc, {
                secret: selectedSvc.manifest.auth_mode === 'cli_login' || selectedSvc.manifest.auth_mode === 'local_no_auth' ? '' : secretInput,
                cfg: modelOrUrl ? { target: modelOrUrl } : {},
                setDefault: selectedSvc.manifest.category.startsWith('ai_'),
              });
            }}
            style={{ marginTop: 14, padding: 12, borderRadius: 'var(--radius-sm)', border: '1px solid var(--brand)', background: 'var(--surface)', display: 'flex', flexDirection: 'column', gap: 10 }}
          >
            <div style={{ display: 'flex', gap: 8, alignItems: 'end', flexWrap: 'wrap' }}>
              {selectedSvc.manifest.auth_mode === 'cli_login' || selectedSvc.manifest.auth_mode === 'local_no_auth' ? (
                <div style={{ flex: 1, fontSize: 12.5, color: 'var(--ink-muted)' }}>
                  <strong>{selectedSvc.manifest.name}</strong> uses your local host login — no API key required.
                </div>
              ) : (
                <label style={{ display: 'block', flex: '1 1 240px' }}>
                  <span className="field-label">{selectedSvc.manifest.name} API Key (Encrypted Vault)</span>
                  <input className="input mono" type="password" autoComplete="new-password" placeholder={`Enter ${selectedSvc.manifest.name} key`} value={secretInput} onChange={(e) => setSecretInput(e.target.value)} />
                </label>
              )}
              <button type="submit" className="btn btn-primary btn-sm" disabled={busy !== null}>Save &amp; Activate</button>
              <button type="button" className="btn btn-sm" onClick={() => setSelectedSvc(null)}>Cancel</button>
            </div>
            <details style={{ fontSize: 12 }}>
              <summary style={{ cursor: 'pointer', color: 'var(--ink-muted)' }}>Advanced: custom model or endpoint</summary>
              <input className="input mono" style={{ marginTop: 6 }} aria-label="Custom model or endpoint" value={modelOrUrl} onChange={(e) => setModelOrUrl(e.target.value)} placeholder={selectedSvc.manifest.default_model || selectedSvc.manifest.endpoint_url} />
            </details>
          </form>
        )}
      </div>

      {/* Section 3: Owner <-> Agent Notes, Feedback & Live Doctor */}
      <AgentNativeDiscoveryCard onNotify={onNotify} />
      <div className="card card-pad">
        <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', gap: 8, flexWrap: 'wrap' }}>
          <strong style={{ fontSize: 13.5 }}>Embedded Architecture & Operator Reference Notes</strong>
          <button type="button" className="btn btn-sm" onClick={async () => {
            if (agentNotes) { setAgentNotes(null); setOpenAgentNote(''); return; }
            try {
              const j = await getJson<{ notes?: Array<{ file: string; title: string; markdown: string }> }>('/api/v3/agent/reference-notes');
              setAgentNotes(j.notes ?? []);
              if (j.notes?.[0]) setOpenAgentNote(j.notes[0].file);
            } catch (e) { onNotify(String(e), true); }
          }}>
            {agentNotes ? 'Hide Reference Notes' : 'Read Operator Reference Notes'}
          </button>
        </div>
        {agentNotes && (
          <div style={{ marginTop: 10, display: 'flex', flexDirection: 'column', gap: 8 }}>
            <div style={{ display: 'flex', gap: 6, flexWrap: 'wrap' }}>
              {agentNotes.map((n) => (
                <button key={n.file} type="button" aria-pressed={openAgentNote === n.file} className={`btn btn-sm ${openAgentNote === n.file ? 'btn-primary' : ''}`} onClick={() => setOpenAgentNote(n.file)}>
                  {n.file.slice(0, 2)} · {n.title}
                </button>
              ))}
            </div>
            {agentNotes.filter((n) => n.file === openAgentNote).map((n) => (
              <pre key={n.file} className="mono" style={{ margin: 0, padding: 10, borderRadius: 8, background: 'var(--surface-2)', fontSize: 11.5, maxHeight: 260, overflow: 'auto', whiteSpace: 'pre-wrap' }}>{n.markdown}</pre>
            ))}
          </div>
        )}
      </div>
      <div className="kpi-grid">
        <div className="card card-pad col-5">
          <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', marginBottom: 10 }}>
            <div style={{ display: 'flex', alignItems: 'center', gap: 8 }}>
              <Wrench size={16} style={{ color: 'var(--brand)' }} />
              <h3 className="card-title">Leave a Note for AI Agents</h3>
            </div>
            <span className="mono" style={{ fontSize: 11, color: 'var(--ink-muted)' }}>statera doctor</span>
          </div>
          <p style={{ margin: '0 0 10px', fontSize: 12, color: 'var(--ink-muted)' }}>
            Jot tweaks, bugs, or runbook notes right here. Any coding agent (Claude, Gemini, Codex, Cursor) reads this live queue via <code>statera doctor</code> + <code>AGENTS.md</code> + <code>.statera/notes/</code>.
          </p>
          <form onSubmit={(e) => void addNote(e)} style={{ display: 'flex', flexDirection: 'column', gap: 8 }}>
            <div style={{ display: 'grid', gridTemplateColumns: '1fr 1fr 1fr', gap: 6 }}>
              <select className="select" aria-label="Agent note kind" value={noteKind} onChange={(e) => setNoteKind(e.target.value)}>
                <option value="fix">Bug / Fix</option>
                <option value="idea">Feature Idea</option>
                <option value="gripe">Gripe</option>
                <option value="runbook">Runbook</option>
              </select>
              <select className="select" aria-label="Agent note area" value={noteArea} onChange={(e) => setNoteArea(e.target.value)}>
                <option value="general">General / Operations</option>
                {hasPos && <option value="pos">POS / KDS</option>}
                <option value="banking">Banking</option>
                <option value="accounting">Accounting</option>
                {hasInbox && <option value="crm">CRM / Inbox</option>}
                <option value="modules">Modules</option>
              </select>
              <select className="select" aria-label="Agent note severity" value={noteSeverity} onChange={(e) => setNoteSeverity(e.target.value)}>
                <option value="normal">Normal</option>
                <option value="high">High</option>
                <option value="low">Low</option>
              </select>
            </div>
            <input className="input" required aria-label="Agent note title" placeholder="Short title (e.g. Add 10% group discount preset)" value={noteTitle} onChange={(e) => setNoteTitle(e.target.value)} />
            <textarea className="textarea" style={{ minHeight: 74 }} aria-label="Details for the agent (files, symptoms, or desired behavior)" placeholder="Details for the agent (files, symptoms, or desired behavior)..." value={noteBody} onChange={(e) => setNoteBody(e.target.value)} />
            <div style={{ display: 'flex', gap: 8 }}>
              <button type="submit" className="btn btn-primary btn-sm" disabled={busy !== null}><Plus size={13} /> Save Agent Note</button>
              <button type="button" className="btn btn-sm" disabled={busy !== null} onClick={() => void runDoctor()}><Stethoscope size={13} /> Run Live Doctor</button>
            </div>
          </form>
        </div>

        <div className="card col-7">
          <div className="card-head">
            <h3 className="card-title">Live Agent Notes &amp; Fix Queue ({notes.filter((n) => n.status === 'open').length} Open)</h3>
            <span className="badge badge-info">Read by AGENTS.md &amp; MCP</span>
          </div>
          <div className="card-pad" style={{ display: 'flex', flexDirection: 'column', gap: 8, maxHeight: 340, overflowY: 'auto' }}>
            {notes.map((n) => (
              <div key={n.id} style={{ padding: 10, borderRadius: 'var(--radius-sm)', border: '1px solid var(--border)', background: 'var(--surface-2)', opacity: n.status === 'resolved' ? 0.6 : 1 }}>
                <div style={{ display: 'flex', alignItems: 'center', gap: 6, flexWrap: 'wrap' }}>
                  <span className={`badge ${n.severity === 'high' ? 'badge-danger' : 'badge-info'}`}>{humanizeEnum(n.kind)} · {humanizeEnum(n.area)}</span>
                  <strong style={{ fontSize: 13 }}>{n.title}</strong>
                  <span style={{ marginInlineStart: 'auto' }}>
                    {n.status === 'open' ? (
                      <button type="button" className="btn btn-sm" disabled={busy !== null} onClick={() => void resolveNote(n.id)}>
                        <CheckCircle2 size={12} /> Resolve
                      </button>
                    ) : (
                      <span className="badge badge-ok">Resolved</span>
                    )}
                  </span>
                </div>
                {n.body_md && <div style={{ fontSize: 12, color: 'var(--ink-muted)', marginTop: 4 }}>{n.body_md}</div>}
              </div>
            ))}
            {doctorReport && (
              <div style={{ marginTop: 8, padding: 10, borderRadius: 'var(--radius-sm)', background: 'var(--surface)', border: '1px solid var(--border)', display: 'grid', gridTemplateColumns: 'repeat(auto-fill, minmax(165px, 1fr))', gap: 8, fontSize: 12 }}>
                {Object.entries(doctorReport).map(([k, v]) => (
                  <div key={k} style={{ padding: '6px 8px', borderRadius: 6, background: 'var(--surface-2)' }}>
                    <div style={{ fontSize: 10.5, color: 'var(--ink-muted)' }}>{humanizeEnum(k)}</div>
                    <strong style={{ fontSize: 12, wordBreak: 'break-word' }}>
                      {Array.isArray(v) ? `${v.length} items` : typeof v === 'boolean' ? (v ? 'Healthy' : 'Attention needed') : typeof v === 'object' && v !== null ? `${Object.keys(v).length} entries` : String(v ?? '—')}
                    </strong>
                  </div>
                ))}
              </div>
            )}
          </div>
        </div>
      </div>
    </div>
  );
}
