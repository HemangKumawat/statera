import { useCallback, useEffect, useRef, useState } from 'react';
import { AlertTriangle, Bot, CheckCircle2, ExternalLink, Globe, Plus, RefreshCw, Star } from 'lucide-react';
import { getJson, humanizeEnum, postJson, safeExternalHref } from '../../api';
import type { ReputationOverviewPayload, WebPresenceListingRow } from './SentimentRadarPanel';

interface Props {
  venues: string[];
  isHospitality?: boolean;
  onNotify: (msg: string, isError?: boolean) => void;
}

const KINDS: Array<{ id: string; label: string }> = [
  { id: 'ALL', label: 'All Places' },
  { id: 'event_portal', label: 'Event Portals' },
  { id: 'event_posting', label: 'Event Pages' },
  { id: 'maps_profile', label: 'Maps & GBP' },
  { id: 'social_profile', label: 'Social Profiles' },
  { id: 'review_portal', label: 'Review Portals' },
  { id: 'delivery_storefront', label: 'Delivery Apps' },
  { id: 'DRIFT', label: 'Drift Alerts' },
];

const fmtNum = (n: number) => new Intl.NumberFormat('de-DE').format(n);

export function WebPresenceReachPanel({ venues, isHospitality = false, onNotify }: Props) {
  const visibleKinds = isHospitality ? KINDS : KINDS.filter((k) => k.id !== 'delivery_storefront');
  const [venue, setVenue] = useState('ALL');
  const [kindFilter, setKindFilter] = useState('ALL');
  const [overview, setOverview] = useState<ReputationOverviewPayload | null>(null);
  const [scraping, setScraping] = useState(false);
  const [adding, setAdding] = useState(false);

  const [newKind, setNewKind] = useState('event_portal');
  const [newPlatform, setNewPlatform] = useState(isHospitality ? 'eventinc' : 'google_maps');
  const [newVenue, setNewVenue] = useState(venues[0] ?? '');
  const [newTitle, setNewTitle] = useState('');
  const [newUrl, setNewUrl] = useState('');
  const [newReach, setNewReach] = useState('5000');

  useEffect(() => {
    if (venue !== 'ALL' && !venues.includes(venue)) setVenue('ALL');
  }, [venues, venue]);

  useEffect(() => {
    if (newVenue && !venues.includes(newVenue)) setNewVenue(venues[0] ?? '');
  }, [venues, newVenue]);

  useEffect(() => {
    const validKinds = visibleKinds.filter((k) => k.id !== 'ALL' && k.id !== 'DRIFT').map((k) => k.id);
    if (!validKinds.includes(newKind)) setNewKind(validKinds[0] ?? 'event_portal');
  }, [visibleKinds, newKind]);

  useEffect(() => {
    if (!isHospitality && newPlatform === 'eventinc') setNewPlatform('google_maps');
  }, [isHospitality, newPlatform]);

  const abortRef = useRef<AbortController | null>(null);
  const [loadErr, setLoadErr] = useState('');

  const load = useCallback(async () => {
    abortRef.current?.abort();
    const controller = new AbortController();
    abortRef.current = controller;
    setOverview(null);
    setLoadErr('');
    try {
      const body = await getJson<{ overview: ReputationOverviewPayload }>(`/api/v3/reputation/overview?venue=${encodeURIComponent(venue)}`, {
        signal: controller.signal,
      });
      if (!controller.signal.aborted) setOverview(body.overview);
    } catch (e) {
      if (!controller.signal.aborted) setLoadErr(e instanceof Error ? e.message : String(e));
    }
  }, [venue]);

  useEffect(() => {
    void load();
    return () => abortRef.current?.abort();
  }, [load]);

  const triggerAgentScrape = async () => {
    setScraping(true);
    try {
      const targetVenue = venue === 'ALL' ? (venues[0] ?? '') : venue;
      const res = await postJson<{ agent_note_id: number }>('/api/v3/reputation/presence/request-scrape', {
        venue_name: targetVenue,
      });
      onNotify(`Queued AI Agent scrape job #${res.agent_note_id} across all web places & event portals`);
    } catch (err) {
      onNotify(err instanceof Error ? err.message : String(err), true);
    } finally {
      setScraping(false);
    }
  };

  const addListing = async () => {
    if (!newTitle.trim() || !newUrl.trim()) {
      onNotify('Title and URL are required', true);
      return;
    }
    try {
      await postJson('/api/v3/reputation/presence/upsert', {
        listing: {
          venue_name: newVenue,
          kind: newKind,
          platform: newPlatform,
          title: newTitle.trim(),
          url: newUrl.trim(),
          reach_30d: Number(newReach) || 0,
          scraped_by: 'manual-ui',
        },
      });
      setNewTitle('');
      setNewUrl('');
      setAdding(false);
      await load();
      onNotify('Added external web place to Consolidated Reach View');
    } catch (err) {
      onNotify(err instanceof Error ? err.message : String(err), true);
    }
  };

  const card = overview?.reach_card;
  const listings: WebPresenceListingRow[] = (overview?.listings ?? []).filter((l) => {
    if (kindFilter === 'ALL') return true;
    if (kindFilter === 'DRIFT') return !l.nap_hours_ok || l.status === 'drift_detected' || l.status === 'stale';
    return l.kind === kindFilter;
  });

  return (
    <div style={{ display: 'flex', flexDirection: 'column', gap: 16 }} data-testid="web-presence-reach-panel">
      {/* Consolidated Reach Overview Hero Card */}
      <div className="card card-pad" style={{ display: 'flex', flexDirection: 'column', gap: 16, borderColor: 'var(--border-strong)' }}>
        <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'flex-start', flexWrap: 'wrap', gap: 12 }}>
          <div>
            <div style={{ display: 'flex', alignItems: 'center', gap: 8 }}>
              <Globe size={18} style={{ color: 'var(--brand)' }} />
              <h3 style={{ margin: 0, fontSize: 17 }}>Consolidated Web Presence, Event Pages &amp; Reach Overview</h3>
            </div>
            <div style={{ fontSize: 12.5, color: 'var(--ink-muted)', marginTop: 2 }}>
              {isHospitality
                ? 'Every external place where your venue appears — Google Maps, EventInc, Hochzeitsportal24, Instagram, Facebook Event Pages, TripAdvisor & Delivery Apps — scraped and rolled up by AI agents.'
                : 'Every external place where your organization appears — Google Maps, Event Pages, Instagram, Facebook, LinkedIn & review directories — scraped and rolled up by AI agents.'}
            </div>
          </div>
          <div style={{ display: 'flex', gap: 8, flexWrap: 'wrap' }}>
            <select className="input" aria-label={isHospitality ? 'Filter by venue' : 'Filter by location'} style={{ width: 'auto' }} value={venue} onChange={(e) => setVenue(e.target.value)}>
              <option value="ALL">{isHospitality ? 'All Venues' : 'All Locations'}</option>
              {venues.map((v) => <option key={v} value={v}>{v}</option>)}
            </select>
            <button type="button" className="btn btn-sm" onClick={() => void load()}><RefreshCw size={12} /> Refresh</button>
            <button type="button" className="btn btn-sm" onClick={() => setAdding((v) => !v)}><Plus size={12} /> Add Place</button>
            <button
              type="button"
              className="btn btn-sm btn-primary"
              disabled={scraping}
              onClick={() => void triggerAgentScrape()}
              data-testid="request-agent-scrape-btn"
            >
              <Bot size={13} /> {scraping ? 'Queuing…' : 'Ask Agent to Scrape All Places'}
            </button>
          </div>
        </div>

        {/* Ranked Reach KPI Strip */}
        {loadErr && (
          <div role="alert" style={{ padding: '8px 10px', borderRadius: 'var(--radius-sm)', background: 'var(--danger-soft)', color: 'var(--danger)', fontSize: 12.5, display: 'flex', justifyContent: 'space-between', alignItems: 'center', gap: 8 }}>
            <span>{loadErr}</span>
            <button type="button" className="btn btn-sm" onClick={() => void load()}>Retry</button>
          </div>
        )}
        <div style={{ display: 'grid', gridTemplateColumns: 'repeat(auto-fit, minmax(175px, 1fr))', gap: 12 }}>
          <div style={{ padding: 14, borderRadius: 'var(--radius-sm)', background: 'var(--surface-2)', border: '1px solid var(--border)' }}>
            <div style={{ fontSize: 11.5, fontWeight: 600, color: 'var(--ink-muted)' }}>Total 30-Day Reach</div>
            <div className="num" style={{ fontSize: 30, fontWeight: 800, color: 'var(--brand)', letterSpacing: '-0.03em' }}>
              {fmtNum(card?.total_reach_30d ?? 0)}
            </div>
            <div style={{ fontSize: 11.5, color: 'var(--ink-muted)' }}>
              {fmtNum(card?.total_impressions_30d ?? 0)} impressions
            </div>
          </div>
          <div style={{ padding: 14, borderRadius: 'var(--radius-sm)', background: 'var(--surface-2)', border: '1px solid var(--border)' }}>
            <div style={{ fontSize: 11.5, fontWeight: 600, color: 'var(--ink-muted)' }}>Clicks &amp; Enquiries (30d)</div>
            <div className="num" style={{ fontSize: 26, fontWeight: 800 }}>
              {fmtNum(card?.total_clicks_30d ?? 0)}
            </div>
            <div style={{ fontSize: 11.5, color: 'var(--ok)', fontWeight: 600 }}>
              {fmtNum(card?.total_enquiries_30d ?? 0)} direct enquiries / orders
            </div>
          </div>
          <div style={{ padding: 14, borderRadius: 'var(--radius-sm)', background: 'var(--surface-2)', border: '1px solid var(--border)' }}>
            <div style={{ fontSize: 11.5, fontWeight: 600, color: 'var(--ink-muted)' }}>Tracked Places &amp; Event Pages</div>
            <div className="num" style={{ fontSize: 26, fontWeight: 800 }}>
              {card?.total_places ?? 0}
            </div>
            <div style={{ fontSize: 11.5, color: 'var(--ink-muted)' }}>
              {card?.event_pages_count ?? 0} event portals/pages · {card?.synced_count ?? 0} synced
            </div>
          </div>
          <div style={{ padding: 14, borderRadius: 'var(--radius-sm)', background: 'var(--surface-2)', border: '1px solid var(--border)' }}>
            <div style={{ fontSize: 11.5, fontWeight: 600, color: 'var(--ink-muted)' }}>Weighted Rating &amp; Followers</div>
            <div className="num" style={{ fontSize: 26, fontWeight: 800, display: 'flex', alignItems: 'center', gap: 5 }}>
              <Star size={18} style={{ color: 'var(--warn)' }} />
              {card && card.weighted_rating_tenths > 0 ? (card.weighted_rating_tenths / 10).toFixed(1) : '—'}
            </div>
            <div style={{ fontSize: 11.5, color: 'var(--ink-muted)' }}>
              {fmtNum(card?.total_platform_reviews ?? 0)} reviews · {fmtNum(card?.total_followers ?? 0)} followers
            </div>
          </div>
          <div style={{ padding: 14, borderRadius: 'var(--radius-sm)', background: 'var(--surface-2)', border: '1px solid var(--border)' }}>
            <div style={{ fontSize: 11.5, fontWeight: 600, color: 'var(--ink-muted)' }}>NAP / Opening-Hours Drift</div>
            <div className="num" style={{ fontSize: 26, fontWeight: 800, color: (card?.drift_alerts_count ?? 0) > 0 ? 'var(--danger)' : 'var(--ok)' }}>
              {card?.drift_alerts_count ?? 0}
            </div>
            <div style={{ fontSize: 11.5, color: 'var(--ink-muted)' }}>
              {(card?.drift_alerts_count ?? 0) > 0 ? 'Outdated hours/info detected' : 'All places consistent'}
            </div>
          </div>
        </div>
      </div>

      {adding && (
        <div className="card card-pad" style={{ display: 'flex', flexDirection: 'column', gap: 10, borderColor: 'var(--brand)' }}>
          <strong style={{ fontSize: 13 }}>Add External Listing, Event Page, or Social Profile</strong>
          <div style={{ display: 'grid', gridTemplateColumns: 'repeat(auto-fit, minmax(170px, 1fr))', gap: 8 }}>
            <select className="input" aria-label="External place category" value={newKind} onChange={(e) => setNewKind(e.target.value)}>
              {visibleKinds.filter((k) => k.id !== 'ALL' && k.id !== 'DRIFT').map((k) => <option key={k.id} value={k.id}>{k.label}</option>)}
            </select>
            <input className="input" aria-label="Platform (e.g. google_maps, eventbrite)" placeholder="Platform (e.g. google_maps, eventbrite)" value={newPlatform} onChange={(e) => setNewPlatform(e.target.value)} />
            <select className="input" aria-label={isHospitality ? 'Target venue' : 'Target location'} value={newVenue} onChange={(e) => setNewVenue(e.target.value)}>
              <option value="">{isHospitality ? 'All Venues' : 'All Locations'}</option>
              {venues.map((v) => <option key={v} value={v}>{v}</option>)}
            </select>
            <input className="input" aria-label="30d reach" placeholder="30d reach" type="number" value={newReach} onChange={(e) => setNewReach(e.target.value)} />
          </div>
          <div style={{ display: 'grid', gridTemplateColumns: '1fr 1fr', gap: 8 }}>
            <input className="input" aria-label="Listing / Event page title" placeholder="Listing / Event page title" value={newTitle} onChange={(e) => setNewTitle(e.target.value)} />
            <input className="input" aria-label="Listing or event page URL" placeholder="https://..." value={newUrl} onChange={(e) => setNewUrl(e.target.value)} />
          </div>
          <div style={{ display: 'flex', justifyContent: 'flex-end', gap: 8 }}>
            <button type="button" className="btn btn-sm" onClick={() => setAdding(false)}>Cancel</button>
            <button type="button" className="btn btn-sm btn-primary" onClick={() => void addListing()}>Save Place</button>
          </div>
        </div>
      )}

      {/* Filter pills */}
      <div style={{ display: 'flex', gap: 6, flexWrap: 'wrap' }}>
        {visibleKinds.map((k) => (
          <button key={k.id} type="button" aria-pressed={kindFilter === k.id} className={`btn btn-sm ${kindFilter === k.id ? 'btn-primary' : ''}`} onClick={() => setKindFilter(k.id)}>
            {k.label}
          </button>
        ))}
      </div>

      {/* Consolidated All-Places Grid */}
      <div style={{ display: 'grid', gridTemplateColumns: 'repeat(auto-fill, minmax(310px, 1fr))', gap: 14 }}>
        {listings.map((l) => (
          <div
            key={l.id}
            className="card card-pad"
            style={{
              display: 'flex',
              flexDirection: 'column',
              gap: 10,
              borderColor: !l.nap_hours_ok || l.status === 'drift_detected' ? 'var(--danger)' : undefined,
            }}
          >
            <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', gap: 6 }}>
              <span className="badge badge-info">{humanizeEnum(l.platform)}</span>
              <span className={`badge ${l.status === 'synced' && l.nap_hours_ok ? 'badge-ok' : 'badge-danger'}`}>
                {l.status === 'synced' && l.nap_hours_ok ? <CheckCircle2 size={11} /> : <AlertTriangle size={11} />}
                {humanizeEnum(l.nap_hours_ok ? l.status : 'drift_detected')}
              </span>
            </div>

            <div>
              <strong style={{ fontSize: 13.5 }}>{l.title}</strong>
              <div style={{ fontSize: 11.5, color: 'var(--ink-muted)', marginTop: 2 }}>
                {l.venue_name || (isHospitality ? 'All Venues' : 'All Locations')} · {humanizeEnum(l.kind)}
              </div>
            </div>

            <div style={{ display: 'grid', gridTemplateColumns: 'repeat(3, 1fr)', gap: 8, padding: '8px 10px', borderRadius: 'var(--radius-sm)', background: 'var(--surface-2)' }}>
              <div>
                <div style={{ fontSize: 10.5, color: 'var(--ink-muted)' }}>Reach 30d</div>
                <strong className="num" style={{ fontSize: 14 }}>{fmtNum(l.reach_30d)}</strong>
              </div>
              <div>
                <div style={{ fontSize: 10.5, color: 'var(--ink-muted)' }}>Clicks</div>
                <strong className="num" style={{ fontSize: 14 }}>{fmtNum(l.clicks_30d)}</strong>
              </div>
              <div>
                <div style={{ fontSize: 10.5, color: 'var(--ink-muted)' }}>Enquiries</div>
                <strong className="num" style={{ fontSize: 14, color: 'var(--ok)' }}>{fmtNum(l.enquiries_30d)}</strong>
              </div>
            </div>

            <div style={{ display: 'flex', gap: 8, flexWrap: 'wrap', fontSize: 11.5, color: 'var(--ink-secondary)' }}>
              {l.rating_tenths > 0 && <span className="badge badge-warn num">{(l.rating_tenths / 10).toFixed(1)} ★ ({fmtNum(l.review_count)})</span>}
              {l.followers_count > 0 && <span className="badge num">{fmtNum(l.followers_count)} followers</span>}
            </div>

            {l.drift_note && (
              <div style={{ padding: '7px 9px', borderRadius: 'var(--radius-sm)', background: 'var(--danger-soft)', color: 'var(--danger)', fontSize: 12, fontWeight: 600 }}>
                <AlertTriangle size={12} style={{ marginInlineEnd: 5, verticalAlign: '-1px' }} />
                {l.drift_note}
              </div>
            )}

            <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', marginTop: 'auto', fontSize: 11, color: 'var(--ink-muted)' }}>
              <span className="mono">scraped by {l.scraped_by}</span>
              {safeExternalHref(l.url) && (
                <a href={safeExternalHref(l.url)!} target="_blank" rel="noreferrer" style={{ display: 'inline-flex', alignItems: 'center', gap: 4, fontWeight: 600 }}>
                  Open Page <ExternalLink size={11} />
                </a>
              )}
            </div>
          </div>
        ))}
      </div>
    </div>
  );
}
