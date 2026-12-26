import { useState } from 'react';
import { ArrowDownLeft, ArrowUpRight, FileSpreadsheet, Package, Plus, ShoppingCart } from 'lucide-react';
import type { BootstrapPayload } from '../types';
import { downloadWithRole, fmtEur, humanizeEnum, parseEurToMinor, postJson } from '../api';
import { useEscapeKey } from '../hooks/useEscapeKey';

interface Props {
  data: BootstrapPayload;
  onRefresh: () => Promise<void>;
  onNotify: (msg: string, isError?: boolean) => void;
}

export function InventoryView({ data, onRefresh, onNotify }: Props) {
  const [showNewProd, setShowNewProd] = useState(false);
  const [showNewPo, setShowNewPo] = useState(false);
  useEscapeKey(showNewProd || showNewPo, () => { setShowNewProd(false); setShowNewPo(false); });

  const [sku, setSku] = useState('');
  const [barcode, setBarcode] = useState('');
  const [name, setName] = useState('');
  const [price, setPrice] = useState('29.00');
  const [cost, setCost] = useState('11.50');
  const [initQty, setInitQty] = useState('24');

  const DEFAULT_QTY = '10';
  const curYear = new Date().getFullYear();
  const [poRef, setPoRef] = useState(`PO-${curYear}-${String((data.purchase_orders?.length ?? 0) + 501)}`);
  const [poSupplier, setPoSupplier] = useState('');
  const [poSku, setPoSku] = useState(data.stock_levels?.[0]?.sku ?? '');
  const [poName, setPoName] = useState(data.stock_levels?.[0]?.name ?? '');
  const [poQty, setPoQty] = useState('24');
  const [poCost, setPoCost] = useState('10.00');
  const [customQtyByProduct, setCustomQtyByProduct] = useState<Record<number, string>>({});
  const [receivingPoId, setReceivingPoId] = useState<number | null>(null);

  const receivePo = async (poId: number, ref: string, qty: number) => {
    setReceivingPoId(poId);
    try {
      await postJson(`/api/v2/inventory/po/${poId}/receive`, {});
      onNotify(`Purchase Order ${ref} received (+${qty} units added to FIFO stock)`);
      await onRefresh();
    } catch (err) {
      onNotify(String(err), true);
    } finally {
      setReceivingPoId(null);
    }
  };

  const totalFifoVal = (data.stock_levels ?? []).reduce((s, r) => s + r.fifo_value_minor, 0);
  const totalUnits = (data.stock_levels ?? []).reduce((s, r) => s + (r.qty_on_hand ?? 0), 0);

  const adjustStock = async (productId: number, delta: number, unitCostMinor: number) => {
    try {
      await postJson('/api/v2/inventory/adjust', {
        product_id: productId,
        delta_qty: delta,
        unit_cost_minor: unitCostMinor,
      });
      onNotify(`Inventory updated (${delta > 0 ? `+${delta} received` : `${delta} issued`} · FIFO layer updated)`);
      await onRefresh();
    } catch (err) {
      onNotify(String(err), true);
    }
  };

  const handleAddProduct = async (e: React.FormEvent) => {
    e.preventDefault();
    try {
      await postJson('/api/v2/inventory/products', {
        sku: sku.trim().toUpperCase(),
        barcode_gs1: barcode.trim(),
        name: name.trim(),
        unit_price_minor: parseEurToMinor(price),
        standard_cost_minor: parseEurToMinor(cost),
        initial_qty: Number.parseInt(initQty, 10) || 0,
      });
      setSku('');
      setBarcode('');
      setName('');
      setShowNewProd(false);
      onNotify(`Created SKU '${sku.trim().toUpperCase()}' with FIFO opening stock`);
      await onRefresh();
    } catch (err) {
      onNotify(String(err), true);
    }
  };

  const handleCreatePo = async (e: React.FormEvent) => {
    e.preventDefault();
    try {
      await postJson('/api/v2/inventory/po', {
        reference: poRef.trim(),
        supplier_name: poSupplier.trim(),
        product_sku: poSku.trim(),
        product_name: poName.trim(),
        qty: Number.parseInt(poQty, 10) || 1,
        unit_cost_minor: parseEurToMinor(poCost),
      });
      setShowNewPo(false);
      setPoRef(`PO-${curYear}-${String((data.purchase_orders?.length ?? 0) + 502)}`);
      onNotify(`Purchase Order ${poRef} created for ${poSupplier}`);
      await onRefresh();
    } catch (err) {
      onNotify(String(err), true);
    }
  };

  return (
    <div style={{ display: 'flex', flexDirection: 'column', gap: 18 }}>
      <div className="kpi-grid">
        <div className="card card-pad col-4">
          <div style={{ fontSize: 12, color: 'var(--ink-muted)', fontWeight: 600 }}>Active Warehouse SKUs</div>
          <div className="num" style={{ fontSize: 24, fontWeight: 800, marginTop: 4 }}>{(data.stock_levels ?? []).length}</div>
        </div>
        <div className="card card-pad col-4">
          <div style={{ fontSize: 12, color: 'var(--ink-muted)', fontWeight: 600 }}>Total Units On Hand</div>
          <div className="num" style={{ fontSize: 24, fontWeight: 800, marginTop: 4 }}>{totalUnits}</div>
        </div>
        <div className="card card-pad col-4">
          <div style={{ fontSize: 12, color: 'var(--ink-muted)', fontWeight: 600 }}>FIFO Inventory Valuation</div>
          <div className="num" style={{ fontSize: 24, fontWeight: 800, marginTop: 4, color: 'var(--ok)' }}>{fmtEur(totalFifoVal)}</div>
        </div>
      </div>

      {/* Stock Levels & FIFO Valuation */}
      <div className="card">
        <div className="card-head">
          <div style={{ display: 'flex', alignItems: 'center', gap: 8 }}>
            <Package size={16} style={{ color: 'var(--brand)' }} />
            <h3 className="card-title">Stock Levels &amp; FIFO Valuation Layers</h3>
          </div>
          <div style={{ display: 'flex', gap: 8, flexWrap: 'wrap' }}>
            <button type="button" className="btn btn-sm" onClick={() => void downloadWithRole('/api/v3/export/inventory.xlsx', 'statera-inventory.xlsx').catch((err) => onNotify(String(err), true))}>
              <FileSpreadsheet size={13} /> Excel (.xlsx)
            </button>
            <button type="button" className="btn btn-sm" onClick={() => setShowNewPo(true)}>
              <ShoppingCart size={13} /> New Purchase Order
            </button>
            <button type="button" className="btn btn-primary btn-sm" onClick={() => setShowNewProd(true)}>
              <Plus size={14} /> Add SKU
            </button>
          </div>
        </div>
        <div className="table-wrap">
          <table className="data-table">
            <thead>
              <tr>
                <th>SKU / GS1 Barcode</th>
                <th>Product</th>
                <th>On Hand</th>
                <th>Unit Cost</th>
                <th>FIFO Value</th>
                <th>Receive / Issue</th>
              </tr>
            </thead>
            <tbody>
              {(data.stock_levels ?? []).map((row) => (
                <tr key={row.product_id}>
                  <td>
                    <div className="mono" style={{ fontWeight: 700 }}>{row.sku}</div>
                    <div className="mono" style={{ fontSize: 11, color: 'var(--ink-muted)' }}>{row.barcode_gs1 || '—'}</div>
                  </td>
                  <td style={{ fontWeight: 600 }}>{row.name}</td>
                  <td>
                    <span className={`badge ${row.qty_on_hand < 10 ? 'badge-warn' : 'badge-ok'} num`}>
                      {row.qty_on_hand} units
                    </span>
                  </td>
                  <td className="num">{fmtEur(row.standard_cost_minor)}</td>
                  <td className="num" style={{ fontWeight: 700 }}>{fmtEur(row.fifo_value_minor)}</td>
                  <td style={{ display: 'flex', gap: 6, alignItems: 'center', flexWrap: 'wrap' }}>
                    <input
                      type="number"
                      min={1}
                      className="input num"
                      style={{ width: 64, padding: '4px 6px', fontSize: 12 }}
                      aria-label={`Quantity to adjust for ${row.sku}`}
                      value={customQtyByProduct[row.product_id] ?? DEFAULT_QTY}
                      onChange={(e) => setCustomQtyByProduct((cur) => ({ ...cur, [row.product_id]: e.target.value }))}
                    />
                    <button type="button"
                      className="btn btn-sm btn-ok"
                      onClick={() => {
                        const q = Math.max(1, Number.parseInt(customQtyByProduct[row.product_id] ?? DEFAULT_QTY, 10) || 1);
                        void adjustStock(row.product_id, q, row.standard_cost_minor || 500);
                      }}
                    >
                      <ArrowDownLeft size={12} /> In
                    </button>
                    <button type="button"
                      className="btn btn-sm"
                      disabled={row.qty_on_hand === 0}
                      onClick={() => {
                        const q = Math.max(1, Number.parseInt(customQtyByProduct[row.product_id] ?? DEFAULT_QTY, 10) || 1);
                        void adjustStock(row.product_id, -Math.min(q, row.qty_on_hand), row.standard_cost_minor || 500);
                      }}
                    >
                      <ArrowUpRight size={12} /> Out
                    </button>
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      </div>

      {/* Supplier Purchase Orders */}
      <div className="card">
        <div className="card-head">
          <h3 className="card-title">Supplier Purchase Orders ({(data.purchase_orders ?? []).length})</h3>
        </div>
        <div className="table-wrap">
          <table className="data-table">
            <thead>
              <tr>
                <th>PO Reference</th>
                <th>Supplier</th>
                <th>Item &amp; Qty</th>
                <th>Total</th>
                <th>State / Receive</th>
              </tr>
            </thead>
            <tbody>
              {(data.purchase_orders ?? []).map((po) => {
                const matchedSku = (data.stock_levels ?? []).find((s) => s.sku === po.product_sku);
                return (
                <tr key={po.id}>
                  <td className="mono" style={{ fontWeight: 700 }}>{po.reference}</td>
                  <td>{po.supplier_name}</td>
                  <td>
                    <span className="mono" style={{ fontSize: 12 }}>{po.product_sku}</span> · {po.product_name} ({po.qty}×)
                  </td>
                  <td className="num" style={{ fontWeight: 700 }}>{fmtEur(po.total_minor)}</td>
                  <td style={{ display: 'flex', gap: 6, alignItems: 'center' }}>
                    <span className={`badge ${po.state === 'received' ? 'badge-ok' : po.state === 'cancelled' ? 'badge-danger' : 'badge-info'}`}>{humanizeEnum(po.state)}</span>
                    {po.state !== 'received' && (
                      matchedSku ? (
                        <button
                          type="button"
                          className="btn btn-sm btn-ok"
                          disabled={receivingPoId === po.id}
                          onClick={() => void receivePo(po.id, po.reference, po.qty)}
                        >
                          <ArrowDownLeft size={12} /> {receivingPoId === po.id ? 'Receiving…' : `Receive +${po.qty}`}
                        </button>
                      ) : (
                        <span className="badge badge-warn" title={`Create product SKU '${po.product_sku}' first to receive stock`}>
                          Add SKU to receive
                        </span>
                      )
                    )}
                  </td>
                </tr>
                );
              })}
            </tbody>
          </table>
        </div>
      </div>

      {/* Add SKU Modal */}
      {showNewProd && (
        <div className="modal-backdrop" role="dialog" aria-modal="true" aria-label="Add Warehouse Product">
          <button type="button" className="modal-scrim" aria-label="Close dialog" onClick={() => setShowNewProd(false)} tabIndex={-1} />
          <div className="modal-card">
            <div className="card-head">
              <h3 className="card-title">Add Warehouse Product / SKU</h3>
              <button type="button" className="btn btn-sm" onClick={() => setShowNewProd(false)}>Close</button>
            </div>
            <form onSubmit={handleAddProduct} className="card-pad" style={{ display: 'flex', flexDirection: 'column', gap: 12 }}>
              <div style={{ display: 'grid', gridTemplateColumns: '1fr 1fr', gap: 10 }}>
                <div>
                  <label className="field-label">SKU Code</label>
                  <input className="input mono" required aria-label="SKU Code" placeholder="SKU-001" value={sku} onChange={(e) => setSku(e.target.value)} />
                </div>
                <div>
                  <label className="field-label">GS1 / EAN Barcode</label>
                  <input className="input mono" aria-label="GS1 or EAN Barcode" placeholder="4001234567890" value={barcode} onChange={(e) => setBarcode(e.target.value)} />
                </div>
              </div>
              <div>
                <label className="field-label">Product Name</label>
                <input className="input" required aria-label="Product Name" placeholder="e.g. Standard Supply Pack" value={name} onChange={(e) => setName(e.target.value)} />
              </div>
              <div style={{ display: 'grid', gridTemplateColumns: '1fr 1fr 1fr', gap: 10 }}>
                <div>
                  <label className="field-label">Sale Price (EUR)</label>
                  <input className="input num" aria-label="Sale Price EUR" value={price} onChange={(e) => setPrice(e.target.value)} />
                </div>
                <div>
                  <label className="field-label">FIFO Unit Cost</label>
                  <input className="input num" aria-label="FIFO Unit Cost EUR" value={cost} onChange={(e) => setCost(e.target.value)} />
                </div>
                <div>
                  <label className="field-label">Opening Qty</label>
                  <input className="input num" aria-label="Opening Quantity" type="number" value={initQty} onChange={(e) => setInitQty(e.target.value)} />
                </div>
              </div>
              <div style={{ display: 'flex', justifyContent: 'flex-end', gap: 8 }}>
                <button type="button" className="btn" onClick={() => setShowNewProd(false)}>Cancel</button>
                <button type="submit" className="btn btn-primary">Create Product</button>
              </div>
            </form>
          </div>
        </div>
      )}

      {/* New Purchase Order Modal */}
      {showNewPo && (
        <div className="modal-backdrop" role="dialog" aria-modal="true" aria-label="Create Supplier Purchase Order">
          <button type="button" className="modal-scrim" aria-label="Close dialog" onClick={() => setShowNewPo(false)} tabIndex={-1} />
          <div className="modal-card">
            <div className="card-head">
              <h3 className="card-title">Create Supplier Purchase Order</h3>
              <button type="button" className="btn btn-sm" onClick={() => setShowNewPo(false)}>Close</button>
            </div>
            <form onSubmit={handleCreatePo} className="card-pad" style={{ display: 'flex', flexDirection: 'column', gap: 12 }}>
              <div style={{ display: 'grid', gridTemplateColumns: '1fr 1.5fr', gap: 10 }}>
                <div>
                  <label className="field-label">PO Reference</label>
                  <input className="input mono" aria-label="Purchase order reference" required value={poRef} onChange={(e) => setPoRef(e.target.value)} />
                </div>
                <div>
                  <label className="field-label">Supplier</label>
                  <input className="input" aria-label="Supplier name" required placeholder="e.g. Acme Wholesale GmbH" value={poSupplier} onChange={(e) => setPoSupplier(e.target.value)} />
                </div>
              </div>
              <div style={{ display: 'grid', gridTemplateColumns: '1fr 1.5fr', gap: 10 }}>
                <div>
                  <label className="field-label">Product SKU</label>
                  <input className="input mono" aria-label="Product SKU" required value={poSku} onChange={(e) => setPoSku(e.target.value)} />
                </div>
                <div>
                  <label className="field-label">Item Name</label>
                  <input className="input" aria-label="Item Name" required value={poName} onChange={(e) => setPoName(e.target.value)} />
                </div>
              </div>
              <div style={{ display: 'grid', gridTemplateColumns: '1fr 1fr', gap: 10 }}>
                <div>
                  <label className="field-label">Order Qty</label>
                  <input className="input num" aria-label="Order Quantity" type="number" min={1} value={poQty} onChange={(e) => setPoQty(e.target.value)} />
                </div>
                <div>
                  <label className="field-label">Unit Cost (EUR)</label>
                  <input className="input num" aria-label="Unit Cost EUR" value={poCost} onChange={(e) => setPoCost(e.target.value)} />
                </div>
              </div>
              <div style={{ display: 'flex', justifyContent: 'flex-end', gap: 8 }}>
                <button type="button" className="btn" onClick={() => setShowNewPo(false)}>Cancel</button>
                <button type="submit" className="btn btn-primary">Place Purchase Order</button>
              </div>
            </form>
          </div>
        </div>
      )}
    </div>
  );
}
