import { useEffect, useState } from 'react';
import { Copy, Plus, UploadCloud } from 'lucide-react';
import { fmtEur, humanizeEnum, parseEurToMinor, postJson } from '../../api';

export interface DeliveryDriverSpec {
  slug: string;
  name: string;
  protocol: string;
  legal_entity: string;
  signature_header: string;
  default_commission_bps: number;
  default_markup_bps: number;
  tax_regime: string;
  clearing_account: string;
  notes: string;
}

export interface DeliveryChannel {
  id: number;
  platform: string;
  display_name: string;
  venue_name: string;
  external_store_id: string;
  webhook_secret_masked: string;
  enabled: boolean;
  auto_accept: boolean;
  default_prep_mins: number;
  commission_bps: number;
  commission_tax_regime: string;
  menu_markup_bps: number;
  clearing_account_code: string;
  paused_until_unix: number;
  pause_reason: string;
  last_menu_sync_at: string;
  last_webhook_at: string;
}

export interface OutboxRow {
  id: number;
  platform: string;
  action: string;
  target_url: string;
  status: string;
  created_at: string;
}

export interface SettlementRow {
  id: number;
  platform: string;
  clearing_account_code: string;
  period_from: string;
  period_to: string;
  order_count: number;
  gross_total_minor: number;
  commission_total_minor: number;
  expected_net_minor: number;
  bank_payout_minor: number;
  created_at: string;
}

export const PLAT_COLORS: Record<string, string> = {
  lieferando: '#ea580c',
  wolt: '#0284c7',
  ubereats: '#15803d',
  glovo: '#ca8a04',
  boltfood: '#059669',
  deliveroo: '#0d9488',
  doordash: '#dc2626',
  direct: '#4f46e5',
};

interface ChannelsProps {
  drivers: DeliveryDriverSpec[];
  channels: DeliveryChannel[];
  venueOptions: string[];
  canManage: boolean;
  nowUnix: number;
  onAction: (fn: () => Promise<void>, okMsg: string) => Promise<void>;
  onNotify: (msg: string, isError?: boolean) => void;
}

export function PosDeliveryChannelsPanel({
  drivers,
  channels,
  venueOptions,
  canManage,
  nowUnix,
  onAction,
  onNotify,
}: ChannelsProps) {
  const [showAdd, setShowAdd] = useState(false);
  const [chPlat, setChPlat] = useState(drivers[0]?.slug ?? 'glovo');
  const [chVenue, setChVenue] = useState(venueOptions[0] ?? 'Main Venue');
  const [chStoreId, setChStoreId] = useState('');
  const [chComm, setChComm] = useState('28');
  const [chMarkup, setChMarkup] = useState('15');
  useEffect(() => {
    if (drivers.length > 0 && !drivers.some((d) => d.slug === chPlat)) setChPlat(drivers[0].slug);
  }, [drivers, chPlat]);
  useEffect(() => {
    if (venueOptions.length > 0 && !venueOptions.includes(chVenue)) setChVenue(venueOptions[0]);
  }, [venueOptions, chVenue]);
  const baseOrigin = window.location.origin;
  const orderEmbed = `<script src="${baseOrigin}/order.js" data-venue="${venueOptions[0] ?? 'Main Venue'}"></script>`;

  const handleAddChannel = async (e: React.FormEvent) => {
    e.preventDefault();
    await onAction(async () => {
      await postJson('/api/v3/delivery/channels', {
        platform: chPlat,
        venue_name: chVenue,
        external_store_id: chStoreId.trim() || `venue-${chPlat}-01`,
        enabled: true,
        auto_accept: false,
        commission_bps: Math.round((Number(chComm) || 25) * 100),
        menu_markup_bps: Math.round((Number(chMarkup) || 15) * 100),
      });
      setShowAdd(false);
      setChStoreId('');
    }, `Connected ${chPlat.toUpperCase()} channel`);
  };

  return (
    <div style={{ display: 'flex', flexDirection: 'column', gap: 14 }}>
      <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', flexWrap: 'wrap', gap: 8 }}>
        <strong style={{ fontSize: 14 }}>Connected Delivery Channels (€0 Middleware · Native APIs)</strong>
        {canManage && (
          <button type="button" className="btn btn-sm btn-primary" onClick={() => setShowAdd((s) => !s)}>
            <Plus size={13} /> Connect Platform (Glovo / Bolt / Deliveroo / DoorDash)
          </button>
        )}
      </div>

      {showAdd && (
        <form className="card card-pad" onSubmit={(e) => void handleAddChannel(e)} style={{ display: 'flex', gap: 8, flexWrap: 'wrap', alignItems: 'end' }}>
          <label style={{ fontSize: 12 }}>
            Platform
            <select className="input" value={chPlat} onChange={(e) => setChPlat(e.target.value)}>
              {drivers.map((d) => <option key={d.slug} value={d.slug}>{d.name}</option>)}
            </select>
          </label>
          <label style={{ fontSize: 12 }}>
            Venue
            <select className="input" value={chVenue} onChange={(e) => setChVenue(e.target.value)}>
              {venueOptions.map((v) => <option key={v} value={v}>{v}</option>)}
            </select>
          </label>
          <label style={{ fontSize: 12 }}>
            Store ID
            <input className="input" placeholder="e.g. berlin-store-1" value={chStoreId} onChange={(e) => setChStoreId(e.target.value)} />
          </label>
          <label style={{ fontSize: 12 }}>
            Commission %
            <input className="input" style={{ width: 80 }} value={chComm} onChange={(e) => setChComm(e.target.value)} />
          </label>
          <label style={{ fontSize: 12 }}>
            Menu Markup %
            <input className="input" style={{ width: 80 }} value={chMarkup} onChange={(e) => setChMarkup(e.target.value)} />
          </label>
          <button type="submit" className="btn btn-sm btn-primary">Save Channel</button>
        </form>
      )}

      <div className="kpi-grid">
        {channels.map((ch) => {
          const hookUrl = `${baseOrigin}/api/v3/webhooks/delivery/${ch.platform}/${ch.external_store_id}`;
          const paused = ch.paused_until_unix > nowUnix;
          const copyVal = ch.platform === 'direct' ? orderEmbed : hookUrl;
          return (
            <div key={ch.id} className="card card-pad col-6" style={{ borderTop: `3px solid ${PLAT_COLORS[ch.platform] ?? '#475569'}` }}>
              <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', marginBottom: 6 }}>
                <strong>{ch.display_name}</strong>
                <div style={{ display: 'flex', gap: 6 }}>
                  {paused && <span className="badge badge-warn">PAUSED</span>}
                  <span className="badge badge-info">SKR04 {ch.clearing_account_code}</span>
                </div>
              </div>
              <div style={{ fontSize: 12, color: 'var(--ink-muted)', marginBottom: 8 }}>
                {ch.venue_name}, Fee {(ch.commission_bps / 100).toFixed(0)}% ({humanizeEnum(ch.commission_tax_regime)}), Menu Markup +{(ch.menu_markup_bps / 100).toFixed(0)}%
              </div>
              <div style={{ display: 'flex', gap: 6, marginBottom: 10 }}>
                <input className="input mono" aria-label={ch.platform === 'direct' ? 'Direct order embed snippet' : `${ch.display_name} webhook URL`} readOnly value={copyVal} style={{ fontSize: 10.5 }} />
                <button
                  type="button"
                  className="btn btn-sm"
                  aria-label={ch.platform === 'direct' ? 'Copy embed snippet' : `Copy ${ch.display_name} webhook URL`}
                  onClick={() => {
                    void navigator.clipboard?.writeText(copyVal);
                    onNotify(ch.platform === 'direct' ? 'Copied /order.js snippet' : 'Copied webhook URL');
                  }}
                >
                  <Copy size={12} />
                </button>
              </div>
              <div style={{ display: 'flex', gap: 6, flexWrap: 'wrap' }}>
                <button
                  type="button"
                  className="btn btn-sm btn-primary"
                  onClick={() =>
                    void onAction(
                      () => postJson(`/api/v3/delivery/channels/${ch.id}/sync-menu`, {}),
                      `Pushed Master Menu (+${ch.menu_markup_bps / 100}% markup) to ${ch.display_name}`
                    )
                  }
                >
                  <UploadCloud size={12} /> Push Master Menu
                </button>
                <button
                  type="button"
                  className="btn btn-sm"
                  onClick={() =>
                    void onAction(
                      () => postJson('/api/v3/delivery/channels/pause', { channel_id: ch.id, pause_mins: paused ? 0 : 30, reason: 'Manual snooze' }),
                      paused ? `Resumed ${ch.display_name}` : `Snoozed ${ch.display_name} for 30m`
                    )
                  }
                >
                  {paused ? 'Resume' : 'Snooze 30m'}
                </button>
              </div>
            </div>
          );
        })}
      </div>
    </div>
  );
}

interface SyncProps {
  outbox: OutboxRow[];
  settlements: SettlementRow[];
  canReconcile: boolean;
  onAction: (fn: () => Promise<void>, okMsg: string) => Promise<void>;
}

export function PosDeliverySyncPanel({ outbox, settlements, canReconcile, onAction }: SyncProps) {
  const [recPlat, setRecPlat] = useState('ubereats');
  const [recBankEur, setRecBankEur] = useState('');

  const handleReconcile = async (e: React.FormEvent) => {
    e.preventDefault();
    const minor = parseEurToMinor(recBankEur);
    await onAction(async () => {
      await postJson('/api/v3/delivery/settlements/reconcile', {
        platform: recPlat,
        period_from: new Date(Date.now() - 7 * 86400e3).toISOString().slice(0, 10),
        period_to: new Date().toISOString().slice(0, 10),
        adjustments_minor: 0,
        bank_payout_minor: minor,
      });
      setRecBankEur('');
    }, `Reconciled ${recPlat.toUpperCase()} bank settlement`);
  };

  return (
    <div className="kpi-grid">
      <div className="card card-pad col-7">
        <h3 className="card-title" style={{ marginBottom: 10 }}>Outbound Sync Log (Auto-86, Menu Push, Callbacks)</h3>
        <div style={{ display: 'flex', flexDirection: 'column', gap: 6 }}>
          {outbox.slice(0, 14).map((ob) => (
            <div key={ob.id} style={{ padding: 8, borderRadius: 6, border: '1px solid var(--border)', fontSize: 12, display: 'flex', justifyContent: 'space-between', gap: 8 }}>
              <div>
                <span className="badge badge-info" style={{ marginInlineEnd: 6 }}>{humanizeEnum(ob.platform)}</span>
                <strong>{humanizeEnum(ob.action)}</strong>
                <div className="mono" style={{ fontSize: 10.5, color: 'var(--ink-muted)' }}>{ob.target_url}</div>
              </div>
              <span className={`badge ${ob.status === 'queued' || ob.status === 'pending' || ob.status === 'retrying' ? 'badge-warn' : ob.status === 'failed' || ob.status === 'dead_letter' ? 'badge-danger' : ob.status === 'sent' || ob.status === 'delivered' ? 'badge-ok' : 'badge-neutral'}`}>{humanizeEnum(ob.status)}</span>
            </div>
          ))}
        </div>
      </div>

      {canReconcile && (
        <div className="card card-pad col-5">
          <h3 className="card-title" style={{ marginBottom: 10 }}>Payout Settlement Reconciliation</h3>
          <form onSubmit={(e) => void handleReconcile(e)} style={{ display: 'flex', flexDirection: 'column', gap: 8, marginBottom: 12 }}>
            <select className="input" aria-label="Delivery platform for payout reconciliation" value={recPlat} onChange={(e) => setRecPlat(e.target.value)}>
              <option value="lieferando">Lieferando (SKR04 1361)</option>
              <option value="wolt">Wolt (SKR04 1362)</option>
              <option value="ubereats">Uber Eats (SKR04 1363)</option>
              <option value="direct">Direct €0 (SKR04 1360)</option>
            </select>
            <input className="input" aria-label="Exact Bank Payout EUR (e.g. 32.19)" placeholder="Exact Bank Payout EUR (e.g. 32.19)" value={recBankEur} onChange={(e) => setRecBankEur(e.target.value)} required />
            <button type="submit" className="btn btn-sm btn-primary">Reconcile Bank Payout (Exact-Cent)</button>
          </form>
          <div style={{ display: 'flex', flexDirection: 'column', gap: 6 }}>
            {settlements.map((s) => (
              <div key={s.id} style={{ padding: 8, borderRadius: 6, border: '1px solid var(--border)', fontSize: 12 }}>
                <strong>{s.platform.toUpperCase()}</strong> ({s.order_count} orders · SKR04 {s.clearing_account_code})
                <div className="num" style={{ color: 'var(--ink-muted)' }}>
                  Gross {fmtEur(s.gross_total_minor)} − Fee {fmtEur(s.commission_total_minor)} = Bank <strong>{fmtEur(s.bank_payout_minor)}</strong>
                </div>
              </div>
            ))}
          </div>
        </div>
      )}
    </div>
  );
}
