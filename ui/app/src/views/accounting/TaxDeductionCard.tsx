import { useState } from 'react';
import { Calculator, SlidersHorizontal } from 'lucide-react';
import { fmtEur, parseEurToMinor, postJson } from '../../api';

interface DeductionResult {
  statutory_ref: string;
  deductible_net_minor: number;
  non_deductible_net_minor: number;
  deductible_vorsteuer_minor: number;
  skr03_debit_account: number;
  compliant: boolean;
  explanation: string;
}

interface Props {
  kleinunternehmerEligible?: boolean;
  onNotify: (msg: string, isError?: boolean) => void;
}

export function TaxDeductionCard({ kleinunternehmerEligible, onNotify }: Props) {
  const [dedCat, setDedCat] = useState('bewirtung');
  const [dedNet, setDedNet] = useState('');
  const [dedDoc, setDedDoc] = useState(false);
  const [dedVendor, setDedVendor] = useState('');
  const [dedDays, setDedDays] = useState('12');
  const [busy, setBusy] = useState(false);
  const [dedRes, setDedRes] = useState<DeductionResult | null>(null);

  const runDeductionCheck = async (e: React.FormEvent) => {
    e.preventDefault();
    setBusy(true);
    try {
      const res = await postJson<{ result: DeductionResult }>('/api/v3/tax/deduction-check', {
        category: dedCat,
        net_minor: parseEurToMinor(dedNet),
        vat_rate_bps: 1900,
        documented_anlass_guests: dedDoc,
        vendor_or_note: dedVendor,
        days_or_hours: Number(dedDays) || 0,
      });
      setDedRes(res.result);
    } catch (err) {
      onNotify(String(err), true);
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="card card-pad col-6">
      <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', marginBottom: 10 }}>
        <h3 className="card-title" style={{ display: 'flex', alignItems: 'center', gap: 6 }}>
          <Calculator size={15} style={{ color: 'var(--brand)' }} />
          German Statutory Deduction Autopilot
        </h3>
        {kleinunternehmerEligible !== undefined && (
          <span className={`badge ${kleinunternehmerEligible ? 'badge-ok' : 'badge-neutral'}`}>
            § 19 UStG: {kleinunternehmerEligible ? 'Eligible' : 'Regelbesteuerung'}
          </span>
        )}
      </div>
      <form onSubmit={runDeductionCheck} style={{ display: 'flex', flexDirection: 'column', gap: 8 }}>
        <div style={{ display: 'grid', gridTemplateColumns: '1fr 1fr', gap: 8 }}>
          <select className="select" aria-label="Statutory deduction category" value={dedCat} onChange={(e) => setDedCat(e.target.value)}>
            <option value="bewirtung">Bewirtungsbeleg (70/30 · § 4 Abs. 5 Nr. 2)</option>
            <option value="gwg">GWG Immediate Write-Off (≤ €800 · § 6 Abs. 2)</option>
            <option value="geschenk">Client Gift (€50 Freigrenze · § 4 Abs. 5 Nr. 1)</option>
            <option value="reverse_charge_13b">§ 13b Reverse Charge (EU/US SaaS &amp; Ads)</option>
            <option value="home_office">Home-Office Pauschale (€6/day · max €1.260)</option>
            <option value="verpflegung">Verpflegungsmehraufwand (€14 / €28)</option>
          </select>
          <input className="input num" value={dedNet} onChange={(e) => setDedNet(e.target.value)} aria-label="Net EUR (e.g. 180.00)" placeholder="Net EUR (e.g. 180.00)" />
        </div>
        <div style={{ display: 'grid', gridTemplateColumns: '1fr auto', gap: 8, alignItems: 'center' }}>
          <input className="input" value={dedVendor} onChange={(e) => setDedVendor(e.target.value)} aria-label="Vendor / Anlass" placeholder="Vendor / Anlass" />
          {dedCat === 'home_office' || dedCat === 'verpflegung' ? (
            <input className="input num" style={{ width: 95 }} value={dedDays} onChange={(e) => setDedDays(e.target.value)} aria-label="Days/Hrs" placeholder="Days/Hrs" />
          ) : (
            <label style={{ display: 'flex', alignItems: 'center', gap: 5, fontSize: 12, whiteSpace: 'nowrap' }}>
              <input type="checkbox" checked={dedDoc} onChange={(e) => setDedDoc(e.target.checked)} />
              {dedCat === 'bewirtung' ? 'Anlass & guests documented' : 'Receipt & business purpose documented'}
            </label>
          )}
        </div>
        <button type="submit" className="btn btn-primary btn-sm" disabled={busy}>
          <SlidersHorizontal size={13} /> Evaluate Statutory Split &amp; Account
        </button>
      </form>
      {dedRes && (
        <div style={{ marginTop: 10, padding: 10, borderRadius: 'var(--radius-sm)', border: `1px solid ${dedRes.compliant ? 'var(--ok)' : 'var(--danger)'}`, background: 'var(--surface-2)', fontSize: 12 }}>
          <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', marginBottom: 4 }}>
            <strong>{dedRes.statutory_ref}</strong>
            <span className="badge badge-info">Account {dedRes.skr03_debit_account}</span>
          </div>
          <div>Deductible: <strong>{fmtEur(dedRes.deductible_net_minor)}</strong> · Non-deductible: <strong>{fmtEur(dedRes.non_deductible_net_minor)}</strong> · Vorsteuer: <strong>{fmtEur(dedRes.deductible_vorsteuer_minor)}</strong></div>
          <div style={{ color: 'var(--ink-muted)', marginTop: 4 }}>{dedRes.explanation}</div>
        </div>
      )}
    </div>
  );
}
