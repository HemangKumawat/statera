import { useState } from 'react';
import {
  ArrowRight,
  ExternalLink,
  FileInput,
  GitBranch,
  Link2,
  Mail,
  Pencil,
  Play,
  Plus,
  Send,
  ShieldCheck,
  Star,
  Trash2,
  TrendingUp,
} from 'lucide-react';
import type { BootstrapPayload, WorkflowRule } from '../types';
import { fmtDateTime, fmtEur, parseEurToMinor, postJson } from '../api';

interface Props {
  data: BootstrapPayload;
  onRefresh: () => Promise<void>;
  onNotify: (msg: string, isError?: boolean) => void;
}

interface WfStep {
  kind: string;
  label: string;
}

const NODE_KINDS = [
  { kind: 'guard', label: 'Lean DSGVO / DND Guard' },
  { kind: 'wait', label: 'Wait Delay (e.g. 2h)' },
  { kind: 'branch', label: 'If / Else Condition' },
  { kind: 'whatsapp', label: 'Send WhatsApp Message' },
  { kind: 'email', label: 'Send Email' },
  { kind: 'tag', label: 'Add Contact Tag' },
  { kind: 'stage', label: 'Move Pipeline Stage' },
  { kind: 'task', label: 'Create Checklist Task' },
  { kind: 'webhook', label: 'Fire Signed Webhook' },
];

export function MarketingView({ data, onRefresh, onNotify }: Props) {
  const [tab, setTab] = useState<'workflows' | 'campaigns' | 'forms' | 'reputation' | 'roas' | 'links'>('workflows');
  const [runTrace, setRunTrace] = useState<{ ruleName: string; outcome: string; trace: string[] } | null>(null);
  const [testContactId, setTestContactId] = useState<number>(data.contacts[0]?.id ?? 1);

  // Multi-step workflow creator / editor modal
  const [showWfModal, setShowWfModal] = useState(false);
  const [editingRuleId, setEditingRuleId] = useState<number | null>(null);
  const [wfName, setWfName] = useState('');
  const [wfDesc, setWfDesc] = useState('');
  const [wfTrigger, setWfTrigger] = useState('banquet_enquiry');
  const [wfCondition, setWfCondition] = useState('DSGVO Opt-In & Not Global DND');
  const [wfSteps, setWfSteps] = useState<WfStep[]>([
    { kind: 'guard', label: 'Verify DSGVO Consent + Not DND (Lean 4)' },
    { kind: 'whatsapp', label: 'Send instant WhatsApp greeting + brochure' },
    { kind: 'wait', label: 'Wait 24h if no reply' },
    { kind: 'task', label: 'Create Banquet Manager follow-up call' },
  ]);

  // Broadcast Campaign form
  const [campName, setCampName] = useState('');
  const [campChannel, setCampChannel] = useState('email');
  const [campSegment, setCampSegment] = useState('all');
  const [campSubject, setCampSubject] = useState('Frühjahr-Menü & freie Hochzeitstermine 2027');
  const [campBody, setCampBody] = useState('Liebe Gäste, entdecken Sie unsere neuen Bankett-Pakete direkt am Tegeler See...');

  // Custom Form Builder
  const [formSlug, setFormSlug] = useState('corporate-catering');
  const [formTitle, setFormTitle] = useState('Firmen-Catering & Tagungsanfrage');
  const [formDesc, setFormDesc] = useState('Individuelle Anfrage für Tagungen, Workshops und Firmenfeiern.');
  const [formFields, setFormFields] = useState<string[]>([
    'Firma / Organisation',
    'Teilnehmerzahl',
    'Wunschdatum',
    'Technik & Verpflegung',
  ]);
  const [newFieldLabel, setNewFieldLabel] = useState('');

  const [linkSlug, setLinkSlug] = useState('');
  const [linkName, setLinkName] = useState('');
  const [linkTarget, setLinkTarget] = useState('https://tegeler-seeterrassen.de/hochzeit');

  const [spendPlatform, setSpendPlatform] = useState('meta_ads');
  const [spendCampaign, setSpendCampaign] = useState('Tegeler Hochzeiten 2027');
  const [spendEur, setSpendEur] = useState('350.00');

  const [reviewContactId, setReviewContactId] = useState<number>(data.contacts[0]?.id ?? 1);
  const [reviewReplyBody, setReviewReplyBody] = useState('Herzlichen Dank für Ihre wunderbare 5-Sterne-Bewertung! Wir freuen uns schon auf Ihren nächsten Besuch.');

  const reviews = data.inbox_messages.filter((m) => m.channel.toLowerCase() === 'gmb');

  const parseSteps = (json: string): WfStep[] => {
    try {
      const parsed = JSON.parse(json) as WfStep[];
      return Array.isArray(parsed) ? parsed : [];
    } catch {
      return [];
    }
  };

  const openNewWf = () => {
    setEditingRuleId(null);
    setWfName('');
    setWfDesc('');
    setWfTrigger('banquet_enquiry');
    setWfCondition('DSGVO Opt-In & Not Global DND');
    setWfSteps([
      { kind: 'guard', label: 'Verify DSGVO Consent + Not DND (Lean 4)' },
      { kind: 'whatsapp', label: 'Send instant WhatsApp greeting' },
      { kind: 'task', label: 'Assign banquet manager follow-up' },
    ]);
    setShowWfModal(true);
  };

  const openEditWf = (rule: WorkflowRule) => {
    setEditingRuleId(rule.id);
    setWfName(rule.name);
    setWfDesc(rule.description);
    setWfTrigger(rule.trigger_event);
    setWfCondition(rule.condition_summary);
    const parsed = parseSteps(rule.steps_json);
    setWfSteps(parsed.length > 0 ? parsed : [{ kind: 'action', label: rule.description }]);
    setShowWfModal(true);
  };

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

  const saveWorkflow = async (e: React.FormEvent) => {
    e.preventDefault();
    try {
      if (editingRuleId) {
        await postJson(`/api/v2/workflows/${editingRuleId}/steps`, {
          description: wfDesc.trim() || `${wfSteps.length} automated steps`,
          trigger_event: wfTrigger,
          condition_summary: wfCondition,
          steps_json: JSON.stringify(wfSteps),
        });
        onNotify(`Updated ${wfSteps.length}-step workflow '${wfName}'`);
      } else {
        await postJson('/api/v2/workflows', {
          name: wfName.trim(),
          description: wfDesc.trim() || `${wfSteps.length} automated steps`,
          trigger_event: wfTrigger,
          condition_summary: wfCondition,
          steps_json: JSON.stringify(wfSteps),
        });
        onNotify(`Created ${wfSteps.length}-step workflow '${wfName.trim()}'`);
      }
      setShowWfModal(false);
      await onRefresh();
    } catch (err) {
      onNotify(String(err), true);
    }
  };

  const handleSendCampaign = async (e: React.FormEvent) => {
    e.preventDefault();
    try {
      const res = await postJson<{ campaign?: { sent_count: number; blocked_dnd_count: number } }>('/api/v2/campaigns', {
        name: campName.trim(),
        channel: campChannel,
        segment: campSegment,
        subject: campSubject.trim(),
        body: campBody.trim(),
      });
      setCampName('');
      onNotify(
        `Campaign queued in safe_outbox: ${res.campaign?.sent_count ?? 0} allowed, ${res.campaign?.blocked_dnd_count ?? 0} blocked by Lean 4 DND/DSGVO`
      );
      await onRefresh();
    } catch (err) {
      onNotify(String(err), true);
    }
  };

  const handleSaveForm = async (e: React.FormEvent) => {
    e.preventDefault();
    try {
      const cleanSlug = formSlug.trim().toLowerCase().replace(/[^a-z0-9-]/g, '-');
      await postJson('/api/v2/forms', {
        slug: cleanSlug,
        title: formTitle.trim(),
        description: formDesc.trim(),
        fields_json: JSON.stringify(formFields.map((label) => ({ label, type: 'text', required: true }))),
      });
      onNotify(`Hosted form live at /forms/${cleanSlug}`);
      await onRefresh();
    } catch (err) {
      onNotify(String(err), true);
    }
  };

  return (
    <div>
      <div className="tabs" style={{ flexWrap: 'wrap' }}>
        <button className={`tab-btn ${tab === 'workflows' ? 'active' : ''}`} onClick={() => setTab('workflows')}>
          <GitBranch size={14} /> Workflows ({data.workflow_rules.length})
        </button>
        <button className={`tab-btn ${tab === 'campaigns' ? 'active' : ''}`} onClick={() => setTab('campaigns')}>
          <Mail size={14} /> Broadcast Campaigns ({(data.campaigns ?? []).length})
        </button>
        <button className={`tab-btn ${tab === 'forms' ? 'active' : ''}`} onClick={() => setTab('forms')}>
          <FileInput size={14} /> Form Builder &amp; /book ({(data.custom_forms ?? []).length})
        </button>
        <button className={`tab-btn ${tab === 'reputation' ? 'active' : ''}`} onClick={() => setTab('reputation')}>
          <Star size={14} /> Reviews ({reviews.length})
        </button>
        <button className={`tab-btn ${tab === 'roas' ? 'active' : ''}`} onClick={() => setTab('roas')}>
          <TrendingUp size={14} /> Cash ROAS &amp; CAPI
        </button>
        <button className={`tab-btn ${tab === 'links' ? 'active' : ''}`} onClick={() => setTab('links')}>
          <Link2 size={14} /> Trigger Links ({data.trigger_links.length})
        </button>
      </div>

      {/* TAB 1: Multi-Step Visual Workflow Builder + Event-Driven Auto-Trigger */}
      {tab === 'workflows' && (
        <div style={{ display: 'flex', flexDirection: 'column', gap: 16 }}>
          <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', flexWrap: 'wrap', gap: 10 }}>
            <div style={{ display: 'flex', alignItems: 'center', gap: 8, flexWrap: 'wrap' }}>
              <span className="badge badge-ok">
                <ShieldCheck size={12} /> Event-Driven Auto-Trigger Live
              </span>
              <span style={{ fontSize: 12.5, color: 'var(--ink-muted)' }}>Test contact:</span>
              <select
                className="select"
                style={{ width: 210, minHeight: 32, padding: '4px 8px' }}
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
            <button className="btn btn-primary btn-sm" onClick={openNewWf}>
              <Plus size={14} /> Build Multi-Step Flow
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
                      <div style={{ display: 'flex', alignItems: 'center', gap: 8, flexWrap: 'wrap' }}>
                        <strong style={{ fontSize: 15 }}>{rule.name}</strong>
                        <span className={`badge ${rule.active ? 'badge-ok' : 'badge-neutral'}`}>
                          {rule.active ? 'Active' : 'Paused'}
                        </span>
                        <span className="badge badge-neutral num">{rule.run_count} runs</span>
                      </div>
                      <div style={{ fontSize: 12.5, color: 'var(--ink-muted)', marginTop: 2 }}>{rule.description}</div>
                    </div>
                    <div style={{ display: 'flex', gap: 6 }}>
                      <button className="btn btn-sm" onClick={() => openEditWf(rule)}>
                        <Pencil size={12} /> Edit Steps ({steps.length})
                      </button>
                      <button className="btn btn-sm" onClick={() => void runWorkflow(rule)}>
                        <Play size={12} /> Test Run
                      </button>
                      <button
                        className="btn btn-sm"
                        onClick={async () => {
                          try {
                            await postJson(`/api/v2/workflows/${rule.id}/toggle`);
                            onNotify(`Workflow '${rule.name}' ${rule.active ? 'paused' : 'activated'}`);
                            await onRefresh();
                          } catch (err) {
                            onNotify(String(err), true);
                          }
                        }}
                      >
                        {rule.active ? 'Pause' : 'Activate'}
                      </button>
                    </div>
                  </div>

                  <div style={{ display: 'flex', alignItems: 'center', gap: 8, flexWrap: 'wrap' }}>
                    <div style={{ padding: '7px 11px', borderRadius: 'var(--radius-sm)', background: 'var(--info-soft)', border: '1px solid var(--info)', fontSize: 12, fontWeight: 600 }}>
                      Trigger: <span className="mono">{rule.trigger_event}</span>
                    </div>
                    <ArrowRight size={14} style={{ color: 'var(--ink-muted)' }} />
                    <div style={{ padding: '7px 11px', borderRadius: 'var(--radius-sm)', background: 'var(--ok-soft)', border: '1px solid var(--ok)', fontSize: 12, fontWeight: 600 }}>
                      <ShieldCheck size={12} style={{ marginRight: 4, verticalAlign: 'middle' }} />
                      {rule.condition_summary || 'DSGVO + DND'}
                    </div>
                    {steps.map((st, idx) => (
                      <div key={idx} style={{ display: 'inline-flex', alignItems: 'center', gap: 8 }}>
                        <ArrowRight size={14} style={{ color: 'var(--ink-muted)' }} />
                        <div style={{ padding: '7px 11px', borderRadius: 'var(--radius-sm)', background: 'var(--surface-2)', border: '1px solid var(--border-strong)', fontSize: 12, fontWeight: 600 }}>
                          <span className="mono" style={{ fontSize: 10.5, color: 'var(--brand)', marginRight: 5 }}>[{st.kind}]</span>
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

      {/* TAB 2: Broadcast Email & WhatsApp Campaigns (Lean DSGVO/DND Filtered + Safe Outbox) */}
      {tab === 'campaigns' && (
        <div className="kpi-grid">
          <div className="card card-pad col-5">
            <h3 className="card-title" style={{ marginBottom: 4 }}>New Email / WhatsApp Broadcast</h3>
            <div style={{ fontSize: 12, color: 'var(--ink-muted)', marginBottom: 12 }}>
              Every recipient passes Lean 4 `canSendCampaign` (DND-locked contacts are automatically blocked &amp; audited). Transport mode: <strong className="mono">{data.transports?.mode ?? 'safe_outbox'}</strong>.
            </div>
            <form onSubmit={handleSendCampaign} style={{ display: 'flex', flexDirection: 'column', gap: 10 }}>
              <input className="input" required placeholder="Campaign name (e.g. Frühjahr-Newsletter)" value={campName} onChange={(e) => setCampName(e.target.value)} />
              <div style={{ display: 'grid', gridTemplateColumns: '1fr 1fr', gap: 8 }}>
                <select className="select" value={campChannel} onChange={(e) => setCampChannel(e.target.value)}>
                  <option value="email">Email Newsletter</option>
                  <option value="whatsapp">WhatsApp Broadcast</option>
                </select>
                <select className="select" value={campSegment} onChange={(e) => setCampSegment(e.target.value)}>
                  <option value="all">All Eligible Contacts</option>
                  <option value="Hochzeit">Hochzeit Segment</option>
                  <option value="Firmenfeier">Firmenfeier Segment</option>
                </select>
              </div>
              <input className="input" required placeholder="Subject" value={campSubject} onChange={(e) => setCampSubject(e.target.value)} />
              <textarea className="textarea" rows={4} required value={campBody} onChange={(e) => setCampBody(e.target.value)} />
              <button type="submit" className="btn btn-primary">
                <Send size={14} /> Run DSGVO Gate &amp; Queue Broadcast
              </button>
            </form>
          </div>

          <div className="card col-7">
            <div className="card-head">
              <h3 className="card-title">Sent / Queued Campaigns ({(data.campaigns ?? []).length})</h3>
            </div>
            <div className="table-wrap">
              <table className="data-table">
                <thead>
                  <tr>
                    <th>Campaign</th>
                    <th>Channel</th>
                    <th>Allowed (Queued)</th>
                    <th>DND Blocked</th>
                    <th>Status</th>
                  </tr>
                </thead>
                <tbody>
                  {(data.campaigns ?? []).map((c) => (
                    <tr key={c.id}>
                      <td>
                        <div style={{ fontWeight: 700 }}>{c.name}</div>
                        <div style={{ fontSize: 12, color: 'var(--ink-muted)' }}>{c.subject}</div>
                      </td>
                      <td><span className="badge badge-info">{c.channel}</span></td>
                      <td className="num" style={{ fontWeight: 700, color: 'var(--ok)' }}>{c.sent_count}</td>
                      <td className="num" style={{ fontWeight: 700, color: c.blocked_dnd_count > 0 ? 'var(--danger)' : 'var(--ink-muted)' }}>
                        {c.blocked_dnd_count}
                      </td>
                      <td><span className="badge badge-ok">{c.status}</span></td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          </div>
        </div>
      )}

      {/* TAB 3: Custom Hosted Forms Builder + Public /book Slot Picker */}
      {tab === 'forms' && (
        <div className="kpi-grid">
          <div className="card card-pad col-5">
            <h3 className="card-title" style={{ marginBottom: 10 }}>Build Custom Hosted Form (/forms/:slug)</h3>
            <form onSubmit={handleSaveForm} style={{ display: 'flex', flexDirection: 'column', gap: 10 }}>
              <div style={{ display: 'grid', gridTemplateColumns: '1fr 1.5fr', gap: 8 }}>
                <div>
                  <label className="field-label">URL Slug</label>
                  <input className="input mono" required value={formSlug} onChange={(e) => setFormSlug(e.target.value)} />
                </div>
                <div>
                  <label className="field-label">Form Title</label>
                  <input className="input" required value={formTitle} onChange={(e) => setFormTitle(e.target.value)} />
                </div>
              </div>
              <input className="input" value={formDesc} onChange={(e) => setFormDesc(e.target.value)} placeholder="Subtitle / description" />
              <div>
                <label className="field-label">Custom Fields ({formFields.length})</label>
                <div style={{ display: 'flex', flexDirection: 'column', gap: 6, marginBottom: 8 }}>
                  {formFields.map((f, idx) => (
                    <div key={idx} style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', padding: '6px 10px', border: '1px solid var(--border)', borderRadius: 'var(--radius-sm)', fontSize: 12.5 }}>
                      <span>{f}</span>
                      <button type="button" className="btn btn-sm" onClick={() => setFormFields(formFields.filter((_, i) => i !== idx))}>
                        <Trash2 size={11} />
                      </button>
                    </div>
                  ))}
                </div>
                <div style={{ display: 'flex', gap: 6 }}>
                  <input className="input" placeholder="Add field label..." value={newFieldLabel} onChange={(e) => setNewFieldLabel(e.target.value)} />
                  <button
                    type="button"
                    className="btn btn-sm"
                    onClick={() => {
                      if (newFieldLabel.trim()) {
                        setFormFields([...formFields, newFieldLabel.trim()]);
                        setNewFieldLabel('');
                      }
                    }}
                  >
                    <Plus size={12} /> Add
                  </button>
                </div>
              </div>
              <button type="submit" className="btn btn-primary btn-sm">Publish Hosted Form</button>
            </form>
          </div>

          <div className="card col-7">
            <div className="card-head">
              <h3 className="card-title">Live Public Forms &amp; Self-Service Booking</h3>
              <a className="btn btn-sm btn-primary" href="/book" target="_blank" rel="noreferrer">
                <ExternalLink size={12} /> Open /book Slot Picker
              </a>
            </div>
            <div className="table-wrap">
              <table className="data-table">
                <thead>
                  <tr>
                    <th>Hosted Route</th>
                    <th>Title</th>
                    <th>Submissions</th>
                    <th>Open</th>
                  </tr>
                </thead>
                <tbody>
                  {(data.custom_forms ?? []).map((f) => (
                    <tr key={f.id}>
                      <td className="mono" style={{ fontWeight: 700 }}>/forms/{f.slug}</td>
                      <td>
                        <div style={{ fontWeight: 600 }}>{f.title}</div>
                        <div style={{ fontSize: 12, color: 'var(--ink-muted)' }}>{f.description}</div>
                      </td>
                      <td className="num"><span className="badge badge-ok">{f.submissions_count}</span></td>
                      <td>
                        <a className="btn btn-sm" href={`/forms/${f.slug}`} target="_blank" rel="noreferrer">
                          <ExternalLink size={12} /> Open Live
                        </a>
                      </td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          </div>
        </div>
      )}

      {/* TAB 4: Reputation & Google Reviews */}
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
              <label className="field-label">Send Review Request</label>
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
                  try {
                    const res = await postJson<{ ok: boolean; result?: { reason: string } }>('/api/v2/reviews/request', {
                      contact_id: reviewContactId,
                      channel: 'whatsapp',
                      source_doc: `reputation-${reviewContactId}-${Date.now()}`,
                    });
                    onNotify(res.ok ? 'Google Review invite sent!' : `Blocked: ${res.result?.reason ?? 'denied'}`, !res.ok);
                  } catch (err) {
                    onNotify(String(err), true);
                  }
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
                    <input className="input" value={reviewReplyBody} onChange={(e) => setReviewReplyBody(e.target.value)} />
                    <button
                      className="btn btn-sm btn-primary"
                      onClick={async () => {
                        try {
                          await postJson('/api/v2/inbox/reply', {
                            contact_id: rev.contact_id,
                            channel: 'gmb',
                            body: reviewReplyBody,
                          });
                          onNotify('Published GBP review reply');
                          await onRefresh();
                        } catch (err) {
                          onNotify(String(err), true);
                        }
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

      {/* TAB 5: True Cash ROAS & CAPI */}
      {tab === 'roas' && (
        <div className="kpi-grid">
          <div className="card card-pad col-5">
            <h3 className="card-title" style={{ marginBottom: 10 }}>Record Campaign Ad Spend</h3>
            <form
              onSubmit={async (e) => {
                e.preventDefault();
                try {
                  await postJson('/api/v2/ad-spend', {
                    platform: spendPlatform,
                    campaign: spendCampaign,
                    spend_minor: parseEurToMinor(spendEur),
                  });
                  onNotify('Ad spend recorded — True Cash ROAS recalculated');
                  await onRefresh();
                } catch (err) {
                  onNotify(String(err), true);
                }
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

      {/* TAB 6: Trigger Links */}
      {tab === 'links' && (
        <div className="kpi-grid">
          <div className="card card-pad col-5">
            <h3 className="card-title" style={{ marginBottom: 10 }}>Create Tracked Trigger Link (/r/:slug)</h3>
            <form
              onSubmit={async (e) => {
                e.preventDefault();
                try {
                  await postJson('/api/v2/links', { slug: linkSlug.trim(), name: linkName.trim(), target_url: linkTarget.trim() });
                  setLinkSlug('');
                  setLinkName('');
                  onNotify(`Trigger link /r/${linkSlug.trim()} active`);
                  await onRefresh();
                } catch (err) {
                  onNotify(String(err), true);
                }
              }}
              style={{ display: 'flex', flexDirection: 'column', gap: 10 }}
            >
              <input className="input mono" required placeholder="slug (e.g. hochzeit-2027)" value={linkSlug} onChange={(e) => setLinkSlug(e.target.value)} />
              <input className="input" required placeholder="Campaign name" value={linkName} onChange={(e) => setLinkName(e.target.value)} />
              <input className="input" required value={linkTarget} onChange={(e) => setLinkTarget(e.target.value)} />
              <button type="submit" className="btn btn-primary btn-sm">Create Trigger Link</button>
            </form>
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

      {/* Multi-Step Visual Workflow Editor Modal */}
      {showWfModal && (
        <div className="modal-backdrop" onClick={() => setShowWfModal(false)}>
          <div className="modal-card" style={{ maxWidth: 680 }} onClick={(e) => e.stopPropagation()}>
            <div className="card-head">
              <h3 className="card-title">
                {editingRuleId ? `Edit Multi-Step Workflow: ${wfName}` : 'Build Multi-Step Workflow Automation'}
              </h3>
              <button className="btn btn-sm" onClick={() => setShowWfModal(false)}>Close</button>
            </div>
            <form onSubmit={saveWorkflow} className="card-pad" style={{ display: 'flex', flexDirection: 'column', gap: 12 }}>
              <div style={{ display: 'grid', gridTemplateColumns: '1.4fr 1fr', gap: 10 }}>
                <div>
                  <label className="field-label">Workflow name</label>
                  <input className="input" required disabled={editingRuleId !== null} value={wfName} onChange={(e) => setWfName(e.target.value)} />
                </div>
                <div>
                  <label className="field-label">Auto-Trigger Event</label>
                  <select className="select" value={wfTrigger} onChange={(e) => setWfTrigger(e.target.value)}>
                    <option value="banquet_enquiry">banquet_enquiry (Public Form / /book)</option>
                    <option value="stage_changed">stage_changed (Pipeline Move)</option>
                    <option value="deal_won">deal_won (Deal Converted)</option>
                    <option value="invoice_posted">invoice_posted (EN 16931 Posted)</option>
                    <option value="contract_signed">contract_signed (E-Sign Complete)</option>
                    <option value="document_ingested">document_ingested (GoBD Upload)</option>
                  </select>
                </div>
              </div>
              <div style={{ display: 'grid', gridTemplateColumns: '1fr 1fr', gap: 10 }}>
                <div>
                  <label className="field-label">Description</label>
                  <input className="input" value={wfDesc} onChange={(e) => setWfDesc(e.target.value)} placeholder="Summary of what this flow automates" />
                </div>
                <div>
                  <label className="field-label">Lean 4 Guard Condition</label>
                  <input className="input" value={wfCondition} onChange={(e) => setWfCondition(e.target.value)} />
                </div>
              </div>

              <div>
                <label className="field-label">Ordered Automation Steps ({wfSteps.length})</label>
                <div style={{ display: 'flex', flexDirection: 'column', gap: 6 }}>
                  {wfSteps.map((step, idx) => (
                    <div key={idx} style={{ display: 'grid', gridTemplateColumns: '140px 1fr 32px', gap: 6, alignItems: 'center' }}>
                      <select
                        className="select"
                        value={step.kind}
                        onChange={(e) => {
                          const next = [...wfSteps];
                          next[idx] = { ...step, kind: e.target.value };
                          setWfSteps(next);
                        }}
                      >
                        {NODE_KINDS.map((nk) => (
                          <option key={nk.kind} value={nk.kind}>{nk.kind}</option>
                        ))}
                      </select>
                      <input
                        className="input"
                        value={step.label}
                        onChange={(e) => {
                          const next = [...wfSteps];
                          next[idx] = { ...step, label: e.target.value };
                          setWfSteps(next);
                        }}
                      />
                      <button
                        type="button"
                        className="btn btn-sm"
                        disabled={wfSteps.length <= 1}
                        onClick={() => setWfSteps(wfSteps.filter((_, i) => i !== idx))}
                      >
                        <Trash2 size={12} />
                      </button>
                    </div>
                  ))}
                </div>
                <button
                  type="button"
                  className="btn btn-sm"
                  style={{ marginTop: 8 }}
                  onClick={() => setWfSteps([...wfSteps, { kind: 'whatsapp', label: 'Follow-up message' }])}
                >
                  <Plus size={12} /> Add Node Step
                </button>
              </div>

              <div style={{ display: 'flex', justifyContent: 'flex-end', gap: 8 }}>
                <button type="button" className="btn" onClick={() => setShowWfModal(false)}>Cancel</button>
                <button type="submit" className="btn btn-primary">Save Multi-Step Workflow</button>
              </div>
            </form>
          </div>
        </div>
      )}
    </div>
  );
}
