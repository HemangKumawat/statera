import { useMemo, useState } from 'react';
import {
  ArrowRight, Briefcase, CalendarDays, CreditCard, FileSignature, FileText, Inbox,
  ShieldCheck, Sparkles, Store, TrendingUp, UtensilsCrossed,
} from 'lucide-react';
import type { AppRoute, AuthSession, BootstrapPayload, UxMode } from '../types';
import { fmtDateTime, fmtEur, fmtEurCompact, postJson } from '../api';
import { AdaptiveBentoGrid, type BentoTileSpec } from '../components/AdaptiveBentoGrid';
import { ComplianceFlowStrip } from '../components/ComplianceFlowStrip';
import { EdgeOpsOverviewTile } from '../components/EdgeOpsOverviewTile';
import { ReachOverviewTile } from '../components/ReachOverviewTile';
import { WorkspaceGateStrip } from '../components/WorkspaceGateStrip';
import { OVERVIEW_DEFAULT_LAYOUTS } from '../layout/overviewLayouts';
import type { ViewportProfile } from '../layout/useViewportProfile';

interface Props {
  data: BootstrapPayload;
  session: AuthSession;
  viewport: ViewportProfile;
  surfaceSyncTick: number;
  syncLocked?: boolean;
  reorganiseMode?: boolean;
  uxMode: UxMode;
  selectedVenue: string;
  onNavigate: (route: AppRoute) => void;
  onJump?: (route: AppRoute, tab?: string) => void;
  onNotify?: (msg: string, isError?: boolean) => void;
}

const STAGES = ['Anfrage', 'Qualifiziert', 'Besichtigung', 'Angebot', 'Option', 'Gewonnen'];

export function OverviewView({
  data, session, viewport, surfaceSyncTick, syncLocked = false, reorganiseMode = false,
  uxMode, selectedVenue, onNavigate, onJump, onNotify,
}: Props) {
  const [aiBrief, setAiBrief] = useState<{ provider: string; draft: string } | null>(null);
  const [briefBusy, setBriefBusy] = useState(false);

  const bookings =
    selectedVenue === 'ALL'
      ? data.banquet_bookings
      : data.banquet_bookings.filter((b) => b.venue_name === selectedVenue);
  const postedRevenue = data.roas?.total_posted_revenue_minor ?? 0;
  const totalSpend = data.roas?.total_ad_spend_minor ?? 0;
  const roasRatio = totalSpend > 0 ? (postedRevenue / totalSpend).toFixed(2) : '—';

  const openDeals = data.opportunities.filter((o) => o.status === 'open');
  const stageStats = STAGES.map((stage) => {
    const list = data.opportunities.filter((o) => o.stage_name === stage);
    const total = list.reduce((s, o) => s + o.monetary_value_minor, 0);
    return { stage, count: list.length, total };
  });
  const maxStageVal = Math.max(1, ...stageStats.map((s) => s.total));

  const venueList = Array.from(new Set(data.venues.map((v) => v.venue_name)));
  const venueStats = venueList.map((vn) => {
    const rooms = data.venues.filter((v) => v.venue_name === vn);
    const active = data.banquet_bookings.filter(
      (b) => b.venue_name === vn && (b.state === 'option' || b.state === 'bestaetigt')
    ).length;
    const occTables = data.pos_tables.filter((t) => t.venue_name === vn && t.status === 'occupied').length;
    const guestsInside = data.pos_tables
      .filter((t) => t.venue_name === vn && t.status === 'occupied')
      .reduce((s, t) => s + t.guest_count, 0);
    return { name: vn, rooms: rooms.length, activeBookings: active, occTables, guestsInside };
  });

  const runOwnerBrief = async () => {
    setBriefBusy(true);
    try {
      setAiBrief(await postJson<{ provider: string; draft: string }>('/api/v3/ai/assist', { task: 'ops_brief', prompt: 'Summarize today for the owner.' }));
    } catch (err) {
      onNotify?.(err instanceof Error ? err.message : String(err), true);
    } finally {
      setBriefBusy(false);
    }
  };

  const allowedRoutes = data.modules?.allowed_routes;
  const enabledIds = data.modules?.enabled_ids;
  const canNav = (r: AppRoute) => !allowedRoutes || allowedRoutes.includes(r);
  const hasMod = (id: string) => Boolean(enabledIds?.includes(id));
  const canAiBrief = (session.role === 'owner' || session.role === 'manager') && (session.allowed_venues?.length ?? 0) === 0;
  const growthEnabled = hasMod('growth-automation');
  const banquetEnabled = hasMod('banquet-events') && canNav('banquet');
  const inboxEnabled = hasMod('inbox-crm') && canNav('inbox');
  const pipelineEnabled = hasMod('inbox-crm') && canNav('pipeline');
  const posEnabled = hasMod('hospitality-pos') && canNav('pos');
  const reputationReachEnabled = hasMod('reputation-reach') && (session.role === 'owner' || session.role === 'manager');
  const edgeOpsEnabled = hasMod('venue-edge-ops') && (session.role === 'owner' || session.role === 'manager' || session.role === 'technician');

  const tiles = useMemo<BentoTileSpec[]>(
    () => [
      ...(reputationReachEnabled
        ? [
            {
              id: 'reach',
              title: 'Web Reach & Sentiment Radar',
              badge: 'All Places',
              render: () => (
                <ReachOverviewTile venue={selectedVenue} onOpenMarketing={() => (onJump ? onJump('marketing', 'presence') : onNavigate('marketing'))} />
              ),
            } satisfies BentoTileSpec,
          ]
        : []),
      ...(edgeOpsEnabled
        ? [
            {
              id: 'edge',
              title: 'CCTV & Wi-Fi Status',
              badge: 'Local',
              render: () => (
                <EdgeOpsOverviewTile venue={selectedVenue} onOpenEdgeOps={() => onNavigate('edge')} />
              ),
            } satisfies BentoTileSpec,
          ]
        : []),
      {
        id: 'revenue',
        title: growthEnabled ? 'Posted Revenue & True ROAS' : 'Posted Revenue',
        badge: 'Ledger Verified',
        render: () => (
          <div style={{ display: 'flex', flexDirection: 'column', justifyContent: 'space-between', height: '100%', gap: 14 }}>
            <div className="adaptive-split">
              <div>
                <div style={{ fontSize: 12, fontWeight: 600, color: 'var(--ink-muted)' }}>
                  Posted cash revenue
                </div>
                <div className="adaptive-kpi-value num" style={{ marginTop: 4 }}>
                  {fmtEur(postedRevenue)}
                </div>
              </div>
              {growthEnabled && (
                <div style={{ textAlign: 'right' }}>
                  <div style={{ fontSize: 12, color: 'var(--ink-muted)', fontWeight: 600 }}>True Cash ROAS</div>
                  <div className="num" style={{ fontSize: 24, fontWeight: 800, color: 'var(--brand)' }}>
                    {roasRatio === '—' ? '—' : `${roasRatio}×`}
                  </div>
                  <div style={{ fontSize: 11.5, color: 'var(--ink-muted)' }}>
                    on {fmtEurCompact(totalSpend)} ad spend
                  </div>
                </div>
              )}
            </div>
            {pipelineEnabled && (
              <div style={{ display: 'flex', flexDirection: 'column', gap: 8 }}>
                <div style={{ display: 'flex', justifyContent: 'space-between', fontSize: 12 }}>
                  <span>Open pipeline ({openDeals.length} deals)</span>
                  <strong className="num">{fmtEur(data.kpis.pipeline_open_minor)}</strong>
                </div>
                <div className="meter-track">
                  <div
                    className="meter-fill ok"
                    style={{
                      width: `${Math.min(100, Math.round((postedRevenue / Math.max(1, postedRevenue + data.kpis.pipeline_open_minor)) * 100))}%`,
                    }}
                  />
                </div>
              </div>
            )}
          </div>
        ),
      },
      ...(banquetEnabled
        ? [
            {
              id: 'bookings',
              title: 'Active Room Bookings',
              badge: `${data.venues.length} halls`,
              render: () => (
                <div style={{ display: 'flex', flexDirection: 'column', justifyContent: 'space-between', height: '100%' }}>
                  <div>
                    <div className="adaptive-kpi-value num">{data.kpis.active_bookings_count}</div>
                    <div style={{ fontSize: 12, color: 'var(--ink-muted)', marginTop: 4 }}>
                      Option &amp; Bestätigt across {data.venues.length} halls
                    </div>
                  </div>
                  <button className="btn btn-sm" style={{ marginTop: 14, width: '100%' }} onClick={() => onNavigate('banquet')}>Open Banquet Gantt</button>
                </div>
              ),
            } satisfies BentoTileSpec,
          ]
        : []),
      {
        id: 'attention',
        title: 'Needs Attention',
        render: () => (
          <div style={{ display: 'flex', flexDirection: 'column', gap: 8 }}>
            {canAiBrief && (
              <div style={{ display: 'flex', justifyContent: 'flex-end' }}>
                <button type="button" className="btn btn-sm" style={{ minHeight: 24, padding: '2px 8px', fontSize: 11.5 }} disabled={briefBusy} onClick={() => void runOwnerBrief()} title="Drafts a private summary for you — sends nothing externally">
                  <Sparkles size={11} /> {briefBusy ? 'Drafting…' : 'AI Brief (Draft)'}
                </button>
              </div>
            )}
            {canNav('accounting') && (
              <button className="btn btn-sm" style={{ justifyContent: 'space-between' }} onClick={() => onNavigate('accounting')}>
                <span>Bank lines to reconcile</span>
                <span className={`badge ${data.kpis.unmatched_bank_count > 0 ? 'badge-warn' : 'badge-ok'}`}>{data.kpis.unmatched_bank_count}</span>
              </button>
            )}
            {canNav('sign') && (
              <button className="btn btn-sm" style={{ justifyContent: 'space-between' }} onClick={() => onNavigate('sign')}>
                <span>Pending signatures</span>
                <span className={`badge ${data.kpis.pending_sign_count > 0 ? 'badge-info' : 'badge-ok'}`}>{data.kpis.pending_sign_count}</span>
              </button>
            )}
            {canNav('documents') && (
              <button className="btn btn-sm" style={{ justifyContent: 'space-between' }} onClick={() => onNavigate('documents')}>
                <span>Missing GoBD receipts</span>
                <span className={`badge ${(data.ops_pulse?.missing_receipts.length ?? 0) > 0 ? 'badge-danger' : 'badge-ok'}`}>{data.ops_pulse?.missing_receipts.length ?? 0}</span>
              </button>
            )}
            {data.ops_pulse && canNav('team') && (
              <button className="btn btn-sm" style={{ justifyContent: 'space-between' }} onClick={() => onNavigate('team')}>
                <span>Live Labor Cost %</span>
                <span className={`badge ${data.ops_pulse.labor_health === 'high' ? 'badge-danger' : data.ops_pulse.labor_health === 'watch' ? 'badge-warn' : 'badge-ok'} num`}>
                  {(data.ops_pulse.labor_cost_pct_tenths / 10).toFixed(1)}%
                </span>
              </button>
            )}
          </div>
        ),
      },
      ...(pipelineEnabled
        ? [
            {
              id: 'pipeline',
              title: 'Deals Pipeline by Stage',
              badge: `${openDeals.length} open`,
              render: () => (
                <div style={{ display: 'flex', flexDirection: 'column', gap: 10 }}>
                  <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center' }}>
                    <span style={{ display: 'inline-flex', alignItems: 'center', gap: 6, fontSize: 12, color: 'var(--ink-muted)' }}>
                      <TrendingUp size={14} style={{ color: 'var(--brand)' }} /> Live deal stages
                    </span>
                    <button className="btn btn-sm" onClick={() => onNavigate('pipeline')}>Open Kanban <ArrowRight size={12} /></button>
                  </div>
                  {stageStats.map((st) => (
                    <div key={st.stage} style={{ display: 'grid', gridTemplateColumns: '98px minmax(0, 1fr) 98px', alignItems: 'center', gap: 10 }}>
                      <div style={{ fontWeight: 600, fontSize: 12.5 }}>{st.stage}</div>
                      <div className="meter-track" style={{ height: 9 }}>
                        <div
                          className={`meter-fill ${st.stage === 'Gewonnen' ? 'ok' : st.stage === 'Option' ? 'warn' : ''}`}
                          style={{ width: `${Math.max(st.count > 0 ? 6 : 0, Math.round((st.total / maxStageVal) * 100))}%` }}
                        />
                      </div>
                      <div className="num" style={{ textAlign: 'right', fontSize: 12, fontWeight: 600 }}>
                        {st.count} · {fmtEurCompact(st.total)}
                      </div>
                    </div>
                  ))}
                </div>
              ),
            } satisfies BentoTileSpec,
          ]
        : []),
      ...((posEnabled || banquetEnabled) && venueStats.length > 0
        ? [
            {
              id: 'venues',
              title: 'Venues & Live Service',
              badge: `${venueStats.length} locations`,
              render: () => (
                <div style={{ display: 'flex', flexDirection: 'column', gap: 10 }}>
                  {venueStats.map((v) => (
                    <div
                      key={v.name}
                      style={{
                        padding: '9px 11px',
                        borderRadius: 'var(--radius-sm)',
                        border: '1px solid var(--border)',
                        background: 'var(--surface-2)',
                      }}
                    >
                      <div style={{ fontWeight: 700, fontSize: 13 }}>{v.name}</div>
                      <div style={{ display: 'flex', gap: 6, marginTop: 6, flexWrap: 'wrap' }}>
                        <span className="badge badge-neutral">{v.rooms} rooms</span>
                        {banquetEnabled && <span className="badge badge-ok">{v.activeBookings} bookings</span>}
                        {posEnabled && <span className="badge badge-brand">{v.guestsInside} guests inside</span>}
                        {posEnabled && <span className="badge badge-info">{v.occTables} seated</span>}
                      </div>
                    </div>
                  ))}
                </div>
              ),
            } satisfies BentoTileSpec,
          ]
        : []),
      ...(banquetEnabled
        ? [
            {
              id: 'schedule',
              title: 'Upcoming Banquet & Hall Schedule',
              badge: `${bookings.length}`,
              render: () => (
                <div style={{ display: 'flex', flexDirection: 'column', gap: 8 }}>
                  <div style={{ display: 'flex', justifyContent: 'flex-end' }}><button className="btn btn-sm" onClick={() => onNavigate('banquet')}>View all</button></div>
                  <div className="table-wrap">
                    <table className="data-table">
                      <thead>
                        <tr>
                          <th>Event</th>
                          <th>Room</th>
                          <th>Window</th>
                          <th>State</th>
                        </tr>
                      </thead>
                      <tbody>
                        {bookings.slice(0, 6).map((b) => (
                          <tr key={b.id}>
                            <td>
                              <div style={{ fontWeight: 600 }}>{b.title}</div>
                              <div style={{ fontSize: 11.5, color: 'var(--ink-muted)' }}>{b.contact_name} · {b.guests} guests</div>
                            </td>
                            <td>
                              <div>{b.room_name}</div>
                              <div style={{ fontSize: 11, color: 'var(--ink-muted)' }}>{b.venue_name}</div>
                            </td>
                            <td className="num" style={{ fontSize: 12 }}>{fmtDateTime(b.occ_from)}</td>
                            <td>
                              <span className={`badge ${b.state === 'bestaetigt' ? 'badge-ok' : b.state === 'option' ? 'badge-warn' : b.state === 'storniert' ? 'badge-neutral' : 'badge-info'}`}>
                                {b.state}
                              </span>
                            </td>
                          </tr>
                        ))}
                        {bookings.length === 0 && (
                          <tr>
                            <td colSpan={4} style={{ color: 'var(--ink-muted)', textAlign: 'center', padding: 18 }}>
                              No bookings for this venue yet.
                            </td>
                          </tr>
                        )}
                      </tbody>
                    </table>
                  </div>
                </div>
              ),
            } satisfies BentoTileSpec,
          ]
        : []),
      ...(inboxEnabled
        ? [
            {
              id: 'inbox',
              title: 'Recent Inbox & Messages',
              badge: `${data.inbox_messages.length}`,
              render: () => (
                <div style={{ display: 'flex', flexDirection: 'column', gap: 8 }}>
                  <div style={{ display: 'flex', justifyContent: 'flex-end' }}><button className="btn btn-sm" onClick={() => onNavigate('inbox')}>Open Inbox</button></div>
                  {data.inbox_messages.slice(0, 5).map((m) => {
                    const contact = data.contacts.find((c) => c.id === m.contact_id);
                    return (
                      <div
                        key={m.id}
                        style={{
                          padding: '9px 11px',
                          borderRadius: 'var(--radius-sm)',
                          border: '1px solid var(--border)',
                          cursor: 'pointer',
                        }}
                        onClick={() => onNavigate('inbox')}
                      >
                        <div style={{ display: 'flex', alignItems: 'center', gap: 6, marginBottom: 3 }}>
                          <span className="badge badge-brand">{m.channel.toUpperCase()}</span>
                          <strong style={{ fontSize: 12.5 }}>{contact?.name ?? `Contact #${m.contact_id}`}</strong>
                          <span style={{ marginLeft: 'auto', fontSize: 11, color: 'var(--ink-muted)' }}>
                            {fmtDateTime(m.created_at)}
                          </span>
                        </div>
                        <div style={{ fontSize: 12.5, color: 'var(--ink-secondary)' }}>{m.body}</div>
                      </div>
                    );
                  })}
                  {data.inbox_messages.length === 0 && (
                    <div style={{ color: 'var(--ink-muted)', padding: 14, textAlign: 'center' }}>Inbox is clear.</div>
                  )}
                </div>
              ),
            } satisfies BentoTileSpec,
          ]
        : []),
    ],
    [banquetEnabled, bookings, briefBusy, canAiBrief, data, edgeOpsEnabled, growthEnabled, inboxEnabled, maxStageVal, onJump, onNavigate, openDeals.length, pipelineEnabled, posEnabled, postedRevenue, reputationReachEnabled, roasRatio, selectedVenue, stageStats, totalSpend, venueStats]
  );

  return (
    <div style={{ display: 'flex', flexDirection: 'column', gap: 18 }}>
      {aiBrief && (
        <div className="card card-pad" style={{ borderColor: 'var(--brand)', background: 'var(--surface-2)' }}>
          <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', marginBottom: 6 }}>
            <strong style={{ fontSize: 13 }}>
              <Sparkles size={13} style={{ marginRight: 6, verticalAlign: '-2px', color: 'var(--brand)' }} />
              AI Owner Brief (Draft-Only · {aiBrief.provider})
            </strong>
            <button type="button" className="btn btn-sm" onClick={() => setAiBrief(null)}>Dismiss</button>
          </div>
          <pre className="prose-cap" style={{ margin: 0, whiteSpace: 'pre-wrap', fontFamily: 'inherit', fontSize: 12.5, lineHeight: 1.5 }}>{aiBrief.draft}</pre>
        </div>
      )}

      {uxMode === 'simple' && (
        <div className="card card-pad" style={{ display: 'flex', flexDirection: 'column', gap: 14 }}>
          <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', flexWrap: 'wrap', gap: 12 }}>
            <div>
              <h2 style={{ margin: 0, fontSize: 20, fontWeight: 700, letterSpacing: '-0.02em' }}>
                Guten Tag — {data.company.name}
              </h2>
              <p className="prose-cap" style={{ margin: '4px 0 0', color: 'var(--ink-muted)' }}>
                Your active daily desks — add or combine more apps anytime in App Store.
              </p>
            </div>
            <div style={{ display: 'flex', alignItems: 'center', gap: 8, flexWrap: 'wrap' }}>
              <span className="badge badge-ok" style={{ padding: '6px 12px', fontSize: 12.5 }}>
                <ShieldCheck size={14} />
                Ledger balanced
              </span>
              {canNav('apps') && (
                <button type="button" className="btn btn-sm" onClick={() => onNavigate('apps')} data-testid="overview-open-app-store">
                  <Store size={13} /> App Store
                </button>
              )}
            </div>
          </div>

          <div className="adaptive-desk-grid">
            {[
              { route: 'inbox' as AppRoute, label: 'Guest Inbox', stat: `${data.inbox_messages.length} messages`, Icon: Inbox },
              { route: 'banquet' as AppRoute, label: 'Room Bookings', stat: `${bookings.length} scheduled`, Icon: CalendarDays },
              { route: 'pipeline' as AppRoute, label: 'Event Deals', stat: `${openDeals.length} open`, Icon: Briefcase },
              { route: 'accounting' as AppRoute, label: 'Money & Bank', stat: `${data.kpis.unmatched_bank_count} to reconcile`, Icon: CreditCard },
              { route: 'documents' as AppRoute, label: 'Auto-Sort Docs', stat: `${data.documents.length} filed${(data.intake_summary?.staged ?? 0) > 0 ? ` · ${data.intake_summary?.staged} to review` : ''}`, Icon: FileText },
              { route: 'pos' as AppRoute, label: 'Restaurant POS', stat: `${data.pos_tables.length} tables ready`, Icon: UtensilsCrossed },
            ]
              .filter((tile) => !data.modules?.allowed_routes || data.modules.allowed_routes.includes(tile.route))
              .map((tile) => (
                <button
                  key={tile.route}
                  className="btn btn-lg"
                  style={{ justifyContent: 'space-between', height: 'auto', padding: '12px 14px', textAlign: 'left' }}
                  onClick={() => onNavigate(tile.route)}
                >
                  <div style={{ display: 'flex', alignItems: 'center', gap: 10 }}>
                    <tile.Icon size={19} style={{ color: 'var(--brand)' }} />
                    <div>
                      <div style={{ fontWeight: 700, fontSize: 13.5 }}>{tile.label}</div>
                      <div style={{ fontSize: 11.5, color: 'var(--ink-muted)', fontWeight: 500 }}>{tile.stat}</div>
                    </div>
                  </div>
                  <ArrowRight size={15} style={{ color: 'var(--ink-muted)' }} />
                </button>
              ))}
          </div>
        </div>
      )}

      {uxMode === 'pro' && <ComplianceFlowStrip data={data} onNavigate={onNavigate} />}

      <WorkspaceGateStrip data={data} mode="overview" onNavigate={canNav('documents') ? onNavigate : undefined} />

      <AdaptiveBentoGrid
        route="overview"
        companyId={session.active_company_id}
        userEmail={session.user_email}
        canSaveCompanyLayout={(session.role === 'owner' || session.role === 'manager') && (session.allowed_venues?.length ?? 0) === 0}
        viewport={viewport}
        tiles={tiles}
        defaultLayouts={OVERVIEW_DEFAULT_LAYOUTS}
        syncTick={surfaceSyncTick}
        syncLocked={syncLocked}
        reorganiseMode={reorganiseMode}
        onNotify={onNotify}
      />

      {canNav('sign') && banquetEnabled && (
      <div className="card card-pad" style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', flexWrap: 'wrap', gap: 12 }}>
        <div style={{ display: 'flex', alignItems: 'center', gap: 12 }}>
          <FileSignature size={20} style={{ color: 'var(--brand)' }} />
          <div>
            <div style={{ fontWeight: 700 }}>Need a banquet contract signed today?</div>
            <div style={{ fontSize: 12.5, color: 'var(--ink-muted)' }}>
              Send a live signing link — completed agreements archive automatically into Contracts with a tamper-evident timestamp.
            </div>
          </div>
        </div>
        <div style={{ display: 'flex', gap: 8, flexWrap: 'wrap' }}>
          {canAiBrief && <button type="button" className="btn" disabled={briefBusy} onClick={() => void runOwnerBrief()}><Sparkles size={14} /> {briefBusy ? 'Briefing…' : 'AI Owner Brief'}</button>}
          <button className="btn" onClick={() => onNavigate('sign')}>Open E-Sign</button>
          <a className="btn btn-primary" href="/forms/banquet-enquiry" target="_blank" rel="noreferrer">Open Public Banquet Form</a>
        </div>
      </div>
      )}
    </div>
  );
}
