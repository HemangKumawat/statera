import { useCallback, useEffect, useRef, useState } from 'react';
import { AlertTriangle, Check, ExternalLink, MessageSquarePlus, RefreshCw, Star, ThumbsDown, ThumbsUp } from 'lucide-react';
import { getJson, humanizeEnum, postJson, safeExternalHref } from '../../api';

export interface AspectHitRow {
  aspect: string;
  label: string;
  score: number;
  excerpt: string;
}

export interface AspectSummaryRow {
  aspect: string;
  label: string;
  avg_score: number;
  mentions: number;
  positive_count: number;
  negative_count: number;
  sample_praise: string;
  sample_complaint: string;
}

export interface SentimentReviewRow {
  id: number;
  venue_name: string;
  platform: string;
  author_name: string;
  rating_tenths: number;
  review_text: string;
  overall_score: number;
  sentiment_label: string;
  aspects: AspectHitRow[];
  urgent_flags: string[];
  reply_draft: string;
  reply_status: string;
  source_url: string;
  scraped_by: string;
  reviewed_at: string;
}

export interface WebPresenceListingRow {
  id: number;
  venue_name: string;
  kind: string;
  platform: string;
  title: string;
  url: string;
  status: string;
  reach_30d: number;
  impressions_30d: number;
  clicks_30d: number;
  enquiries_30d: number;
  rating_tenths: number;
  review_count: number;
  followers_count: number;
  nap_hours_ok: boolean;
  drift_note: string;
  last_scraped_at: string;
  scraped_by: string;
}

export interface ReputationOverviewPayload {
  preset: string;
  review_count: number;
  avg_rating_tenths: number;
  overall_sentiment_score: number;
  positive_count: number;
  mixed_count: number;
  negative_count: number;
  urgent_review_count: number;
  aspects: AspectSummaryRow[];
  reach_card: {
    total_places: number;
    event_pages_count: number;
    synced_count: number;
    drift_alerts_count: number;
    total_reach_30d: number;
    total_impressions_30d: number;
    total_clicks_30d: number;
    total_enquiries_30d: number;
    total_followers: number;
    weighted_rating_tenths: number;
    total_platform_reviews: number;
  };
  reviews: SentimentReviewRow[];
  listings: WebPresenceListingRow[];
}

interface Props {
  venues: string[];
  defaultPreset?: string;
  enabledModules?: string[];
  onNotify: (msg: string, isError?: boolean) => void;
}

const PLATFORMS = [
  'ALL', 'google_maps', 'tripadvisor', 'table_booking', 'lieferando', 'wolt', 'uber_eats', 'eventinc', 'trustpilot',
  'social_instagram', 'social_facebook', 'social_x', 'social_tiktok', 'social_gbp',
];

const HOSPITALITY_PLATFORMS = new Set(['tripadvisor', 'table_booking', 'lieferando', 'wolt', 'uber_eats', 'eventinc']);

export function SentimentRadarPanel({ venues, defaultPreset = 'general', enabledModules, onNotify }: Props) {
  const hasHospitality = !enabledModules || enabledModules.includes('hospitality-pos') || enabledModules.includes('banquet-events') || enabledModules.includes('reservations-host');
  const hasNgo = !enabledModules || enabledModules.includes('ngo-funds-grants');
  const hasScience = !enabledModules || enabledModules.includes('science-lab-ops');
  const allowedPresets = [
    ...(hasHospitality ? ['hospitality'] : []),
    ...(hasNgo ? ['ngo'] : []),
    ...(hasScience ? ['university'] : []),
    'general',
  ];
  const [venue, setVenue] = useState('ALL');
  const [preset, setPreset] = useState(allowedPresets.includes(defaultPreset) ? defaultPreset : 'general');
  useEffect(() => {
    setPreset(allowedPresets.includes(defaultPreset) ? defaultPreset : 'general');
  }, [defaultPreset, hasHospitality, hasNgo, hasScience]);
  const [platformFilter, setPlatformFilter] = useState('ALL');
  const [overview, setOverview] = useState<ReputationOverviewPayload | null>(null);
  const [drafts, setDrafts] = useState<Record<number, string>>({});
  const [adding, setAdding] = useState(false);
  const [newPlat, setNewPlat] = useState('google_maps');
  const [newVenue, setNewVenue] = useState(venues[0] ?? '');
  const [newAuthor, setNewAuthor] = useState('');
  const [newStars, setNewStars] = useState(5);
  const [newText, setNewText] = useState('');

  useEffect(() => {
    if (venue !== 'ALL' && !venues.includes(venue)) setVenue('ALL');
    if (newVenue && !venues.includes(newVenue)) setNewVenue(venues[0] ?? '');
  }, [venues, venue, newVenue]);

  useEffect(() => {
    if (preset !== 'hospitality' && HOSPITALITY_PLATFORMS.has(newPlat)) setNewPlat('google_maps');
    if (preset !== 'hospitality' && HOSPITALITY_PLATFORMS.has(platformFilter)) setPlatformFilter('ALL');
  }, [preset, newPlat, platformFilter]);

  const abortRef = useRef<AbortController | null>(null);
  const [loadErr, setLoadErr] = useState('');

  const load = useCallback(async () => {
    abortRef.current?.abort();
    const controller = new AbortController();
    abortRef.current = controller;
    setOverview(null);
    setLoadErr('');
    try {
      const qs = new URLSearchParams({ venue, preset });
      const body = await getJson<{ overview: ReputationOverviewPayload }>(`/api/v3/reputation/overview?${qs.toString()}`, {
        signal: controller.signal,
      });
      if (!controller.signal.aborted) setOverview(body.overview);
    } catch (e) {
      if (!controller.signal.aborted) setLoadErr(e instanceof Error ? e.message : String(e));
    }
  }, [preset, venue]);

  useEffect(() => {
    void load();
    return () => abortRef.current?.abort();
  }, [load]);

  useEffect(() => {
    const onTopic = (ev: Event) => {
      const t = (ev as CustomEvent<string>).detail;
      if (t === 'marketing' || t === 'social_autopilot' || t === 'reconnect') void load();
    };
    window.addEventListener('statera:live-topic', onTopic);
    return () => window.removeEventListener('statera:live-topic', onTopic);
  }, [load]);

  const ingestOne = async () => {
    if (!newAuthor.trim() || !newText.trim()) {
      onNotify('Author and review text are required', true);
      return;
    }
    try {
      await postJson('/api/v3/reputation/reviews/ingest', {
        review: {
          venue_name: newVenue,
          platform: newPlat,
          author_name: newAuthor.trim(),
          rating_tenths: newStars * 10,
          review_text: newText.trim(),
          preset,
          scraped_by: 'manual-ui',
        },
      });
      setNewAuthor('');
      setNewText('');
      setAdding(false);
      await load();
      onNotify('Review analyzed & added to Sentiment Radar');
    } catch (err) {
      onNotify(err instanceof Error ? err.message : String(err), true);
    }
  };

  const saveDraft = async (id: number, status: 'approved' | 'posted', fallbackDraft = '') => {
    const text = (drafts[id] ?? fallbackDraft).trim();
    if (!text) {
      onNotify('Enter a reply draft first', true);
      return;
    }
    try {
      await postJson(`/api/v3/reputation/reviews/${id}/reply-draft`, {
        reply_draft: text,
        reply_status: status,
      });
      await load();
      onNotify(`Reply draft saved (${status})`);
    } catch (err) {
      onNotify(err instanceof Error ? err.message : String(err), true);
    }
  };

  const isHospitalityPreset = preset === 'hospitality';
  const basePlatforms = isHospitalityPreset
    ? PLATFORMS
    : PLATFORMS.filter((p) => !HOSPITALITY_PLATFORMS.has(p));
  const dynamicPlatforms = Array.from(new Set([...basePlatforms, ...(overview?.reviews ?? []).map((r) => r.platform)]));
  const filteredReviews = (overview?.reviews ?? []).filter(
    (r) => platformFilter === 'ALL' || r.platform === platformFilter
  );

  return (
    <div style={{ display: 'flex', flexDirection: 'column', gap: 16 }} data-testid="sentiment-radar-panel">
      <div className="card card-pad" style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', flexWrap: 'wrap', gap: 10 }}>
        <div>
          <h3 style={{ margin: 0, fontSize: 16 }}>Adaptive Aspect Sentiment Radar</h3>
          <div style={{ fontSize: 12, color: 'var(--ink-muted)' }}>
            {isHospitalityPreset
              ? 'Scores Google Maps, TripAdvisor, reservation portals, delivery apps & event pages by domain aspects (Food, Speed, Warmth, Delivery, Events).'
              : 'Scores Google Maps, Trustpilot, social channels & public directories by domain aspects tailored to your organization.'}
          </div>
        </div>
        <div style={{ display: 'flex', gap: 8, flexWrap: 'wrap', alignItems: 'center' }}>
          <select className="input" style={{ width: 'auto' }} value={venue} onChange={(e) => setVenue(e.target.value)} aria-label={isHospitalityPreset ? 'Filter venue' : 'Filter location'}>
            <option value="ALL">{isHospitalityPreset ? 'All Venues' : 'All Locations'}</option>
            {venues.map((v) => <option key={v} value={v}>{v}</option>)}
          </select>
          <select className="input" style={{ width: 'auto' }} value={preset} onChange={(e) => setPreset(e.target.value)} aria-label="Aspect domain preset">
            {hasHospitality && <option value="hospitality">Restaurant / Gastro Aspects</option>}
            {hasNgo && <option value="ngo">NGO / Verein Aspects</option>}
            {hasScience && <option value="university">University / Lab Aspects</option>}
            <option value="general">General Business Aspects</option>
          </select>
          <button type="button" className="btn btn-sm" onClick={() => void load()}><RefreshCw size={12} /> Refresh</button>
          <button type="button" className="btn btn-sm btn-primary" onClick={() => setAdding((v) => !v)}>
            <MessageSquarePlus size={12} /> Log Review
          </button>
        </div>
      </div>

      {loadErr && (
        <div role="alert" className="card card-pad" style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', gap: 10, borderColor: 'var(--danger)', color: 'var(--danger)', fontSize: 13 }}>
          <span>{loadErr}</span>
          <button type="button" className="btn btn-sm" onClick={() => void load()}>Retry</button>
        </div>
      )}

      {adding && (
        <div className="card card-pad" style={{ display: 'flex', flexDirection: 'column', gap: 10, borderColor: 'var(--brand)' }}>
          <strong style={{ fontSize: 13 }}>Ingest &amp; Auto-Score External Review</strong>
          <div style={{ display: 'grid', gridTemplateColumns: 'repeat(auto-fit, minmax(170px, 1fr))', gap: 8 }}>
            <select className="input" aria-label="Review platform" value={newPlat} onChange={(e) => setNewPlat(e.target.value)}>
              {basePlatforms.filter((p) => p !== 'ALL').map((p) => <option key={p} value={p}>{humanizeEnum(p)}</option>)}
            </select>
            <select className="input" aria-label="Review location" value={newVenue} onChange={(e) => setNewVenue(e.target.value)}>
              <option value="">All / General</option>
              {venues.map((v) => <option key={v} value={v}>{v}</option>)}
            </select>
            <input className="input" aria-label="Reviewer name" placeholder="Reviewer name" value={newAuthor} onChange={(e) => setNewAuthor(e.target.value)} />
            <select className="input" aria-label="Star rating" value={newStars} onChange={(e) => setNewStars(Number(e.target.value))}>
              {[5, 4, 3, 2, 1].map((n) => <option key={n} value={n}>{n} ★</option>)}
            </select>
          </div>
          <textarea className="input" rows={2} aria-label="Paste review text (DE or EN): aspects scored deterministically" placeholder="Paste review text (DE or EN): aspects scored deterministically..." value={newText} onChange={(e) => setNewText(e.target.value)} />
          <div style={{ display: 'flex', justifyContent: 'flex-end', gap: 8 }}>
            <button type="button" className="btn btn-sm" onClick={() => setAdding(false)}>Cancel</button>
            <button type="button" className="btn btn-sm btn-primary" onClick={() => void ingestOne()}>Analyze &amp; Save</button>
          </div>
        </div>
      )}

      {/* Summary KPI strip */}
      <div className="kpi-grid">
        <div className="card card-pad col-3">
          <div style={{ fontSize: 12, color: 'var(--ink-muted)', fontWeight: 600 }}>Overall Sentiment</div>
          <div className="num" style={{ fontSize: 28, fontWeight: 800, color: (overview?.overall_sentiment_score ?? 0) >= 25 ? 'var(--ok)' : (overview?.overall_sentiment_score ?? 0) <= -15 ? 'var(--danger)' : 'var(--warn)' }}>
            {overview ? `${overview.overall_sentiment_score > 0 ? '+' : ''}${overview.overall_sentiment_score}` : '—'}
          </div>
          <div style={{ fontSize: 11.5, color: 'var(--ink-muted)' }}>scale -100 to +100 · {overview?.review_count ?? 0} reviews</div>
        </div>
        <div className="card card-pad col-3">
          <div style={{ fontSize: 12, color: 'var(--ink-muted)', fontWeight: 600 }}>Average Rating</div>
          <div className="num" style={{ fontSize: 28, fontWeight: 800, display: 'flex', alignItems: 'center', gap: 6 }}>
            <Star size={20} style={{ color: 'var(--warn)' }} />
            {overview && overview.avg_rating_tenths > 0 ? (overview.avg_rating_tenths / 10).toFixed(1) : '—'}
          </div>
          <div style={{ fontSize: 11.5, color: 'var(--ink-muted)' }}>across all scraped platforms</div>
        </div>
        <div className="card card-pad col-3">
          <div style={{ fontSize: 12, color: 'var(--ink-muted)', fontWeight: 600 }}>Sentiment Split</div>
          <div style={{ display: 'flex', gap: 6, marginTop: 8, flexWrap: 'wrap' }}>
            <span className="badge badge-ok">{overview?.positive_count ?? 0} positive</span>
            <span className="badge badge-warn">{overview?.mixed_count ?? 0} mixed</span>
            <span className="badge badge-danger">{overview?.negative_count ?? 0} negative</span>
          </div>
        </div>
        <div className="card card-pad col-3">
          <div style={{ fontSize: 12, color: 'var(--ink-muted)', fontWeight: 600 }}>Urgent Ops Flags</div>
          <div className="num" style={{ fontSize: 28, fontWeight: 800, color: (overview?.urgent_review_count ?? 0) > 0 ? 'var(--danger)' : 'var(--ok)' }}>
            {overview?.urgent_review_count ?? 0}
          </div>
          <div style={{ fontSize: 11.5, color: 'var(--ink-muted)' }}>
            {isHospitalityPreset ? 'food safety, hygiene, billing' : 'compliance, quality, billing'}
          </div>
        </div>
      </div>

      {/* Aspect Heatmap */}
      <div className="card card-pad" style={{ display: 'flex', flexDirection: 'column', gap: 12 }}>
        <strong style={{ fontSize: 14 }}>
          {isHospitalityPreset
            ? 'Aspect-Level Sentiment Heatmap (Restaurant & Venue Breakdown)'
            : 'Aspect-Level Sentiment Heatmap (Organization & Channel Breakdown)'}
        </strong>
        {(overview?.aspects?.length ?? 0) === 0 ? (
          <div style={{ color: 'var(--ink-muted)', fontSize: 13 }}>No aspect mentions scored yet.</div>
        ) : (
          <div style={{ display: 'grid', gridTemplateColumns: 'repeat(auto-fill, minmax(300px, 1fr))', gap: 12 }}>
            {(overview?.aspects ?? []).map((asp) => {
              const pct = Math.round(((asp.avg_score + 100) / 200) * 100);
              const tone = asp.avg_score >= 25 ? 'ok' : asp.avg_score <= -15 ? '' : 'warn';
              return (
                <div key={asp.aspect} style={{ padding: 12, borderRadius: 'var(--radius-sm)', border: '1px solid var(--border)', background: 'var(--surface-2)', display: 'flex', flexDirection: 'column', gap: 6 }}>
                  <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center' }}>
                    <strong style={{ fontSize: 13 }}>{asp.label}</strong>
                    <span className={`badge ${asp.avg_score >= 25 ? 'badge-ok' : asp.avg_score <= -15 ? 'badge-danger' : 'badge-warn'} num`}>
                      {asp.avg_score > 0 ? '+' : ''}{asp.avg_score} ({asp.mentions}×)
                    </span>
                  </div>
                  <div className="meter-track"><div className={`meter-fill ${tone}`} style={{ width: `${Math.max(4, pct)}%` }} /></div>
                  <div style={{ display: 'flex', gap: 10, fontSize: 11.5, color: 'var(--ink-muted)' }}>
                    <span><ThumbsUp size={11} style={{ verticalAlign: '-1px' }} /> {asp.positive_count}</span>
                    <span><ThumbsDown size={11} style={{ verticalAlign: '-1px' }} /> {asp.negative_count}</span>
                  </div>
                  {asp.sample_complaint && (
                    <div style={{ fontSize: 11.5, color: 'var(--danger)' }}>Watch: “{asp.sample_complaint}”</div>
                  )}
                  {asp.sample_praise && (
                    <div style={{ fontSize: 11.5, color: 'var(--ok)' }}>Strength: “{asp.sample_praise}”</div>
                  )}
                </div>
              );
            })}
          </div>
        )}
      </div>

      {/* Multi-Platform Reviews Feed */}
      <div className="card card-pad" style={{ display: 'flex', flexDirection: 'column', gap: 12 }}>
        <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', flexWrap: 'wrap', gap: 8 }}>
          <strong style={{ fontSize: 14 }}>Multi-Platform Reviews ({filteredReviews.length})</strong>
          <div style={{ display: 'flex', gap: 6, flexWrap: 'wrap' }}>
            {dynamicPlatforms.map((p) => (
              <button key={p} type="button" aria-pressed={platformFilter === p} className={`btn btn-sm ${platformFilter === p ? 'btn-primary' : ''}`} onClick={() => setPlatformFilter(p)}>
                {p === 'ALL' ? 'All Platforms' : humanizeEnum(p)}
              </button>
            ))}
          </div>
        </div>
        <div style={{ display: 'flex', flexDirection: 'column', gap: 10 }}>
          {filteredReviews.map((r) => (
            <div key={r.id} style={{ padding: 12, borderRadius: 'var(--radius-sm)', border: '1px solid var(--border)', display: 'flex', flexDirection: 'column', gap: 8 }}>
              <div style={{ display: 'flex', alignItems: 'center', flexWrap: 'wrap', gap: 8 }}>
                <span className="badge badge-info">{humanizeEnum(r.platform)}</span>
                <strong>{r.author_name}</strong>
                {r.rating_tenths > 0 ? (
                  <span className="badge badge-warn num">{(r.rating_tenths / 10).toFixed(1)} ★</span>
                ) : (
                  <span className="badge badge-neutral">Unrated</span>
                )}
                {r.venue_name && <span className="badge">{r.venue_name}</span>}
                <span className={`badge ${r.sentiment_label === 'positive' ? 'badge-ok' : r.sentiment_label === 'negative' ? 'badge-danger' : 'badge-warn'}`}>
                  {humanizeEnum(r.sentiment_label)} ({r.overall_score > 0 ? '+' : ''}{r.overall_score})
                </span>
                {r.urgent_flags.map((f) => (
                  <span key={f} className="badge badge-danger"><AlertTriangle size={11} /> {humanizeEnum(f)}</span>
                ))}
                {safeExternalHref(r.source_url) && (
                  <a href={safeExternalHref(r.source_url)!} target="_blank" rel="noreferrer" style={{ marginInlineStart: 'auto', fontSize: 12, display: 'inline-flex', alignItems: 'center', gap: 4 }}>
                    Source <ExternalLink size={11} />
                  </a>
                )}
              </div>
              <div className="prose-cap" style={{ fontSize: 13 }}>{r.review_text}</div>
              {r.aspects.length > 0 && (
                <div style={{ display: 'flex', gap: 6, flexWrap: 'wrap' }}>
                  {r.aspects.map((a) => (
                    <span key={a.aspect} className={`badge ${a.score >= 20 ? 'badge-ok' : a.score <= -15 ? 'badge-danger' : 'badge-neutral'}`}>
                      {a.label}: {a.score > 0 ? '+' : ''}{a.score}
                    </span>
                  ))}
                </div>
              )}
              <div style={{ display: 'flex', gap: 8, alignItems: 'center', flexWrap: 'wrap' }}>
                <input
                  className="input"
                  aria-label="Draft owner reply"
                  style={{ flex: 1, minWidth: 220 }}
                  placeholder="Draft owner reply (never auto-posted externally)..."
                  value={drafts[r.id] ?? r.reply_draft}
                  onChange={(e) => setDrafts((d) => ({ ...d, [r.id]: e.target.value }))}
                />
                <button type="button" className="btn btn-sm" onClick={() => void saveDraft(r.id, 'approved', r.reply_draft)}>
                  <Check size={12} /> Approve Draft
                </button>
                {r.reply_status !== 'posted' && (
                  <button type="button" className="btn btn-sm btn-primary" onClick={() => void saveDraft(r.id, 'posted', r.reply_draft)}>
                    Mark Posted
                  </button>
                )}
                <span className="badge">{humanizeEnum(r.reply_status)}</span>
              </div>
            </div>
          ))}
        </div>
      </div>
    </div>
  );
}
