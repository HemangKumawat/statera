import { useCallback, useEffect, useRef, useState } from 'react';
import { CalendarDays, CheckCircle2, Download, FileCheck2, Landmark, Send, ShieldCheck } from 'lucide-react';
import type { BootstrapPayload } from '../../types';
import { downloadWithRole, fmtEur, getJson, postJson } from '../../api';
import { requestPasskeyStepupToken } from '../../webauthn';
import { TaxAuditReadinessCard } from './TaxAuditReadinessCard';
import { TaxDeductionCard } from './TaxDeductionCard';

interface UstvaKz { kz: string; label: string; base_minor: number; tax_minor: number; source_move_ids: number[]; }
interface BwaLine { line_no: number; label: string; amount_minor: number; pct_of_revenue_tenths: number; }
interface SusaRow { account_code: number; name_de: string; debit_minor: number; credit_minor: number; balance_minor: number; }
interface TaxFilingRow {
  id: number; filing_kind: string; period_label: string; status: string; tax_due_minor: number;
  xml_sha3_hex: string; transfer_ticket: string; eric_mode: string; created_at: string; submitted_at: string;
}
interface TaxDeadline { id: string; filing_kind: string; title: string; due_date: string; statutory_note: string; frequency: string; }
interface TaxCockpit {
  company_name: string;
  legal_form: string;
  is_corporation: boolean;
  hebesatz_pct: number;
  dauerfrist: boolean;
  liquid_cash_minor: number;
  ustva_zahllast_minor: number;
  gewst_est_minor: number;
  kst_est_minor: number;
  solz_est_minor: number;
  est_single_minor: number;
  total_tax_reserve_minor: number;
  safe_to_spend_minor: number;
  kleinunternehmer_eligible: boolean;
  ustva_kennzahlen: UstvaKz[];
  bwa_lines: BwaLine[];
  susa_rows: SusaRow[];
  eur: {
    revenue_19_net_minor: number;
    revenue_7_net_minor: number;
    vat_collected_minor: number;
    goods_materials_minor: number;
    personnel_minor: number;
    rent_operating_minor: number;
    vat_paid_vorsteuer_minor: number;
    profit_minor: number;
  };
  bilanz: {
    fixed_assets_minor: number;
    inventory_receivables_minor: number;
    cash_and_bank_minor: number;
    total_aktiva_minor: number;
    equity_and_profit_minor: number;
    liabilities_and_vat_minor: number;
    total_passiva_minor: number;
    balanced: boolean;
  };
  deadlines: TaxDeadline[];
  filings: TaxFilingRow[];
}

interface Props {
  data: BootstrapPayload;
  onRefresh: () => Promise<void>;
  onNotify: (msg: string, isError?: boolean) => void;
}

const CITY_HEBESAETZE = [
  { label: 'Berlin (410%)', val: 410 },
  { label: 'München (490%)', val: 490 },
  { label: 'Hamburg (470%)', val: 470 },
  { label: 'Frankfurt (460%)', val: 460 },
  { label: 'Köln (475%)', val: 475 },
  { label: 'Zossen (270%)', val: 270 },
  { label: 'Monheim (250%)', val: 250 },
];

export function TaxFilingTab({ data, onRefresh, onNotify }: Props) {
  const canMutate = Boolean(data.capabilities?.mutate_ledger);
  const canFiscalExport = data.session?.role !== 'ai_agent';
  const canAuditReadiness = data.session?.role !== 'betriebspruefer' && data.session?.role !== 'ai_agent';
  const [hebesatz, setHebesatz] = useState(410);
  const [steuernummer, setSteuernummer] = useState(data.company.steuernummer ?? '');
  useEffect(() => {
    setSteuernummer(data.company.steuernummer ?? '');
  }, [data.company.id, data.company.steuernummer]);
  const currentYear = new Date().getFullYear();
  const fiscalYearOptions = [currentYear - 2, currentYear - 1, currentYear, currentYear + 1, currentYear + 2];
  const [fiscalYear, setFiscalYear] = useState(currentYear);
  useEffect(() => {
    if (!fiscalYearOptions.includes(fiscalYear)) setFiscalYear(currentYear);
  }, [currentYear, fiscalYear]);
  const [periodLabel, setPeriodLabel] = useState(() => {
    const d = new Date();
    return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, '0')}`;
  });
  const [dauerfrist, setDauerfrist] = useState(false);
  const [cockpit, setCockpit] = useState<TaxCockpit | null>(null);
  const [loadErr, setLoadErr] = useState('');
  const [stmtView, setStmtView] = useState<'ustva' | 'bwa' | 'euer' | 'bilanz' | 'susa'>('ustva');
  const [busy, setBusy] = useState<string | null>(null);
  const reqIdRef = useRef(0);

  const loadCockpit = useCallback(async (signal?: AbortSignal) => {
    const reqId = ++reqIdRef.current;
    setLoadErr('');
    try {
      const j = await getJson<{ cockpit?: TaxCockpit }>(`/api/v3/tax/cockpit?year=${fiscalYear}&hebesatz=${hebesatz}&dauerfrist=${dauerfrist}`, { signal });
      if (signal?.aborted || reqId !== reqIdRef.current) return;
      if (j.cockpit) setCockpit(j.cockpit);
    } catch (err) {
      if (signal?.aborted || reqId !== reqIdRef.current || (err as { name?: string })?.name === 'AbortError') return;
      const msg = err instanceof Error ? err.message : String(err);
      setLoadErr(msg); onNotify(msg, true);
    }
  }, [fiscalYear, hebesatz, dauerfrist, onNotify]);

  useEffect(() => {
    setCockpit(null);
    const ctrl = new AbortController();
    void loadCockpit(ctrl.signal);
    return () => ctrl.abort();
  }, [loadCockpit, data.journal_moves.length]);

  const downloadTaxExport = async (url: string, filename: string, label: string) => {
    try {
      const meta = await downloadWithRole(url, filename);
      const shaBit = meta.sha3 ? ` · Checksum ${meta.sha3.slice(0, 12)}…` : '';
      const sigBit = meta.signature ? ' · Signed' : '';
      onNotify(`Exported ${label}${shaBit}${sigBit}`);
    } catch (err) { onNotify(err instanceof Error ? err.message : String(err), true); }
  };

  const stageFiling = async (kind: 'ustva' | 'euer' | 'ebilanz') => {
    if (kind === 'ustva' && data.fiscal_mode === 'de_prod' && !steuernummer.trim()) {
      onNotify('Enter your real Finanzamt Steuernummer above (or save it under Settings → Letterhead) before staging UStVA.', true);
      return;
    }
    setBusy(`stage:${kind}`);
    try {
      const res = await postJson<{ filing: TaxFilingRow }>('/api/v3/tax/filings/prepare', {
        filing_kind: kind,
        period_label: kind === 'ustva' ? periodLabel.trim() : String(fiscalYear),
        hebesatz,
        steuernummer: steuernummer.trim(),
      });
      onNotify(`Staged ${kind.toUpperCase()} #${res.filing.id} — review XML & confirm Step 2 to seal/submit`);
      await loadCockpit();
    } catch (err) {
      onNotify(String(err), true);
    } finally {
      setBusy(null);
    }
  };

  const confirmSubmit = async (id: number) => {
    setBusy(`submit:${id}`);
    try {
      const stepupToken = await requestPasskeyStepupToken({ action: 'elster_submit', filing_id: id });
      const res = await postJson<{ filing: TaxFilingRow }>(`/api/v3/tax/filings/${id}/submit`, {
        confirm: true,
        stepup_token: stepupToken,
      });
      onNotify(`Sealed & confirmed filing #${id} (Ticket: ${res.filing.transfer_ticket})`);
      await loadCockpit();
      await onRefresh();
    } catch (err) {
      onNotify(String(err), true);
    } finally {
      setBusy(null);
    }
  };

  const fmtSigned = (m: number) => `${m < 0 ? '-' : ''}${fmtEur(Math.abs(m))}`;

  return (
    <div style={{ display: 'flex', flexDirection: 'column', gap: 18 }}>
      {/* 1. Hero Live Tax Reserve Autopilot ("How much do I owe Finanzamt TODAY?") */}
      <div className="card card-pad">
        <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', flexWrap: 'wrap', gap: 10, marginBottom: 14 }}>
          <div>
            <h3 className="card-title" style={{ display: 'flex', alignItems: 'center', gap: 7 }}>
              <Landmark size={16} style={{ color: 'var(--brand)' }} />
              German Tax Filing &amp; Live Reserve Autopilot (ELSTER, ERiC, HGB, GoBD)
            </h3>
            <div style={{ fontSize: 12, color: 'var(--ink-muted)', marginTop: 2 }}>
              Derived directly from your balanced SKR03/SKR04/SKR42 ledger · Ready for ELSTER &amp; Steuerberater review
            </div>
          </div>
          <div style={{ display: 'flex', alignItems: 'center', gap: 8, flexWrap: 'wrap' }}>
            <select className="select" style={{ width: 88, minHeight: 30, fontSize: 12 }} aria-label="Fiscal Year" value={fiscalYear} onChange={(e) => setFiscalYear(Number(e.target.value))}>
              {fiscalYearOptions.map((y) => <option key={y} value={y}>{y}</option>)}
            </select>
            <input className="input mono" style={{ width: 92, minHeight: 30, fontSize: 12 }} aria-label="UStVA Period" placeholder="YYYY-MM" value={periodLabel} onChange={(e) => setPeriodLabel(e.target.value)} />
            {canMutate && (
              <input
                className="input mono"
                style={{ width: 138, minHeight: 30, fontSize: 12 }}
                aria-label="Steuernummer"
                placeholder="Steuernummer"
                value={steuernummer}
                onChange={(e) => setSteuernummer(e.target.value)}
              />
            )}
            <select
              className="select"
              aria-label="Municipality trade tax multiplier (Hebesatz)"
              style={{ width: 165, minHeight: 30, fontSize: 12 }}
              value={hebesatz}
              onChange={(e) => setHebesatz(Number(e.target.value))}
            >
              {CITY_HEBESAETZE.map((c) => (
                <option key={c.val} value={c.val}>{c.label}</option>
              ))}
            </select>
            <label style={{ display: 'flex', alignItems: 'center', gap: 5, fontSize: 12 }}>
              <input type="checkbox" checked={dauerfrist} onChange={(e) => setDauerfrist(e.target.checked)} />
              Dauerfrist (+1 Mo)
            </label>
          </div>
        </div>

        {loadErr && (
          <div role="alert" style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', gap: 10, padding: '8px 10px', marginBottom: 10, borderRadius: 'var(--radius-sm)', background: 'var(--danger-soft)', color: 'var(--danger)', fontSize: 12.5 }}>
            <span>Could not load tax cockpit: {loadErr}</span>
            <button type="button" className="btn btn-sm" onClick={() => void loadCockpit()}>Retry</button>
          </div>
        )}
        {cockpit && (
          <div style={{ display: 'grid', gridTemplateColumns: 'repeat(auto-fit, minmax(195px, 1fr))', gap: 10 }}>
            <div style={{ padding: 12, borderRadius: 'var(--radius-sm)', background: 'var(--surface-2)', border: '1px solid var(--border)' }}>
              <div style={{ fontSize: 11.5, color: 'var(--ink-muted)' }}>UStVA Zahllast (KZ 83)</div>
              <div className="num" style={{ fontSize: 22, fontWeight: 800, color: cockpit.ustva_zahllast_minor > 0 ? 'var(--warn)' : 'var(--ok)' }}>
                {fmtSigned(cockpit.ustva_zahllast_minor)}
              </div>
              <div style={{ fontSize: 11, color: 'var(--ink-muted)' }}>Output USt − Input Vorsteuer</div>
            </div>
            <div style={{ padding: 12, borderRadius: 'var(--radius-sm)', background: 'var(--surface-2)', border: '1px solid var(--border)' }}>
              <div style={{ fontSize: 11.5, color: 'var(--ink-muted)' }}>
                {cockpit.is_corporation ? `GewSt (${cockpit.hebesatz_pct}%) + KSt + SolZ` : `GewSt (${cockpit.hebesatz_pct}%) + ESt Est.`}
              </div>
              <div className="num" style={{ fontSize: 22, fontWeight: 800 }}>
                {fmtEur(
                  cockpit.is_corporation
                    ? cockpit.gewst_est_minor + cockpit.kst_est_minor + cockpit.solz_est_minor
                    : cockpit.gewst_est_minor + cockpit.est_single_minor
                )}
              </div>
              <div style={{ fontSize: 11, color: 'var(--ink-muted)' }}>
                {cockpit.is_corporation
                  ? `GewSt ${fmtEur(cockpit.gewst_est_minor)} · KSt ${fmtEur(cockpit.kst_est_minor)}`
                  : `Freibetrag €24.500 applied`}
              </div>
            </div>
            <div style={{ padding: 12, borderRadius: 'var(--radius-sm)', background: 'var(--surface-2)', border: '1px solid var(--warn)' }}>
              <div style={{ fontSize: 11.5, color: 'var(--ink-muted)' }}>Total Tax Reserve Today</div>
              <div className="num" style={{ fontSize: 22, fontWeight: 800, color: 'var(--warn)' }}>
                {fmtEur(cockpit.total_tax_reserve_minor)}
              </div>
              <div style={{ fontSize: 11, color: 'var(--ink-muted)' }}>Set aside for Finanzamt</div>
            </div>
            <div style={{ padding: 12, borderRadius: 'var(--radius-sm)', background: 'var(--surface-2)', border: '1px solid var(--ok)' }}>
              <div style={{ fontSize: 11.5, color: 'var(--ink-muted)' }}>Safe-to-Spend Net Cash</div>
              <div className="num" style={{ fontSize: 22, fontWeight: 800, color: cockpit.safe_to_spend_minor >= 0 ? 'var(--ok)' : 'var(--danger)' }}>
                {fmtSigned(cockpit.safe_to_spend_minor)}
              </div>
              <div style={{ fontSize: 11, color: 'var(--ink-muted)' }}>
                Liquid {fmtSigned(cockpit.liquid_cash_minor)} − Tax Reserve
              </div>
            </div>
          </div>
        )}
      </div>

      {/* 2. Live Financial & Tax Statements + 2-Step ELSTER Filing Workbench */}
      {cockpit && (
        <div className="card">
          <div className="card-head" style={{ flexWrap: 'wrap', gap: 8 }}>
            <div style={{ display: 'flex', gap: 6, flexWrap: 'wrap' }}>
              {[
                { id: 'ustva', label: 'UStVA Kennzahlen' },
                { id: 'bwa', label: 'BWA (Form 01)' },
                { id: 'euer', label: 'Anlage EÜR' },
                { id: 'bilanz', label: 'HGB Bilanz & E-Bilanz' },
                { id: 'susa', label: `SuSa (${cockpit.susa_rows.length})` },
              ].map((t) => (
                <button
                  key={t.id}
                  type="button"
                  aria-pressed={stmtView === t.id}
                  className={`btn btn-sm ${stmtView === t.id ? 'btn-primary' : ''}`}
                  onClick={() => setStmtView(t.id as typeof stmtView)}
                >
                  {t.label}
                </button>
              ))}
            </div>
            <div style={{ display: 'flex', gap: 6, flexWrap: 'wrap' }}>
              {canMutate && (
                <>
                  <button type="button" className="btn btn-sm btn-primary" disabled={busy !== null} onClick={() => void stageFiling('ustva')}>
                    <FileCheck2 size={13} /> Stage UStVA (Step 1)
                  </button>
                  <button type="button" className="btn btn-sm" disabled={busy !== null} onClick={() => void stageFiling('euer')}>
                    Stage EÜR
                  </button>
                  <button type="button" className="btn btn-sm" disabled={busy !== null} onClick={() => void stageFiling('ebilanz')}>
                    Stage E-Bilanz
                  </button>
                </>
              )}
              {canFiscalExport && (
                <>
                  <button
                    type="button"
                    className="btn btn-sm"
                    onClick={() => {
                      const periodNum = periodLabel.replace('-', '').slice(0, 6);
                      const isTest = data.fiscal_mode !== 'de_prod';
                      const stnr = steuernummer.trim();
                      if (!isTest && !stnr) {
                        onNotify('Enter your real Finanzamt Steuernummer above (or save it under Settings → Letterhead) before exporting production UStVA XML.', true);
                        return;
                      }
                      const qs = new URLSearchParams({
                        ...(stnr ? { steuernummer: stnr } : {}),
                        test: String(isTest),
                        ...(periodNum.length === 6 && /^\d{6}$/.test(periodNum) ? { period: periodNum } : {}),
                      });
                      void downloadTaxExport(`/api/v3/export/elster/ustva.xml?${qs.toString()}`, 'statera-ustva.xml', 'UStVA XML');
                    }}
                  ><Download size={12} /> UStVA.xml</button>
                  <button type="button" className="btn btn-sm" onClick={() => void downloadTaxExport(`/api/v3/tax/export/euer.xml?year=${fiscalYear}`, 'statera-anlage-euer.xml', 'Anlage EÜR XML')}><Download size={12} /> EÜR.xml</button>
                  <button type="button" className="btn btn-sm" onClick={() => void downloadTaxExport(`/api/v3/tax/export/ebilanz.xbrl.xml?year=${fiscalYear}`, 'statera-ebilanz-xbrl.xml', 'E-Bilanz XBRL')}><Download size={12} /> E-Bilanz XBRL</button>
                  <button type="button" className="btn btn-sm" onClick={() => void downloadTaxExport(`/api/v3/tax/export/susa.csv?year=${fiscalYear}`, 'statera-susa.csv', 'SuSa CSV')}><Download size={12} /> SuSa.csv</button>
                  <button type="button" className="btn btn-sm btn-primary" onClick={() => void downloadTaxExport(`/api/v3/tax/steuerberater-pack.zip?year=${fiscalYear}&hebesatz=${hebesatz}&dauerfrist=${dauerfrist}`, `statera-steuerberater-${fiscalYear}.zip`, 'Steuerberater Pack')}><Download size={12} /> Steuerberater .zip</button>
                </>
              )}
            </div>
          </div>

          <div className="table-wrap">
            {stmtView === 'ustva' && (
              <table className="data-table">
                <thead>
                  <tr><th>KZ</th><th>ELSTER Position</th><th>Bemessungsgrundlage</th><th>Steuer / Vorsteuer</th><th>Provenance Moves</th></tr>
                </thead>
                <tbody>
                  {cockpit.ustva_kennzahlen.map((k) => (
                    <tr key={k.kz}>
                      <td className="mono" style={{ fontWeight: 800 }}>KZ {k.kz}</td>
                      <td>{k.label}</td>
                      <td className="num">{fmtSigned(k.base_minor)}</td>
                      <td className="num" style={{ fontWeight: 700 }}>{fmtSigned(k.tax_minor)}</td>
                      <td className="mono" style={{ fontSize: 11.5, color: 'var(--ink-muted)' }}>
                        {k.source_move_ids.length > 0 ? k.source_move_ids.map((m) => `#${m}`).join(', ') : 'Derived total'}
                      </td>
                    </tr>
                  ))}
                </tbody>
              </table>
            )}
            {stmtView === 'bwa' && (
              <table className="data-table">
                <thead><tr><th>Zeile</th><th>DATEV BWA Form 01 Position</th><th>Betrag</th><th>% Umsatz</th></tr></thead>
                <tbody>
                  {cockpit.bwa_lines.map((l) => (
                    <tr key={l.line_no}>
                      <td className="mono">{l.line_no}</td>
                      <td style={{ fontWeight: l.line_no === 1300 || l.line_no === 1080 ? 700 : 400 }}>{l.label}</td>
                      <td className="num" style={{ fontWeight: 700 }}>{fmtSigned(l.amount_minor)}</td>
                      <td className="num">{(l.pct_of_revenue_tenths / 10).toFixed(1)}%</td>
                    </tr>
                  ))}
                </tbody>
              </table>
            )}
            {stmtView === 'euer' && (
              <div className="card-pad" style={{ display: 'grid', gridTemplateColumns: 'repeat(auto-fit, minmax(220px, 1fr))', gap: 10 }}>
                <div><div style={{ fontSize: 11.5, color: 'var(--ink-muted)' }}>Einnahmen 19% Netto</div><strong className="num">{fmtSigned(cockpit.eur.revenue_19_net_minor)}</strong></div>
                <div><div style={{ fontSize: 11.5, color: 'var(--ink-muted)' }}>Einnahmen 7% Netto</div><strong className="num">{fmtSigned(cockpit.eur.revenue_7_net_minor)}</strong></div>
                <div><div style={{ fontSize: 11.5, color: 'var(--ink-muted)' }}>Wareneinkauf / Material</div><strong className="num">{fmtSigned(cockpit.eur.goods_materials_minor)}</strong></div>
                <div><div style={{ fontSize: 11.5, color: 'var(--ink-muted)' }}>Personalkosten</div><strong className="num">{fmtSigned(cockpit.eur.personnel_minor)}</strong></div>
                <div><div style={{ fontSize: 11.5, color: 'var(--ink-muted)' }}>Betriebsausgaben</div><strong className="num">{fmtSigned(cockpit.eur.rent_operating_minor)}</strong></div>
                <div><div style={{ fontSize: 11.5, color: 'var(--ink-muted)' }}>Steuerlicher Gewinn (EÜR)</div><strong className="num" style={{ color: 'var(--brand)', fontSize: 16 }}>{fmtSigned(cockpit.eur.profit_minor)}</strong></div>
              </div>
            )}
            {stmtView === 'bilanz' && (
              <div className="card-pad" style={{ display: 'grid', gridTemplateColumns: '1fr 1fr', gap: 14 }}>
                <div style={{ padding: 12, background: 'var(--surface-2)', borderRadius: 'var(--radius-sm)' }}>
                  <strong>AKTIVA (HGB § 266)</strong>
                  <div style={{ display: 'flex', justifyContent: 'space-between', marginTop: 8, fontSize: 12.5 }}><span>Anlagevermögen</span><span className="num">{fmtSigned(cockpit.bilanz.fixed_assets_minor)}</span></div>
                  <div style={{ display: 'flex', justifyContent: 'space-between', marginTop: 4, fontSize: 12.5 }}><span>Vorräte &amp; Forderungen</span><span className="num">{fmtSigned(cockpit.bilanz.inventory_receivables_minor)}</span></div>
                  <div style={{ display: 'flex', justifyContent: 'space-between', marginTop: 4, fontSize: 12.5 }}><span>Kasse &amp; Bank</span><span className="num">{fmtSigned(cockpit.bilanz.cash_and_bank_minor)}</span></div>
                  <div style={{ display: 'flex', justifyContent: 'space-between', marginTop: 8, paddingTop: 6, borderTop: '1px solid var(--border)', fontWeight: 800 }}><span>Summe Aktiva</span><span className="num">{fmtSigned(cockpit.bilanz.total_aktiva_minor)}</span></div>
                </div>
                <div style={{ padding: 12, background: 'var(--surface-2)', borderRadius: 'var(--radius-sm)' }}>
                  <strong>PASSIVA (HGB § 266)</strong>
                  <div style={{ display: 'flex', justifyContent: 'space-between', marginTop: 8, fontSize: 12.5 }}><span>Eigenkapital + Jahresüberschuss</span><span className="num">{fmtSigned(cockpit.bilanz.equity_and_profit_minor)}</span></div>
                  <div style={{ display: 'flex', justifyContent: 'space-between', marginTop: 4, fontSize: 12.5 }}><span>Verbindlichkeiten &amp; USt</span><span className="num">{fmtSigned(cockpit.bilanz.liabilities_and_vat_minor)}</span></div>
                  <div style={{ display: 'flex', justifyContent: 'space-between', marginTop: 8, paddingTop: 6, borderTop: '1px solid var(--border)', fontWeight: 800 }}><span>Summe Passiva</span><span className="num">{fmtSigned(cockpit.bilanz.total_passiva_minor)}</span></div>
                </div>
              </div>
            )}
            {stmtView === 'susa' && (
              <table className="data-table">
                <thead><tr><th>Konto</th><th>Bezeichnung</th><th>Soll</th><th>Haben</th><th>Saldo</th></tr></thead>
                <tbody>
                  {cockpit.susa_rows.map((r) => (
                    <tr key={r.account_code}>
                      <td className="mono" style={{ fontWeight: 700 }}>{r.account_code}</td>
                      <td>{r.name_de}</td>
                      <td className="num">{fmtEur(r.debit_minor)}</td>
                      <td className="num">{fmtEur(r.credit_minor)}</td>
                      <td className="num" style={{ fontWeight: 700 }}>{fmtSigned(r.balance_minor)}</td>
                    </tr>
                  ))}
                </tbody>
              </table>
            )}
          </div>
        </div>
      )}

      {/* 3. Staged & Submitted Filings (2-Step ELSTER Gate) + Deduction Autopilot + Deadlines */}
      <div className="kpi-grid">
        <TaxDeductionCard kleinunternehmerEligible={cockpit?.kleinunternehmer_eligible} onNotify={onNotify} />

        <div className="card card-pad col-6">
          <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', marginBottom: 10 }}>
            <h3 className="card-title" style={{ display: 'flex', alignItems: 'center', gap: 6 }}>
              <CalendarDays size={15} style={{ color: 'var(--brand)' }} />
              Tax Deadlines (Fristenwächter) &amp; 2-Step ELSTER Log
            </h3>
            <a className="btn btn-sm" href={`/api/v3/tax/deadlines.ics?dauerfrist=${dauerfrist}`} download>
              <Download size={12} /> .ics Feed
            </a>
          </div>

          {cockpit && cockpit.filings.length > 0 && (
            <div style={{ display: 'flex', flexDirection: 'column', gap: 6, marginBottom: 12 }}>
              {cockpit.filings.slice(0, 4).map((f) => {
                const finalized = f.status === 'submitted' || f.status === 'sealed_for_manual_upload';
                return (
                  <div key={f.id} style={{ padding: '8px 10px', borderRadius: 'var(--radius-sm)', border: `1px solid ${finalized ? 'var(--ok)' : 'var(--warn)'}`, background: 'var(--surface-2)', display: 'flex', alignItems: 'center', justifyContent: 'space-between', gap: 8, flexWrap: 'wrap' }}>
                    <div>
                      <strong style={{ fontSize: 12.5 }}>{f.filing_kind.toUpperCase()} · {f.period_label}</strong>
                      <div className="mono" style={{ fontSize: 11, color: 'var(--ink-muted)' }}>
                        {finalized ? `✓ ${f.transfer_ticket}` : `Checksum ${f.xml_sha3_hex.slice(0, 14)}…`}
                      </div>
                    </div>
                    <div style={{ display: 'flex', gap: 6 }}>
                      {canFiscalExport && (
                        <button type="button" className="btn btn-sm" onClick={() => void downloadTaxExport(`/api/v3/tax/filings/${f.id}/xml`, `statera-${f.filing_kind}-${f.id}.xml`, `${f.filing_kind.toUpperCase()} #${f.id} XML`)}>XML</button>
                      )}
                      {!finalized ? (
                        canMutate ? (
                          <button type="button" className="btn btn-sm btn-primary" disabled={busy !== null} onClick={() => void confirmSubmit(f.id)}>
                            <Send size={12} /> Confirm &amp; Seal (Step 2)
                          </button>
                        ) : (
                          <span className="badge badge-warn">Staged (Step 1)</span>
                        )
                      ) : (
                        <span className="badge badge-ok">
                          <CheckCircle2 size={11} /> {f.status === 'submitted' ? 'Submitted' : 'Sealed for ELSTER'}
                        </span>
                      )}
                    </div>
                  </div>
                );
              })}
            </div>
          )}

          <div style={{ display: 'flex', flexDirection: 'column', gap: 6 }}>
            {(cockpit?.deadlines ?? []).slice(0, 4).map((d) => (
              <div key={d.id} style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', fontSize: 12, padding: '6px 8px', background: 'var(--surface-2)', borderRadius: 'var(--radius-sm)' }}>
                <div>
                  <strong>{d.title}</strong>
                  <div style={{ fontSize: 11, color: 'var(--ink-muted)' }}>{d.statutory_note}</div>
                </div>
                <span className="badge badge-neutral mono" style={{ whiteSpace: 'nowrap' }}>{d.due_date}</span>
              </div>
            ))}
          </div>
        </div>
      </div>

      {/* 4. Betriebsprüfungs-Simulator (§ 193 AO) & Auto-Generated GoBD Verfahrensdokumentation */}
      {canAuditReadiness && <TaxAuditReadinessCard ledgerVersion={data.journal_moves.length} onNotify={onNotify} />}

      <div style={{ fontSize: 11.5, color: 'var(--ink-muted)', display: 'flex', alignItems: 'center', gap: 6 }}>
        <ShieldCheck size={13} />
        <span>
          Statutory note (§ 2 StBerG): Statera prepares, validates, and exports your own company&apos;s returns from verified books (direct ELSTER ERiC bridge or 1-click Mein ELSTER XML). Always review before Step-2 submission.
        </span>
      </div>
    </div>
  );
}
