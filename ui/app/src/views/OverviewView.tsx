import { useState } from 'react';
import {
  ArrowRight,
  Briefcase,
  CalendarDays,
  CreditCard,
  FileSignature,
  FileText,
  Inbox,
  ShieldCheck,
  Sparkles,
  TrendingUp,
  UtensilsCrossed,
} from 'lucide-react';
import type { AppRoute, BootstrapPayload, UxMode } from '../types';
import { fmtDateTime, fmtEur, fmtEurCompact, postJson } from '../api';
import { ComplianceFlowStrip } from '../components/ComplianceFlowStrip';

interface Props {
  data: BootstrapPayload;
  uxMode: UxMode;
  selectedVenue: string;
  onNavigate: (route: AppRoute) => void;
}

const STAGES = ['Anfrage', 'Qualifiziert', 'Besichtigung', 'Angebot', 'Option', 'Gewonnen'];

export function OverviewView({ data, uxMode, selectedVenue, onNavigate }: Props) {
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
      const res = await postJson<{ provider: string; draft: string }>('/api/v3/ai/assist', {
        task: 'ops_brief',
        prompt: 'Summarize today for the owner.',
      });
      setAiBrief(res);
    } finally {
      setBriefBusy(false);
    }
  };

  return (
    <div style={{ display: 'flex', flexDirection: 'column', gap: 20 }}>
      {aiBrief && (
        <div className="card card-pad" style={{ borderColor: 'var(--brand)', background: 'var(--surface-2)' }}>
          <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', marginBottom: 6 }}>
            <strong style={{ fontSize: 13 }}>
              <Sparkles size={13} style={{ marginRight: 6, verticalAlign: '-2px', color: 'var(--brand)' }} />
              AI Owner Brief (Draft-Only · {aiBrief.provider})
            </strong>
            <button type="button" className="btn btn-sm" onClick={() => setAiBrief(null)}>Dismiss</button>
          </div>
          <pre style={{ margin: 0, whiteSpace: 'pre-wrap', fontFamily: 'inherit', fontSize: 12.5, lineHeight: 1.5 }}>{aiBrief.draft}</pre>
        </div>
      )}
      {/* Simple Owner Mode Quick-Action Hero */}
      {uxMode === 'simple' && (
        <div className="card card-pad" style={{ display: 'flex', flexDirection: 'column', gap: 16 }}>
          <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', flexWrap: 'wrap', gap: 12 }}>
            <div>
              <h2 style={{ margin: 0, fontSize: 20, fontWeight: 700, letterSpacing: '-0.02em' }}>
                Guten Tag — {data.company.name}
              </h2>
              <p style={{ margin: '4px 0 0', color: 'var(--ink-muted)' }}>
                Six plain daily desks. Everything backed by verified accounting, automatic GoBD filing, and DSGVO protection.
              </p>
            </div>
            <span className="badge badge-ok" style={{ padding: '6px 12px', fontSize: 12.5 }}>
              <ShieldCheck size={14} />
              Ledger balanced · {data.verification?.audit_entries_verified ?? 0} signed links
            </span>
          </div>

          <div style={{ display: 'grid', gridTemplateColumns: 'repeat(auto-fill, minmax(210px, 1fr))', gap: 12 }}>
            {[
              { route: 'inbox' as AppRoute, label: 'Guest Inbox', stat: `${data.inbox_messages.length} messages`, Icon: Inbox },
              { route: 'banquet' as AppRoute, label: 'Room Bookings', stat: `${bookings.length} scheduled`, Icon: CalendarDays },
              { route: 'pipeline' as AppRoute, label: 'Event Deals', stat: `${openDeals.length} open`, Icon: Briefcase },
              { route: 'accounting' as AppRoute, label: 'Money & Bank', stat: `${data.kpis.unmatched_bank_count} to reconcile`, Icon: CreditCard },
              { route: 'documents' as AppRoute, label: 'Auto-Sort Docs', stat: `${data.documents.length} filed GoBD`, Icon: FileText },
              { route: 'pos' as AppRoute, label: 'Restaurant POS', stat: `${data.pos_tables.length} tables ready`, Icon: UtensilsCrossed },
            ]
              .filter((tile) => !data.modules?.allowed_routes || data.modules.allowed_routes.includes(tile.route))
              .map((tile) => (
              <button
                key={tile.route}
                className="btn btn-lg"
                style={{ justifyContent: 'space-between', height: 'auto', padding: '14px 16px', textAlign: 'left' }}
                onClick={() => onNavigate(tile.route)}
              >
                <div style={{ display: 'flex', alignItems: 'center', gap: 12 }}>
                  <tile.Icon size={20} style={{ color: 'var(--brand)' }} />
                  <div>
                    <div style={{ fontWeight: 700, fontSize: 14 }}>{tile.label}</div>
                    <div style={{ fontSize: 12, color: 'var(--ink-muted)', fontWeight: 500 }}>{tile.stat}</div>
                  </div>
                </div>
                <ArrowRight size={16} style={{ color: 'var(--ink-muted)' }} />
              </button>
            ))}
          </div>
        </div>
      )}

      {/* Mini-Note 06: Live Compliance Dependency Chain & Reactive Assurance PROMPT Card */}
      <ComplianceFlowStrip data={data} onNavigate={onNavigate} />

      {/* Ranked Hierarchy KPI Grid (3b1b: deciding metric largest) */}
      <div className="kpi-grid">
        <div className="card card-pad col-6" style={{ display: 'flex', flexDirection: 'column', justifyContent: 'space-between', gap: 14 }}>
          <div style={{ display: 'flex', alignItems: 'flex-start', justifyContent: 'space-between', gap: 12 }}>
            <div>
              <div style={{ fontSize: 12.5, fontWeight: 600, color: 'var(--ink-muted)' }}>
                Posted cash revenue (SKR03 verified)
              </div>
              <div className="num" style={{ fontSize: 34, fontWeight: 800, letterSpacing: '-0.03em', marginTop: 4 }}>
                {fmtEur(postedRevenue)}
              </div>
            </div>
            <div style={{ textAlign: 'right' }}>
              <div style={{ fontSize: 12, color: 'var(--ink-muted)', fontWeight: 600 }}>True Cash ROAS</div>
              <div className="num" style={{ fontSize: 24, fontWeight: 800, color: 'var(--brand)' }}>
                {roasRatio === '—' ? '—' : `${roasRatio}×`}
              </div>
              <div style={{ fontSize: 11.5, color: 'var(--ink-muted)' }}>
                on {fmtEurCompact(totalSpend)} ad spend
              </div>
            </div>
          </div>

          {/* 3b1b visual proportion: Cash vs Open Pipeline */}
          <div style={{ display: 'flex', flexDirection: 'column', gap: 8 }}>
            <div style={{ display: 'flex', justifyContent: 'space-between', fontSize: 12 }}>
              <span>Open event pipeline ({openDeals.length} deals)</span>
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
            <div style={{ display: 'flex', justifyContent: 'space-between', fontSize: 11.5, color: 'var(--ink-muted)' }}>
              <span>Collected / Posted vs Open Pipeline</span>
              <span>Zero fake estimates — bound to posted invoices &amp; TSE POS</span>
            </div>
          </div>
        </div>

        <div className="card card-pad col-3" style={{ display: 'flex', flexDirection: 'column', justifyContent: 'space-between' }}>
          <div>
            <div style={{ fontSize: 12.5, fontWeight: 600, color: 'var(--ink-muted)' }}>Active Room Bookings</div>
            <div className="num" style={{ fontSize: 28, fontWeight: 800, marginTop: 6 }}>
              {data.kpis.active_bookings_count}
            </div>
            <div style={{ fontSize: 12, color: 'var(--ink-muted)', marginTop: 2 }}>
              Option &amp; Bestätigt across {data.venues.length} halls
            </div>
          </div>
          <button className="btn btn-sm" style={{ marginTop: 14, width: '100%' }} onClick={() => onNavigate('banquet')}>
            Open Banquet Gantt
          </button>
        </div>

        <div className="card card-pad col-3" style={{ display: 'flex', flexDirection: 'column', justifyContent: 'space-between' }}>
          <div>
            <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', gap: 6 }}>
              <div style={{ fontSize: 12.5, fontWeight: 600, color: 'var(--ink-muted)' }}>Needs Attention</div>
              <button
                type="button"
                className="btn btn-sm"
                style={{ minHeight: 24, padding: '2px 8px', fontSize: 11.5 }}
                disabled={briefBusy}
                onClick={() => void runOwnerBrief()}
              >
                <Sparkles size={11} /> {briefBusy ? 'Briefing…' : 'AI Brief'}
              </button>
            </div>
            <div style={{ display: 'flex', flexDirection: 'column', gap: 8, marginTop: 10 }}>
              <button className="btn btn-sm" style={{ justifyContent: 'space-between' }} onClick={() => onNavigate('accounting')}>
                <span>Bank lines to reconcile</span>
                <span className={`badge ${data.kpis.unmatched_bank_count > 0 ? 'badge-warn' : 'badge-ok'}`}>
                  {data.kpis.unmatched_bank_count}
                </span>
              </button>
              <button className="btn btn-sm" style={{ justifyContent: 'space-between' }} onClick={() => onNavigate('sign')}>
                <span>Pending signatures</span>
                <span className={`badge ${data.kpis.pending_sign_count > 0 ? 'badge-info' : 'badge-ok'}`}>
                  {data.kpis.pending_sign_count}
                </span>
              </button>
              <button className="btn btn-sm" style={{ justifyContent: 'space-between' }} onClick={() => onNavigate('documents')}>
                <span>Missing GoBD receipts</span>
                <span className={`badge ${(data.ops_pulse?.missing_receipts.length ?? 0) > 0 ? 'badge-danger' : 'badge-ok'}`}>
                  {data.ops_pulse?.missing_receipts.length ?? 0}
                </span>
              </button>
              {data.ops_pulse && (
                <button className="btn btn-sm" style={{ justifyContent: 'space-between' }} onClick={() => onNavigate('team')}>
                  <span>Live Labor Cost %</span>
                  <span className={`badge ${data.ops_pulse.labor_health === 'high' ? 'badge-danger' : data.ops_pulse.labor_health === 'watch' ? 'badge-warn' : 'badge-ok'} num`}>
                    {(data.ops_pulse.labor_cost_pct_tenths / 10).toFixed(1)}%
                  </span>
                </button>
              )}
            </div>
          </div>
        </div>
      </div>

      {/* Pipeline Funnel (3b1b horizontal bars) + Multi-Venue Status */}
      <div className="kpi-grid">
        <div className="card col-8">
          <div className="card-head">
            <div style={{ display: 'flex', alignItems: 'center', gap: 8 }}>
              <TrendingUp size={16} style={{ color: 'var(--brand)' }} />
              <h3 className="card-title">Event &amp; Banquet Pipeline by Stage</h3>
            </div>
            <button className="btn btn-sm" onClick={() => onNavigate('pipeline')}>
              Open Kanban <ArrowRight size={13} />
            </button>
          </div>
          <div className="card-pad" style={{ display: 'flex', flexDirection: 'column', gap: 12 }}>
            {stageStats.map((st) => (
              <div key={st.stage} style={{ display: 'grid', gridTemplateColumns: '115px minmax(0, 1fr) 110px', alignItems: 'center', gap: 12 }}>
                <div style={{ fontWeight: 600, fontSize: 13 }}>{st.stage}</div>
                <div className="meter-track" style={{ height: 10 }}>
                  <div
                    className={`meter-fill ${st.stage === 'Gewonnen' ? 'ok' : st.stage === 'Option' ? 'warn' : ''}`}
                    style={{ width: `${Math.max(st.count > 0 ? 6 : 0, Math.round((st.total / maxStageVal) * 100))}%` }}
                  />
                </div>
                <div className="num" style={{ textAlign: 'right', fontSize: 12.5, fontWeight: 600 }}>
                  {st.count} · {fmtEurCompact(st.total)}
                </div>
              </div>
            ))}
          </div>
        </div>

        <div className="card col-4">
          <div className="card-head">
            <h3 className="card-title">Venues &amp; Live Service</h3>
            <span className="badge badge-neutral">{venueStats.length} locations</span>
          </div>
          <div className="card-pad" style={{ display: 'flex', flexDirection: 'column', gap: 12 }}>
            {venueStats.map((v) => (
              <div
                key={v.name}
                style={{
                  padding: '10px 12px',
                  borderRadius: 'var(--radius-sm)',
                  border: '1px solid var(--border)',
                  background: 'var(--surface-2)',
                }}
              >
                <div style={{ fontWeight: 700, fontSize: 13.5 }}>{v.name}</div>
                <div style={{ display: 'flex', gap: 8, marginTop: 6, flexWrap: 'wrap' }}>
                  <span className="badge badge-neutral">{v.rooms} rooms</span>
                  <span className="badge badge-ok">{v.activeBookings} bookings</span>
                  <span className="badge badge-brand">{v.guestsInside} guests inside</span>
                  <span className="badge badge-info">{v.occTables} seated tables</span>
                </div>
              </div>
            ))}
          </div>
        </div>
      </div>

      {/* Upcoming Banquet Schedule + Recent Inbox */}
      <div className="kpi-grid">
        <div className="card col-6">
          <div className="card-head">
            <h3 className="card-title">Upcoming Banquet &amp; Hall Schedule</h3>
            <button className="btn btn-sm" onClick={() => onNavigate('banquet')}>
              View all
            </button>
          </div>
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
                      <div style={{ fontSize: 12, color: 'var(--ink-muted)' }}>
                        {b.contact_name} · {b.guests} guests
                      </div>
                    </td>
                    <td>
                      <div>{b.room_name}</div>
                      <div style={{ fontSize: 11.5, color: 'var(--ink-muted)' }}>{b.venue_name}</div>
                    </td>
                    <td className="num" style={{ fontSize: 12.5 }}>
                      {fmtDateTime(b.occ_from)}
                    </td>
                    <td>
                      <span
                        className={`badge ${
                          b.state === 'bestaetigt'
                            ? 'badge-ok'
                            : b.state === 'option'
                              ? 'badge-warn'
                              : b.state === 'storniert'
                                ? 'badge-neutral'
                                : 'badge-info'
                        }`}
                      >
                        {b.state}
                      </span>
                    </td>
                  </tr>
                ))}
                {bookings.length === 0 && (
                  <tr>
                    <td colSpan={4} style={{ color: 'var(--ink-muted)', textAlign: 'center', padding: 24 }}>
                      No bookings for this venue yet.
                    </td>
                  </tr>
                )}
              </tbody>
            </table>
          </div>
        </div>

        <div className="card col-6">
          <div className="card-head">
            <h3 className="card-title">Recent Omnichannel Inbox &amp; Reviews</h3>
            <button className="btn btn-sm" onClick={() => onNavigate('inbox')}>
              Open 3-Pane Inbox
            </button>
          </div>
          <div className="card-pad" style={{ display: 'flex', flexDirection: 'column', gap: 10 }}>
            {data.inbox_messages.slice(0, 5).map((m) => {
              const contact = data.contacts.find((c) => c.id === m.contact_id);
              return (
                <div
                  key={m.id}
                  style={{
                    padding: '10px 12px',
                    borderRadius: 'var(--radius-sm)',
                    border: '1px solid var(--border)',
                    cursor: 'pointer',
                  }}
                  onClick={() => onNavigate('inbox')}
                >
                  <div style={{ display: 'flex', alignItems: 'center', gap: 8, marginBottom: 4 }}>
                    <span className="badge badge-brand">{m.channel.toUpperCase()}</span>
                    <strong style={{ fontSize: 13 }}>{contact?.name ?? `Contact #${m.contact_id}`}</strong>
                    <span style={{ marginLeft: 'auto', fontSize: 11.5, color: 'var(--ink-muted)' }}>
                      {fmtDateTime(m.created_at)}
                    </span>
                  </div>
                  <div style={{ fontSize: 13, color: 'var(--ink-secondary)' }}>{m.body}</div>
                </div>
              );
            })}
            {data.inbox_messages.length === 0 && (
              <div style={{ color: 'var(--ink-muted)', padding: 16, textAlign: 'center' }}>
                Inbox is clear.
              </div>
            )}
          </div>
        </div>
      </div>

      {/* Quick Sign CTA */}
      <div className="card card-pad" style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', flexWrap: 'wrap', gap: 12 }}>
        <div style={{ display: 'flex', alignItems: 'center', gap: 12 }}>
          <FileSignature size={20} style={{ color: 'var(--brand)' }} />
          <div>
            <div style={{ fontWeight: 700 }}>Need a banquet contract signed today?</div>
            <div style={{ fontSize: 12.5, color: 'var(--ink-muted)' }}>
              Send a live signing link — completed agreements seal with ML-DSA-65 and file straight into 05_Vertraege_Miete.
            </div>
          </div>
        </div>
        <div style={{ display: 'flex', gap: 8, flexWrap: 'wrap' }}>
          <button
            type="button"
            className="btn"
            disabled={briefBusy}
            onClick={() => void runOwnerBrief()}
          >
            <Sparkles size={14} /> {briefBusy ? 'Briefing…' : 'AI Owner Brief'}
          </button>
          <button className="btn" onClick={() => onNavigate('sign')}>
            Open E-Sign
          </button>
          <a className="btn btn-primary" href="/forms/banquet-enquiry" target="_blank" rel="noreferrer">
            Open Public Banquet Form
          </a>
        </div>
      </div>
    </div>
  );
}
