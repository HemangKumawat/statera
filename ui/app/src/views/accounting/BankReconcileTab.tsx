import { useState } from 'react';
import { CheckCircle2, Landmark, Send } from 'lucide-react';
import type { BankTransaction, BootstrapPayload } from '../../types';
import { fmtEur, fmtShortDate, parseEurToMinor, postJson } from '../../api';

interface Props {
  data: BootstrapPayload;
  onRefresh: () => Promise<void>;
  onNotify: (msg: string, isError?: boolean) => void;
  onOpenCamt: () => void;
}

export function BankReconcileTab({ data, onRefresh, onNotify, onOpenCamt }: Props) {
  const canMutate = Boolean(data.capabilities?.mutate_ledger);
  const [selectedTxId, setSelectedTxId] = useState<number>(
    data.bank_transactions.find((t) => !t.matched_ref)?.id ?? data.bank_transactions[0]?.id ?? 0
  );
  const [sepaCreditor, setSepaCreditor] = useState('');
  const [sepaIban, setSepaIban] = useState('DE44500105175407324931');
  const [sepaEur, setSepaEur] = useState('1420.50');
  const [sepaStepupToken, setSepaStepupToken] = useState('');
  const [sepaBoundMsgId, setSepaBoundMsgId] = useState('');
  const [totpCode, setTotpCode] = useState('');
  const [cosignBusy, setCosignBusy] = useState(false);

  const mintTotpStepup = async () => {
    if (!totpCode.trim()) {
      onNotify('Enter your 6-digit TOTP authenticator code to mint a SEPA co-sign token', true);
      return;
    }
    const amt = parseEurToMinor(sepaEur);
    const mid = `PAIN-${Date.now().toString().slice(-6)}`;
    setCosignBusy(true);
    try {
      const res = await postJson<{ stepup_token?: string; msg_id?: string }>('/api/v3/auth/totp/stepup', {
        code: totpCode.trim(),
        action: 'approve_sepa',
        sepa_msg_id: mid,
        sepa_iban: sepaIban.trim(),
        sepa_amount_minor: amt,
      });
      if (res.stepup_token) {
        setSepaStepupToken(res.stepup_token);
        setSepaBoundMsgId(res.msg_id ?? mid);
        setTotpCode('');
        onNotify(`Co-signed SEPA token bound to ${res.msg_id ?? mid} & ${fmtEur(amt)} (180s TTL)`);
      }
    } catch (err) {
      onNotify(String(err), true);
    } finally {
      setCosignBusy(false);
    }
  };

  const activeTx: BankTransaction | undefined =
    data.bank_transactions.find((t) => t.id === selectedTxId) ?? data.bank_transactions[0];

  const reconcileWith = async (tx: BankTransaction, matchedRef: string) => {
    try {
      const res = await postJson<{ move_id?: number }>(`/api/v2/bank/transactions/${tx.id}/reconcile`, {
        matched_ref: matchedRef,
      });
      onNotify(`Reconciled ${fmtEur(tx.amount_minor)} → ${matchedRef} (SKR03 Move #${res.move_id ?? ''})`);
      await onRefresh();
    } catch (err) {
      onNotify(String(err), true);
    }
  };

  const handleSepaBatch = async (e: React.FormEvent) => {
    e.preventDefault();
    try {
      const res = await postJson<{ batch?: { outcome: string; msg_id: string } }>('/api/v2/bank/sepa-batch', {
        msg_id: sepaBoundMsgId || `PAIN-${Date.now().toString().slice(-6)}`,
        creditor_name: sepaCreditor.trim(),
        creditor_iban: sepaIban.trim(),
        amount_minor: parseEurToMinor(sepaEur),
        remittance: `Payment ${sepaCreditor.trim()}`,
        stepup_token: sepaStepupToken.trim() || undefined,
      });
      setSepaCreditor('');
      setSepaStepupToken('');
      setSepaBoundMsgId('');
      onNotify(`SEPA pain.001 ${res.batch?.msg_id ?? ''}: ${res.batch?.outcome ?? 'ok'}`);
      await onRefresh();
    } catch (err) {
      onNotify(String(err), true);
    }
  };

  return (
    <div style={{ display: 'grid', gridTemplateColumns: 'minmax(0, 1.15fr) minmax(0, 0.85fr)', gap: 16 }}>
      <div className="card">
        <div className="card-head">
          <div style={{ display: 'flex', alignItems: 'center', gap: 8 }}>
            <Landmark size={16} style={{ color: 'var(--brand)' }} />
            <h3 className="card-title">Bank Statement Lines (CAMT.053 / EBICS)</h3>
          </div>
          {canMutate && (
            <button className="btn btn-sm" onClick={onOpenCamt}>
              Import CAMT.053 XML
            </button>
          )}
        </div>
        <div className="table-wrap">
          <table className="data-table">
            <thead>
              <tr>
                <th>Date</th>
                <th>Remittance</th>
                <th>Amount</th>
                <th>Status</th>
              </tr>
            </thead>
            <tbody>
              {data.bank_transactions.map((tx) => {
                const matched = Boolean(tx.matched_ref);
                return (
                  <tr
                    key={tx.id}
                    role="button"
                    tabIndex={0}
                    onClick={() => setSelectedTxId(tx.id)}
                    onKeyDown={(e) => { if (e.key === 'Enter' || e.key === ' ') { e.preventDefault(); setSelectedTxId(tx.id); } }}
                    style={{
                      cursor: 'pointer',
                      background: activeTx?.id === tx.id ? 'var(--brand-soft)' : undefined,
                    }}
                  >
                    <td className="num" style={{ fontSize: 12.5 }}>{fmtShortDate(tx.booking_date)}</td>
                    <td>
                      <div style={{ fontWeight: 600, fontSize: 13 }}>{tx.remittance_info || tx.bank_tx_id}</div>
                      <div className="mono" style={{ fontSize: 11, color: 'var(--ink-muted)' }}>{tx.bank_tx_id}</div>
                    </td>
                    <td className="num" style={{ fontWeight: 700, color: tx.is_credit ? 'var(--ok)' : 'var(--danger)' }}>
                      {tx.is_credit ? '+' : '−'}
                      {fmtEur(tx.amount_minor)}
                    </td>
                    <td>
                      {matched ? (
                        <span className="badge badge-ok">
                          <CheckCircle2 size={11} /> {tx.matched_ref}
                        </span>
                      ) : (
                        <span className="badge badge-warn">Unmatched</span>
                      )}
                    </td>
                  </tr>
                );
              })}
            </tbody>
          </table>
        </div>
      </div>

      <div style={{ display: 'flex', flexDirection: 'column', gap: 16 }}>
        <div className="card card-pad">
          <h3 className="card-title" style={{ marginBottom: 12 }}>Reconcile Selected Line</h3>
          {activeTx ? (
            <div style={{ display: 'flex', flexDirection: 'column', gap: 12 }}>
              <div style={{ padding: 12, borderRadius: 'var(--radius-sm)', background: 'var(--surface-2)' }}>
                <div style={{ display: 'flex', justifyContent: 'space-between' }}>
                  <span style={{ fontWeight: 700 }}>{activeTx.remittance_info}</span>
                  <strong className="num" style={{ color: activeTx.is_credit ? 'var(--ok)' : 'var(--danger)' }}>
                    {activeTx.is_credit ? '+' : '−'}
                    {fmtEur(activeTx.amount_minor)}
                  </strong>
                </div>
                <div style={{ fontSize: 12, color: 'var(--ink-muted)', marginTop: 4 }}>
                  Booked {fmtShortDate(activeTx.booking_date)} · IBAN {activeTx.bank_account}
                </div>
              </div>

              {activeTx.matched_ref ? (
                <div className="badge badge-ok" style={{ padding: '8px 12px' }}>
                  <CheckCircle2 size={14} /> Matched to {activeTx.matched_ref} (GL Move #{activeTx.move_id ?? 'posted'})
                </div>
              ) : (
                <div style={{ display: 'flex', flexDirection: 'column', gap: 8 }}>
                  {data.orders.map((ord) => (
                    <div
                      key={ord.id}
                      style={{
                        display: 'flex',
                        alignItems: 'center',
                        justifyContent: 'space-between',
                        padding: '8px 10px',
                        border: '1px solid var(--border)',
                        borderRadius: 'var(--radius-sm)',
                      }}
                    >
                      <div>
                        <div style={{ fontWeight: 600, fontSize: 13 }}>{ord.reference} · {ord.buyer_name}</div>
                        <div className="num" style={{ fontSize: 12, color: 'var(--ink-muted)' }}>
                          {fmtEur(ord.gross_total_minor)} ({ord.state})
                        </div>
                      </div>
                      {canMutate && (
                        <button className="btn btn-sm btn-ok" onClick={() => void reconcileWith(activeTx, ord.reference)}>
                          Match
                        </button>
                      )}
                    </div>
                  ))}
                  {canMutate && (
                    <button
                      className="btn btn-sm"
                      onClick={() => void reconcileWith(activeTx, `DIRECT-${activeTx.bank_tx_id}`)}
                    >
                      Post Direct Bank Settlement (SKR03 1200)
                    </button>
                  )}
                </div>
              )}
            </div>
          ) : (
            <div style={{ color: 'var(--ink-muted)', fontSize: 13 }}>Select a bank line on the left.</div>
          )}
        </div>

        {canMutate && (
          <div className="card card-pad">
            <h3 className="card-title" style={{ marginBottom: 10 }}>
              Outbound SEPA Transfer (pain.001 · Server Passkey/TOTP Dual-Control)
            </h3>
            <form onSubmit={handleSepaBatch} style={{ display: 'flex', flexDirection: 'column', gap: 8 }}>
              <input
                className="input"
                required
                aria-label="Supplier / Creditor name (e.g. Wholesale Foods GmbH)" placeholder="Supplier / Creditor name (e.g. Wholesale Foods GmbH)"
                value={sepaCreditor}
                onChange={(e) => setSepaCreditor(e.target.value)}
              />
              <div style={{ display: 'grid', gridTemplateColumns: '1.5fr 1fr', gap: 8 }}>
                <input className="input mono" required value={sepaIban} onChange={(e) => setSepaIban(e.target.value)} />
                <input className="input num" required value={sepaEur} onChange={(e) => setSepaEur(e.target.value)} />
              </div>
              <div style={{ display: 'flex', gap: 6 }}>
                <input className="input mono" style={{ width: 120 }} aria-label="6-digit TOTP" placeholder="6-digit TOTP" value={totpCode} onChange={(e) => setTotpCode(e.target.value)} />
                <button type="button" className="btn btn-sm" disabled={cosignBusy} onClick={() => void mintTotpStepup()}>
                  {cosignBusy ? 'Verifying…' : 'Co-Sign Step-Up'}
                </button>
              </div>
              <input
                className="input mono"
                aria-label="Server-minted WebAuthn / TOTP stepup_token (auto-filled above or paste)" placeholder="Server-minted WebAuthn / TOTP stepup_token (auto-filled above or paste)"
                value={sepaStepupToken}
                onChange={(e) => setSepaStepupToken(e.target.value)}
              />
              <button type="submit" className="btn btn-primary btn-sm">
                <Send size={13} /> Sign &amp; Queue SEPA Batch (ML-DSA-65)
              </button>
            </form>
          </div>
        )}
      </div>
    </div>
  );
}
