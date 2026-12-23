import { useCallback, useEffect, useRef, useState } from 'react';
import {
  AlertTriangle,
  CheckCircle2,
  Download,
  FileText,
  Info,
  Printer,
  RefreshCw,
  ShieldAlert,
  ShieldCheck,
} from 'lucide-react';
import { downloadWithRole, getJson } from '../../api';

interface AuditCheckCard {
  id: string;
  title: string;
  statutory_ref: string;
  severity: 'pass' | 'info' | 'warn' | 'critical';
  metric_label: string;
  summary: string;
  evidence: string[];
  remediation: string;
}

interface TaxAuditReadinessReport {
  company_name: string;
  audit_year: number;
  score_0_100: number;
  overall_status: string;
  critical_count: number;
  warn_count: number;
  pass_count: number;
  nachschau_ready: boolean;
  checks: AuditCheckCard[];
  generated_at: string;
  owner_work_product_notice: string;
}

interface Props {
  ledgerVersion: number;
  onNotify: (msg: string, isError?: boolean) => void;
}

export function TaxAuditReadinessCard({ ledgerVersion, onNotify }: Props) {
  const [report, setReport] = useState<TaxAuditReadinessReport | null>(null);
  const curYear = new Date().getFullYear();
  const yearOptions = [curYear + 1, curYear, curYear - 1, curYear - 2];
  const [year, setYear] = useState<number>(curYear);
  const [loading, setLoading] = useState(false);
  const [loadErr, setLoadErr] = useState<string>('');
  const reqIdRef = useRef(0);
  const ctrlRef = useRef<AbortController | null>(null);

  const loadReport = useCallback(async (externalSignal?: AbortSignal) => {
    ctrlRef.current?.abort();
    const localCtrl = externalSignal ? null : new AbortController();
    ctrlRef.current = localCtrl;
    const signal = externalSignal ?? localCtrl?.signal;
    const reqId = ++reqIdRef.current;
    setLoading(true);
    setLoadErr('');
    try {
      const j = await getJson<{ report?: TaxAuditReadinessReport }>(`/api/v3/tax/audit/readiness?year=${year}`, {
        signal,
      });
      if (reqId !== reqIdRef.current || signal?.aborted) return;
      if (j.report) {
        setReport(j.report);
      } else {
        setReport(null);
        setLoadErr('Audit readiness report was empty');
      }
    } catch (err) {
      if (reqId === reqIdRef.current && !signal?.aborted && (err as { name?: string })?.name !== 'AbortError') {
        const msg = String(err);
        setReport(null);
        setLoadErr(msg);
        onNotify(msg, true);
      }
    } finally {
      if (reqId === reqIdRef.current && !signal?.aborted) setLoading(false);
    }
  }, [year, onNotify]);

  useEffect(() => {
    const ctrl = new AbortController();
    setReport(null);
    setLoadErr('');
    void loadReport(ctrl.signal);
    return () => {
      reqIdRef.current += 1;
      ctrl.abort();
      ctrlRef.current?.abort();
    };
  }, [loadReport, ledgerVersion]);

  const handleSignedDownload = async (url: string, filename: string, label: string) => {
    try {
      const meta = await downloadWithRole(url, filename);
      const sigBit = meta.signature ? ' · Signed' : '';
      const shaBit = meta.sha3 ? ` · Checksum ${meta.sha3.slice(0, 12)}…` : '';
      onNotify(`Downloaded ${label}${shaBit}${sigBit}`);
    } catch (err) {
      onNotify(err instanceof Error ? err.message : String(err), true);
    }
  };

  const sevBadge = (sev: AuditCheckCard['severity']) => {
    if (sev === 'critical') return { cls: 'badge-danger', Icon: ShieldAlert, label: 'CRITICAL' };
    if (sev === 'warn') return { cls: 'badge-warn', Icon: AlertTriangle, label: 'WARN' };
    if (sev === 'info') return { cls: 'badge-info', Icon: Info, label: 'INFO' };
    return { cls: 'badge-ok', Icon: CheckCircle2, label: 'PASS' };
  };

  return (
    <div className="card card-pad">
      <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', flexWrap: 'wrap', gap: 10, marginBottom: 12 }}>
        <div>
          <h3 className="card-title" style={{ display: 'flex', alignItems: 'center', gap: 7 }}>
            <ShieldCheck size={16} style={{ color: 'var(--brand)' }} />
            Betriebsprüfungs-Simulator (§ 193 AO) &amp; Kassen-Nachschau (§ 146b AO)
          </h3>
          <div style={{ fontSize: 12, color: 'var(--ink-muted)', marginTop: 2 }}>
            Automated GoBD / IDEA pre-audit checks · Auto-generated 4-section GoBD Verfahrensdokumentation
          </div>
        </div>
        <div style={{ display: 'flex', alignItems: 'center', gap: 6, flexWrap: 'wrap' }}>
          <select
            className="select"
            aria-label="Tax audit year"
            style={{ width: 92, minHeight: 30, fontSize: 12 }}
            value={year}
            onChange={(e) => setYear(Number(e.target.value))}
          >
            {yearOptions.map((y) => (
              <option key={y} value={y}>{y}</option>
            ))}
          </select>
          <button type="button" className="btn btn-sm" disabled={loading} onClick={() => void loadReport()}>
            <RefreshCw size={12} /> {loading ? 'Scanning…' : 'Re-Scan'}
          </button>
          <a
            className="btn btn-sm btn-primary"
            href="/api/v3/tax/verfahrensdokumentation.html"
            target="_blank"
            rel="noreferrer"
          >
            <Printer size={12} /> Verfahrensdoku (HTML/PDF)
          </a>
          <button
            type="button"
            className="btn btn-sm"
            onClick={() =>
              void handleSignedDownload(
                '/api/v3/tax/verfahrensdokumentation.md',
                'statera-verfahrensdokumentation.md',
                'GoBD Verfahrensdokumentation (.md)'
              )
            }
          >
            <FileText size={12} /> .md
          </button>
          <button
            type="button"
            className="btn btn-sm"
            onClick={() =>
              void handleSignedDownload(
                '/api/v3/tax/export/gdpdu-index.xml',
                'index.xml',
                'GoBD Z3 index.xml'
              )
            }
          >
            <Download size={12} /> Z3 index.xml
          </button>
        </div>
      </div>

      {loadErr && (
        <div role="alert" style={{ padding: 12, marginBottom: 10, borderRadius: 'var(--radius-sm)', border: '1px solid var(--warn)', background: 'var(--surface-2)', fontSize: 12.5 }}>
          {loadErr}
        </div>
      )}

      {report ? (
        <>
          <div style={{ display: 'flex', alignItems: 'center', gap: 10, flexWrap: 'wrap', marginBottom: 12 }}>
            <span
              className={`badge ${
                report.critical_count > 0
                  ? 'badge-danger'
                  : report.warn_count > 0
                    ? 'badge-warn'
                    : 'badge-ok'
              }`}
              style={{ fontSize: 12.5, padding: '5px 10px' }}
            >
              Audit Score: {report.score_0_100}/100
            </span>
            <span className={`badge ${report.nachschau_ready ? 'badge-ok' : 'badge-danger'}`}>
              {report.nachschau_ready
                ? '✓ Kassen-Nachschau § 146b AO Ready'
                : '⚠ Fix Critical Gaps Before Kassen-Nachschau'}
            </span>
            <span className="badge badge-neutral">
              {report.pass_count} Pass, {report.warn_count} Warn, {report.critical_count} Critical
            </span>
            <span style={{ fontSize: 11, color: 'var(--ink-muted)', marginInlineStart: 'auto' }}>
              {report.owner_work_product_notice}
            </span>
          </div>

          <div style={{ display: 'grid', gridTemplateColumns: 'repeat(auto-fit, minmax(280px, 1fr))', gap: 10 }}>
            {report.checks.map((c) => {
              const b = sevBadge(c.severity);
              return (
                <div
                  key={c.id}
                  style={{
                    padding: 11,
                    borderRadius: 'var(--radius-sm)',
                    border: `1px solid ${
                      c.severity === 'critical'
                        ? 'var(--danger)'
                        : c.severity === 'warn'
                          ? 'var(--warn)'
                          : 'var(--border)'
                    }`,
                    background: 'var(--surface-2)',
                    display: 'flex',
                    flexDirection: 'column',
                    gap: 5,
                  }}
                >
                  <div style={{ display: 'flex', alignItems: 'flex-start', justifyContent: 'space-between', gap: 8 }}>
                    <strong style={{ fontSize: 12.5 }}>{c.title}</strong>
                    <span className={`badge ${b.cls}`} style={{ flexShrink: 0, fontSize: 10.5 }}>
                      <b.Icon size={10} /> {b.label}
                    </span>
                  </div>
                  <div className="mono" style={{ fontSize: 11, color: 'var(--brand)' }}>
                    {c.metric_label}
                  </div>
                  <div style={{ fontSize: 12, color: 'var(--ink)' }}>{c.summary}</div>
                  {c.evidence.length > 0 && (
                    <div className="mono" style={{ fontSize: 10.5, color: 'var(--warn)', marginTop: 2 }}>
                      {c.evidence.slice(0, 3).join(' · ')}
                    </div>
                  )}
                  <div style={{ fontSize: 11, color: 'var(--ink-muted)', marginTop: 'auto' }}>
                    {c.statutory_ref}
                  </div>
                </div>
              );
            })}
          </div>
        </>
      ) : !loadErr ? (
        <div className="skeleton" style={{ height: 140 }} />
      ) : null}
    </div>
  );
}
