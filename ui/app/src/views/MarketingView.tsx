import { useEffect, useState } from 'react';
import { FileInput, GitBranch, Globe, Link2, Mail, Send, Star, TrendingUp } from 'lucide-react';
import type { BootstrapPayload } from '../types';
import { fmtDateTime, fmtEur, parseEurToMinor, postJson } from '../api';
import { WorkflowsTab } from './marketing/WorkflowsTab';
import { CampaignsFormsTab } from './marketing/CampaignsFormsTab';
import { SentimentRadarPanel } from './marketing/SentimentRadarPanel';
import { SocialAutopilotPanel } from './marketing/SocialAutopilotPanel';
import { WebPresenceReachPanel } from './marketing/WebPresenceReachPanel';
import { OmarchyWorkflowsPanel } from '../components/OmarchyWorkflowsPanel';

interface Props {
  data: BootstrapPayload;
  initialTab?: string;
  reorganiseMode?: boolean;
  onRefresh: () => Promise<void>;
  onNotify: (msg: string, isError?: boolean) => void;
}

type MktTab = 'workflows' | 'campaigns' | 'forms' | 'social' | 'reputation' | 'presence' | 'roas' | 'links';

export function MarketingView({ data, initialTab, reorganiseMode = false, onRefresh, onNotify }: Props) {
  const enabledIds = data.modules?.enabled_ids;
  const growthEnabled = !enabledIds || enabledIds.includes('growth-automation');
  const omarchyEnabled = !enabledIds || enabledIds.includes('omarchy-workflows');
  const reputationReachEnabled = Boolean(enabledIds?.includes('reputation-reach'));
  const socialAutopilotEnabled = Boolean(enabledIds?.includes('postiz-social-autopilot'));
  const isTabAllowed = (t: MktTab): boolean => {
    if (t === 'social') return socialAutopilotEnabled;
    if (t === 'presence') return reputationReachEnabled;
    if (t === 'reputation') return reputationReachEnabled || growthEnabled;
    if (t === 'workflows') return growthEnabled || omarchyEnabled;
    return growthEnabled;
  };
  const fallbackTab: MktTab = socialAutopilotEnabled
    ? 'social'
    : reputationReachEnabled
      ? 'presence'
      : growthEnabled || omarchyEnabled
        ? 'workflows'
        : 'reputation';
  const [tab, setTab] = useState<MktTab>(fallbackTab);
  useEffect(() => {
    if (initialTab && ['workflows', 'campaigns', 'forms', 'social', 'reputation', 'presence', 'roas', 'links'].includes(initialTab)) {
      const want = initialTab as MktTab;
      if (isTabAllowed(want)) setTab(want);
    }
  }, [initialTab, growthEnabled, omarchyEnabled, reputationReachEnabled, socialAutopilotEnabled]);
  useEffect(() => {
    if (!isTabAllowed(tab)) setTab(fallbackTab);
  }, [tab, fallbackTab, growthEnabled, omarchyEnabled, reputationReachEnabled, socialAutopilotEnabled]);
  const venueNames = Array.from(new Set(data.venues.map((v) => v.venue_name)));
  const [linkSlug, setLinkSlug] = useState('');
  const [linkName, setLinkName] = useState('');
  const [linkTarget, setLinkTarget] = useState('https://example.com/events');

  const [spendPlatform, setSpendPlatform] = useState('meta_ads');
  const [spendCampaign, setSpendCampaign] = useState('Spring Events 2027');
  const [spendEur, setSpendEur] = useState('350.00');

  const [reviewContactId, setReviewContactId] = useState<number>(data.contacts[0]?.id ?? 1);
  const [reviewReplyDrafts, setReviewReplyDrafts] = useState<Record<number, string>>({});
  const [showLegacyRules, setShowLegacyRules] = useState(false);

  const reviews = data.inbox_messages.filter((m) => m.channel.toLowerCase() === 'gmb');
  const parsedRatings = reviews
    .map((r) => {
      const m = r.body.match(/\[(\d(?:\.\d)?)\s*\/\s*5/);
      return m ? Number.parseFloat(m[1]) : null;
    })
    .filter((n): n is number => n !== null && Number.isFinite(n));
  const avgGoogleRating =
    parsedRatings.length > 0
      ? (parsedRatings.reduce((a, b) => a + b, 0) / parsedRatings.length).toFixed(1)
      : '—';

  return (
    <div>
      <div className="tabs" style={{ flexWrap: 'wrap' }}>
        {(growthEnabled || omarchyEnabled) && (
          <button className={`tab-btn ${tab === 'workflows' ? 'active' : ''}`} onClick={() => setTab('workflows')}>
            <GitBranch size={14} /> Automations &amp; Omarchy
          </button>
        )}
        {growthEnabled && (
          <button className={`tab-btn ${tab === 'campaigns' ? 'active' : ''}`} onClick={() => setTab('campaigns')}>
            <Mail size={14} /> Broadcast Campaigns ({(data.campaigns ?? []).length})
          </button>
        )}
        {growthEnabled && (
          <button className={`tab-btn ${tab === 'forms' ? 'active' : ''}`} onClick={() => setTab('forms')}>
            <FileInput size={14} /> Form Builder &amp; /book ({(data.custom_forms ?? []).length})
          </button>
        )}
        {socialAutopilotEnabled && (
          <button className={`tab-btn ${tab === 'social' ? 'active' : ''}`} onClick={() => setTab('social')} data-testid="tab-social-autopilot">
            <Send size={14} /> Social Autopilot
          </button>
        )}
        {reputationReachEnabled && (
          <button className={`tab-btn ${tab === 'presence' ? 'active' : ''}`} onClick={() => setTab('presence')} data-testid="tab-web-presence">
            <Globe size={14} /> Web Presence &amp; Reach
          </button>
        )}
        <button className={`tab-btn ${tab === 'reputation' ? 'active' : ''}`} onClick={() => setTab('reputation')} data-testid="tab-sentiment-reviews">
          <Star size={14} /> Sentiment &amp; Reviews ({reviews.length})
        </button>
        {growthEnabled && (
          <button className={`tab-btn ${tab === 'roas' ? 'active' : ''}`} onClick={() => setTab('roas')}>
            <TrendingUp size={14} /> Cash ROAS &amp; CAPI
          </button>
        )}
        {growthEnabled && (
          <button className={`tab-btn ${tab === 'links' ? 'active' : ''}`} onClick={() => setTab('links')}>
            <Link2 size={14} /> Trigger Links ({data.trigger_links.length})
          </button>
        )}
      </div>

      {tab === 'workflows' && (growthEnabled || omarchyEnabled) && (
        <div style={{ display: 'flex', flexDirection: 'column', gap: 14 }}>
          {omarchyEnabled && <OmarchyWorkflowsPanel onRefresh={onRefresh} onNotify={onNotify} />}
          {growthEnabled && (
            <>
              <div style={{ display: 'flex', justifyContent: 'flex-end' }}>
                <button type="button" className="btn btn-sm" onClick={() => setShowLegacyRules((v) => !v)}>
                  {showLegacyRules ? 'Hide Legacy Trigger Rules' : `Legacy Rules (${data.workflow_rules.length})`}
                </button>
              </div>
              {showLegacyRules && <WorkflowsTab data={data} onRefresh={onRefresh} onNotify={onNotify} />}
            </>
          )}
        </div>
      )}

      {(tab === 'campaigns' || tab === 'forms') && growthEnabled && (
        <CampaignsFormsTab mode={tab} data={data} onRefresh={onRefresh} onNotify={onNotify} />
      )}

      {tab === 'social' && socialAutopilotEnabled && (
        <SocialAutopilotPanel venues={venueNames} reorganiseMode={reorganiseMode} onNotify={onNotify} />
      )}

      {tab === 'presence' && reputationReachEnabled && (
        <WebPresenceReachPanel venues={venueNames} onNotify={onNotify} />
      )}

      {tab === 'reputation' && (
        <div style={{ display: 'flex', flexDirection: 'column', gap: 18 }}>
          {reputationReachEnabled && <SentimentRadarPanel venues={venueNames} onNotify={onNotify} />}
          <div className="kpi-grid">
          <div className="card card-pad col-4" style={{ display: 'flex', flexDirection: 'column', gap: 14 }}>
            <div>
              <div style={{ fontSize: 12, color: 'var(--ink-muted)', fontWeight: 600 }}>Average Google Rating</div>
              <div className="num" style={{ fontSize: 34, fontWeight: 800, display: 'flex', alignItems: 'center', gap: 8 }}>
                {avgGoogleRating} <Star size={24} style={{ color: 'var(--warn)', fill: 'var(--warn)' }} />
              </div>
              <div style={{ fontSize: 12, color: 'var(--ink-muted)' }}>
                {parsedRatings.length > 0 ? `Computed from ${parsedRatings.length} verified reviews` : 'No rated Google reviews yet'} · Anti-storm guard active
              </div>
            </div>

            <div style={{ borderTop: '1px solid var(--border)', paddingTop: 12 }}>
              <label className="field-label">Send Review Request</label>
              <select
                className="select"
                style={{ marginBottom: 8 }}
                value={reviewContactId}
                onChange={(e) => setReviewContactId(Number(e.target.value))}
              >
                {data.contacts.map((c) => (
                  <option key={c.id} value={c.id}>{c.name}</option>
                ))}
              </select>
              <button
                className="btn btn-primary btn-sm"
                style={{ width: '100%' }}
                onClick={async () => {
                  try {
                    const res = await postJson<{ ok: boolean; result?: { reason: string } }>('/api/v2/reviews/request', {
                      contact_id: reviewContactId,
                      channel: 'whatsapp',
                      source_doc: `reputation-${reviewContactId}-${Date.now()}`,
                    });
                    onNotify(res.ok ? 'Google Review invite sent!' : `Blocked: ${res.result?.reason ?? 'denied'}`, !res.ok);
                  } catch (err) {
                    onNotify(String(err), true);
                  }
                }}
              >
                Send Review Invite
              </button>
            </div>
          </div>

          <div className="card card-pad col-8" style={{ display: 'flex', flexDirection: 'column', gap: 12 }}>
            <h3 className="card-title">Live Google Business Profile Reviews</h3>
            {reviews.map((rev) => (
              <div key={rev.id} style={{ padding: 14, borderRadius: 'var(--radius-sm)', border: '1px solid var(--border)', background: 'var(--surface-2)' }}>
                <div style={{ display: 'flex', justifyContent: 'space-between', marginBottom: 6 }}>
                  <strong>{data.contacts.find((c) => c.id === rev.contact_id)?.name ?? `Guest #${rev.contact_id}`}</strong>
                  <span style={{ fontSize: 11.5, color: 'var(--ink-muted)' }}>{fmtDateTime(rev.created_at)}</span>
                </div>
                <div style={{ fontSize: 13.5, marginBottom: 10 }}>{rev.body}</div>
                {rev.direction === 'inbound' && (
                  <div style={{ display: 'flex', gap: 8 }}>
                    <input
                      className="input"
                      placeholder="Write thoughtful owner reply…"
                      value={reviewReplyDrafts[rev.id] ?? ''}
                      onChange={(e) => setReviewReplyDrafts((d) => ({ ...d, [rev.id]: e.target.value }))}
                    />
                    <button
                      className="btn btn-sm btn-primary"
                      onClick={async () => {
                        const body = (reviewReplyDrafts[rev.id] ?? '').trim();
                        if (!body) return onNotify('Enter a reply first', true);
                        try {
                          await postJson('/api/v2/inbox/reply', {
                            contact_id: rev.contact_id,
                            channel: 'gmb',
                            body,
                          });
                          setReviewReplyDrafts((d) => ({ ...d, [rev.id]: '' }));
                          onNotify('Published GBP review reply');
                          await onRefresh();
                        } catch (err) {
                          onNotify(String(err), true);
                        }
                      }}
                    >
                      Reply
                    </button>
                  </div>
                )}
              </div>
            ))}
          </div>
        </div>
        </div>
      )}

      {tab === 'roas' && (
        <div className="kpi-grid">
          <div className="card card-pad col-5">
            <h3 className="card-title" style={{ marginBottom: 10 }}>Record Campaign Ad Spend</h3>
            <form
              onSubmit={async (e) => {
                e.preventDefault();
                try {
                  await postJson('/api/v2/ad-spend', {
                    platform: spendPlatform,
                    campaign: spendCampaign,
                    spend_minor: parseEurToMinor(spendEur),
                  });
                  onNotify('Ad spend recorded — True Cash ROAS recalculated');
                  await onRefresh();
                } catch (err) {
                  onNotify(String(err), true);
                }
              }}
              style={{ display: 'flex', flexDirection: 'column', gap: 10 }}
            >
              <select className="select" value={spendPlatform} onChange={(e) => setSpendPlatform(e.target.value)}>
                <option value="meta_ads">Meta Ads (FB / Instagram)</option>
                <option value="google_ads">Google Search / Maps Ads</option>
                <option value="tiktok_ads">TikTok Ads</option>
              </select>
              <input className="input" required value={spendCampaign} onChange={(e) => setSpendCampaign(e.target.value)} />
              <input className="input num" required value={spendEur} onChange={(e) => setSpendEur(e.target.value)} />
              <button type="submit" className="btn btn-primary btn-sm">Add Spend</button>
            </form>
          </div>

          <div className="card col-7">
            <div className="card-head">
              <h3 className="card-title">DSGVO-Proved Server-Side CAPI Outbox ({data.capi_outbox.length})</h3>
              <span className="badge badge-ok">SHA-256 PII · Consent Verified</span>
            </div>
            <div className="table-wrap">
              <table className="data-table">
                <thead>
                  <tr>
                    <th>Destination</th>
                    <th>Event</th>
                    <th>Posted Cash</th>
                    <th>Decision</th>
                  </tr>
                </thead>
                <tbody>
                  {data.capi_outbox.map((c) => (
                    <tr key={c.id}>
                      <td><span className="badge badge-info">{c.destination}</span></td>
                      <td className="mono">{c.event_name} ({c.source_doc})</td>
                      <td className="num">{fmtEur(c.revenue_minor)}</td>
                      <td>
                        <span className={`badge ${c.decision.includes('allow') || c.decision.includes('Allow') ? 'badge-ok' : 'badge-danger'}`}>
                          {c.decision}
                        </span>
                      </td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          </div>
        </div>
      )}

      {tab === 'links' && (
        <div className="kpi-grid">
          <div className="card card-pad col-5">
            <h3 className="card-title" style={{ marginBottom: 10 }}>Create Tracked Trigger Link (/r/:slug)</h3>
            <form
              onSubmit={async (e) => {
                e.preventDefault();
                try {
                  await postJson('/api/v2/links', { slug: linkSlug.trim(), name: linkName.trim(), target_url: linkTarget.trim() });
                  setLinkSlug('');
                  setLinkName('');
                  onNotify(`Trigger link /r/${linkSlug.trim()} active`);
                  await onRefresh();
                } catch (err) {
                  onNotify(String(err), true);
                }
              }}
              style={{ display: 'flex', flexDirection: 'column', gap: 10 }}
            >
              <input className="input mono" required aria-label="slug (e.g. events-2027)" placeholder="slug (e.g. events-2027)" value={linkSlug} onChange={(e) => setLinkSlug(e.target.value)} />
              <input className="input" required aria-label="Campaign name" placeholder="Campaign name" value={linkName} onChange={(e) => setLinkName(e.target.value)} />
              <input className="input" required value={linkTarget} onChange={(e) => setLinkTarget(e.target.value)} />
              <button type="submit" className="btn btn-primary btn-sm">Create Trigger Link</button>
            </form>
          </div>

          <div className="card col-7">
            <div className="card-head">
              <h3 className="card-title">Active Trigger Links ({data.trigger_links.length})</h3>
            </div>
            <div className="table-wrap">
              <table className="data-table">
                <thead>
                  <tr>
                    <th>Short URL</th>
                    <th>Name</th>
                    <th>Clicks</th>
                    <th>Target</th>
                  </tr>
                </thead>
                <tbody>
                  {data.trigger_links.map((l) => (
                    <tr key={l.id}>
                      <td className="mono"><a href={`/r/${l.slug}`} target="_blank" rel="noreferrer">/r/{l.slug}</a></td>
                      <td style={{ fontWeight: 600 }}>{l.name}</td>
                      <td className="num" style={{ fontWeight: 700 }}>{l.clicks}</td>
                      <td style={{ fontSize: 12, color: 'var(--ink-muted)' }}>{l.target_url}</td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          </div>
        </div>
      )}
    </div>
  );
}
