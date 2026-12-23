import { useState } from 'react';
import { ArrowLeft, CheckCircle2, FileWarning, ShieldCheck } from 'lucide-react';
import { postPublicJson } from '../api';
import { PublicLegalFooter } from '../components/PublicLegalFooter';

interface WithdrawalReceipt {
  id: number;
  order_ref: string;
  contract_kind: string;
  consumer_name: string;
  consumer_email: string;
  created_at: string;
}

const CONTRACT_KIND_LABELS: Record<string, string> = {
  online_order: 'Online-Bestellung',
  gutschein: 'Gutschein / Erlebnis-Gutschein',
  subscription: 'Abonnement / Mitgliedschaft',
  banquet: 'Event / Veranstaltung',
};

export function PublicWithdrawalView() {
  const qs = new URLSearchParams(window.location.search);
  const [step, setStep] = useState<1 | 2 | 3>(1);
  const [orderRef, setOrderRef] = useState(qs.get('ref') ?? '');
  const rawKind = qs.get('kind') ?? 'online_order';
  const [contractKind, setContractKind] = useState(rawKind in CONTRACT_KIND_LABELS ? rawKind : 'online_order');
  const [consumerName, setConsumerName] = useState('');
  const [consumerEmail, setConsumerEmail] = useState('');
  const [reason, setReason] = useState('');
  const [submitting, setSubmitting] = useState(false);
  const [error, setError] = useState('');
  const [receipt, setReceipt] = useState<{ row: WithdrawalReceipt; emailed: boolean } | null>(null);

  const handleStep1 = (e: React.FormEvent) => {
    e.preventDefault();
    if (!orderRef.trim() || !consumerName.trim() || !consumerEmail.includes('@')) {
      setError('Bitte Bestellnummer, Name und gültige E-Mail-Adresse angeben.');
      return;
    }
    setError('');
    setStep(2);
  };

  const handleConfirm = async () => {
    setSubmitting(true);
    setError('');
    try {
      const tenantParams = new URLSearchParams();
      if (qs.get('company_id')) tenantParams.set('company_id', qs.get('company_id') ?? '');
      if (qs.get('slug')) tenantParams.set('slug', qs.get('slug') ?? '');
      const tq = tenantParams.toString();
      const res = await postPublicJson<{
        ok: boolean;
        withdrawal: WithdrawalReceipt;
        durable_receipt_queued: boolean;
      }>(`/api/v3/public/withdrawal${tq ? `?${tq}` : ''}`, {
        order_ref: orderRef.trim(),
        contract_kind: contractKind,
        consumer_name: consumerName.trim(),
        consumer_email: consumerEmail.trim(),
        reason: reason.trim(),
        confirmed: true,
      });
      setReceipt({ row: res.withdrawal, emailed: res.durable_receipt_queued });
      setStep(3);
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setSubmitting(false);
    }
  };

  return (
    <main style={{ maxWidth: 640, margin: '36px auto', padding: '0 16px 40px' }}>
      <div className="card">
        <div className="card-head" style={{ background: 'var(--surface-2)' }}>
          <div style={{ display: 'flex', alignItems: 'center', gap: 10 }}>
            <FileWarning size={20} style={{ color: 'var(--brand)' }} />
            <div>
              <h1 style={{ margin: 0, fontSize: 18, fontWeight: 700 }}>Vertrag widerrufen (§ 356a BGB)</h1>
              <div style={{ fontSize: 12, color: 'var(--ink-muted)' }}>
                Elektronische Widerrufsfunktion in zwei klaren Schritten mit sofortiger Eingangsbestätigung
              </div>
            </div>
          </div>
        </div>

        <div className="card-pad" style={{ display: 'flex', flexDirection: 'column', gap: 14 }}>
          {step === 1 && (
            <form onSubmit={handleStep1} style={{ display: 'flex', flexDirection: 'column', gap: 12 }}>
              <div style={{ fontSize: 13, color: 'var(--ink-muted)' }}>
                Schritt 1 von 2: Angaben zum Vertrag, den Sie widerrufen möchten (ohne Login).
              </div>
              <div>
                <label htmlFor="w-ref" className="field-label">Bestellnummer / Gutschein-Code / Referenz *</label>
                <input
                  id="w-ref"
                  className="input"
                  required
                  value={orderRef}
                  onChange={(e) => setOrderRef(e.target.value)}
                  placeholder={`z.B. DIR-4A9B12 oder GUT-${new Date().getFullYear()}-001`}
                />
              </div>
              <div>
                <label htmlFor="w-kind" className="field-label">Vertragsart</label>
                <select id="w-kind" className="select" value={contractKind} onChange={(e) => setContractKind(e.target.value)}>
                  <option value="online_order">Online-Bestellung</option>
                  <option value="gutschein">Gutschein / Erlebnis-Gutschein</option>
                  <option value="subscription">Abonnement / Mitgliedschaft</option>
                  <option value="banquet">Event / Veranstaltung</option>
                </select>
              </div>
              <div style={{ display: 'grid', gridTemplateColumns: 'repeat(auto-fit, minmax(220px, 1fr))', gap: 10 }}>
                <div>
                  <label htmlFor="w-name" className="field-label">Ihr vollständiger Name *</label>
                  <input
                    id="w-name"
                    className="input"
                    required
                    value={consumerName}
                    onChange={(e) => setConsumerName(e.target.value)}
                    placeholder="Vor- und Nachname"
                  />
                </div>
                <div>
                  <label htmlFor="w-email" className="field-label">E-Mail für Eingangsbestätigung *</label>
                  <input
                    id="w-email"
                    className="input"
                    type="email"
                    required
                    value={consumerEmail}
                    onChange={(e) => setConsumerEmail(e.target.value)}
                    placeholder="name@beispiel.de"
                  />
                </div>
              </div>
              <div>
                <label htmlFor="w-reason" className="field-label">Hinweis (freiwillig)</label>
                <input
                  id="w-reason"
                  className="input"
                  value={reason}
                  onChange={(e) => setReason(e.target.value)}
                  placeholder="Optional (kein Grund erforderlich)"
                />
              </div>
              {error && <div role="alert" className="badge badge-danger">{error}</div>}
              <button type="submit" className="btn btn-primary btn-lg">
                Vertrag widerrufen (weiter zur Bestätigung)
              </button>
            </form>
          )}

          {step === 2 && (
            <div style={{ display: 'flex', flexDirection: 'column', gap: 12 }}>
              <div style={{ fontSize: 13, color: 'var(--ink-muted)' }}>
                Schritt 2 von 2: Bitte prüfen und bestätigen Sie Ihren Widerruf verbindlich.
              </div>
              <div
                style={{
                  padding: 14,
                  borderRadius: 'var(--radius-sm)',
                  background: 'var(--surface-2)',
                  border: '1px solid var(--border)',
                  display: 'flex',
                  flexDirection: 'column',
                  gap: 6,
                  fontSize: 13,
                }}
              >
                <div><strong>Referenz:</strong> {orderRef}</div>
                <div><strong>Vertragsart:</strong> {CONTRACT_KIND_LABELS[contractKind] ?? 'Sonstiger Vertrag'}</div>
                <div><strong>Verbraucher:</strong> {consumerName} ({consumerEmail})</div>
                {reason.trim() && <div><strong>Hinweis:</strong> {reason.trim()}</div>}
              </div>
              {error && <div role="alert" className="badge badge-danger">{error}</div>}
              <div style={{ display: 'flex', gap: 8, flexWrap: 'wrap' }}>
                <button type="button" className="btn" onClick={() => setStep(1)} disabled={submitting}>
                  <ArrowLeft size={14} className="rtl-flip" /> Zurück
                </button>
                <button
                  type="button"
                  className="btn btn-primary"
                  style={{ flex: 1 }}
                  disabled={submitting}
                  onClick={() => void handleConfirm()}
                >
                  {submitting ? 'Wird protokolliert…' : 'Widerruf bestätigen'}
                </button>
              </div>
            </div>
          )}

          {step === 3 && receipt && (
            <div style={{ textAlign: 'center', padding: '18px 8px', display: 'flex', flexDirection: 'column', gap: 10, alignItems: 'center' }}>
              <CheckCircle2 size={42} style={{ color: 'var(--ok)' }} />
              <h2 style={{ margin: 0, fontSize: 18 }}>Widerruf eingegangen &amp; protokolliert</h2>
              <p style={{ margin: 0, fontSize: 13, color: 'var(--ink-muted)', maxWidth: 460 }}>
                Ihr Widerruf für <strong>{receipt.row.order_ref}</strong> wurde am{' '}
                <span className="mono">{receipt.row.created_at}</span> unveränderbar registriert (Vorgang #{receipt.row.id}).
              </p>
              <span className="badge badge-ok">
                <ShieldCheck size={13} />{' '}
                {receipt.emailed
                  ? `Dauerhafte Eingangsbestätigung an ${receipt.row.consumer_email} für den Versand eingereiht`
                  : 'Protokoll gespeichert'}
              </span>
            </div>
          )}
        </div>
      </div>

      <PublicLegalFooter locale="de" />
    </main>
  );
}
