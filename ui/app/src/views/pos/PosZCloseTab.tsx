import { useEffect, useState } from 'react';
import { Calculator, CheckCircle2, Download, Printer, Receipt, ShieldCheck } from 'lucide-react';
import type { BootstrapPayload } from '../../types';
import { fmtEur, parseEurToMinor, postJson } from '../../api';

interface ReceiptRow {
  id: number;
  session_id: number;
  amount_minor: number;
  method: string;
  vat_rate_bps: number;
  tse_provider: string;
  tse_serial: string;
  tse_tx_number: number;
  certified_bsi: boolean;
  created_at: string;
}

interface ZCloseResp {
  ok: boolean;
  session_id: number;
  total_sales_minor: number;
  expected_drawer_cash_minor: number;
  counted_cash_minor: number;
  variance_minor: number;
  z_report_move_id?: number | null;
  next_session_id?: number | null;
  print_url: string;
}

interface Props {
  data: BootstrapPayload;
  onRefresh: () => Promise<void>;
  onNotify: (msg: string, isError?: boolean) => void;
}

export function PosZCloseTab({ data, onRefresh, onNotify }: Props) {
  const openSession = [...data.pos_sessions]
    .reverse()
    .find((s) => s.state === 'opened' || s.state === 'open');
  const expectedMinor = openSession
    ? openSession.opening_cash_minor + openSession.cash_sales_minor
    : 0;
  const [countedEur, setCountedEur] = useState('');
  const [note, setNote] = useState('');
  const [reopenNext, setReopenNext] = useState(true);
  const [closing, setClosing] = useState(false);
  const [lastClose, setLastClose] = useState<ZCloseResp | null>(null);
  const [receipts, setReceipts] = useState<ReceiptRow[]>([]);
  const [registers, setRegisters] = useState<Array<{ id: number; register_code: string; venue_name: string; adapter_kind: string; active: boolean }>>([]);
  const [regCode, setRegCode] = useState('POS-MAIN-01');
  const [regAdapter, setRegAdapter] = useState<'fiskaly_cloud_v2' | 'swissbit_usb_local' | 'dev_sandbox'>('fiskaly_cloud_v2');
  const [regEndpoint, setRegEndpoint] = useState('https://kassensichv-middleware.fiskaly.com');
  const [regTssId, setRegTssId] = useState('');
  const [regApiKey, setRegApiKey] = useState('');
  const [regApiSecret, setRegApiSecret] = useState('');

  const loadRegisters = () => {
    void fetch('/api/v3/pos/registers', { credentials: 'same-origin' })
      .then((r) => (r.ok ? r.json() : null))
      .then((j: { registers?: Array<{ id: number; register_code: string; venue_name: string; adapter_kind: string; active: boolean }> } | null) => {
        if (j?.registers) setRegisters(j.registers);
      })
      .catch(() => {});
  };

  useEffect(() => {
    setCountedEur('');
  }, [openSession?.id]);

  useEffect(() => {
    void fetch('/api/v3/pos/receipts', { credentials: 'same-origin' })
      .then((r) => (r.ok ? r.json() : null))
      .then((j: { receipts?: ReceiptRow[] } | null) => {
        if (j?.receipts) setReceipts(j.receipts);
      })
      .catch(() => {});
    loadRegisters();
  }, [data.pos_sessions.length, lastClose?.session_id]);

  const saveRegister = async (e: React.FormEvent) => {
    e.preventDefault();
    try {
      const cfg: Record<string, string> = {};
      if (regApiKey.trim()) cfg.api_key = regApiKey.trim();
      if (regApiSecret.trim()) cfg.api_secret = regApiSecret.trim();
      await postJson('/api/v3/pos/registers', {
        register_code: regCode.trim(),
        venue_name: data.venues[0]?.venue_name ?? '',
        adapter_kind: regAdapter,
        endpoint: regEndpoint.trim().replace(/\/+$/, '').replace(/\/api\/v2$/, ''),
        tss_id: regTssId.trim() || `tss-${regCode.trim().toLowerCase()}`,
        client_id: `client-${regCode.trim().toLowerCase()}`,
        config_json: JSON.stringify(cfg),
        active: true,
      });
      setRegApiKey('');
      setRegApiSecret('');
      onNotify(`Saved BSI TSE register '${regCode.trim()}' (${regAdapter})`);
      loadRegisters();
    } catch (err) {
      onNotify(String(err), true);
    }
  };

  const countedMinor = parseEurToMinor(countedEur);
  const varianceMinor = countedMinor - expectedMinor;

  const handleZClose = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!openSession) return;
    setClosing(true);
    try {
      const res = await postJson<ZCloseResp>('/api/v3/pos/sessions/z-close', {
        session_id: openSession.id,
        counted_cash_minor: countedMinor,
        note: note.trim(),
        reopen_next_shift: reopenNext,
      });
      setLastClose(res);
      setNote('');
      onNotify(
        `Z-Abschluss #${res.session_id} posted to SKR03${res.next_session_id ? ` · Shift #${res.next_session_id} opened` : ''}`
      );
      await onRefresh();
    } catch (err) {
      onNotify(String(err), true);
    } finally {
      setClosing(false);
    }
  };

  return (
    <div style={{ display: 'flex', flexDirection: 'column', gap: 16 }}>
      {/* Live Shift Cash Count & End-of-Day Z-Abschluss */}
      <div className="kpi-grid">
        <div className="card card-pad col-5">
          <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', marginBottom: 10 }}>
            <h3 className="card-title" style={{ display: 'flex', alignItems: 'center', gap: 6 }}>
              <Calculator size={15} style={{ color: 'var(--brand)' }} />
              End-of-Day Z-Abschluss (Kassensturz)
            </h3>
            {openSession && <span className="badge badge-ok">Shift #{openSession.id} Open</span>}
          </div>

          {openSession ? (
            <form onSubmit={handleZClose} style={{ display: 'flex', flexDirection: 'column', gap: 10 }}>
              <div style={{ display: 'grid', gridTemplateColumns: '1fr 1fr', gap: 8, padding: 10, background: 'var(--surface-2)', borderRadius: 'var(--radius-sm)', fontSize: 12.5 }}>
                <div>
                  <div style={{ color: 'var(--ink-muted)', fontSize: 11 }}>Opening Float</div>
                  <strong className="num">{fmtEur(openSession.opening_cash_minor)}</strong>
                </div>
                <div>
                  <div style={{ color: 'var(--ink-muted)', fontSize: 11 }}>Cash Sales (SKR03 1000)</div>
                  <strong className="num">{fmtEur(openSession.cash_sales_minor)}</strong>
                </div>
                <div>
                  <div style={{ color: 'var(--ink-muted)', fontSize: 11 }}>Card Sales (SKR03 1200)</div>
                  <strong className="num">{fmtEur(openSession.card_sales_minor)}</strong>
                </div>
                <div>
                  <div style={{ color: 'var(--ink-muted)', fontSize: 11 }}>Expected Drawer Cash</div>
                  <strong className="num" style={{ color: 'var(--brand)' }}>{fmtEur(expectedMinor)}</strong>
                </div>
              </div>

              <div>
                <label className="field-label">Physical Counted Drawer Cash (EUR)</label>
                <div style={{ display: 'flex', gap: 8, alignItems: 'center' }}>
                  <input
                    className="input num"
                    required
                    aria-label="Enter physical counted cash (e.g. 245,50)" placeholder="Enter physical counted cash (e.g. 245,50)"
                    value={countedEur}
                    onChange={(e) => setCountedEur(e.target.value)}
                  />
                  {countedEur.trim() !== '' && (
                    <span
                      className={`badge ${
                        varianceMinor === 0
                          ? 'badge-ok'
                          : Math.abs(varianceMinor) <= 500
                            ? 'badge-warn'
                            : 'badge-danger'
                      }`}
                      style={{ whiteSpace: 'nowrap' }}
                    >
                      {varianceMinor === 0
                        ? 'Exact €0,00'
                        : `${varianceMinor > 0 ? '+' : '-'}${fmtEur(Math.abs(varianceMinor))}`}
                    </span>
                  )}
                </div>
              </div>

              <div>
                <label className="field-label">Shift Note (optional · sealed in ML-DSA-65 chain)</label>
                <input
                  className="input"
                  aria-label="e.g. Late shift closed by manager" placeholder="e.g. Late shift closed by manager"
                  value={note}
                  onChange={(e) => setNote(e.target.value)}
                />
              </div>

              <label style={{ display: 'flex', alignItems: 'center', gap: 6, fontSize: 12.5 }}>
                <input type="checkbox" checked={reopenNext} onChange={(e) => setReopenNext(e.target.checked)} />
                Automatically open next shift with same cash float
              </label>

              <div style={{ display: 'flex', gap: 8, flexWrap: 'wrap' }}>
                <button type="submit" className="btn btn-primary" disabled={closing || countedEur.trim() === ''}>
                  <ShieldCheck size={14} /> {closing ? 'Posting Z-Abschluss…' : 'Post Z-Abschluss (SKR03)'}
                </button>
                <a className="btn" href="/api/v3/pos/dsfinvk.zip" target="_blank" rel="noreferrer">
                  <Download size={14} /> DSFinV-K 2.4 (.zip)
                </a>
                <a className="btn" href="/api/v3/pos/kassennachschau.zip" target="_blank" rel="noreferrer" title="§ 146b AO Unannounced Cash Audit Bundle">
                  <Download size={14} /> Kassen-Nachschau (.zip)
                </a>
              </div>
            </form>
          ) : (
            <div style={{ fontSize: 12.5, color: 'var(--ink-muted)' }}>
              No open POS shift right now. Ring a sale or open a new session to close.
            </div>
          )}

          {lastClose && (
            <div style={{ marginTop: 12, padding: 10, borderRadius: 'var(--radius-sm)', border: '1px solid var(--ok)', background: 'var(--surface-2)', fontSize: 12 }}>
              <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center' }}>
                <strong style={{ display: 'flex', alignItems: 'center', gap: 5, color: 'var(--ok)' }}>
                  <CheckCircle2 size={13} /> Z-Abschluss #{lastClose.session_id} Sealed
                </strong>
                <a className="btn btn-sm" href={lastClose.print_url} target="_blank" rel="noreferrer">
                  <Printer size={12} /> Print Z-Bon
                </a>
              </div>
              <div style={{ marginTop: 4, color: 'var(--ink-muted)' }}>
                Sales {fmtEur(lastClose.total_sales_minor)} · Counted {fmtEur(lastClose.counted_cash_minor)}
                {lastClose.z_report_move_id ? ` · Move #${lastClose.z_report_move_id}` : ''}
              </div>
            </div>
          )}

          <div style={{ marginTop: 14, paddingTop: 12, borderTop: '1px solid var(--border)' }}>
            <div style={{ fontSize: 12.5, fontWeight: 700, marginBottom: 6 }}>BSI TSE Fiscal Registers ({registers.length})</div>
            <div style={{ display: 'flex', flexDirection: 'column', gap: 5, marginBottom: 8 }}>
              {registers.map((r) => (
                <div key={r.id} className="mono" style={{ fontSize: 11.5, display: 'flex', justifyContent: 'space-between', padding: '5px 8px', background: 'var(--surface-2)', borderRadius: 6 }}>
                  <span>{r.register_code} ({r.venue_name || 'All'})</span>
                  <span className={`badge ${r.active ? 'badge-ok' : ''}`}>{r.adapter_kind}</span>
                </div>
              ))}
            </div>
            {data.session?.role === 'owner' && (
              <form onSubmit={saveRegister} style={{ display: 'grid', gridTemplateColumns: '1fr 1fr', gap: 6 }}>
                <input className="input mono" value={regCode} onChange={(e) => setRegCode(e.target.value)} aria-label="Register code" placeholder="Register code" required />
                <select className="select" value={regAdapter} onChange={(e) => setRegAdapter(e.target.value as typeof regAdapter)}>
                  <option value="fiskaly_cloud_v2">Fiskaly Cloud TSE v2</option>
                  <option value="swissbit_usb_local">Swissbit USB Local TSE</option>
                  <option value="dev_sandbox">Dev Sandbox TSE</option>
                </select>
                <input className="input mono" value={regEndpoint} onChange={(e) => setRegEndpoint(e.target.value)} aria-label="https://kassensichv-middleware.fiskaly.com" placeholder="https://kassensichv-middleware.fiskaly.com" />
                <input className="input mono" value={regTssId} onChange={(e) => setRegTssId(e.target.value)} aria-label="TSS ID / Serial" placeholder="TSS ID / Serial" />
                <input className="input mono" value={regApiKey} onChange={(e) => setRegApiKey(e.target.value)} aria-label="Fiskaly API Key (blank preserves existing)" placeholder="Fiskaly API Key (blank preserves existing)" />
                <input className="input mono" type="password" value={regApiSecret} onChange={(e) => setRegApiSecret(e.target.value)} aria-label="Fiskaly API Secret (blank preserves)" placeholder="Fiskaly API Secret (blank preserves)" />
                <button type="submit" className="btn btn-sm btn-primary" style={{ gridColumn: '1 / -1' }}>Save BSI TSE Register</button>
              </form>
            )}
          </div>
        </div>

        {/* All POS Sessions + Print Z-Report */}
        <div className="card col-7">
          <div className="card-head">
            <h3 className="card-title">POS Sessions &amp; GoBD Z-Reports ({data.pos_sessions.length})</h3>
            <a className="btn btn-sm" href="/api/v3/pos/receipts/latest/print.html" target="_blank" rel="noreferrer">
              <Printer size={13} /> Print Latest 80mm Bon
            </a>
          </div>
          <div className="table-wrap">
            <table className="data-table">
              <thead>
                <tr>
                  <th>Shift</th>
                  <th>State</th>
                  <th>Float</th>
                  <th>Cash</th>
                  <th>Card</th>
                  <th>Z-Bon</th>
                </tr>
              </thead>
              <tbody>
                {[...data.pos_sessions].reverse().map((s) => (
                  <tr key={s.id}>
                    <td className="mono" style={{ fontWeight: 700 }}>#{s.id}</td>
                    <td>
                      <span className={`badge ${s.state === 'opened' || s.state === 'open' ? 'badge-ok' : 'badge-neutral'}`}>
                        {s.state}
                      </span>
                    </td>
                    <td className="num">{fmtEur(s.opening_cash_minor)}</td>
                    <td className="num">{fmtEur(s.cash_sales_minor)}</td>
                    <td className="num">{fmtEur(s.card_sales_minor)}</td>
                    <td>
                      <a
                        className="btn btn-sm"
                        href={`/api/v3/pos/sessions/${s.id}/z-report.html`}
                        target="_blank"
                        rel="noreferrer"
                      >
                        <Printer size={12} /> {s.z_report_posted ? 'Z-Bon' : 'X-Bon'}
                      </a>
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        </div>
      </div>

      {/* Recent KassenSichV 80mm Printable Receipts */}
      <div className="card">
        <div className="card-head">
          <h3 className="card-title" style={{ display: 'flex', alignItems: 'center', gap: 6 }}>
            <Receipt size={15} /> Recent KassenSichV Receipts (80mm Thermal Print Ready · {receipts.length})
          </h3>
        </div>
        <div className="table-wrap">
          <table className="data-table">
            <thead>
              <tr>
                <th>Beleg</th>
                <th>Shift</th>
                <th>Method</th>
                <th>Gross</th>
                <th>MwSt</th>
                <th>TSE TX #</th>
                <th>80mm Thermal</th>
              </tr>
            </thead>
            <tbody>
              {receipts.map((r) => (
                <tr key={r.id}>
                  <td className="mono" style={{ fontWeight: 700 }}>#{r.id}</td>
                  <td className="mono">#{r.session_id}</td>
                  <td><span className="badge badge-neutral">{r.method.toUpperCase()}</span></td>
                  <td className="num" style={{ fontWeight: 700 }}>{fmtEur(r.amount_minor)}</td>
                  <td className="num">{(r.vat_rate_bps / 100).toFixed(0)}%</td>
                  <td className="mono" style={{ fontSize: 11.5 }}>
                    #{r.tse_tx_number} · {r.certified_bsi ? 'BSI' : 'Sandbox'}
                  </td>
                  <td>
                    <a
                      className="btn btn-sm"
                      href={`/api/v3/pos/receipts/${r.id}/print.html`}
                      target="_blank"
                      rel="noreferrer"
                    >
                      <Printer size={12} /> Print 80mm
                    </a>
                  </td>
                </tr>
              ))}
              {receipts.length === 0 && (
                <tr>
                  <td colSpan={7} style={{ textAlign: 'center', color: 'var(--ink-muted)', padding: 18 }}>
                    No paid receipts yet: check out any table to generate a KassenSichV 80mm receipt.
                  </td>
                </tr>
              )}
            </tbody>
          </table>
        </div>
      </div>
    </div>
  );
}
