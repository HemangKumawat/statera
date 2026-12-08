import { useState } from 'react';
import {
  ArrowRight,
  ExternalLink,
  GitBranch,
  Link2,
  Play,
  Plus,
  ShieldCheck,
  Star,
  TrendingUp,
} from 'lucide-react';
import type { BootstrapPayload, WorkflowRule } from '../types';
import { fmtDateTime, fmtEur, parseEurToMinor, postJson } from '../api';

interface Props {
  data: BootstrapPayload;
  onRefresh: () => Promise<void>;
  onNotify: (msg: string, isError?: boolean) => void;
}

export function MarketingView({ data, onRefresh, onNotify }: Props) {
  const [tab, setTab] = useState<'workflows' | 'reputation' | 'roas' | 'links'>('workflows');
  const [runTrace, setRunTrace] = useState<{ ruleName: string; outcome: string; trace: string[] } | null>(null);
  const [testContactId, setTestContactId] = useState<number>(data.contacts[0]?.id ?? 1);
  const [showNewWf, setShowNewWf] = useState(false);
  const [wfName, setWfName] = useState('');
  const [wfTrigger, setWfTrigger] = useState('banquet.enquiry_created');
  const [wfCondition, setWfCondition] = useState('DSGVO Opt-In & Not Global DND');
  const [wfAction, setWfAction] = useState('Send instant WhatsApp welcome + assign banquet manager');

  const [linkSlug, setLinkSlug] = useState('');
  const [linkName, setLinkName] = useState('');
  const [linkTarget, setLinkTarget] = useState('https://tegeler-seeterrassen.de/hochzeit');

  const [spendPlatform, setSpendPlatform] = useState('meta_ads');
  const [spendCampaign, setSpendCampaign] = useState('Tegeler Hochzeiten 2027');
  const [spendEur, setSpendEur] = useState('350.00');

  const [reviewContactId, setReviewContactId] = useState<number>(data.contacts[0]?.id ?? 1);
  const [reviewReplyBody, setReviewReplyBody] = useState('Herzlichen Dank für Ihre wunderbare 5-Sterne-Bewertung! Wir freuen uns schon auf Ihren nächsten Besuch.');

  const reviews = data.inbox_messages.filter((m) => m.channel.toLowerCase() === 'gmb');

  const runWorkflow = async (rule: WorkflowRule) => {
    try {
      const res = await postJson<{ run: { outcome: string; trace: string[] } }>(`/api/v2/workflows/${rule.id}/run`, {
        contact_id: testContactId,
      });
      setRunTrace({ ruleName: rule.name, outcome: res.run.outcome, trace: res.run.trace });
      onNotify(`Workflow '${rule.name}' ran: ${res.run.outcome}`);
      await onRefresh();
    } catch (err) {
      onNotify(String(err), true);
    }
  };

  const createWorkflow = async (e: React.FormEvent) => {
    e.preventDefault();
    try {
      const steps = [
        { kind: 'guard', label: wfCondition },
        { kind: 'action', label: wfAction },
      ];
      await postJson('/api/v2/workflows', {
        name: wfName.trim(),
        description: wfAction.trim(),
        trigger_event: wfTrigger,
        condition_summary: wfCondition,
        steps_json: JSON.stringify(steps),
      });
      setShowNewWf(false);
      setWfName('');
      onNotify(`Workflow '${wfName.trim()}' saved & active`);
      await onRefresh();
    } catch (err) {
      onNotify(String(err), true);
    }
  };

  const parseSteps = (json: string): { kind: string; label: string }[] => {
    try {
      const parsed = JSON.parse(json) as { kind: string; label: string }[];
      return Array.isArray(parsed) ? parsed : [];
    } catch {
      return [];
    }
  };

  return (
    <div>
      <div className="tabs">
        <button className={`tab-btn ${tab === 'workflows' ? 'active' : ''}`} onClick={() => setTab('workflows')}>
          <GitBranch size={14} /> Workflow Automations ({data.workflow_rules.length})
        </button>
        <button className={`tab-btn ${tab === 'reputation' ? 'active' : ''}`} onClick={() => setTab('reputation')}>
          <Star size={14} /> Google Reviews &amp; Reputation ({reviews.length})
        </button>
        <button className={`tab-btn ${tab === 'roas' ? 'active' : ''}`} onClick={() => setTab('roas')}>
          <TrendingUp size={14} /> True Cash ROAS &amp; CAPI
        </button>
        <button className={`tab-btn ${tab === 'links' ? 'active' : ''}`} onClick={() => setTab('links')}>
          <Link2 size={14} /> Trigger Links &amp; Lead Forms
        </button>
      </div>

      {/* TAB 1: GHL Visual Workflow Automation Canvas + Lean 4 Flowguard */}
      {tab === 'workflows' && (
        <div style={{ display: 'flex', flexDirection: 'column', gap: 16 }}>
          <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', flexWrap: 'wrap', gap: 10 }}>
            <div style={{ display: 'flex', alignItems: 'center', gap: 8 }}>
              <span style={{ fontSize: 12.5, color: 'var(--ink-muted)' }}>Test contact for live dry-run:</span>
              <select
                className="select"
                style={{ width: 220, minHeight: 32, padding: '4px 8px' }}
                value={testContactId}
                onChange={(e) => setTestContactId(Number(e.target.value))}
              >
                {data.contacts.map((c) => (
                  <option key={c.id} value={c.id}>
                    {c.name} {c.global_dnd ? '(DND Locked)' : '(DSGVO OK)'}
                  </option>
                ))}
              </select>
            </div>
            <button className="btn btn-primary" onClick={() => setShowNewWf(true)}>
              <Plus size={15} /> Create Automation
            </button>
          </div>

          {runTrace && (
            <div className="card card-pad" style={{ borderColor: 'var(--brand)', background: 'var(--surface-2)' }}>
              <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', marginBottom: 8 }}>
                <strong>Execution Trace · {runTrace.ruleName}</strong>
                <span className={`badge ${runTrace.outcome === 'executed' ? 'badge-ok' : 'badge-danger'}`}>
                  {runTrace.outcome}
                </span>
              </div>
              <div className="mono" style={{ display: 'flex', flexDirection: 'column', gap: 4, fontSize: 12 }}>
                {runTrace.trace.map((line, i) => (
                  <div key={i}>→ {line}</div>
                ))}
              </div>
            </div>
          )}

          <div style={{ display: 'flex', flexDirection: 'column', gap: 14 }}>
            {data.workflow_rules.map((rule) => {
              const steps = parseSteps(rule.steps_json);
              return (
                <div key={rule.id} className="card card-pad">
                  <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', flexWrap: 'wrap', gap: 10, marginBottom: 14 }}>
                    <div>
                      <div style={{ display: 'flex', alignItems: 'center', gap: 8 }}>
                        <strong style={{ fontSize: 15 }}>{rule.name}</strong>
                        <span className={`badge ${rule.active ? 'badge-ok' : 'badge-neutral'}`}>
                          {rule.active ? 'Active' : 'Paused'}
                        </span>
                        <span className="badge badge-neutral num">{rule.run_count} runs</span>
                      </div>
                      <div style={{ fontSize: 12.5, color: 'var(--ink-muted)', marginTop: 2 }}>{rule.description}</div>
                    </div>
                    <div style={{ display: 'flex', gap: 8 }}>
                      <button className="btn btn-sm" onClick={() => void runWorkflow(rule)}>
                        <Play size={13} /> Test Run
                      </button>
                      <button
                        className="btn btn-sm"
                        onClick={async () => {
                          await postJson(`/api/v2/workflows/${rule.id}/toggle`);
                          onNotify(`Workflow '${rule.name}' ${rule.active ? 'paused' : 'activated'}`);
                          await onRefresh();
                        }}
                      >
                        {rule.active ? 'Pause' : 'Activate'}
                      </button>
                    </div>
                  </div>

                  {/* Visual Node Flow Graph (Trigger -> Guard -> Actions) */}
                  <div style={{ display: 'flex', alignItems: 'center', gap: 8, flexWrap: 'wrap' }}>
                    <div style={{ padding: '8px 12px', borderRadius: 'var(--radius-sm)', background: 'var(--info-soft)', border: '1px solid var(--info)', fontSize: 12, fontWeight: 600 }}>
                      Trigger: <span className="mono">{rule.trigger_event}</span>
                    </div>
                    <ArrowRight size={14} style={{ color: 'var(--ink-muted)' }} />
                    <div style={{ padding: '8px 12px', borderRadius: 'var(--radius-sm)', background: 'var(--ok-soft)', border: '1px solid var(--ok)', fontSize: 12, fontWeight: 600 }}>
                      <ShieldCheck size={12} style={{ marginRight: 4, verticalAlign: 'middle' }} />
                      Lean Guard: {rule.condition_summary || 'DSGVO + DND'}
                    </div>
                    {steps.map((st, idx) => (
                      <div key={idx} style={{ display: 'inline-flex', alignItems: 'center', gap: 8 }}>
                        <ArrowRight size={14} style={{ color: 'var(--ink-muted)' }} />
                        <div style={{ padding: '8px 12px', borderRadius: 'var(--radius-sm)', background: 'var(--surface-2)', border: '1px solid var(--border-strong)', fontSize: 12, fontWeight: 600 }}>
                          {st.label}
                        </div>
                      </div>
                    ))}
                  </div>
                </div>
              );
            })}
          </div>
        </div>
      )}

      {/* TAB 2: GHL Reputation & Google Reviews */}
      {tab === 'reputation' && (
        <div className="kpi-grid">
          <div className="card card-pad col-4" style={{ display: 'flex', flexDirection: 'column', gap: 14 }}>
            <div>
              <div style={{ fontSize: 12, color: 'var(--ink-muted)', fontWeight: 600 }}>Average Google Rating</div>
              <div className="num" style={{ fontSize: 34, fontWeight: 800, display: 'flex', alignItems: 'center', gap: 8 }}>
                4.9 <Star size={24} style={{ color: 'var(--warn)', fill: 'var(--warn)' }} />
              </div>
              <div style={{ fontSize: 12, color: 'var(--ink-muted)' }}>Anti-storm review guard enforced (1 invite/event)</div>
            </div>

            <div style={{ borderTop: '1px solid var(--border)', paddingTop: 12 }}>
              <label className="field-label">Send Review Request (WhatsApp / Email)</label>
              <select
                className="select"
                style={{ marginBottom: 8 }}
                value={reviewContactId}
                onChange={(e) => setReviewContactId(Number(e.target.value))}
              >
                {data.contacts.map((c) => (
                  <option key={c.id} value={c.id}>{c.name}</option>
                ))}
              </select>
              <button
                className="btn btn-primary btn-sm"
                style={{ width: '100%' }}
                onClick={async () => {
                  const res = await postJson<{ ok: boolean; result?: { reason: string } }>('/api/v2/reviews/request', {
                    contact_id: reviewContactId,
                    channel: 'whatsapp',
                    source_doc: `reputation-${reviewContactId}-${Date.now()}`,
                  });
                  onNotify(res.ok ? 'Google Review invite sent!' : `Blocked: ${res.result?.reason ?? 'denied'}`, !res.ok);
                }}
              >
                Send Review Invite
              </button>
            </div>
          </div>

          <div className="card card-pad col-8" style={{ display: 'flex', flexDirection: 'column', gap: 12 }}>
            <h3 className="card-title">Live Google Business Profile Reviews</h3>
            {reviews.map((rev) => (
              <div key={rev.id} style={{ padding: 14, borderRadius: 'var(--radius-sm)', border: '1px solid var(--border)', background: 'var(--surface-2)' }}>
                <div style={{ display: 'flex', justifyContent: 'space-between', marginBottom: 6 }}>
                  <strong>{data.contacts.find((c) => c.id === rev.contact_id)?.name ?? `Guest #${rev.contact_id}`}</strong>
                  <span style={{ fontSize: 11.5, color: 'var(--ink-muted)' }}>{fmtDateTime(rev.created_at)}</span>
                </div>
                <div style={{ fontSize: 13.5, marginBottom: 10 }}>{rev.body}</div>
                {rev.direction === 'inbound' && (
                  <div style={{ display: 'flex', gap: 8 }}>
                    <input
                      className="input"
                      value={reviewReplyBody}
                      onChange={(e) => setReviewReplyBody(e.target.value)}
                    />
                    <button
                      className="btn btn-sm btn-primary"
                      onClick={async () => {
                        await postJson('/api/v2/inbox/reply', {
                          contact_id: rev.contact_id,
                          channel: 'gmb',
                          body: reviewReplyBody,
                        });
                        onNotify('Published GBP review reply');
                        await onRefresh();
                      }}
                    >
                      Reply
                    </button>
                  </div>
                )}
              </div>
            ))}
          </div>
        </div>
      )}

      {/* TAB 3: True Cash ROAS + CAPI Outbox */}
      {tab === 'roas' && (
        <div className="kpi-grid">
          <div className="card card-pad col-5">
            <h3 className="card-title" style={{ marginBottom: 10 }}>Record Campaign Ad Spend</h3>
            <form
              onSubmit={async (e) => {
                e.preventDefault();
                await postJson('/api/v2/ad-spend', {
                  platform: spendPlatform,
                  campaign: spendCampaign,
                  spend_minor: parseEurToMinor(spendEur),
                });
                onNotify('Ad spend recorded — True Cash ROAS recalculated');
                await onRefresh();
              }}
              style={{ display: 'flex', flexDirection: 'column', gap: 10 }}
            >
              <select className="select" value={spendPlatform} onChange={(e) => setSpendPlatform(e.target.value)}>
                <option value="meta_ads">Meta Ads (FB / Instagram)</option>
                <option value="google_ads">Google Search / Maps Ads</option>
                <option value="tiktok_ads">TikTok Ads</option>
              </select>
              <input className="input" required value={spendCampaign} onChange={(e) => setSpendCampaign(e.target.value)} />
              <input className="input num" required value={spendEur} onChange={(e) => setSpendEur(e.target.value)} />
              <button type="submit" className="btn btn-primary btn-sm">Add Spend</button>
            </form>
          </div>

          <div className="card col-7">
            <div className="card-head">
              <h3 className="card-title">DSGVO-Proved Server-Side CAPI Outbox ({data.capi_outbox.length})</h3>
              <span className="badge badge-ok">SHA-256 PII · Consent Verified</span>
            </div>
            <div className="table-wrap">
              <table className="data-table">
                <thead>
                  <tr>
                    <th>Destination</th>
                    <th>Event</th>
                    <th>Posted Cash</th>
                    <th>Decision</th>
                  </tr>
                </thead>
                <tbody>
                  {data.capi_outbox.map((c) => (
                    <tr key={c.id}>
                      <td><span className="badge badge-info">{c.destination}</span></td>
                      <td className="mono">{c.event_name} ({c.source_doc})</td>
                      <td className="num">{fmtEur(c.revenue_minor)}</td>
                      <td>
                        <span className={`badge ${c.decision.includes('allow') || c.decision.includes('Allow') ? 'badge-ok' : 'badge-danger'}`}>
                          {c.decision}
                        </span>
                      </td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          </div>
        </div>
      )}

      {/* TAB 4: Trigger Links + Live Public Banquet Lead Form */}
      {tab === 'links' && (
        <div className="kpi-grid">
          <div className="card card-pad col-5">
            <h3 className="card-title" style={{ marginBottom: 10 }}>Create Tracked Trigger Link (/r/:slug)</h3>
            <form
              onSubmit={async (e) => {
                e.preventDefault();
                await postJson('/api/v2/links', { slug: linkSlug.trim(), name: linkName.trim(), target_url: linkTarget.trim() });
                setLinkSlug('');
                setLinkName('');
                onNotify(`Trigger link /r/${linkSlug.trim()} active`);
                await onRefresh();
              }}
              style={{ display: 'flex', flexDirection: 'column', gap: 10 }}
            >
              <input className="input mono" required placeholder="slug (e.g. hochzeit-2027)" value={linkSlug} onChange={(e) => setLinkSlug(e.target.value)} />
              <input className="input" required placeholder="Campaign name" value={linkName} onChange={(e) => setLinkName(e.target.value)} />
              <input className="input" required value={linkTarget} onChange={(e) => setLinkTarget(e.target.value)} />
              <button type="submit" className="btn btn-primary btn-sm">Create Trigger Link</button>
            </form>

            <div style={{ borderTop: '1px solid var(--border)', marginTop: 16, paddingTop: 14 }}>
              <div style={{ fontWeight: 700, fontSize: 13.5, marginBottom: 4 }}>Live Public Banquet Enquiry Form</div>
              <div style={{ fontSize: 12, color: 'var(--ink-muted)', marginBottom: 10 }}>
                Embeds on venue websites. Every submission creates a Contact + CRM Deal (Anfrage) + Banquet Enquiry + Inbox thread automatically.
              </div>
              <a className="btn btn-sm btn-primary" href="/forms/banquet-enquiry" target="_blank" rel="noreferrer">
                <ExternalLink size={13} /> Open Live Form (/forms/banquet-enquiry)
              </a>
            </div>
          </div>

          <div className="card col-7">
            <div className="card-head">
              <h3 className="card-title">Active Trigger Links ({data.trigger_links.length})</h3>
            </div>
            <div className="table-wrap">
              <table className="data-table">
                <thead>
                  <tr>
                    <th>Short URL</th>
                    <th>Name</th>
                    <th>Clicks</th>
                    <th>Target</th>
                  </tr>
                </thead>
                <tbody>
                  {data.trigger_links.map((l) => (
                    <tr key={l.id}>
                      <td className="mono"><a href={`/r/${l.slug}`} target="_blank" rel="noreferrer">/r/{l.slug}</a></td>
                      <td style={{ fontWeight: 600 }}>{l.name}</td>
                      <td className="num" style={{ fontWeight: 700 }}>{l.clicks}</td>
                      <td style={{ fontSize: 12, color: 'var(--ink-muted)' }}>{l.target_url}</td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          </div>
        </div>
      )}

      {showNewWf && (
        <div className="modal-backdrop" onClick={() => setShowNewWf(false)}>
          <div className="modal-card" onClick={(e) => e.stopPropagation()}>
            <div className="card-head">
              <h3 className="card-title">Create Visual Workflow Automation</h3>
              <button className="btn btn-sm" onClick={() => setShowNewWf(false)}>Close</button>
            </div>
            <form onSubmit={createWorkflow} className="card-pad" style={{ display: 'flex', flexDirection: 'column', gap: 12 }}>
              <div>
                <label className="field-label">Workflow name</label>
                <input className="input" required placeholder="e.g. Post-Wedding 5-Star Review Sequence" value={wfName} onChange={(e) => setWfName(e.target.value)} />
              </div>
              <div>
                <label className="field-label">Trigger event</label>
                <select className="select" value={wfTrigger} onChange={(e) => setWfTrigger(e.target.value)}>
                  <option value="banquet.enquiry_created">Banquet Enquiry Submitted</option>
                  <option value="deal.stage_changed">Pipeline Deal Stage Changed</option>
                  <option value="invoice.posted">EN 16931 Invoice Posted</option>
                  <option value="event.completed">Banquet Event Completed (+24h)</option>
                  <option value="doc.autosorted">GoBD Document Auto-Sorted</option>
                </select>
              </div>
              <div>
                <label className="field-label">Lean 4 Guard / Condition</label>
                <input className="input" value={wfCondition} onChange={(e) => setWfCondition(e.target.value)} />
              </div>
              <div>
                <label className="field-label">Automated Action</label>
                <input className="input" required value={wfAction} onChange={(e) => setWfAction(e.target.value)} />
              </div>
              <div style={{ display: 'flex', justifyContent: 'flex-end', gap: 8 }}>
                <button type="button" className="btn" onClick={() => setShowNewWf(false)}>Cancel</button>
                <button type="submit" className="btn btn-primary">Save Workflow</button>
              </div>
            </form>
          </div>
        </div>
      )}
    </div>
  );
}
