import { useCallback, useEffect, useRef, useState } from 'react';
import {
  AlertTriangle,
  Bike,
  CheckCircle2,
  ExternalLink,
  PauseCircle,
  PlayCircle,
  RefreshCw,
  Send,
  SlidersHorizontal,
  XCircle,
} from 'lucide-react';
import { fmtEur, getJson, humanizeEnum, postJson } from '../../api';
import {
  PLAT_COLORS,
  PosDeliveryChannelsPanel,
  PosDeliverySyncPanel,
  type DeliveryChannel,
  type DeliveryDriverSpec,
  type OutboxRow,
  type SettlementRow,
} from './PosDeliveryChannelsPanel';

interface DeliveryItem {
  external_sku: string;
  name: string;
  qty: number;
  unit_minor: number;
  vat_bps: number;
  modifiers: string[];
  kitchen_note: string;
}

interface DeliveryOrder {
  id: number;
  platform: string;
  venue_name: string;
  display_code: string;
  fulfillment_type: string;
  status: string;
  customer_name: string;
  customer_phone: string;
  delivery_address: string;
  courier_pin: string;
  cutlery_requested: boolean;
  allergy_note: string;
  items: DeliveryItem[];
  food_7pct_minor: number;
  drinks_19pct_minor: number;
  delivery_fee_minor: number;
  tip_minor: number;
  gross_total_minor: number;
  commission_minor: number;
  commission_vat_minor: number;
  reverse_charge_13b: boolean;
  net_payout_minor: number;
  prep_mins: number;
  kds_ticket_id: number | null;
  tse_receipt_id: number | null;
  settlement_batch_id: number | null;
  created_at: string;
}

interface OverviewRes {
  drivers: DeliveryDriverSpec[];
  channels: DeliveryChannel[];
  orders: DeliveryOrder[];
  outbox: OutboxRow[];
  settlements: SettlementRow[];
  can_manage_channels: boolean;
  can_reconcile: boolean;
  fiscal_mode: string;
  summary: {
    incoming_count: number;
    active_count: number;
    total_gross_minor: number;
    total_commission_minor: number;
    direct_gross_minor: number;
    direct_commission_saved_minor: number;
  };
}

interface Props {
  selectedVenue: string;
  venueOptions: string[];
  onRefresh: () => Promise<void>;
  onNotify: (msg: string, isError?: boolean) => void;
}

export function PosDeliveryTab({ selectedVenue, venueOptions, onRefresh, onNotify }: Props) {
  const [ov, setOv] = useState<OverviewRes | null>(null);
  const [loadErr, setLoadErr] = useState('');
  const [section, setSection] = useState<'orders' | 'channels' | 'sync'>('orders');
  const [platFilter, setPlatFilter] = useState('ALL');

  const abortRef = useRef<AbortController | null>(null);

  const load = useCallback(async () => {
    abortRef.current?.abort();
    const controller = new AbortController();
    abortRef.current = controller;
    setOv(null);
    setLoadErr('');
    try {
      const qs = new URLSearchParams();
      if (selectedVenue !== 'ALL') qs.set('venue', selectedVenue);
      const json = await getJson<OverviewRes>(`/api/v3/delivery/overview?${qs.toString()}`, { signal: controller.signal });
      if (!controller.signal.aborted) {
        setOv(json);
        setLoadErr('');
      }
    } catch (e) {
      if (!controller.signal.aborted) setLoadErr(e instanceof Error ? e.message : String(e));
    }
  }, [selectedVenue]);

  useEffect(() => {
    void load();
    return () => abortRef.current?.abort();
  }, [load]);

  const act = async (fn: () => Promise<void>, okMsg: string) => {
    try {
      await fn();
      onNotify(okMsg);
      await Promise.all([load(), onRefresh()]);
    } catch (err) {
      onNotify(err instanceof Error ? err.message : String(err), true);
    }
  };

  if (loadErr && !ov) {
    return (
      <div role="alert" className="card card-pad" style={{ borderColor: 'var(--danger)', color: 'var(--danger)', display: 'flex', justifyContent: 'space-between', alignItems: 'center', gap: 10 }}>
        <span><strong>Delivery Hub error:</strong> {loadErr}</span>
        <button type="button" className="btn btn-sm" onClick={() => void load()}><RefreshCw size={12} /> Retry</button>
      </div>
    );
  }
  if (!ov) {
    return (
      <div className="kpi-grid">
        <div className="skeleton col-12" style={{ height: 90 }} />
        <div className="skeleton col-6" style={{ height: 220 }} />
        <div className="skeleton col-6" style={{ height: 220 }} />
      </div>
    );
  }

  const nowUnix = Math.floor(Date.now() / 1000);
  const anyPaused = ov.channels.some((c) => c.enabled && c.paused_until_unix > nowUnix);
  const visibleOrders = ov.orders.filter((o) => platFilter === 'ALL' || o.platform === platFilter);

  return (
    <div style={{ display: 'flex', flexDirection: 'column', gap: 16 }}>
      <div className="card card-pad" style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', flexWrap: 'wrap', gap: 10 }}>
        <div style={{ display: 'flex', alignItems: 'center', gap: 8, flexWrap: 'wrap' }}>
          <Bike size={18} style={{ color: 'var(--brand)' }} />
          <strong style={{ fontSize: 15 }}>Unified Delivery Hub</strong>
          <span className="badge badge-ok">€0 Middleware Fee</span>
          <span className="badge badge-info">{ov.summary.active_count} active</span>
          {ov.summary.incoming_count > 0 && (
            <span className="badge badge-warn">{ov.summary.incoming_count} awaiting accept</span>
          )}
        </div>
        <div style={{ display: 'flex', gap: 8, flexWrap: 'wrap' }}>
          <button
            type="button"
            aria-pressed={anyPaused}
            className={`btn btn-sm ${anyPaused ? 'btn-primary' : ''}`}
            onClick={() =>
              void act(
                () => postJson('/api/v3/delivery/channels/pause', { pause_mins: anyPaused ? 0 : 30, reason: 'Kitchen rush' }),
                anyPaused ? 'Resumed all delivery channels' : 'Paused all delivery channels for 30 min'
              )
            }
          >
            {anyPaused ? <PlayCircle size={13} /> : <PauseCircle size={13} />}
            {anyPaused ? 'Resume Delivery' : 'Pause All 30m'}
          </button>
          <a className="btn btn-sm" href="/order" target="_blank" rel="noreferrer">
            <ExternalLink size={13} /> Direct €0 /order
          </a>
          <button type="button" className="btn btn-sm" aria-label="Refresh delivery orders" onClick={() => void load()}>
            <RefreshCw size={13} />
          </button>
        </div>
      </div>

      {ov.can_reconcile && (
        <div className="kpi-grid">
          <div className="card card-pad col-3">
            <div style={{ fontSize: 11.5, color: 'var(--ink-muted)' }}>Gross Delivery Sales (Saldierungsverbot)</div>
            <strong className="num" style={{ fontSize: 22 }}>{fmtEur(ov.summary.total_gross_minor)}</strong>
          </div>
          <div className="card card-pad col-3">
            <div style={{ fontSize: 11.5, color: 'var(--ink-muted)' }}>Platform Commissions + VAT</div>
            <strong className="num" style={{ fontSize: 22, color: 'var(--warn)' }}>{fmtEur(ov.summary.total_commission_minor)}</strong>
          </div>
          <div className="card card-pad col-3">
            <div style={{ fontSize: 11.5, color: 'var(--ink-muted)' }}>Direct €0 Storefront Sales</div>
            <strong className="num" style={{ fontSize: 22, color: 'var(--ok)' }}>{fmtEur(ov.summary.direct_gross_minor)}</strong>
          </div>
          <div className="card card-pad col-3">
            <div style={{ fontSize: 11.5, color: 'var(--ink-muted)' }}>Commission Saved via Direct /order</div>
            <strong className="num" style={{ fontSize: 22, color: 'var(--brand)' }}>{fmtEur(ov.summary.direct_commission_saved_minor)}</strong>
          </div>
        </div>
      )}

      <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', flexWrap: 'wrap', gap: 8 }}>
        <div role="tablist" aria-label="Delivery hub sections" style={{ display: 'flex', gap: 6, flexWrap: 'wrap' }}>
          <button type="button" role="tab" aria-selected={section === 'orders'} className={`btn btn-sm ${section === 'orders' ? 'btn-primary' : ''}`} onClick={() => setSection('orders')}>
            Live Orders ({ov.orders.length})
          </button>
          <button type="button" role="tab" aria-selected={section === 'channels'} className={`btn btn-sm ${section === 'channels' ? 'btn-primary' : ''}`} onClick={() => setSection('channels')}>
            Platforms &amp; Menu Sync ({ov.channels.length})
          </button>
          <button type="button" role="tab" aria-selected={section === 'sync'} className={`btn btn-sm ${section === 'sync' ? 'btn-primary' : ''}`} onClick={() => setSection('sync')}>
            Auto-86 Outbox ({ov.outbox.length}) &amp; Payouts
          </button>
        </div>
        {ov.fiscal_mode === 'dev_sandbox' && (
          <div style={{ display: 'flex', gap: 6, flexWrap: 'wrap' }}>
            {(['lieferando', 'wolt', 'ubereats'] as const).map((p) => (
              <button
                key={p}
                type="button"
                className="btn btn-sm"
                style={{ borderColor: PLAT_COLORS[p], color: PLAT_COLORS[p] }}
                onClick={() =>
                  void act(
                    () => postJson(`/api/v3/delivery/simulate/${p}`, {}),
                    `Injected signed ${p.toUpperCase()} webhook order`
                  )
                }
              >
                <SlidersHorizontal size={12} /> + Sim {p === 'ubereats' ? 'Uber Eats' : p === 'lieferando' ? 'Lieferando' : 'Wolt'}
              </button>
            ))}
          </div>
        )}
      </div>

      {section === 'orders' && (
        <div style={{ display: 'flex', flexDirection: 'column', gap: 12 }}>
          <div style={{ display: 'flex', gap: 6, flexWrap: 'wrap' }}>
            {['ALL', 'lieferando', 'wolt', 'ubereats', 'direct', 'glovo', 'boltfood'].map((p) => (
              <button key={p} type="button" aria-pressed={platFilter === p} className={`btn btn-sm ${platFilter === p ? 'btn-primary' : ''}`} onClick={() => setPlatFilter(p)}>
                {p === 'ALL' ? 'All Channels' : humanizeEnum(p)}
              </button>
            ))}
          </div>
          <div className="kpi-grid">
            {visibleOrders.map((o) => {
              const accent = PLAT_COLORS[o.platform] ?? '#475569';
              return (
                <div key={o.id} className="card card-pad col-6" style={{ borderInlineStart: `4px solid ${accent}` }}>
                  <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', gap: 8, marginBottom: 8 }}>
                    <div style={{ display: 'flex', alignItems: 'center', gap: 6, flexWrap: 'wrap' }}>
                      <span className="badge" style={{ background: accent, color: '#fff', fontWeight: 700 }}>{humanizeEnum(o.platform)}</span>
                      <strong className="mono">{o.display_code}</strong>
                      <span className="badge badge-info">{humanizeEnum(o.fulfillment_type)}</span>
                    </div>
                    <span className={`badge ${o.status === 'incoming' ? 'badge-warn' : o.status === 'delivered' ? 'badge-ok' : o.status === 'rejected' || o.status === 'cancelled' ? 'badge-danger' : 'badge-brand'}`}>
                      {humanizeEnum(o.status)}
                    </span>
                  </div>
                  <div style={{ fontSize: 13, marginBottom: 6 }}>
                    <strong>{o.customer_name}</strong>
                    {o.courier_pin && <span className="mono" style={{ marginInlineStart: 8, color: 'var(--ink-muted)' }}>PIN {o.courier_pin}</span>}
                    {o.delivery_address && <div style={{ fontSize: 12, color: 'var(--ink-muted)' }}>{o.delivery_address}</div>}
                  </div>
                  {o.allergy_note && (
                    <div style={{ display: 'flex', alignItems: 'center', gap: 6, padding: '6px 8px', borderRadius: 6, background: 'rgba(234,88,12,0.1)', color: '#c2410c', fontSize: 12, marginBottom: 8 }}>
                      <AlertTriangle size={13} /> {o.allergy_note}
                    </div>
                  )}
                  <div style={{ display: 'flex', flexDirection: 'column', gap: 4, marginBottom: 10 }}>
                    {o.items.map((it, i) => (
                      <div key={i} style={{ display: 'flex', justifyContent: 'space-between', fontSize: 12.5 }}>
                        <span>
                          <strong>{it.qty}×</strong> {it.name}
                          {it.modifiers.length > 0 && <span style={{ color: 'var(--ink-muted)' }}> ({it.modifiers.join(', ')})</span>}
                          <span className="mono" style={{ fontSize: 10.5, marginInlineStart: 6, color: 'var(--ink-muted)' }}>{it.vat_bps / 100}%</span>
                        </span>
                        <span className="num">{fmtEur(it.unit_minor * it.qty)}</span>
                      </div>
                    ))}
                  </div>
                  <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', borderTop: '1px solid var(--border)', paddingTop: 8, fontSize: 12, marginBottom: 10, flexWrap: 'wrap', gap: 6 }}>
                    <span className="num">
                      Gross <strong>{fmtEur(o.gross_total_minor)}</strong> (7%: {fmtEur(o.food_7pct_minor)} · 19%: {fmtEur(o.drinks_19pct_minor + o.delivery_fee_minor)})
                    </span>
                    {ov.can_reconcile && (
                      <span className="num" style={{ color: 'var(--ink-muted)' }}>
                        Fee {fmtEur(o.commission_minor + o.commission_vat_minor)}{o.reverse_charge_13b ? ' (§13b RC)' : ''} → Net <strong>{fmtEur(o.net_payout_minor)}</strong>
                      </span>
                    )}
                  </div>
                  <div style={{ display: 'flex', gap: 6, flexWrap: 'wrap', alignItems: 'center' }}>
                    {o.status === 'incoming' && (
                      <>
                        {[15, 25, 40].map((m) => (
                          <button
                            key={m}
                            type="button"
                            className="btn btn-sm btn-primary"
                            onClick={() =>
                              void act(
                                () => postJson(`/api/v3/delivery/orders/${o.id}/accept`, { prep_mins: m }),
                                `Accepted ${o.display_code} (${m}m) → KDS & BSI TSE signed`
                              )
                            }
                          >
                            <CheckCircle2 size={12} /> Accept {m}m → KDS
                          </button>
                        ))}
                        <button
                          type="button"
                          className="btn btn-sm"
                          onClick={() =>
                            void act(
                              () => postJson(`/api/v3/delivery/orders/${o.id}/status`, { status: 'rejected', reason: 'Kitchen full' }),
                              `Rejected ${o.display_code}`
                            )
                          }
                        >
                          <XCircle size={12} /> Reject
                        </button>
                      </>
                    )}
                    {(o.status === 'accepted' || o.status === 'preparing') && (
                      <button
                        type="button"
                        className="btn btn-sm btn-primary"
                        onClick={() =>
                          void act(
                            () => postJson(`/api/v3/delivery/orders/${o.id}/status`, { status: 'ready_for_pickup' }),
                            `${o.display_code} marked Ready for Courier`
                          )
                        }
                      >
                        <Send size={12} /> Mark Ready for Courier
                      </button>
                    )}
                    {o.status === 'ready_for_pickup' && (
                      <button
                        type="button"
                        className="btn btn-sm btn-primary"
                        onClick={() =>
                          void act(
                            () => postJson(`/api/v3/delivery/orders/${o.id}/status`, { status: 'delivered' }),
                            `${o.display_code} completed`
                          )
                        }
                      >
                        <CheckCircle2 size={12} /> Handed to Courier / Delivered
                      </button>
                    )}
                    {o.kds_ticket_id && <span className="badge badge-ok mono">KDS #{o.kds_ticket_id}</span>}
                    {o.tse_receipt_id && <span className="badge badge-info mono">TSE #{o.tse_receipt_id}</span>}
                  </div>
                </div>
              );
            })}
          </div>
        </div>
      )}

      {section === 'channels' && (
        <PosDeliveryChannelsPanel
          drivers={ov.drivers}
          channels={ov.channels}
          venueOptions={venueOptions}
          canManage={ov.can_manage_channels}
          nowUnix={nowUnix}
          onAction={act}
          onNotify={onNotify}
        />
      )}

      {section === 'sync' && (
        <PosDeliverySyncPanel
          outbox={ov.outbox}
          settlements={ov.settlements}
          canReconcile={ov.can_reconcile}
          onAction={act}
        />
      )}
    </div>
  );
}
