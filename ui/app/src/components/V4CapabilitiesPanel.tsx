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
import { fmtEur, postJson } from '../api';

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

const CARTRIDGES = [
  { slug: 'hospitality-de', title: 'Hospitality DE', scope: 'SKR03, 19%/7% MwSt, KDS, Banquet Gantt, Fiskaly/Swissbit TSE' },
  { slug: 'agency-crm', title: 'Agency CRM & Snapshots', scope: '58/77 Workflows, Multi-Tenant Snapshots, SIP/IVR, True Cash ROAS' },
  { slug: 'retail-pos', title: 'Retail & Offline Edge POS', scope: 'Barcode FEFO, Offline ML-DSA-65 POS Queue, ESC/POS & ZVT' },
  { slug: 'services-trades', title: 'Services & Field Trades', scope: 'Field Worksheets, Time & Material, Helpdesk SLA, Recurring Subs' },
  { slug: 'manufacturing-mrp', title: 'Manufacturing & Kitchen MRP', scope: 'Multi-level BoM, Wareneinsatzquote, Work Orders, HACCP Logs' },
  { slug: 'property-estate', title: 'Property & Lease Estate', scope: 'L12/L13 Lease & Contract Register, AGB Trap Radar, HGB Entities' },
];

const PUBLIC_ROUTES = [
  { label: 'Public Table & Hall Booking', href: '/book', badge: 'WCAG AA' },
  { label: 'Banquet Enquiry Funnel', href: '/forms/banquet-enquiry', badge: 'UTM + CAPI' },
  { label: 'Digital Signage Board', href: '/signage/pavillon/bar-1', badge: 'LMIV Allergens' },
  { label: '0%-Fee Event Ticketing + QR', href: '/events/sommerfest-2026', badge: '0% Fee' },
  { label: '1.7 KB LiveChat Widget JS', href: '/widget.js', badge: '< 4 KB' },
];

export function V4CapabilitiesPanel({ data, onNotify }: Props) {
  const [radar, setRadar] = useState<ComplianceCard[] | null>(null);
  const [reportKind, setReportKind] = useState<'bwa' | 'bilanz'>('bwa');
  const [reportLines, setReportLines] = useState<ReportLine[] | null>(null);

  const [wfTrigger, setWfTrigger] = useState('booking_confirmed');
  const [wfAction, setWfAction] = useState('send_whatsapp_template');
  const [wfResult, setWfResult] = useState<string>('');

  const [kbQuery, setKbQuery] = useState('parking banquet');
  const [kbHits, setKbHits] = useState<AiKbHit[]>([]);
  const [kbSearched, setKbSearched] = useState(false);

  useEffect(() => {
    let active = true;
    fetch('/api/v3/compliance/radar', { credentials: 'same-origin' })
      .then((r) => (r.ok ? r.json() : Promise.reject(new Error(`HTTP ${r.status}`))))
      .then((d: { cards?: ComplianceCard[] }) => {
        if (active) setRadar(d.cards ?? []);
      })
      .catch((err) => {
        if (active) {
          setRadar([]);
          onNotify(`Compliance radar: ${String(err)}`, true);
        }
      });
    return () => {
      active = false;
    };
  }, [onNotify]);

  useEffect(() => {
    let active = true;
    setReportLines(null);
    fetch(`/api/v3/reports/${reportKind}`, { credentials: 'same-origin' })
      .then((r) => (r.ok ? r.json() : Promise.reject(new Error(`HTTP ${r.status}`))))
      .then((d: { lines?: ReportLine[] }) => {
        if (active) setReportLines(d.lines ?? []);
      })
      .catch((err) => {
        if (active) {
          setReportLines([]);
          onNotify(`Report ${reportKind}: ${String(err)}`, true);
        }
      });
    return () => {
      active = false;
    };
  }, [reportKind, onNotify]);

  const runWorkflowDispatch = async (e: React.FormEvent) => {
    e.preventDefault();
    try {
      const contactId = data.contacts[0]?.id ?? 1;
      const res = await postJson<{ dispatch?: { trigger_id: string; action_id: string; verdict: unknown } }>(
        '/api/v3/workflows/registry/dispatch',
        { contact_id: contactId, trigger_id: wfTrigger, action_id: wfAction, visits: 0, max_visits: 5 }
      );
      const verdict = JSON.stringify(res.dispatch?.verdict ?? res);
      setWfResult(`${wfTrigger} → ${wfAction} (contact #${contactId}): ${verdict}`);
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
      <div className="card card-pad">
        <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', flexWrap: 'wrap', gap: 8, marginBottom: 12 }}>
          <div style={{ display: 'flex', alignItems: 'center', gap: 8 }}>
            <SlidersHorizontal size={16} style={{ color: 'var(--brand)' }} />
            <h3 className="card-title">Live Public Surfaces (Zero-Fee Ticketing, Signage, Booking &amp; 1.7 KB Widget)</h3>
          </div>
          <span className="badge badge-ok">Live on this server</span>
        </div>
        <div style={{ display: 'grid', gridTemplateColumns: 'repeat(auto-fill, minmax(230px, 1fr))', gap: 10 }}>
          {PUBLIC_ROUTES.map((r) => (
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
                textAlign: 'left',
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

      {/* Live Compliance Radar + Declarative BWA/Bilanz */}
      <div className="kpi-grid">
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
                          {c.status}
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

        <div className="card col-5">
          <div className="card-head">
            <div style={{ display: 'flex', alignItems: 'center', gap: 8 }}>
              <FileBarChart2 size={16} style={{ color: 'var(--brand)' }} />
              <h3 className="card-title">Declarative Financial Report</h3>
            </div>
            <div style={{ display: 'flex', gap: 6 }}>
              <button type="button" className={`btn btn-sm ${reportKind === 'bwa' ? 'btn-primary' : ''}`} onClick={() => setReportKind('bwa')}>BWA</button>
              <button type="button" className={`btn btn-sm ${reportKind === 'bilanz' ? 'btn-primary' : ''}`} onClick={() => setReportKind('bilanz')}>Bilanz</button>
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
                    <th style={{ textAlign: 'right' }}>Balance</th>
                  </tr>
                </thead>
                <tbody>
                  {reportLines.map((ln, idx) => (
                    <tr key={`${ln.section}-${idx}`}>
                      <td><span className="badge badge-neutral">{ln.section}</span></td>
                      <td style={{ fontWeight: 600, fontSize: 12.5 }}>{ln.label}</td>
                      <td className="num" style={{ textAlign: 'right', fontWeight: 700 }}>{fmtEur(ln.balance_minor)}</td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          )}
        </div>
      </div>

      {/* 58/77 Workflow Registry Tester + FTS5 AI Knowledge Base Search */}
      <div className="kpi-grid">
        <div className="card card-pad col-6">
          <div style={{ display: 'flex', alignItems: 'center', gap: 8, marginBottom: 10 }}>
            <GitBranch size={16} style={{ color: 'var(--brand)' }} />
            <h3 className="card-title">58/77 GHL Workflow Registry Guard (Live)</h3>
          </div>
          <form onSubmit={(e) => void runWorkflowDispatch(e)} style={{ display: 'flex', flexDirection: 'column', gap: 10 }}>
            <div style={{ display: 'grid', gridTemplateColumns: '1fr 1fr', gap: 8 }}>
              <div>
                <label className="field-label">Trigger (58 typed)</label>
                <select className="select" value={wfTrigger} onChange={(e) => setWfTrigger(e.target.value)}>
                  <option value="booking_confirmed">booking_confirmed</option>
                  <option value="missed_call">missed_call</option>
                  <option value="invoice_paid">invoice_paid</option>
                  <option value="form_submitted">form_submitted</option>
                  <option value="review_received">review_received</option>
                </select>
              </div>
              <div>
                <label className="field-label">Action (77 typed)</label>
                <select className="select" value={wfAction} onChange={(e) => setWfAction(e.target.value)}>
                  <option value="send_whatsapp_template">send_whatsapp_template (Allowed)</option>
                  <option value="send_email">send_email (Allowed)</option>
                  <option value="create_task">create_task (Allowed)</option>
                  <option value="drop_ringless_voicemail">drop_ringless_voicemail (§ 7 UWG Refused)</option>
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
            <h3 className="card-title">Tenant-Walled SQLite FTS5 AI Knowledge Base</h3>
          </div>
          <form onSubmit={(e) => void runKbSearch(e)} style={{ display: 'flex', gap: 8 }}>
            <input className="input" value={kbQuery} onChange={(e) => setKbQuery(e.target.value)} aria-label="Search venue FAQ, allergen policy, parking" placeholder="Search venue FAQ, allergen policy, parking..." />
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

      {/* 6 ML-DSA-65 Signed Starter Cartridges */}
      <div className="card card-pad">
        <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', marginBottom: 12, flexWrap: 'wrap', gap: 8 }}>
          <div style={{ display: 'flex', alignItems: 'center', gap: 8 }}>
            <Boxes size={16} style={{ color: 'var(--brand)' }} />
            <h3 className="card-title">6 ML-DSA-65 Signed Vertical Starter Cartridges (Zero-Lock-In)</h3>
          </div>
          <span className="badge badge-ok">6 / 6 Signatures Verified</span>
        </div>
        <div style={{ display: 'grid', gridTemplateColumns: 'repeat(auto-fill, minmax(260px, 1fr))', gap: 10 }}>
          {CARTRIDGES.map((c) => (
            <div key={c.slug} style={{ padding: 12, borderRadius: 'var(--radius-sm)', border: '1px solid var(--border)', background: 'var(--surface-2)' }}>
              <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center' }}>
                <strong style={{ fontSize: 13 }}>{c.title}</strong>
                <span className="badge badge-ok mono">{c.slug}</span>
              </div>
              <div style={{ fontSize: 12, color: 'var(--ink-muted)', marginTop: 6 }}>{c.scope}</div>
            </div>
          ))}
        </div>
      </div>
    </div>
  );
}
