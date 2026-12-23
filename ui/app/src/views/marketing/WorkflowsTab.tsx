import { useEffect, useState } from 'react';
import { ArrowRight, Pencil, Play, Plus, ShieldCheck, Trash2 } from 'lucide-react';
import type { BootstrapPayload, WorkflowRule } from '../../types';
import { postJson } from '../../api';
import { humanizeEnum } from '../../humanize';
import { useEscapeKey } from '../../hooks/useEscapeKey';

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
  { kind: 'guard', label: 'DSGVO / Do-Not-Disturb Guard' },
  { kind: 'wait', label: 'Wait Delay (e.g. 2h)' },
  { kind: 'branch', label: 'If / Else Condition' },
  { kind: 'whatsapp', label: 'Send WhatsApp Message' },
  { kind: 'email', label: 'Send Email' },
  { kind: 'tag', label: 'Add Contact Tag' },
  { kind: 'stage', label: 'Move Pipeline Stage' },
  { kind: 'task', label: 'Create Checklist Task' },
  { kind: 'webhook', label: 'Fire Signed Webhook' },
];

export function WorkflowsTab({ data, onRefresh, onNotify }: Props) {
  const isHospitality = Boolean(
    data.modules?.allowed_routes?.includes('banquet') || data.modules?.allowed_routes?.includes('pos')
  );
  const [runTrace, setRunTrace] = useState<{ ruleName: string; outcome: string; trace: string[] } | null>(null);
  const [testContactId, setTestContactId] = useState<number>(data.contacts[0]?.id ?? 0);
  useEffect(() => {
    if (data.contacts.length > 0 && !data.contacts.some((c) => c.id === testContactId)) {
      setTestContactId(data.contacts[0].id);
    }
  }, [data.contacts, testContactId]);

  const [showWfModal, setShowWfModal] = useState(false);
  useEscapeKey(showWfModal, () => setShowWfModal(false));
  const [editingRuleId, setEditingRuleId] = useState<number | null>(null);
  const [wfName, setWfName] = useState('');
  const [wfDesc, setWfDesc] = useState('');
  const [wfTrigger, setWfTrigger] = useState(isHospitality ? 'banquet_enquiry' : 'contact_enquiry');
  const [wfCondition, setWfCondition] = useState('DSGVO Opt-In & Not Global DND');
  const [wfSteps, setWfSteps] = useState<WfStep[]>([
    { kind: 'guard', label: 'Verify DSGVO Consent + Not DND' },
    { kind: 'email', label: 'Send instant welcome confirmation' },
    { kind: 'wait', label: 'Wait 24h if no reply' },
    { kind: 'task', label: isHospitality ? 'Create Banquet Manager follow-up call' : 'Create Coordinator follow-up task' },
  ]);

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
    setWfTrigger(isHospitality ? 'banquet_enquiry' : 'contact_enquiry');
    setWfCondition('DSGVO Opt-In & Not Global DND');
    setWfSteps([
      { kind: 'guard', label: 'Verify DSGVO Consent + Not DND' },
      { kind: 'email', label: 'Send instant welcome confirmation' },
      { kind: 'task', label: isHospitality ? 'Assign event manager follow-up' : 'Assign coordinator follow-up' },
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
    setWfSteps(parsed.length > 0 ? parsed : [{ kind: 'task', label: rule.description }]);
    setShowWfModal(true);
  };

  const runWorkflow = async (rule: WorkflowRule) => {
    try {
      const res = await postJson<{ run: { outcome: string; trace: string[] } }>(`/api/v2/workflows/${rule.id}/run`, {
        contact_id: testContactId,
      });
      setRunTrace({ ruleName: rule.name, outcome: res.run.outcome, trace: res.run.trace });
      onNotify(`Workflow '${rule.name}' ran: ${humanizeEnum(res.run.outcome)}`);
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

  return (
    <div style={{ display: 'flex', flexDirection: 'column', gap: 16 }}>
      <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', flexWrap: 'wrap', gap: 10 }}>
        <div style={{ display: 'flex', alignItems: 'center', gap: 8, flexWrap: 'wrap' }}>
          <span className="badge badge-ok">
            <ShieldCheck size={12} /> Event-Driven Auto-Trigger Live
          </span>
          <span style={{ fontSize: 12.5, color: 'var(--ink-muted)' }}>Test contact:</span>
          <select
            className="select"
            aria-label="Test contact for workflow run"
            style={{ width: 210, minHeight: 32, padding: '4px 8px' }}
            value={testContactId}
            onChange={(e) => setTestContactId(Number(e.target.value))}
          >
            {data.contacts.map((c) => (
              <option key={c.id} value={c.id}>
                {c.name} {c.global_dnd ? '(DND Locked)' : '(Not DND — opt-in checked on send)'}
              </option>
            ))}
          </select>
        </div>
        <button type="button" className="btn btn-primary btn-sm" onClick={openNewWf}>
          <Plus size={14} /> Build Multi-Step Flow
        </button>
      </div>

      {runTrace && (
        <div className="card card-pad" style={{ borderColor: 'var(--brand)', background: 'var(--surface-2)' }}>
          <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', marginBottom: 8 }}>
            <strong>Execution Trace · {runTrace.ruleName}</strong>
            <span className={`badge ${runTrace.outcome === 'executed' ? 'badge-ok' : 'badge-danger'}`}>
              {humanizeEnum(runTrace.outcome)}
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
                  <button type="button" className="btn btn-sm" onClick={() => openEditWf(rule)}>
                    <Pencil size={12} /> Edit Steps ({steps.length})
                  </button>
                  <button type="button" className="btn btn-sm" onClick={() => void runWorkflow(rule)}>
                    <Play size={12} /> Test Run
                  </button>
                  <button type="button"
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
                  Trigger: <span>{humanizeEnum(rule.trigger_event)}</span>
                </div>
                <ArrowRight size={14} className="rtl-flip" style={{ color: 'var(--ink-muted)' }} />
                <div style={{ padding: '7px 11px', borderRadius: 'var(--radius-sm)', background: 'var(--ok-soft)', border: '1px solid var(--ok)', fontSize: 12, fontWeight: 600 }}>
                  <ShieldCheck size={12} style={{ marginInlineEnd: 4, verticalAlign: 'middle' }} />
                  {rule.condition_summary || 'DSGVO + DND'}
                </div>
                {steps.map((st, idx) => (
                  <div key={idx} style={{ display: 'inline-flex', alignItems: 'center', gap: 8 }}>
                    <ArrowRight size={14} className="rtl-flip" style={{ color: 'var(--ink-muted)' }} />
                    <div style={{ padding: '7px 11px', borderRadius: 'var(--radius-sm)', background: 'var(--surface-2)', border: '1px solid var(--border-strong)', fontSize: 12, fontWeight: 600 }}>
                      <span style={{ fontSize: 10.5, color: 'var(--brand)', marginInlineEnd: 5 }}>
                        [{NODE_KINDS.find((nk) => nk.kind === st.kind)?.label ?? humanizeEnum(st.kind)}]
                      </span>
                      {st.label}
                    </div>
                  </div>
                ))}
              </div>
            </div>
          );
        })}
      </div>

      {showWfModal && (
        <div className="modal-backdrop" role="dialog" aria-modal="true" aria-label={editingRuleId ? `Edit Multi-Step Workflow ${wfName}` : 'Build Multi-Step Workflow Automation'}>
          <button type="button" className="modal-scrim" aria-label="Close dialog" onClick={() => setShowWfModal(false)} tabIndex={-1} />
          <div className="modal-card" style={{ maxWidth: 680 }}>
            <div className="card-head">
              <h3 className="card-title">
                {editingRuleId ? `Edit Multi-Step Workflow: ${wfName}` : 'Build Multi-Step Workflow Automation'}
              </h3>
              <button type="button" className="btn btn-sm" onClick={() => setShowWfModal(false)}>Close</button>
            </div>
            <form onSubmit={saveWorkflow} className="card-pad" style={{ display: 'flex', flexDirection: 'column', gap: 12 }}>
              <div style={{ display: 'grid', gridTemplateColumns: '1.4fr 1fr', gap: 10 }}>
                <div>
                  <label className="field-label">Workflow name</label>
                  <input className="input" aria-label="Workflow name" required disabled={editingRuleId !== null} value={wfName} onChange={(e) => setWfName(e.target.value)} />
                </div>
                <div>
                  <label className="field-label">Auto-Trigger Event</label>
                  <select className="select" aria-label="Auto-trigger event" value={wfTrigger} onChange={(e) => setWfTrigger(e.target.value)}>
                    {(isHospitality || wfTrigger === 'banquet_enquiry') && (
                      <option value="banquet_enquiry">Banquet Enquiry (Public Form / Booking)</option>
                    )}
                    <option value="contact_enquiry">Contact Enquiry (New Contact / Public Form)</option>
                    <option value="stage_changed">Stage Changed (Pipeline Move)</option>
                    <option value="deal_won">Deal Won (Deal Converted)</option>
                    <option value="invoice_posted">Invoice Posted (EN 16931 Posted)</option>
                    <option value="contract_signed">Contract Signed (E-Sign Complete)</option>
                    <option value="document_ingested">Document Ingested (GoBD Upload)</option>
                  </select>
                </div>
              </div>
              <div style={{ display: 'grid', gridTemplateColumns: '1fr 1fr', gap: 10 }}>
                <div>
                  <label className="field-label">Description</label>
                  <input className="input" value={wfDesc} onChange={(e) => setWfDesc(e.target.value)} aria-label="Summary of what this flow automates" placeholder="Summary of what this flow automates" />
                </div>
                <div>
                  <label htmlFor="wf-condition" className="field-label">Safety Guard Condition</label>
                  <input id="wf-condition" className="input" value={wfCondition} onChange={(e) => setWfCondition(e.target.value)} />
                </div>
              </div>

              <div>
                <label className="field-label">Ordered Automation Steps ({wfSteps.length})</label>
                <div style={{ display: 'flex', flexDirection: 'column', gap: 6 }}>
                  {wfSteps.map((step, idx) => (
                    <div key={idx} style={{ display: 'grid', gridTemplateColumns: '140px 1fr 32px', gap: 6, alignItems: 'center' }}>
                      <select
                        className="select"
                        aria-label={`Step ${idx + 1} kind`}
                        value={step.kind}
                        onChange={(e) => {
                          const next = [...wfSteps];
                          next[idx] = { ...step, kind: e.target.value };
                          setWfSteps(next);
                        }}
                      >
                        {NODE_KINDS.map((nk) => (
                          <option key={nk.kind} value={nk.kind}>{nk.label}</option>
                        ))}
                      </select>
                      <input
                        className="input"
                        aria-label={`Step ${idx + 1} description`}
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
                        aria-label={`Remove automation step ${idx + 1}`}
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
