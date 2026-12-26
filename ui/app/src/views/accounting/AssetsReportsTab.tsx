import { useState } from 'react';
import { RefreshCw } from 'lucide-react';
import type { BootstrapPayload } from '../../types';
import { fmtEur, humanizeEnum, parseEurToMinor, postJson } from '../../api';

interface Props {
  mode: 'assets' | 'reports' | 'ledger';
  data: BootstrapPayload;
  onRefresh: () => Promise<void>;
  onNotify: (msg: string, isError?: boolean) => void;
}

export function AssetsReportsTab({ mode, data, onRefresh, onNotify }: Props) {
  const canMutate = Boolean(data.capabilities?.mutate_ledger);
  const [assetName, setAssetName] = useState('');
  const [assetAcq, setAssetAcq] = useState('12000.00');
  const [assetPeriods, setAssetPeriods] = useState('60');
  const [subCust, setSubCust] = useState('');
  const [subPlan, setSubPlan] = useState('');
  const [subPrice, setSubPrice] = useState('950.00');

  const presetLower = (data.company?.preset ?? '').toLowerCase();
  const isSkr04Like = ['skr04', 'gmbh_skr04', 'skr42', 'ngo_skr42', 'de_skr04', 'de_skr42', 'de_uni_drittmittel'].includes(presetLower);
  const chartLabel = presetLower.includes('skr42') || presetLower.includes('ngo') ? 'SKR42' : presetLower.includes('drittmittel') ? 'Drittmittel' : isSkr04Like ? 'SKR04' : 'SKR03';
  const isHospitality = Boolean(data.modules?.allowed_routes?.includes('pos') || data.modules?.allowed_routes?.includes('banquet'));
  const totalRevenue = data.trial_balance
    .filter((a) => (isSkr04Like ? a.code >= 4000 && a.code < 5000 : a.code >= 8000 && a.code < 9000))
    .reduce((s, a) => s + Math.max(0, a.credit_minor - a.debit_minor), 0);
  const totalVatOut = data.trial_balance
    .filter((a) => (isSkr04Like ? a.code === 3806 || a.code === 3801 : a.code === 1776 || a.code === 1771))
    .reduce((s, a) => s + Math.max(0, a.credit_minor - a.debit_minor), 0);
  const totalBankCash = data.trial_balance
    .filter((a) => (isSkr04Like ? a.code === 1600 || a.code === 1800 : a.code === 1000 || a.code === 1200))
    .reduce((s, a) => s + Math.max(0, a.debit_minor - a.credit_minor), 0);
  const totalAr = data.trial_balance
    .filter((a) => (isSkr04Like ? a.code === 1200 : a.code === 1400))
    .reduce((s, a) => s + Math.max(0, a.debit_minor - a.credit_minor), 0);

  if (mode === 'assets') {
    return (
      <div style={{ display: 'grid', gridTemplateColumns: 'repeat(auto-fit, minmax(340px, 1fr))', gap: 16 }}>
        <div className="card">
          <div className="card-head">
            <h3 className="card-title">Fixed Assets &amp; AfA Depreciation ({chartLabel} {isSkr04Like ? '6220/440' : '4830/200'})</h3>
          </div>
          <div className="card-pad" style={{ display: 'flex', flexDirection: 'column', gap: 10 }}>
            {(data.fixed_assets ?? []).map((a) => (
              <div key={a.id} style={{ padding: 10, border: '1px solid var(--border)', borderRadius: 'var(--radius-sm)' }}>
                <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center' }}>
                  <strong>{a.name}</strong>
                  <span className="badge badge-info">{a.periods_posted}/{a.periods_total} mo</span>
                </div>
                <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', marginTop: 6 }}>
                  <span className="num" style={{ fontSize: 12.5, color: 'var(--ink-muted)' }}>
                    Acq {fmtEur(a.acquisition_minor)} · Monthly {fmtEur(a.schedule_minor[a.periods_posted] ?? 0)}
                  </span>
                  {canMutate && (
                    <button type="button"
                      className="btn btn-sm"
                      onClick={async () => {
                        try {
                          await postJson(`/api/v2/assets/${a.id}/depreciate`);
                          onNotify(`Posted monthly AfA depreciation for ${a.name}`);
                          await onRefresh();
                        } catch (err) {
                          onNotify(String(err), true);
                        }
                      }}
                    >
                      Post Monthly AfA
                    </button>
                  )}
                </div>
              </div>
            ))}
            {canMutate && (
            <form
              onSubmit={async (e) => {
                e.preventDefault();
                try {
                  await postJson('/api/v2/assets', {
                    name: assetName.trim(),
                    acquisition_minor: parseEurToMinor(assetAcq),
                    periods_total: Number.parseInt(assetPeriods, 10) || 60,
                  });
                  setAssetName('');
                  onNotify(`Registered asset '${assetName.trim()}'`);
                  await onRefresh();
                } catch (err) {
                  onNotify(String(err), true);
                }
              }}
              style={{ display: 'flex', gap: 6, flexWrap: 'wrap', marginTop: 4 }}
            >
              <input className="input" style={{ flex: 2, minWidth: 140 }} required aria-label={isHospitality ? 'New kitchen equipment' : 'New capital asset'} placeholder={isHospitality ? 'New kitchen equipment...' : 'New equipment or asset...'} value={assetName} onChange={(e) => setAssetName(e.target.value)} />
              <input className="input num" style={{ width: 95 }} aria-label="Acquisition cost EUR" value={assetAcq} onChange={(e) => setAssetAcq(e.target.value)} />
              <input className="input num" style={{ width: 65 }} aria-label="Depreciation months" value={assetPeriods} onChange={(e) => setAssetPeriods(e.target.value)} title="Months" />
              <button type="submit" className="btn btn-primary btn-sm">Add Asset</button>
            </form>
            )}
          </div>
        </div>

        <div className="card">
          <div className="card-head">
            <h3 className="card-title">{isHospitality ? 'Recurring Retainers & Catering Contracts' : 'Recurring Retainers & Subscriptions'}</h3>
          </div>
          <div className="card-pad" style={{ display: 'flex', flexDirection: 'column', gap: 10 }}>
            {(data.subscriptions ?? []).map((s) => (
              <div key={s.id} style={{ padding: 10, border: '1px solid var(--border)', borderRadius: 'var(--radius-sm)' }}>
                <div style={{ display: 'flex', justifyContent: 'space-between' }}>
                  <strong>{s.plan_name}</strong>
                  <span className="num" style={{ fontWeight: 700 }}>{fmtEur(s.recurring_minor)}/mo</span>
                </div>
                <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', marginTop: 6 }}>
                  <span style={{ fontSize: 12, color: 'var(--ink-muted)' }}>
                    {s.customer_name} · Billed: {s.billed_periods.join(', ') || 'none'}
                  </span>
                  {canMutate && (
                    <button type="button"
                      className="btn btn-sm btn-ok"
                      onClick={async () => {
                        try {
                          const nowD = new Date();
                          const curYm = nowD.getFullYear() * 100 + (nowD.getMonth() + 1);
                          const maxBilled = s.billed_periods.length > 0 ? Math.max(...s.billed_periods) : 0;
                          const nextPeriod = maxBilled > 0
                            ? (maxBilled % 100 === 12 ? (Math.floor(maxBilled / 100) + 1) * 100 + 1 : maxBilled + 1)
                            : curYm;
                          await postJson(`/api/v2/subscriptions/${s.id}/bill`, { period_id: nextPeriod });
                          onNotify(`Billed ${s.plan_name} for ${nextPeriod}`);
                          await onRefresh();
                        } catch (err) {
                          onNotify(String(err), true);
                        }
                      }}
                    >
                      <RefreshCw size={12} /> Bill Period
                    </button>
                  )}
                </div>
              </div>
            ))}
            {canMutate && (
            <form
              onSubmit={async (e) => {
                e.preventDefault();
                try {
                  await postJson('/api/v2/subscriptions', {
                    customer_name: subCust.trim(),
                    plan_name: subPlan.trim(),
                    recurring_minor: parseEurToMinor(subPrice),
                  });
                  setSubCust('');
                  setSubPlan('');
                  onNotify('Created recurring contract');
                  await onRefresh();
                } catch (err) {
                  onNotify(String(err), true);
                }
              }}
              style={{ display: 'flex', gap: 6, flexWrap: 'wrap', marginTop: 4 }}
            >
              <input className="input" style={{ flex: 1, minWidth: 110 }} required aria-label="Client" placeholder="Client" value={subCust} onChange={(e) => setSubCust(e.target.value)} />
              <input className="input" style={{ flex: 1, minWidth: 120 }} required aria-label="Plan name" placeholder="Plan name" value={subPlan} onChange={(e) => setSubPlan(e.target.value)} />
              <input className="input num" style={{ width: 85 }} aria-label="Monthly recurring price EUR" value={subPrice} onChange={(e) => setSubPrice(e.target.value)} />
              <button type="submit" className="btn btn-primary btn-sm">Add</button>
            </form>
            )}
          </div>
        </div>

        <div className="card">
          <div className="card-head">
            <h3 className="card-title">Draft Proposals &amp; Approvals Queue</h3>
          </div>
          <div className="card-pad" style={{ display: 'flex', flexDirection: 'column', gap: 8 }}>
            {(data.approvals ?? []).map((p) => (
              <div key={p.id} style={{ padding: 10, border: '1px solid var(--border)', borderRadius: 'var(--radius-sm)', display: 'flex', justifyContent: 'space-between', alignItems: 'center', gap: 10 }}>
                <div>
                  <div style={{ fontWeight: 600, fontSize: 13 }}>{p.summary}</div>
                  <div style={{ fontSize: 11.5, color: 'var(--ink-muted)' }}>{p.agent_name} · {humanizeEnum(p.kind)}</div>
                </div>
                {p.status === 'approved' ? (
                  <span className="badge badge-ok">Approved</span>
                ) : canMutate ? (
                  <button type="button"
                    className="btn btn-sm btn-primary"
                    onClick={async () => {
                      try {
                        await postJson(`/api/v2/approvals/${p.id}/approve`);
                        onNotify(`Approved proposal #${p.id}`);
                        await onRefresh();
                      } catch (err) {
                        onNotify(String(err), true);
                      }
                    }}
                  >
                    Approve
                  </button>
                ) : (
                  <span className="badge badge-warn">{humanizeEnum(p.status)}</span>
                )}
              </div>
            ))}
            {(data.approvals ?? []).length === 0 && (
              <div style={{ fontSize: 12.5, color: 'var(--ink-muted)' }}>
                All draft agent/manager proposals are cleared.
              </div>
            )}
          </div>
        </div>
      </div>
    );
  }

  if (mode === 'reports') {
    return (
      <div style={{ display: 'flex', flexDirection: 'column', gap: 16 }}>
        <div className="kpi-grid">
          {[
            { label: `Net Revenue (${chartLabel} ${isSkr04Like ? '4xxx' : '8xxx'})`, val: totalRevenue },
            { label: `Bank & Cash (${isSkr04Like ? '1600 / 1800' : '1000 / 1200'})`, val: totalBankCash },
            { label: `Accounts Receivable (${isSkr04Like ? '1200' : '1400'})`, val: totalAr },
            { label: 'VAT Output Liability (UStVA)', val: totalVatOut },
          ].map((m) => (
            <div key={m.label} className="card card-pad col-3">
              <div style={{ fontSize: 12, color: 'var(--ink-muted)', fontWeight: 600 }}>{m.label}</div>
              <div className="num" style={{ fontSize: 22, fontWeight: 800, marginTop: 6 }}>{fmtEur(m.val)}</div>
            </div>
          ))}
        </div>

        <div className="card">
          <div className="card-head">
            <h3 className="card-title">{chartLabel} Trial Balance (Summen- und Saldenliste)</h3>
            <span className="badge badge-ok">
              Balanced: Debit {fmtEur(data.verification?.total_debit_minor ?? 0)} = Credit {fmtEur(data.verification?.total_credit_minor ?? 0)}
            </span>
          </div>
          <div className="table-wrap">
            <table className="data-table">
              <thead>
                <tr>
                  <th>Account</th>
                  <th>Name</th>
                  <th style={{ textAlign: 'end' }}>Debit (Soll)</th>
                  <th style={{ textAlign: 'end' }}>Credit (Haben)</th>
                  <th style={{ textAlign: 'end' }}>Net Balance</th>
                </tr>
              </thead>
              <tbody>
                {data.trial_balance.map((r) => (
                  <tr key={r.account_id}>
                    <td className="mono" style={{ fontWeight: 700 }}>{r.code}</td>
                    <td>{r.name}</td>
                    <td className="num" style={{ textAlign: 'end' }}>{fmtEur(r.debit_minor)}</td>
                    <td className="num" style={{ textAlign: 'end' }}>{fmtEur(r.credit_minor)}</td>
                    <td className="num" style={{ textAlign: 'end', fontWeight: 700 }}>
                      {fmtEur(Math.abs(r.debit_minor - r.credit_minor))} {r.debit_minor >= r.credit_minor ? 'S' : 'H'}
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        </div>
      </div>
    );
  }

  return (
    <div style={{ display: 'flex', flexDirection: 'column', gap: 12 }}>
      {data.journal_moves.map((mv) => (
        <div key={mv.id} className="card">
          <div className="card-head" style={{ padding: '10px 16px' }}>
            <div>
              <strong className="mono">#{mv.id} · {mv.reference}</strong>
              <span className={`badge ${mv.state === 'posted' ? 'badge-ok' : mv.state === 'draft' ? 'badge-warn' : mv.state === 'cancelled' || mv.state === 'reversed' ? 'badge-danger' : 'badge-neutral'}`} style={{ marginInlineStart: 8 }}>{humanizeEnum(mv.state)}</span>
            </div>
            <span className="num" style={{ fontWeight: 700 }}>
              {fmtEur(mv.total_debit_minor)} = {fmtEur(mv.total_credit_minor)}
            </span>
          </div>
          <div className="table-wrap">
          <table className="data-table">
            <tbody>
              {mv.lines.map((l, idx) => (
                <tr key={idx}>
                  <td className="mono" style={{ width: 90 }}>{l.account_code}</td>
                  <td>{l.account_name}</td>
                  <td className="num" style={{ textAlign: 'end', width: 130 }}>
                    {l.debit_minor > 0 ? fmtEur(l.debit_minor) : ''}
                  </td>
                  <td className="num" style={{ textAlign: 'end', width: 130 }}>
                    {l.credit_minor > 0 ? fmtEur(l.credit_minor) : ''}
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
          </div>
        </div>
      ))}
    </div>
  );
}
