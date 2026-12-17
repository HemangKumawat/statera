import { useState } from 'react';
import { Activity, Bot, CheckCircle2, CloudDownload, KeyRound, Plus, SlidersHorizontal, Stethoscope, Terminal, Trash2, Wrench } from 'lucide-react';
import type { BootstrapPayload, ServiceConnectorStatusRow } from '../types';
import { postJson } from '../api';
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

  const [githubRepo, setGithubRepo] = useState('HemangKumawat/statera');
  const [preferGithub, setPreferGithub] = useState(false);
  const [selectedSvc, setSelectedSvc] = useState<ServiceConnectorStatusRow | null>(null);
  const [secretInput, setSecretInput] = useState('');
  const [modelOrUrl, setModelOrUrl] = useState('');
  const [busy, setBusy] = useState<string | null>(null);

  const [aiBrief, setAiBrief] = useState<{ provider: string; mode: string; draft: string; fallback_note?: string | null } | null>(null);
  const [miniNotes, setMiniNotes] = useState<Array<{ file: string; title: string; markdown: string }> | null>(null);
  const [openMiniNote, setOpenMiniNote] = useState('');
  const [doctorJson, setDoctorJson] = useState<string>('');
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

  const [noteKind, setNoteKind] = useState('fix');
  const [noteArea, setNoteArea] = useState('pos');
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
      onNotify(`Configured "${svc.manifest.name}" (${res.service?.source_kind ?? 'bundled'})`);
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
      onNotify(`Removed "${slug}" and cleared its 0600 vault secret`);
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
      const r = await fetch('/api/v3/agent/doctor', { credentials: 'same-origin' });
      const d = (await r.json()) as { doctor?: unknown };
      setDoctorJson(JSON.stringify(d.doctor ?? d, null, 2));
      onNotify('Live statera doctor report refreshed');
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
      onNotify('Saved mini-note to live Agent Fix Queue (visible in statera doctor)');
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
            <button type="button" className="btn btn-sm btn-primary" disabled={busy !== null} onClick={() => void runAiBrief()}>
              <SlidersHorizontal size={13} /> Test AI Owner Brief (Draft-Only)
            </button>
          </div>
        </div>
        <p style={{ margin: '0 0 12px', fontSize: 12.5, color: 'var(--ink-muted)' }}>
          Zero vendor markup: in-app AI buttons run on <strong>your own logged-in Claude / Gemini / Codex CLI subscription</strong>, local <strong>Ollama</strong> (100% DSGVO), or your own API key (stored in an external <code>0600</code> vault file, never SQLite). Strictly draft-only under <code>AgentGate</code>.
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
                  {s.has_secret && <span className="badge badge-ok"><KeyRound size={10} /> 0600 Key Saved</span>}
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
                <span className="mono" style={{ fontSize: 10.5, color: 'var(--ink-muted)', overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }}>{s.manifest.default_model || s.manifest.auth_mode}</span>
                <div style={{ display: 'flex', gap: 5, flexShrink: 0 }}>
                  <button
                    type="button"
                    className="btn btn-sm"
                    style={{ whiteSpace: 'nowrap' }}
                    disabled={busy !== null}
                    onClick={() => void testService(s.manifest.slug)}
                    title="Run live host CLI / local / 0600 vault health probe"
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
                    <button type="button" className="btn btn-sm" disabled={busy !== null} onClick={() => void removeService(s.manifest.slug)}>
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
              <span className="badge badge-info">{aiBrief.provider} · {aiBrief.mode}</span>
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
            <input className="input mono" style={{ width: 195, fontSize: 11.5 }} value={githubRepo} onChange={(e) => setGithubRepo(e.target.value)} />
          </div>
        </div>
        <div style={{ display: 'grid', gridTemplateColumns: 'repeat(auto-fill, minmax(255px, 1fr))', gap: 10 }}>
          {extServices.map((s) => (
            <div key={s.manifest.slug} style={{ padding: 12, borderRadius: 'var(--radius-sm)', border: `1px solid ${s.installed ? 'var(--brand)' : 'var(--border)'}`, background: 'var(--surface-2)', display: 'flex', flexDirection: 'column', justifyContent: 'space-between', gap: 8 }}>
              <div>
                <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', gap: 6 }}>
                  <strong style={{ fontSize: 13 }}>{s.manifest.name}</strong>
                  <span className={`badge ${s.installed ? 'badge-ok' : 'badge-neutral'}`}>{s.installed ? 'Connected' : s.manifest.category}</span>
                </div>
                <div style={{ fontSize: 11.5, color: 'var(--ink-muted)', marginTop: 4 }}>{s.manifest.notes}</div>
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
                    <button type="button" className="btn btn-sm" disabled={busy !== null} onClick={() => void removeService(s.manifest.slug)}>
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
                secret: secretInput,
                cfg: modelOrUrl ? { target: modelOrUrl } : {},
                setDefault: selectedSvc.manifest.category.startsWith('ai_'),
              });
            }}
            style={{ marginTop: 14, padding: 12, borderRadius: 'var(--radius-sm)', border: '1px solid var(--brand)', background: 'var(--surface)', display: 'grid', gridTemplateColumns: '1fr 1fr auto auto', gap: 8, alignItems: 'end' }}
          >
            <div>
              <label className="field-label">API Key / Secret for {selectedSvc.manifest.name} (ML-KEM-1024 + X25519 encrypted vault)</label>
              <input className="input mono" type="password" autoComplete="new-password" aria-label="sk-... / token / app-password" placeholder="sk-... / token / app-password" value={secretInput} onChange={(e) => setSecretInput(e.target.value)} />
            </div>
            <div>
              <label className="field-label">Model or Endpoint (optional)</label>
              <input className="input mono" value={modelOrUrl} onChange={(e) => setModelOrUrl(e.target.value)} aria-label="Field input" placeholder={selectedSvc.manifest.default_model || selectedSvc.manifest.endpoint_url} />
            </div>
            <button type="submit" className="btn btn-primary btn-sm" disabled={busy !== null}>Save &amp; Activate</button>
            <button type="button" className="btn btn-sm" onClick={() => setSelectedSvc(null)}>Cancel</button>
          </form>
        )}
      </div>

      {/* Section 3: Owner <-> Agent Mini-Notes, Gripes & Live Doctor (DHH x Omarchy x Soma) */}
      <AgentNativeDiscoveryCard onNotify={onNotify} />
      <div className="card card-pad">
        <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', gap: 8, flexWrap: 'wrap' }}>
          <strong style={{ fontSize: 13.5 }}>Embedded Architecture Mini-Notes (01–06 · incl. Problem-Solution Ontology)</strong>
          <button type="button" className="btn btn-sm" onClick={async () => {
            if (miniNotes) { setMiniNotes(null); setOpenMiniNote(''); return; }
            try {
              const r = await fetch('/api/v3/agent/mini-notes', { credentials: 'same-origin' });
              const j = (await r.json()) as { notes?: Array<{ file: string; title: string; markdown: string }> };
              setMiniNotes(j.notes ?? []);
              if (j.notes?.[0]) setOpenMiniNote(j.notes[0].file);
            } catch (e) { onNotify(String(e), true); }
          }}>
            {miniNotes ? 'Hide Mini-Notes' : 'Read .statera/notes/ (01..06)'}
          </button>
        </div>
        {miniNotes && (
          <div style={{ marginTop: 10, display: 'flex', flexDirection: 'column', gap: 8 }}>
            <div style={{ display: 'flex', gap: 6, flexWrap: 'wrap' }}>
              {miniNotes.map((n) => (
                <button key={n.file} type="button" className={`btn btn-sm ${openMiniNote === n.file ? 'btn-primary' : ''}`} onClick={() => setOpenMiniNote(n.file)}>
                  {n.file.slice(0, 2)} · {n.title}
                </button>
              ))}
            </div>
            {miniNotes.filter((n) => n.file === openMiniNote).map((n) => (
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
              <h3 className="card-title">Leave a Mini-Note for AI Agents</h3>
            </div>
            <span className="mono" style={{ fontSize: 11, color: 'var(--ink-muted)' }}>statera doctor</span>
          </div>
          <p style={{ margin: '0 0 10px', fontSize: 12, color: 'var(--ink-muted)' }}>
            Jot tweaks, bugs, or runbook notes right here. Any coding agent (Claude, Gemini, Codex, Cursor) reads this live queue via <code>statera doctor</code> + <code>AGENTS.md</code> + <code>.statera/notes/</code>.
          </p>
          <form onSubmit={(e) => void addNote(e)} style={{ display: 'flex', flexDirection: 'column', gap: 8 }}>
            <div style={{ display: 'grid', gridTemplateColumns: '1fr 1fr 1fr', gap: 6 }}>
              <select className="select" value={noteKind} onChange={(e) => setNoteKind(e.target.value)}>
                <option value="fix">Bug / Fix</option>
                <option value="idea">Feature Idea</option>
                <option value="gripe">Gripe</option>
                <option value="runbook">Runbook</option>
              </select>
              <select className="select" value={noteArea} onChange={(e) => setNoteArea(e.target.value)}>
                <option value="pos">POS / KDS</option>
                <option value="banking">Banking</option>
                <option value="accounting">Accounting</option>
                <option value="crm">CRM / Inbox</option>
                <option value="modules">Modules</option>
              </select>
              <select className="select" value={noteSeverity} onChange={(e) => setNoteSeverity(e.target.value)}>
                <option value="normal">Normal</option>
                <option value="high">High</option>
                <option value="low">Low</option>
              </select>
            </div>
            <input className="input" required aria-label="Short title (e.g. Add 10% group discount preset)" placeholder="Short title (e.g. Add 10% group discount preset)" value={noteTitle} onChange={(e) => setNoteTitle(e.target.value)} />
            <textarea className="textarea" style={{ minHeight: 74 }} aria-label="Details for the agent (files, symptoms, or desired behavior)" placeholder="Details for the agent (files, symptoms, or desired behavior)..." value={noteBody} onChange={(e) => setNoteBody(e.target.value)} />
            <div style={{ display: 'flex', gap: 8 }}>
              <button type="submit" className="btn btn-primary btn-sm" disabled={busy !== null}><Plus size={13} /> Save Agent Note</button>
              <button type="button" className="btn btn-sm" disabled={busy !== null} onClick={() => void runDoctor()}><Stethoscope size={13} /> Run Live Doctor</button>
            </div>
          </form>
        </div>

        <div className="card col-7">
          <div className="card-head">
            <h3 className="card-title">Live Agent Mini-Notes &amp; Fix Queue ({notes.filter((n) => n.status === 'open').length} Open)</h3>
            <span className="badge badge-info">Read by AGENTS.md &amp; MCP</span>
          </div>
          <div className="card-pad" style={{ display: 'flex', flexDirection: 'column', gap: 8, maxHeight: 340, overflowY: 'auto' }}>
            {notes.map((n) => (
              <div key={n.id} style={{ padding: 10, borderRadius: 'var(--radius-sm)', border: '1px solid var(--border)', background: 'var(--surface-2)', opacity: n.status === 'resolved' ? 0.6 : 1 }}>
                <div style={{ display: 'flex', alignItems: 'center', gap: 6, flexWrap: 'wrap' }}>
                  <span className={`badge ${n.severity === 'high' ? 'badge-danger' : 'badge-info'}`}>{n.kind} · {n.area}</span>
                  <strong style={{ fontSize: 13 }}>{n.title}</strong>
                  <span style={{ marginLeft: 'auto' }}>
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
            {doctorJson && (
              <pre className="mono" style={{ margin: '8px 0 0', padding: 10, borderRadius: 'var(--radius-sm)', background: 'var(--surface)', border: '1px solid var(--border)', fontSize: 11, maxHeight: 180, overflow: 'auto' }}>
                {doctorJson}
              </pre>
            )}
          </div>
        </div>
      </div>
    </div>
  );
}
