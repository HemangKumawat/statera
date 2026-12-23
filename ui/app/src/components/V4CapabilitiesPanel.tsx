import { useEffect, useState } from 'react';
import {
  Boxes,
  ExternalLink,
  FileBarChart2,
  GitBranch,
  Search,
  ShieldAlert,
  SlidersHorizontal,
} from 'lucide-react';
import type { BootstrapPayload } from '../types';
import { fmtEur, getJson, postJson } from '../api';
import { humanizeEnum } from '../humanize';

interface Props {
  data: BootstrapPayload;
  onNotify: (msg: string, isError?: boolean) => void;
}

interface ComplianceCard {
  rule_id: string;
  title: string;
  status: string;
  detail: string;
}

interface ReportLine {
  section: string;
  label: string;
  balance_minor: number;
}

interface AiKbHit {
  doc_id: number;
  source_url: string;
  title: string;
  snippet: string;
}

const PUBLIC_ROUTES: Array<{ label: string; href: string; badge: string; anyModules: string[] }> = [
  { label: 'Public Table & Hall Booking', href: '/book', badge: 'WCAG AA', anyModules: ['reservations-host'] },
  { label: '0%-Commission Direct Ordering', href: '/order', badge: '0% Fee', anyModules: ['delivery-aggregators'] },
  { label: 'Online Gift Voucher (Gutschein) Shop', href: '/gutschein', badge: 'PDF + QR', anyModules: ['hospitality-pos'] },
  { label: 'Event Enquiry Funnel', href: '/forms/banquet-enquiry', badge: 'UTM + CAPI', anyModules: ['banquet-events'] },
  { label: '< 4 KB LiveChat Widget JS', href: '/widget.js', badge: '< 4 KB', anyModules: ['support-desk', 'growth-automation'] },
];

export function V4CapabilitiesPanel({ data, onNotify }: Props) {
  const enabledIds = data.modules?.enabled_ids ?? [];
  const isHospitality = enabledIds.includes('hospitality-pos') || enabledIds.includes('banquet-events');
  const visiblePublicRoutes = PUBLIC_ROUTES.filter((r) => r.anyModules.some((m) => enabledIds.includes(m)));
  const hasCompliance = enabledIds.includes('compliance-estate');
  const hasGrowth = enabledIds.includes('growth-automation');
  const activeModules = (data.modules?.modules ?? []).filter((m) => m.enabled);
  const installedPacks = (data.modules?.cartridges ?? []).filter(
    (c) => c.installed && (!c.required_module || enabledIds.includes(c.required_module))
  );
  const [radar, setRadar] = useState<ComplianceCard[] | null>(null);
  const [reportKind, setReportKind] = useState<'bwa' | 'bilanz'>('bwa');
  const [reportLines, setReportLines] = useState<ReportLine[] | null>(null);

  const [wfTrigger, setWfTrigger] = useState(isHospitality ? 'appointment_booked' : 'contact_created');
  const [wfAction, setWfAction] = useState('send_whatsapp');
  const [wfResult, setWfResult] = useState<string>('');

  const [kbQuery, setKbQuery] = useState(isHospitality ? 'parking event' : 'policy faq');
  useEffect(() => {
    setWfTrigger(isHospitality ? 'appointment_booked' : 'contact_created');
    setKbQuery(isHospitality ? 'parking event' : 'policy faq');
  }, [isHospitality]);
  const [kbHits, setKbHits] = useState<AiKbHit[]>([]);
  const [kbSearched, setKbSearched] = useState(false);

  useEffect(() => {
    if (!hasCompliance) {
      setRadar([]);
      return;
    }
    const ac = new AbortController();
    getJson<{ cards?: ComplianceCard[] }>('/api/v3/compliance/radar', { signal: ac.signal })
      .then((d) => { if (!ac.signal.aborted) setRadar(d.cards ?? []); })
      .catch((err) => {
        if (!ac.signal.aborted && !(err instanceof DOMException && err.name === 'AbortError')) {
          setRadar([]); onNotify(`Compliance radar: ${String(err)}`, true);
        }
      });
    return () => ac.abort();
  }, [hasCompliance, onNotify]);

  useEffect(() => {
    const ac = new AbortController();
    setReportLines(null);
    getJson<{ lines?: ReportLine[] }>(`/api/v3/reports/${reportKind}`, { signal: ac.signal })
      .then((d) => { if (!ac.signal.aborted) setReportLines(d.lines ?? []); })
      .catch((err) => {
        if (!ac.signal.aborted && !(err instanceof DOMException && err.name === 'AbortError')) {
          setReportLines([]); onNotify(`Report ${reportKind}: ${String(err)}`, true);
        }
      });
    return () => ac.abort();
  }, [reportKind, onNotify]);

  const runWorkflowDispatch = async (e: React.FormEvent) => {
    e.preventDefault();
    try {
      const contactId = data.contacts[0]?.id ?? 1;
      const res = await postJson<{ dispatch?: { trigger_id: string; action_id: string; verdict: unknown } }>(
        '/api/v3/workflows/registry/dispatch',
        { contact_id: contactId, trigger_id: wfTrigger, action_id: wfAction, visits: 0, max_visits: 5 }
      );
      const rawVerdict = res.dispatch?.verdict;
      const verdictText = typeof rawVerdict === 'string'
        ? humanizeEnum(rawVerdict)
        : (rawVerdict && typeof rawVerdict === 'object' && 'decision' in rawVerdict
          ? humanizeEnum(String((rawVerdict as { decision: unknown }).decision))
          : 'Evaluated');
      setWfResult(`${humanizeEnum(wfTrigger)} → ${humanizeEnum(wfAction)} (contact #${contactId}): ${verdictText}`);
      onNotify('Workflow registry evaluated');
    } catch (err) {
      setWfResult(`Refused / Guarded: ${String(err)}`);
      onNotify(String(err), true);
    }
  };

  const runKbSearch = async (e: React.FormEvent) => {
    e.preventDefault();
    try {
      const res = await postJson<{ hits?: AiKbHit[] }>('/api/v3/ai/kb/search', { query: kbQuery.trim() });
      setKbHits(res.hits ?? []);
      setKbSearched(true);
    } catch (err) {
      onNotify(String(err), true);
    }
  };

  return (
    <div style={{ display: 'flex', flexDirection: 'column', gap: 18 }}>
      {/* Public Surfaces Quick Launcher */}
      {visiblePublicRoutes.length > 0 && (
      <div className="card card-pad">
        <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', flexWrap: 'wrap', gap: 8, marginBottom: 12 }}>
          <div style={{ display: 'flex', alignItems: 'center', gap: 8 }}>
            <SlidersHorizontal size={16} style={{ color: 'var(--brand)' }} />
            <h3 className="card-title">
              {isHospitality
                ? 'Live Public Surfaces (Booking, Direct Ordering, Vouchers & < 4 KB Widget)'
                : 'Live Public Surfaces (Enabled Modules)'}
            </h3>
          </div>
          <span className="badge badge-ok">Live on this server</span>
        </div>
        <div style={{ display: 'grid', gridTemplateColumns: 'repeat(auto-fill, minmax(230px, 1fr))', gap: 10 }}>
          {visiblePublicRoutes.map((r) => (
            <a
              key={r.href}
              href={r.href}
              target="_blank"
              rel="noreferrer"
              className="btn"
              style={{
                flexDirection: 'column',
                alignItems: 'stretch',
                gap: 6,
                height: 'auto',
                padding: '12px 14px',
                textDecoration: 'none',
                whiteSpace: 'normal',
                textAlign: 'start',
              }}
            >
              <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', gap: 8 }}>
                <span className="badge badge-info">{r.badge}</span>
                <ExternalLink size={13} style={{ color: 'var(--ink-muted)', flexShrink: 0 }} />
              </div>
              <div style={{ fontWeight: 700, fontSize: 13.5, lineHeight: 1.25 }}>{r.label}</div>
              <div className="mono" style={{ fontSize: 11, color: 'var(--ink-muted)', wordBreak: 'break-all' }}>{r.href}</div>
            </a>
          ))}
        </div>
      </div>
      )}

      {/* Live Compliance Radar + Declarative BWA/Bilanz */}
      <div className="kpi-grid">
        {hasCompliance && (
        <div className="card col-7">
          <div className="card-head">
            <div style={{ display: 'flex', alignItems: 'center', gap: 8 }}>
              <ShieldAlert size={16} style={{ color: 'var(--brand)' }} />
              <h3 className="card-title">German Compliance Radar (L1–L14 Live Audit)</h3>
            </div>
            <span className="badge badge-info">{radar ? `${radar.length} checks` : 'live'}</span>
          </div>
          {radar === null ? (
            <div className="card-pad"><div className="skeleton" style={{ height: 180 }} /></div>
          ) : (
            <div className="table-wrap" style={{ maxHeight: 320, overflowY: 'auto' }}>
              <table className="data-table">
                <thead>
                  <tr>
                    <th>Rule</th>
                    <th>Check</th>
                    <th>Status</th>
                    <th>Live Detail</th>
                  </tr>
                </thead>
                <tbody>
                  {radar.map((c) => (
                    <tr key={c.rule_id}>
                      <td className="mono" style={{ fontWeight: 700 }}>{c.rule_id}</td>
                      <td style={{ fontWeight: 600, fontSize: 12.5 }}>{c.title}</td>
                      <td>
                        <span className={`badge ${c.status === 'pass' ? 'badge-ok' : c.status === 'warn' ? 'badge-warn' : c.status === 'fail' ? 'badge-danger' : 'badge-info'}`}>
                          {humanizeEnum(c.status)}
                        </span>
                      </td>
                      <td style={{ fontSize: 12, color: 'var(--ink-muted)' }}>{c.detail}</td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          )}
        </div>
        )}

        <div className={`card ${hasCompliance ? 'col-5' : 'col-12'}`}>
          <div className="card-head">
            <div style={{ display: 'flex', alignItems: 'center', gap: 8 }}>
              <FileBarChart2 size={16} style={{ color: 'var(--brand)' }} />
              <h3 className="card-title">Declarative Financial Report</h3>
            </div>
            <div style={{ display: 'flex', gap: 6 }}>
              <button type="button" aria-pressed={reportKind === 'bwa'} className={`btn btn-sm ${reportKind === 'bwa' ? 'btn-primary' : ''}`} onClick={() => setReportKind('bwa')}>BWA</button>
              <button type="button" aria-pressed={reportKind === 'bilanz'} className={`btn btn-sm ${reportKind === 'bilanz' ? 'btn-primary' : ''}`} onClick={() => setReportKind('bilanz')}>Bilanz</button>
            </div>
          </div>
          {reportLines === null ? (
            <div className="card-pad"><div className="skeleton" style={{ height: 180 }} /></div>
          ) : (
            <div className="table-wrap">
              <table className="data-table">
                <thead>
                  <tr>
                    <th>Section</th>
                    <th>Line</th>
                    <th style={{ textAlign: 'end' }}>Balance</th>
                  </tr>
                </thead>
                <tbody>
                  {reportLines.map((ln, idx) => (
                    <tr key={`${ln.section}-${idx}`}>
                      <td><span className="badge badge-neutral">{ln.section}</span></td>
                      <td style={{ fontWeight: 600, fontSize: 12.5 }}>{ln.label}</td>
                      <td className="num" style={{ textAlign: 'end', fontWeight: 700 }}>{fmtEur(ln.balance_minor)}</td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          )}
        </div>
      </div>

      {/* Workflow Registry Tester + Knowledge Base Search */}
      {hasGrowth && (
      <div className="kpi-grid">
        <div className="card card-pad col-6">
          <div style={{ display: 'flex', alignItems: 'center', gap: 8, marginBottom: 10 }}>
            <GitBranch size={16} style={{ color: 'var(--brand)' }} />
            <h3 className="card-title">Automation Workflow Guard (Live)</h3>
          </div>
          <form onSubmit={(e) => void runWorkflowDispatch(e)} style={{ display: 'flex', flexDirection: 'column', gap: 10 }}>
            <div style={{ display: 'grid', gridTemplateColumns: '1fr 1fr', gap: 8 }}>
              <div>
                <label className="field-label">Trigger (58 typed)</label>
                <select className="select" aria-label="Workflow trigger" value={wfTrigger} onChange={(e) => setWfTrigger(e.target.value)}>
                  {isHospitality && <option value="appointment_booked">Booking Confirmed</option>}
                  <option value="contact_created">Contact Created</option>
                  <option value="call_status">Missed Call / Call Status</option>
                  <option value="payment_received">Payment Received</option>
                  <option value="form_submitted">Form Submitted</option>
                  <option value="new_review_received">New Review Received</option>
                </select>
              </div>
              <div>
                <label className="field-label">Action (77 typed)</label>
                <select className="select" aria-label="Workflow action" value={wfAction} onChange={(e) => setWfAction(e.target.value)}>
                  <option value="send_whatsapp">Send WhatsApp Message (Allowed)</option>
                  <option value="send_email">Send Email (Allowed)</option>
                  <option value="create_contact_task">Create Contact Task (Allowed)</option>
                  <option value="voicemail_drop_ringless">Drop Ringless Voicemail (§ 7 UWG Refused)</option>
                </select>
              </div>
            </div>
            <button type="submit" className="btn btn-primary btn-sm" style={{ width: 'fit-content' }}>
              Test Typed Dispatch
            </button>
          </form>
          {wfResult && (
            <div className="mono" style={{ marginTop: 10, padding: 10, borderRadius: 'var(--radius-sm)', background: 'var(--surface-2)', fontSize: 12, wordBreak: 'break-word' }}>
              {wfResult}
            </div>
          )}
        </div>

        <div className="card card-pad col-6">
          <div style={{ display: 'flex', alignItems: 'center', gap: 8, marginBottom: 10 }}>
            <Search size={16} style={{ color: 'var(--brand)' }} />
            <h3 className="card-title">Tenant-Isolated Knowledge Base</h3>
          </div>
          <form onSubmit={(e) => void runKbSearch(e)} style={{ display: 'flex', gap: 8 }}>
            <input className="input" value={kbQuery} onChange={(e) => setKbQuery(e.target.value)} aria-label="Search knowledge base articles and FAQs" placeholder="Search knowledge base, policies, FAQs..." />
            <button type="submit" className="btn btn-primary btn-sm">Search KB</button>
          </form>
          <div style={{ marginTop: 10, display: 'flex', flexDirection: 'column', gap: 8 }}>
            {kbHits.map((h) => (
              <div key={h.doc_id} style={{ padding: 10, borderRadius: 'var(--radius-sm)', border: '1px solid var(--border)', background: 'var(--surface-2)' }}>
                <div style={{ fontWeight: 700, fontSize: 13 }}>{h.title}</div>
                <div style={{ fontSize: 12, color: 'var(--ink-muted)', marginTop: 2 }}>{h.snippet}</div>
              </div>
            ))}
            {kbSearched && kbHits.length === 0 && (
              <div style={{ fontSize: 12.5, color: 'var(--ink-muted)' }}>No matching tenant KB articles for that query.</div>
            )}
          </div>
        </div>
      </div>
      )}

      {/* Active Workspace Modules & Signed Extension Packs */}
      <div className="card card-pad">
        <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', marginBottom: 12, flexWrap: 'wrap', gap: 8 }}>
          <div style={{ display: 'flex', alignItems: 'center', gap: 8 }}>
            <Boxes size={16} style={{ color: 'var(--brand)' }} />
            <h3 className="card-title">Active Workspace Modules &amp; Installed Packs</h3>
          </div>
          <span className="badge badge-ok">
            {activeModules.length} active modules · {installedPacks.length} signed packs
          </span>
        </div>
        <div style={{ display: 'grid', gridTemplateColumns: 'repeat(auto-fill, minmax(260px, 1fr))', gap: 10 }}>
          {activeModules.map((m) => (
            <div key={m.id} style={{ padding: 12, borderRadius: 'var(--radius-sm)', border: '1px solid var(--border)', background: 'var(--surface-2)' }}>
              <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', gap: 6 }}>
                <strong style={{ fontSize: 13 }}>{m.name}</strong>
                <span className="badge badge-ok mono">{m.id}</span>
              </div>
              <div style={{ fontSize: 12, color: 'var(--ink-muted)', marginTop: 6 }}>{m.summary}</div>
            </div>
          ))}
          {installedPacks.map((c) => (
            <div key={c.slug} style={{ padding: 12, borderRadius: 'var(--radius-sm)', border: '1px solid var(--border)', background: 'var(--surface-2)' }}>
              <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', gap: 6 }}>
                <strong style={{ fontSize: 13 }}>{c.name}</strong>
                <span className="badge badge-info mono">{c.slug}</span>
              </div>
              <div style={{ fontSize: 12, color: 'var(--ink-muted)', marginTop: 6 }}>{c.summary}</div>
            </div>
          ))}
        </div>
      </div>
    </div>
  );
}
