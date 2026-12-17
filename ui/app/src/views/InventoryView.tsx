import { useState } from 'react';
import { ArrowDownLeft, ArrowUpRight, Package, Plus, ShoppingCart } from 'lucide-react';
import type { BootstrapPayload } from '../types';
import { fmtEur, parseEurToMinor, postJson } from '../api';

interface Props {
  data: BootstrapPayload;
  onRefresh: () => Promise<void>;
  onNotify: (msg: string, isError?: boolean) => void;
}

export function InventoryView({ data, onRefresh, onNotify }: Props) {
  const [showNewProd, setShowNewProd] = useState(false);
  const [showNewPo, setShowNewPo] = useState(false);

  const [sku, setSku] = useState('');
  const [barcode, setBarcode] = useState('');
  const [name, setName] = useState('');
  const [price, setPrice] = useState('29.00');
  const [cost, setCost] = useState('11.50');
  const [initQty, setInitQty] = useState('24');

  const [poRef, setPoRef] = useState(`PO-2026-${String((data.purchase_orders?.length ?? 0) + 501)}`);
  const [poSupplier, setPoSupplier] = useState('Getränke Hoffmann Berlin');
  const [poSku, setPoSku] = useState(data.stock_levels?.[0]?.sku ?? 'WINE-RIESLING');
  const [poName, setPoName] = useState(data.stock_levels?.[0]?.name ?? 'Rheingau Riesling Trocken');
  const [poQty, setPoQty] = useState('36');
  const [poCost, setPoCost] = useState('7.40');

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
      setPoRef(`PO-2026-${String((data.purchase_orders?.length ?? 0) + 502)}`);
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
          <div style={{ fontSize: 12, color: 'var(--ink-muted)', fontWeight: 600 }}>Lean-Proved FIFO Valuation</div>
          <div className="num" style={{ fontSize: 24, fontWeight: 800, marginTop: 4, color: 'var(--ok)' }}>{fmtEur(totalFifoVal)}</div>
        </div>
      </div>

      {/* Stock Levels & FIFO Valuation */}
      <div className="card">
        <div className="card-head">
          <div style={{ display: 'flex', alignItems: 'center', gap: 8 }}>
            <Package size={16} style={{ color: 'var(--brand)' }} />
            <h3 className="card-title">Warehouse Stock &amp; FIFO Layers (Inventory.lean Conservation)</h3>
          </div>
          <div style={{ display: 'flex', gap: 8 }}>
            <button className="btn btn-sm" onClick={() => setShowNewPo(true)}>
              <ShoppingCart size={13} /> New Purchase Order
            </button>
            <button className="btn btn-primary btn-sm" onClick={() => setShowNewProd(true)}>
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
                  <td style={{ display: 'flex', gap: 6 }}>
                    <button
                      className="btn btn-sm btn-ok"
                      onClick={() => void adjustStock(row.product_id, 10, row.standard_cost_minor || 500)}
                    >
                      <ArrowDownLeft size={12} /> +10 In
                    </button>
                    <button
                      className="btn btn-sm"
                      disabled={row.qty_on_hand === 0}
                      onClick={() => void adjustStock(row.product_id, -1, row.standard_cost_minor || 500)}
                    >
                      <ArrowUpRight size={12} /> −1 Out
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
                <th>State</th>
              </tr>
            </thead>
            <tbody>
              {(data.purchase_orders ?? []).map((po) => (
                <tr key={po.id}>
                  <td className="mono" style={{ fontWeight: 700 }}>{po.reference}</td>
                  <td>{po.supplier_name}</td>
                  <td>
                    <span className="mono" style={{ fontSize: 12 }}>{po.product_sku}</span> · {po.product_name} ({po.qty}×)
                  </td>
                  <td className="num" style={{ fontWeight: 700 }}>{fmtEur(po.total_minor)}</td>
                  <td><span className="badge badge-info">{po.state}</span></td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      </div>

      {/* Add SKU Modal */}
      {showNewProd && (
        <div className="modal-backdrop" role="dialog" aria-modal="true">
          <button type="button" className="modal-scrim" aria-label="Close dialog" onClick={() => setShowNewProd(false)} tabIndex={-1} />
          <div className="modal-card">
            <div className="card-head">
              <h3 className="card-title">Add Warehouse Product / SKU</h3>
              <button className="btn btn-sm" onClick={() => setShowNewProd(false)}>Close</button>
            </div>
            <form onSubmit={handleAddProduct} className="card-pad" style={{ display: 'flex', flexDirection: 'column', gap: 12 }}>
              <div style={{ display: 'grid', gridTemplateColumns: '1fr 1fr', gap: 10 }}>
                <div>
                  <label className="field-label">SKU Code</label>
                  <input className="input mono" required aria-label="CHAMP-BRUT" placeholder="CHAMP-BRUT" value={sku} onChange={(e) => setSku(e.target.value)} />
                </div>
                <div>
                  <label className="field-label">GS1 / EAN Barcode</label>
                  <input className="input mono" aria-label="4001234567890" placeholder="4001234567890" value={barcode} onChange={(e) => setBarcode(e.target.value)} />
                </div>
              </div>
              <div>
                <label className="field-label">Product Name</label>
                <input className="input" required aria-label="Crémant de Loire Brut 0.75L" placeholder="Crémant de Loire Brut 0.75L" value={name} onChange={(e) => setName(e.target.value)} />
              </div>
              <div style={{ display: 'grid', gridTemplateColumns: '1fr 1fr 1fr', gap: 10 }}>
                <div>
                  <label className="field-label">Sale Price (EUR)</label>
                  <input className="input num" value={price} onChange={(e) => setPrice(e.target.value)} />
                </div>
                <div>
                  <label className="field-label">FIFO Unit Cost</label>
                  <input className="input num" value={cost} onChange={(e) => setCost(e.target.value)} />
                </div>
                <div>
                  <label className="field-label">Opening Qty</label>
                  <input className="input num" type="number" value={initQty} onChange={(e) => setInitQty(e.target.value)} />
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
        <div className="modal-backdrop" role="dialog" aria-modal="true">
          <button type="button" className="modal-scrim" aria-label="Close dialog" onClick={() => setShowNewPo(false)} tabIndex={-1} />
          <div className="modal-card">
            <div className="card-head">
              <h3 className="card-title">Create Supplier Purchase Order</h3>
              <button className="btn btn-sm" onClick={() => setShowNewPo(false)}>Close</button>
            </div>
            <form onSubmit={handleCreatePo} className="card-pad" style={{ display: 'flex', flexDirection: 'column', gap: 12 }}>
              <div style={{ display: 'grid', gridTemplateColumns: '1fr 1.5fr', gap: 10 }}>
                <div>
                  <label className="field-label">PO Reference</label>
                  <input className="input mono" required value={poRef} onChange={(e) => setPoRef(e.target.value)} />
                </div>
                <div>
                  <label className="field-label">Supplier</label>
                  <input className="input" required value={poSupplier} onChange={(e) => setPoSupplier(e.target.value)} />
                </div>
              </div>
              <div style={{ display: 'grid', gridTemplateColumns: '1fr 1.5fr', gap: 10 }}>
                <div>
                  <label className="field-label">Product SKU</label>
                  <input className="input mono" required value={poSku} onChange={(e) => setPoSku(e.target.value)} />
                </div>
                <div>
                  <label className="field-label">Item Name</label>
                  <input className="input" required value={poName} onChange={(e) => setPoName(e.target.value)} />
                </div>
              </div>
              <div style={{ display: 'grid', gridTemplateColumns: '1fr 1fr', gap: 10 }}>
                <div>
                  <label className="field-label">Order Qty</label>
                  <input className="input num" type="number" min={1} value={poQty} onChange={(e) => setPoQty(e.target.value)} />
                </div>
                <div>
                  <label className="field-label">Unit Cost (EUR)</label>
                  <input className="input num" value={poCost} onChange={(e) => setPoCost(e.target.value)} />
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
