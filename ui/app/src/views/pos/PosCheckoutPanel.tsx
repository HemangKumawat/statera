import { useEffect, useMemo, useState } from 'react';
import { Banknote, CreditCard } from 'lucide-react';
import type { PosTable } from '../../types';
import { fmtEur, postJson } from '../../api';

export interface TseReceiptInfo {
  id?: number;
  receipt_id?: number;
  amount_minor: number;
  method: string;
  tse_serial: string;
  tse_tx_number: number;
  tse_sig_value: string;
  certified_bsi?: boolean;
}

interface SplitProgress {
  totalMinor: number;
  paidMinor: number;
  sharesPaid: number;
}

interface Props {
  activeTable: PosTable | undefined;
  selectedItemIdx: number[];
  canCheckout: boolean;
  onClearSplit: () => void;
  onReceipt: (receipt: TseReceiptInfo) => void;
  onRefresh: () => Promise<void>;
  onNotify: (msg: string, isError?: boolean) => void;
}

export function PosCheckoutPanel({
  activeTable,
  selectedItemIdx,
  canCheckout,
  onClearSplit,
  onReceipt,
  onRefresh,
  onNotify,
}: Props) {
  const [splitWays, setSplitWays] = useState(1);
  const [tipPct, setTipPct] = useState(0);
  const [voucherCode, setVoucherCode] = useState('');
  const [paying, setPaying] = useState(false);
  const [splitLedger, setSplitLedger] = useState<Record<number, SplitProgress>>({});

  const tableId = activeTable?.id ?? 0;
  const checkTotalMinor = activeTable?.check_total_minor ?? 0;

  useEffect(() => {
    setSplitWays(1);
    setTipPct(0);
    setVoucherCode('');
  }, [tableId]);

  useEffect(() => {
    if (selectedItemIdx.length > 0 && splitWays > 1) {
      setSplitWays(1);
    }
  }, [selectedItemIdx.length, splitWays]);

  const isPartialItemSplit =
    activeTable !== undefined &&
    selectedItemIdx.length > 0 &&
    selectedItemIdx.length < activeTable.items.length;

  const localProg = activeTable ? splitLedger[activeTable.id] : undefined;
  const validLocalProg =
    localProg && activeTable && activeTable.items.length > 0 && localProg.totalMinor === checkTotalMinor
      ? localProg
      : undefined;

  const { paidBaseMinor, remainingBaseMinor, sharesPaid } = useMemo(() => {
    if (!activeTable || checkTotalMinor <= 0) {
      return { paidBaseMinor: 0, remainingBaseMinor: 0, sharesPaid: 0 };
    }
    if (activeTable.remaining_minor !== undefined) {
      const rem = Math.max(0, Math.min(checkTotalMinor, activeTable.remaining_minor));
      const paid = activeTable.paid_minor !== undefined
        ? Math.max(0, Math.min(checkTotalMinor, activeTable.paid_minor))
        : Math.max(0, checkTotalMinor - rem);
      return { paidBaseMinor: paid, remainingBaseMinor: rem, sharesPaid: validLocalProg?.sharesPaid ?? 0 };
    }
    if (activeTable.paid_minor !== undefined) {
      const paid = Math.max(0, Math.min(checkTotalMinor, activeTable.paid_minor));
      return {
        paidBaseMinor: paid,
        remainingBaseMinor: Math.max(0, checkTotalMinor - paid),
        sharesPaid: validLocalProg?.sharesPaid ?? 0,
      };
    }
    const paid = Math.min(checkTotalMinor, validLocalProg?.paidMinor ?? 0);
    return {
      paidBaseMinor: paid,
      remainingBaseMinor: Math.max(0, checkTotalMinor - paid),
      sharesPaid: validLocalProg?.sharesPaid ?? 0,
    };
  }, [activeTable, checkTotalMinor, validLocalProg]);

  const isEqualSplit = !isPartialItemSplit && splitWays > 1 && remainingBaseMinor > 0;
  const remainingShares = isEqualSplit ? Math.max(1, splitWays - sharesPaid) : 1;
  const splitShareMinor = isEqualSplit
    ? remainingShares === 1
      ? remainingBaseMinor
      : Math.min(remainingBaseMinor, Math.ceil(remainingBaseMinor / remainingShares))
    : remainingBaseMinor;

  const selectedItemsMinor = useMemo(() => {
    if (!activeTable || !isPartialItemSplit) return 0;
    return activeTable.items
      .filter((_, idx) => selectedItemIdx.includes(idx))
      .reduce((s, i) => s + i.unit_minor * i.qty, 0);
  }, [activeTable, isPartialItemSplit, selectedItemIdx]);

  const chargeBaseMinor = isPartialItemSplit
    ? selectedItemsMinor
    : isEqualSplit
      ? splitShareMinor
      : remainingBaseMinor;
  const tipMinor = Math.round((chargeBaseMinor * tipPct) / 100);
  const chargeTotalMinor = chargeBaseMinor + tipMinor;
  const willCloseTable = !isPartialItemSplit && remainingBaseMinor > 0 && chargeBaseMinor >= remainingBaseMinor;
  const paidPct = checkTotalMinor > 0 ? Math.min(100, Math.round((paidBaseMinor * 100) / checkTotalMinor)) : 0;

  const checkout = async (method: 'card' | 'cash') => {
    if (!activeTable || paying || chargeBaseMinor <= 0) return;
    setPaying(true);
    try {
      const endpoint = isPartialItemSplit
        ? `/api/v2/pos/tables/${activeTable.id}/checkout-items`
        : `/api/v2/pos/tables/${activeTable.id}/checkout`;
      const isPartialAmountPay = !isPartialItemSplit && (isEqualSplit || paidBaseMinor > 0);
      const splitLabel = isEqualSplit
        ? `Guest ${sharesPaid + 1}/${splitWays} (÷${splitWays})`
        : paidBaseMinor > 0
          ? 'Remaining balance'
          : undefined;
      const payload = isPartialItemSplit
        ? {
            selected_indices: selectedItemIdx,
            method,
            tip_minor: tipMinor,
            voucher_code: voucherCode.trim() || null,
          }
        : {
            method,
            tip_minor: tipMinor,
            voucher_code: isPartialAmountPay ? null : voucherCode.trim() || null,
            ...(isPartialAmountPay
              ? { partial_amount_minor: chargeBaseMinor, split_label: splitLabel }
              : {}),
          };

      const res = await postJson<{
        receipt: TseReceiptInfo;
        paid_minor?: number;
        remaining_minor?: number;
        check_closed?: boolean;
        table_closed?: boolean;
      }>(endpoint, payload);

      onReceipt(res.receipt);
      setVoucherCode('');
      setTipPct(0);
      const certLabel = res.receipt.certified_bsi ? 'BSI TSE certified' : 'sandbox receipt';

      if (isPartialItemSplit) {
        onClearSplit();
        setSplitWays(1);
        onNotify(`Settled selected person/items on ${activeTable.label} · remaining items stayed open`);
      } else {
        const nextPaid = res.paid_minor ?? Math.min(checkTotalMinor, paidBaseMinor + chargeBaseMinor);
        const nextRemaining = res.remaining_minor ?? Math.max(0, checkTotalMinor - nextPaid);
        const checkClosed = res.check_closed ?? res.table_closed ?? nextRemaining <= 0;

        if (checkClosed) {
          setSplitLedger((prev) => {
            const copy = { ...prev };
            delete copy[activeTable.id];
            return copy;
          });
          setSplitWays(1);
          onClearSplit();
          onNotify(`Table ${activeTable.label} paid (${method.toUpperCase()}) & marked EMPTY · ${certLabel}`);
        } else {
          setSplitLedger((prev) => ({
            ...prev,
            [activeTable.id]: {
              totalMinor: checkTotalMinor,
              paidMinor: nextPaid,
              sharesPaid: sharesPaid + 1,
            },
          }));
          onNotify(
            `${splitLabel ?? 'Partial payment'} settled (${fmtEur(chargeTotalMinor)}) · Remaining ${fmtEur(nextRemaining)}`
          );
        }
      }
      await onRefresh();
    } catch (err) {
      onNotify(String(err), true);
    } finally {
      setPaying(false);
    }
  };

  if (!canCheckout) {
    return (
      <div style={{ padding: 12, borderRadius: 'var(--radius-sm)', background: 'var(--surface-2)', border: '1px dashed var(--border-strong)', fontSize: 12, color: 'var(--ink-muted)', textAlign: 'center' }}>
        <strong style={{ color: 'var(--ink)', display: 'block', marginBottom: 4 }}>
          Table Total: {fmtEur(remainingBaseMinor)}
        </strong>
        Checkout, cash drawer &amp; voids are restricted to Waiter POS and Manager roles.
      </div>
    );
  }

  return (
    <>
      <div style={{ display: 'flex', flexDirection: 'column', gap: 8 }}>
        <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center' }}>
          <span style={{ fontSize: 12.5, fontWeight: 600 }}>Tip</span>
          <div style={{ display: 'flex', gap: 4 }}>
            {[0, 5, 10, 15].map((p) => (
              <button key={p} type="button" aria-pressed={tipPct === p} className={`btn btn-sm ${tipPct === p ? 'btn-primary' : ''}`} onClick={() => setTipPct(p)}>{p}%</button>
            ))}
          </div>
        </div>
        <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center' }}>
          <span style={{ fontSize: 12.5, fontWeight: 600 }}>Equal split</span>
          <div style={{ display: 'flex', gap: 4 }}>
            {[1, 2, 3, 4].map((w) => (
              <button
                key={w}
                type="button"
                aria-pressed={splitWays === w}
                disabled={w > 1 && sharesPaid >= w}
                className={`btn btn-sm ${splitWays === w ? 'btn-primary' : ''}`}
                onClick={() => {
                  if (w > 1 && selectedItemIdx.length > 0) onClearSplit();
                  setSplitWays(w);
                }}
              >
                ÷{w}
              </button>
            ))}
          </div>
        </div>
        <input
          className="input mono"
          aria-label="Gift Voucher Code"
          disabled={isEqualSplit || paidBaseMinor > 0}
          placeholder={isEqualSplit || paidBaseMinor > 0 ? 'Vouchers unavailable during equal split' : `Gift Voucher Code (e.g. GIFT-${new Date().getFullYear()}-100)`}
          value={isEqualSplit || paidBaseMinor > 0 ? '' : voucherCode}
          onChange={(e) => setVoucherCode(e.target.value)}
        />
      </div>

      {(isEqualSplit || paidBaseMinor > 0) && checkTotalMinor > 0 && (
        <div style={{ padding: 10, borderRadius: 'var(--radius-sm)', border: '1px solid var(--brand)', background: 'var(--surface-2)', display: 'flex', flexDirection: 'column', gap: 6 }} data-testid="pos-split-progress">
          <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', fontSize: 12, fontWeight: 700 }}>
            <span>Paid {fmtEur(paidBaseMinor)} / Remaining {fmtEur(remainingBaseMinor)}</span>
            {isEqualSplit && (
              <span className="badge badge-brand">
                Guest {Math.min(splitWays, sharesPaid + 1)} / {splitWays}
              </span>
            )}
          </div>
          <div className="meter-track" role="progressbar" aria-label="Check split payment progress" aria-valuenow={paidPct} aria-valuemin={0} aria-valuemax={100}>
            <div className="meter-fill ok" style={{ width: `${paidPct}%` }} />
          </div>
        </div>
      )}

      <div style={{ padding: 12, background: 'var(--surface-2)', borderRadius: 'var(--radius-sm)' }}>
        <div style={{ display: 'flex', justifyContent: 'space-between', fontSize: 12.5, color: 'var(--ink-muted)' }}>
          <span>
            {isPartialItemSplit
              ? `Selected (${selectedItemIdx.length} items)`
              : isEqualSplit
                ? `Share ${sharesPaid + 1}/${splitWays} (÷${splitWays})`
                : paidBaseMinor > 0
                  ? 'Remaining balance'
                  : 'Subtotal'}{' '}
            + Tip ({tipPct}%)
          </span>
          <span className="num">{fmtEur(chargeBaseMinor)} + {fmtEur(tipMinor)}</span>
        </div>
        <div style={{ display: 'flex', justifyContent: 'space-between', fontSize: 18, fontWeight: 800, marginTop: 4 }}>
          <span>
            {isPartialItemSplit
              ? 'Partial Pay'
              : isEqualSplit
                ? remainingShares === 1 ? 'Final Share' : `Guest ${sharesPaid + 1} Share`
                : paidBaseMinor > 0
                  ? 'Pay Remaining'
                  : 'Total'}
          </span>
          <span className="num">{fmtEur(chargeTotalMinor)}</span>
        </div>
        {isEqualSplit && (
          <div style={{ fontSize: 11.5, color: 'var(--ink-muted)', marginTop: 2 }}>
            Full check: {fmtEur(checkTotalMinor)} · Remaining after this pay: {fmtEur(Math.max(0, remainingBaseMinor - chargeBaseMinor))}
          </div>
        )}
      </div>

      <div style={{ display: 'grid', gridTemplateColumns: '1fr 1fr', gap: 8 }}>
        <button type="button" className="btn btn-primary btn-lg" disabled={paying || !activeTable || chargeBaseMinor <= 0} onClick={() => void checkout('card')} data-testid="pos-pay-card">
          <CreditCard size={16} />{' '}
          {paying ? 'Settling…' : isPartialItemSplit ? 'Split Card' : isEqualSplit ? 'Pay Share Card' : 'Pay Card'}
        </button>
        <button type="button" className="btn btn-ok btn-lg" disabled={paying || !activeTable || chargeBaseMinor <= 0} onClick={() => void checkout('cash')} data-testid="pos-pay-cash">
          <Banknote size={16} />{' '}
          {paying ? 'Settling…' : isPartialItemSplit ? 'Split Cash' : isEqualSplit ? 'Pay Share Cash' : 'Pay Cash'}
        </button>
      </div>
      {chargeBaseMinor > 0 && (
        <div style={{ fontSize: 11.5, color: 'var(--ink-muted)', textAlign: 'center' }}>
          {willCloseTable
            ? `Full payment automatically marks ${activeTable?.label} empty & open on /book.`
            : `Partial split keeps ${activeTable?.label} open until Remaining reaches ${fmtEur(0)}.`}
        </div>
      )}
    </>
  );
}
