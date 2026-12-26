import { useEffect, useRef, useState } from 'react';
import { CheckCircle2, Landmark, Send, Upload } from 'lucide-react';
import type { BankTransaction, BootstrapPayload } from '../../types';
import { fmtEur, fmtShortDate, humanizeEnum, parseEurToMinor, postJson } from '../../api';
import { browserSupportsWebAuthn, requestPasskeyStepupToken } from '../../webauthn';

interface Props {
  data: BootstrapPayload;
  onRefresh: () => Promise<void>;
  onNotify: (msg: string, isError?: boolean) => void;
  onOpenCamt: () => void;
  sepaPrefill?: { creditor: string; iban: string; amountEur: string } | null;
  onClearSepaPrefill?: () => void;
}

export function BankReconcileTab({ data, onRefresh, onNotify, onOpenCamt, sepaPrefill, onClearSepaPrefill }: Props) {
  const canMutate = Boolean(data.capabilities?.mutate_ledger);
  const presetLower = (data.company?.preset ?? '').toLowerCase();
  const isSkr04Like = ['skr04', 'gmbh_skr04', 'skr42', 'ngo_skr42', 'de_skr04', 'de_skr42', 'de_uni_drittmittel'].includes(presetLower);
  const chartLabel = presetLower.includes('skr42') || presetLower.includes('ngo') ? 'SKR42' : presetLower.includes('drittmittel') ? 'Drittmittel' : isSkr04Like ? 'SKR04' : 'SKR03';
  const [selectedTxId, setSelectedTxId] = useState<number>(
    data.bank_transactions.find((t) => !t.matched_ref)?.id ?? data.bank_transactions[0]?.id ?? 0
  );
  const [sepaCreditor, setSepaCreditor] = useState('');
  const [sepaIban, setSepaIban] = useState('');
  const [sepaTown, setSepaTown] = useState('');
  const [sepaCountry, setSepaCountry] = useState('DE');
  const [sepaEur, setSepaEur] = useState('');
  const [sepaVopStatus, setSepaVopStatus] = useState<'unchecked' | 'match' | 'close_match' | 'no_match'>('unchecked');
  const vopDispatchAllowed = sepaVopStatus === 'match' || sepaVopStatus === 'close_match';
  const [sepaStepupToken, setSepaStepupToken] = useState('');
  const [sepaBoundMsgId, setSepaBoundMsgId] = useState('');
  const [totpCode, setTotpCode] = useState('');
  const [cosignBusy, setCosignBusy] = useState(false);
  const [csvBusy, setCsvBusy] = useState(false);
  const bankCsvInputRef = useRef<HTMLInputElement | null>(null);

  const handleImportBankCsv = async (file?: File) => {
    if (!file) return;
    setCsvBusy(true);
    try {
      const csv_text = await file.text();
      const res = await postJson<{ imported?: number; matched_invoices?: number; report?: { imported?: number; matched_invoices?: number } }>(
        '/api/v2/bank/import-csv',
        { bank_account: data.company.iban, csv_text, csv: csv_text }
      );
      const imported = res.report?.imported ?? res.imported ?? 0;
      const matched = res.report?.matched_invoices ?? res.matched_invoices ?? 0;
      onNotify(`Bank CSV imported: ${imported} line(s), ${matched} auto-matched`);
      await onRefresh();
    } catch (err) {
      onNotify(err instanceof Error ? err.message : String(err), true);
    } finally {
      setCsvBusy(false);
      if (bankCsvInputRef.current) bankCsvInputRef.current.value = '';
    }
  };

  useEffect(() => {
    if (!sepaPrefill) return;
    setSepaCreditor(sepaPrefill.creditor);
    setSepaIban(sepaPrefill.iban);
    setSepaEur(sepaPrefill.amountEur);
    setSepaTown('');
    setSepaVopStatus('unchecked');
    setSepaStepupToken('');
    setSepaBoundMsgId('');
    onClearSepaPrefill?.();
  }, [sepaPrefill, onClearSepaPrefill]);

  const mintPasskeyStepup = async () => {
    const amt = parseEurToMinor(sepaEur);
    if (!vopDispatchAllowed) {
      onNotify('Confirm Verification of Payee (Match or Close Match override) before co-signing', true);
      return;
    }
    if (!sepaIban.trim() || amt <= 0) {
      onNotify('Enter Creditor IBAN and Amount before passkey co-signing', true);
      return;
    }
    const mid = `PAIN-${Date.now().toString().slice(-6)}`;
    setCosignBusy(true);
    try {
      const tok = await requestPasskeyStepupToken({
        action: 'approve_sepa',
        sepa_msg_id: mid,
        sepa_iban: sepaIban.trim(),
        sepa_amount_minor: amt,
        sepa_vop_status: sepaVopStatus,
        sepa_allow_close_match_override: sepaVopStatus === 'close_match',
      });
      setSepaStepupToken(tok);
      setSepaBoundMsgId(mid);
      onNotify(`Passkey co-signed SEPA token bound to ${mid} & ${fmtEur(amt)} (180s TTL)`);
    } catch (err) {
      onNotify(err instanceof Error ? err.message : String(err), true);
    } finally {
      setCosignBusy(false);
    }
  };

  const mintTotpStepup = async () => {
    if (!vopDispatchAllowed) {
      onNotify('Confirm Verification of Payee (Match or Close Match override) before co-signing', true);
      return;
    }
    if (!totpCode.trim()) {
      onNotify('Enter your 6-digit authenticator code to mint a SEPA co-sign token', true);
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
        sepa_vop_status: sepaVopStatus,
        sepa_allow_close_match_override: sepaVopStatus === 'close_match',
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
      onNotify(`Reconciled ${fmtEur(tx.amount_minor)} → ${matchedRef} (${chartLabel} Move #${res.move_id ?? ''})`);
      await onRefresh();
    } catch (err) {
      onNotify(String(err), true);
    }
  };

  const handleSepaBatch = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!vopDispatchAllowed) {
      onNotify('EU Instant Payments VoP blocks dispatch while payee status is Unchecked or No Match', true);
      return;
    }
    try {
      const res = await postJson<{ batch?: { outcome: string; msg_id: string } }>('/api/v2/bank/sepa-batch', {
        msg_id: sepaBoundMsgId || `PAIN-${Date.now().toString().slice(-6)}`,
        creditor_name: sepaCreditor.trim(),
        creditor_iban: sepaIban.trim(),
        creditor_address: { town_name: sepaTown.trim(), country: sepaCountry.trim().toUpperCase() || 'DE' },
        amount_minor: parseEurToMinor(sepaEur),
        remittance: `Payment ${sepaCreditor.trim()}`,
        vop_status: sepaVopStatus,
        allow_close_match_override: sepaVopStatus === 'close_match',
        stepup_token: sepaStepupToken.trim() || undefined,
      });
      setSepaCreditor('');
      setSepaTown('');
      setSepaVopStatus('unchecked');
      setSepaStepupToken('');
      setSepaBoundMsgId('');
      onNotify(`SEPA pain.001 ${res.batch?.msg_id ?? ''}: ${res.batch?.outcome ? humanizeEnum(res.batch.outcome) : 'OK'}`);
      await onRefresh();
    } catch (err) {
      onNotify(String(err), true);
    }
  };

  return (
    <div className="split-60-40">
      <div className="card">
        <div className="card-head">
          <div style={{ display: 'flex', alignItems: 'center', gap: 8 }}>
            <Landmark size={16} style={{ color: 'var(--brand)' }} />
            <h3 className="card-title">Bank Statement Lines (CAMT.053 / EBICS)</h3>
          </div>
          {canMutate && (
            <div style={{ display: 'flex', gap: 6, flexWrap: 'wrap' }}>
              <input
                ref={bankCsvInputRef}
                type="file"
                accept=".csv,text/csv"
                aria-label="Upload bank statement CSV"
                hidden
                onChange={(e) => void handleImportBankCsv(e.target.files?.[0])}
                data-testid="bank-csv-upload-input"
              />
              <button
                type="button"
                className="btn btn-sm"
                disabled={csvBusy}
                onClick={() => bankCsvInputRef.current?.click()}
                data-testid="bank-csv-import-btn"
              >
                <Upload size={13} /> {csvBusy ? 'Importing…' : 'Import Bank CSV'}
              </button>
              <button type="button" className="btn btn-sm" onClick={onOpenCamt}>
                Import CAMT.053 XML
              </button>
            </div>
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
                    onClick={() => setSelectedTxId(tx.id)}
                    style={{
                      cursor: 'pointer',
                      background: activeTx?.id === tx.id ? 'var(--brand-soft)' : undefined,
                    }}
                  >
                    <td className="num" style={{ fontSize: 12.5 }}>{fmtShortDate(tx.booking_date)}</td>
                    <td>
                      <button
                        type="button"
                        className="row-link-btn"
                        style={{ fontWeight: 600, fontSize: 13 }}
                        onClick={(e) => { e.stopPropagation(); setSelectedTxId(tx.id); }}
                      >
                        {tx.remittance_info || tx.bank_tx_id}
                      </button>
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
                  {(activeTx.is_credit ? data.orders : []).map((ord) => (
                    <div
                      key={`ord-${ord.id}`}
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
                          Invoice · {fmtEur(ord.gross_total_minor)} ({humanizeEnum(ord.state)})
                        </div>
                      </div>
                      {canMutate && (
                        <button type="button" className="btn btn-sm btn-ok" onClick={() => void reconcileWith(activeTx, ord.reference)}>
                          Match
                        </button>
                      )}
                    </div>
                  ))}
                  {(!activeTx.is_credit ? (data.vendor_bills ?? []) : []).map((bill) => (
                    <div
                      key={`bill-${bill.id}`}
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
                        <div style={{ fontWeight: 600, fontSize: 13 }}>{bill.reference} · {bill.supplier_name}</div>
                        <div className="num" style={{ fontSize: 12, color: 'var(--ink-muted)' }}>
                          Supplier Bill · {fmtEur(bill.gross_minor)} ({humanizeEnum(bill.state)})
                        </div>
                      </div>
                      {canMutate && (
                        <button type="button" className="btn btn-sm btn-ok" onClick={() => void reconcileWith(activeTx, bill.reference)}>
                          Match Bill
                        </button>
                      )}
                    </div>
                  ))}
                  {canMutate && (
                    <button type="button"
                      className="btn btn-sm"
                      onClick={() => void reconcileWith(activeTx, `DIRECT-${activeTx.bank_tx_id}`)}
                    >
                      Post Direct Bank Settlement ({chartLabel} {isSkr04Like ? '1800' : '1200'})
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
                aria-label="Supplier / Creditor name" placeholder="Supplier / Creditor name"
                value={sepaCreditor}
                onChange={(e) => setSepaCreditor(e.target.value)}
              />
              <div className="form-grid-2">
                <label style={{ display: 'block' }}>
                  <span className="field-label">Creditor IBAN</span>
                  <input className="input mono" required placeholder="DE89 3704 0044 0532 0130 00" value={sepaIban} onChange={(e) => setSepaIban(e.target.value)} />
                </label>
                <label style={{ display: 'block' }}>
                  <span className="field-label">Amount (EUR)</span>
                  <input className="input num" required placeholder="0.00" value={sepaEur} onChange={(e) => setSepaEur(e.target.value)} />
                </label>
              </div>
              <div className="form-grid-2">
                <label style={{ display: 'block' }}>
                  <span className="field-label">Creditor City (EPC Structured Address)</span>
                  <input className="input" required placeholder="Berlin" value={sepaTown} onChange={(e) => setSepaTown(e.target.value)} />
                </label>
                <label style={{ display: 'block' }}>
                  <span className="field-label">Country (ISO-2)</span>
                  <input className="input mono" required maxLength={2} placeholder="DE" value={sepaCountry} onChange={(e) => setSepaCountry(e.target.value.toUpperCase())} />
                </label>
              </div>
              <label style={{ display: 'block' }}>
                <span className="field-label">Verification of Payee (EU VoP)</span>
                <select className="input" value={sepaVopStatus} onChange={(e) => { setSepaVopStatus(e.target.value as 'unchecked' | 'match' | 'close_match' | 'no_match'); setSepaStepupToken(''); }}>
                  <option value="unchecked">Unchecked: verify payee name &amp; IBAN first</option>
                  <option value="match">Exact payee name &amp; IBAN match</option>
                  <option value="close_match">Close match (dual-control override)</option>
                  <option value="no_match">No match (blocked by EU VoP)</option>
                </select>
              </label>
              <div style={{ display: 'flex', gap: 6, flexWrap: 'wrap' }}>
                {browserSupportsWebAuthn() && (
                  <button type="button" className="btn btn-sm btn-primary" disabled={cosignBusy || !vopDispatchAllowed} onClick={() => void mintPasskeyStepup()}>
                    {cosignBusy ? 'Verifying…' : 'Co-Sign with Passkey'}
                  </button>
                )}
                <input className="input mono" style={{ width: 120 }} aria-label="6-digit authenticator code" placeholder="6-digit code" value={totpCode} onChange={(e) => setTotpCode(e.target.value)} />
                <button type="button" className="btn btn-sm" disabled={cosignBusy || !vopDispatchAllowed} onClick={() => void mintTotpStepup()}>
                  {cosignBusy ? 'Verifying…' : 'Co-Sign Code'}
                </button>
              </div>
              <input
                className="input mono"
                aria-label="Approval verification token" placeholder="Approval verification token (auto-filled above)"
                value={sepaStepupToken}
                onChange={(e) => setSepaStepupToken(e.target.value)}
              />
              <button type="submit" className="btn btn-primary btn-sm" disabled={!vopDispatchAllowed}>
                <Send size={13} /> Sign &amp; Queue SEPA Batch
              </button>
            </form>
          </div>
        )}
      </div>
    </div>
  );
}
