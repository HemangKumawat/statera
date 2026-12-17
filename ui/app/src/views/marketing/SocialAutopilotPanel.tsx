import { useCallback, useEffect, useState } from 'react';
import { AlertTriangle, CheckCircle2, MessageSquareWarning, Send, ShieldCheck, SlidersHorizontal } from 'lucide-react';
import { getJson, postJson } from '../../api';
import { ReorderableSectionGrid, type ReorderableBox } from '../../components/ReorderableSectionGrid';

interface SocialChannel {
  id: number;
  venue_name: string;
  platform: string;
  handle: string;
  provider: string;
  status: string;
  missing_reason: string;
  followers_count: number | null;
  last_posted_at: string;
  stale_48h: boolean;
}

interface SocialPost {
  id: number;
  channel_id: number;
  venue_name: string;
  platform: string;
  copy_text: string;
  media_ref: string;
  image_alt: string;
  scheduled_at: string;
  content_fingerprint: string;
  version: number;
  status: string;
  approved_by: string;
  reach_count: number | null;
  likes_count: number | null;
  comments_count: number | null;
  missing_metrics_reason: string;
}

interface GuestComplaint {
  id: number;
  venue_name: string;
  channel: string;
  date_reported: string;
  subject: string;
  theme_tag: string;
  first_answer_date: string;
  action_taken: string;
  gesture_offered: string;
  follow_up: string;
  guest_satisfied: string;
  sla_tier: string;
}

interface SocialOverview {
  channels: SocialChannel[];
  posts: SocialPost[];
  complaints: GuestComplaint[];
  stale_channels_48h: string[];
  repeat_complaint_themes: { theme_tag: string; count: number; open_count: number }[];
  awaiting_approval_count: number;
  scheduled_count: number;
  published_count: number;
  total_post_reach: number;
}

interface Props {
  venues: string[];
  reorganiseMode?: boolean;
  onNotify: (msg: string, isError?: boolean) => void;
}

export function SocialAutopilotPanel({ venues, reorganiseMode = false, onNotify }: Props) {
  const [venue, setVenue] = useState('');
  const [ov, setOv] = useState<SocialOverview | null>(null);
  const [loading, setLoading] = useState(true);
  const [platform, setPlatform] = useState('instagram');
  const [selectedChannelId, setSelectedChannelId] = useState<number>(0);
  const [newChHandle, setNewChHandle] = useState('');
  const [newChProvider, setNewChProvider] = useState('postiz_bridge');
  const [copyText, setCopyText] = useState('');
  const [mediaRef, setMediaRef] = useState('/media/venue-special.jpg');
  const [imageAlt, setImageAlt] = useState('Fresh seasonal dish on oak dining table');
  const [scheduledAt, setScheduledAt] = useState('2026-12-20T17:00:00Z');
  const [pubUrl, setPubUrl] = useState<Record<number, string>>({});
  const [pubReach, setPubReach] = useState<Record<number, string>>({});
  const [commentAuthor, setCommentAuthor] = useState('Instagram Guest');
  const [commentText, setCommentText] = useState('');

  const load = useCallback(async () => {
    setLoading(true);
    try {
      const q = venue ? `?venue=${encodeURIComponent(venue)}` : '';
      const res = await getJson<{ overview: SocialOverview }>(`/api/v3/social-autopilot/overview${q}`);
      setOv(res.overview);
    } catch (e) {
      onNotify(String(e), true);
    } finally {
      setLoading(false);
    }
  }, [venue, onNotify]);

  useEffect(() => {
    void load();
    const onTopic = (ev: Event) => {
      const t = (ev as CustomEvent<string>).detail;
      if (t === 'social_autopilot' || t === 'marketing' || t === 'reconnect') void load();
    };
    window.addEventListener('statera:live-topic', onTopic);
    return () => window.removeEventListener('statera:live-topic', onTopic);
  }, [load]);

  const connectChannel = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!newChHandle.trim()) return;
    try {
      await postJson('/api/v3/social-autopilot/channels', {
        venue_name: venue || venues[0] || 'Seeblick Pavillon',
        platform,
        handle: newChHandle.trim(),
        provider: newChProvider,
        status: 'connected',
        dsgvo_vvt_ok: true,
      });
      setNewChHandle('');
      onNotify(`Connected ${platform} channel ${newChHandle.trim()}`);
      await load();
    } catch (err) {
      onNotify(String(err), true);
    }
  };

  const draftPost = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!ov) return;
    const ch =
      ov.channels.find((c) => c.id === selectedChannelId) ??
      ov.channels.find((c) => c.platform === platform) ??
      ov.channels[0];
    if (!ch) {
      onNotify('Connect a social channel first before drafting posts.', true);
      return;
    }
    try {
      const res = await postJson<{ post_id: number; content_fingerprint: string }>('/api/v3/social-autopilot/posts', {
        channel_id: ch.id,
        venue_name: venue || ch.venue_name || venues[0] || 'Seeblick Pavillon',
        platform: ch.platform || platform,
        copy_text: copyText,
        media_ref: mediaRef,
        image_alt: imageAlt,
        scheduled_at: scheduledAt,
      });
      setCopyText('');
      onNotify(`Draft #${res.post_id} locked with SHA3-256 fingerprint ${res.content_fingerprint.slice(0, 12)}`);
      await load();
    } catch (err) {
      onNotify(String(err), true);
    }
  };

  const approvePost = async (post: SocialPost) => {
    try {
      const res = await postJson<{ status: string }>(`/api/v3/social-autopilot/posts/${post.id}/approve`, {
        content_fingerprint: post.content_fingerprint,
      });
      onNotify(`Post #${post.id} approved -> ${res.status}`);
      await load();
    } catch (err) {
      onNotify(String(err), true);
    }
  };

  const publishPost = async (post: SocialPost) => {
    const extUrl = (pubUrl[post.id] ?? '').trim();
    const reachNum = pubReach[post.id]?.trim() ? Number(pubReach[post.id]) : null;
    try {
      await postJson(`/api/v3/social-autopilot/posts/${post.id}/publish`, {
        external_post_url: extUrl,
        reach_count: reachNum,
        likes_count: null,
        comments_count: null,
      });
      onNotify(
        extUrl
          ? `Post #${post.id} published & synced to Web Presence Reach (${reachNum ?? 0} reach)`
          : `Post #${post.id} marked published (paste live URL + reach to sync into Web Presence)`
      );
      await load();
    } catch (err) {
      onNotify(String(err), true);
    }
  };

  const resolveComplaint = async (c: GuestComplaint) => {
    try {
      await postJson('/api/v3/social-autopilot/complaints', {
        id: c.id,
        venue_name: c.venue_name,
        channel: c.channel,
        date_reported: c.date_reported,
        subject: c.subject,
        theme_tag: c.theme_tag,
        first_answer_date: c.first_answer_date || new Date().toISOString().slice(0, 10),
        action_taken: c.action_taken || 'Owner followed up with guest',
        gesture_offered: c.gesture_offered || 'Personal apology + voucher',
        follow_up: 'Resolved in Statera',
        guest_satisfied: 'yes',
      });
      onNotify(`Complaint #${c.id} marked resolved`);
      await load();
    } catch (err) {
      onNotify(String(err), true);
    }
  };

  const syncComment = async (e: React.FormEvent) => {
    e.preventDefault();
    try {
      const res = await postJson<{ review_id: number; complaint_id: number | null }>(
        '/api/v3/social-autopilot/sync-comment',
        {
          venue_name: venue || venues[0] || 'Seeblick Pavillon',
          platform,
          external_comment_id: `social-ui-${Date.now()}`,
          author_name: commentAuthor,
          comment_text: commentText,
        }
      );
      setCommentText('');
      onNotify(
        res.complaint_id
          ? `Comment synced to Sentiment Radar (#${res.review_id}) & flagged in Complaint Register (#${res.complaint_id})`
          : `Comment synced to Sentiment Radar (#${res.review_id})`
      );
      await load();
    } catch (err) {
      onNotify(String(err), true);
    }
  };

  if (loading && !ov) {
    return <div className="skeleton" style={{ height: 320 }} />;
  }
  if (!ov) return null;

  const boxes: ReorderableBox[] = [
    {
      id: 'channels',
      title: 'Connected Channels & Postiz Bridge',
      badge: `${ov.channels.length} channels`,
      span: 'half',
      render: () => (
        <div style={{ display: 'flex', flexDirection: 'column', gap: 10 }}>
          {ov.stale_channels_48h.length > 0 && (
            <div style={{ padding: 10, borderRadius: 8, background: 'rgba(217,119,6,0.12)', border: '1px solid var(--warn)', fontSize: 12.5, display: 'flex', gap: 8, alignItems: 'center' }}>
              <AlertTriangle size={15} style={{ color: 'var(--warn)', flexShrink: 0 }} />
              <span><strong>48h Staleness Alert:</strong> {ov.stale_channels_48h.join(', ')}</span>
            </div>
          )}
          {ov.channels.map((ch) => (
            <div key={ch.id} style={{ padding: 10, borderRadius: 8, border: '1px solid var(--border)', display: 'flex', justifyContent: 'space-between', gap: 10, flexWrap: 'wrap' }}>
              <div>
                <div style={{ fontWeight: 700, fontSize: 13.5 }}>{ch.handle} <span className="pill">{ch.platform}</span> <span className="pill">{ch.provider}</span></div>
                <div style={{ fontSize: 12, color: 'var(--ink-muted)', marginTop: 2 }}>
                  {ch.venue_name} · Followers: {ch.followers_count !== null ? ch.followers_count.toLocaleString('de-DE') : `n/a (${ch.missing_reason || 'not_connected'})`}
                </div>
              </div>
              <div style={{ textAlign: 'right', fontSize: 11.5 }}>
                <span className={`pill ${ch.status === 'connected' ? 'ok' : 'warn'}`}>{ch.status}</span>
                {ch.stale_48h && <div style={{ color: 'var(--warn)', marginTop: 3 }}>Idle ≥ 48h</div>}
              </div>
            </div>
          ))}
          <form onSubmit={connectChannel} style={{ display: 'flex', gap: 6, flexWrap: 'wrap', paddingTop: 6, borderTop: '1px solid var(--border)' }}>
            <input className="input" style={{ flex: 1, minWidth: 140 }} value={newChHandle} onChange={(e) => setNewChHandle(e.target.value)} aria-label="@handle or page name" placeholder="@handle or page name" required />
            <select className="select" style={{ width: 135 }} value={newChProvider} onChange={(e) => setNewChProvider(e.target.value)}>
              <option value="postiz_bridge">Postiz Bridge</option>
              <option value="direct_api">Direct API</option>
              <option value="manual_handoff">Manual Handoff</option>
            </select>
            <button type="submit" className="btn btn-sm btn-primary">Connect Channel</button>
          </form>
        </div>
      ),
    },
    {
      id: 'composer',
      title: 'Draft & Schedule Post (SHA3-256 Approval Lock)',
      badge: platform === 'x' ? `${copyText.length}/280` : `${copyText.length}/2200`,
      span: 'half',
      render: () => (
        <form onSubmit={draftPost} style={{ display: 'flex', flexDirection: 'column', gap: 10 }}>
          <div style={{ display: 'grid', gridTemplateColumns: '1fr 1fr', gap: 8 }}>
            <select className="select" value={selectedChannelId} onChange={(e) => {
              const cid = Number(e.target.value);
              setSelectedChannelId(cid);
              const found = ov.channels.find((c) => c.id === cid);
              if (found) setPlatform(found.platform);
            }}>
              <option value={0}>Auto channel ({platform})</option>
              {ov.channels.map((c) => <option key={c.id} value={c.id}>{c.handle} ({c.platform})</option>)}
            </select>
            <select className="select" value={platform} onChange={(e) => setPlatform(e.target.value)}>
              <option value="instagram">Instagram (Media + Alt Req)</option>
              <option value="facebook">Facebook (Postiz / Meta)</option>
              <option value="gbp">Google Business Profile</option>
              <option value="x">X / Twitter (280 char cap)</option>
              <option value="tiktok">TikTok</option>
            </select>
          </div>
          <input className="input" value={scheduledAt} onChange={(e) => setScheduledAt(e.target.value)} aria-label="ISO Schedule" placeholder="ISO Schedule" />
          <textarea className="input" rows={3} value={copyText} onChange={(e) => setCopyText(e.target.value)} aria-label="Write bilingual post copy: any edit automatically resets approval to draft" placeholder="Write bilingual post copy: any edit automatically resets approval to draft..." required />
          <div style={{ display: 'grid', gridTemplateColumns: '1fr 1fr', gap: 8 }}>
            <input className="input" value={mediaRef} onChange={(e) => setMediaRef(e.target.value)} aria-label="Media path or URL" placeholder="Media path or URL" />
            <input className="input" value={imageAlt} onChange={(e) => setImageAlt(e.target.value)} aria-label="Accessible image alt text" placeholder="Accessible image alt text" />
          </div>
          <button type="submit" className="btn btn-primary btn-sm" data-testid="social-draft-submit">
            <SlidersHorizontal size={13} /> Save Fingerprint-Locked Draft
          </button>
        </form>
      ),
    },
    {
      id: 'queue',
      title: 'Approval & Publishing Queue',
      badge: `${ov.awaiting_approval_count} draft · ${ov.scheduled_count} scheduled · ${ov.published_count} live`,
      span: 'full',
      render: () => (
        <div style={{ display: 'grid', gridTemplateColumns: 'repeat(auto-fit, minmax(280px, 1fr))', gap: 10 }}>
          {ov.posts.map((p) => (
            <div key={p.id} style={{ padding: 12, borderRadius: 8, border: '1px solid var(--border)', background: 'var(--surface-2)', display: 'flex', flexDirection: 'column', gap: 8 }}>
              <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', gap: 6 }}>
                <strong>#{p.id} · {p.platform.toUpperCase()} ({p.venue_name})</strong>
                <span className={`pill ${p.status === 'published' ? 'ok' : p.status === 'scheduled' ? 'info' : 'warn'}`}>{p.status}</span>
              </div>
              <p style={{ margin: 0, fontSize: 13, lineHeight: 1.45 }}>{p.copy_text}</p>
              <div className="mono" style={{ fontSize: 11, color: 'var(--ink-muted)' }}>
                v{p.version} · SHA3 {p.content_fingerprint.slice(0, 14)} · {p.reach_count !== null ? `Reach ${p.reach_count.toLocaleString('de-DE')}` : p.missing_metrics_reason}
              </div>
              <div style={{ display: 'flex', gap: 6, flexWrap: 'wrap' }}>
                {p.status === 'draft' && (
                  <button type="button" className="btn btn-sm btn-primary" onClick={() => void approvePost(p)}>
                    <ShieldCheck size={12} /> Approve Fingerprint
                  </button>
                )}
                {(p.status === 'approved' || p.status === 'scheduled' || p.status === 'published') && (
                  <div style={{ display: 'flex', gap: 6, flexWrap: 'wrap', width: '100%' }}>
                    <input className="input" style={{ flex: 1, minWidth: 150 }} placeholder="https://instagram.com/p/..." value={pubUrl[p.id] ?? ''} onChange={(e) => setPubUrl((m) => ({ ...m, [p.id]: e.target.value }))} />
                    <input className="input" style={{ width: 96 }} type="number" min={0} placeholder="Reach" value={pubReach[p.id] ?? (p.reach_count ?? '')} onChange={(e) => setPubReach((m) => ({ ...m, [p.id]: e.target.value }))} />
                    <button type="button" className="btn btn-sm btn-primary" onClick={() => void publishPost(p)}>
                      <Send size={12} /> {p.status === 'published' ? 'Update Reach' : 'Publish & Sync'}
                    </button>
                  </div>
                )}
              </div>
            </div>
          ))}
        </div>
      ),
    },
    {
      id: 'sentiment-bridge',
      title: 'Social Comment -> Sentiment Radar & 9-Field Complaint Register',
      badge: `${ov.complaints.length} logged · ${ov.repeat_complaint_themes.length} themes`,
      span: 'full',
      render: () => (
        <div style={{ display: 'flex', flexDirection: 'column', gap: 12 }}>
          <form onSubmit={syncComment} style={{ display: 'flex', gap: 8, flexWrap: 'wrap' }}>
            <input className="input" style={{ width: 170 }} value={commentAuthor} onChange={(e) => setCommentAuthor(e.target.value)} aria-label="Author" placeholder="Author" />
            <input className="input" style={{ flex: 1, minWidth: 220 }} value={commentText} onChange={(e) => setCommentText(e.target.value)} aria-label="Paste social comment (DE/EN) to score into Sentiment Radar + auto-flag complaints" placeholder="Paste social comment (DE/EN) to score into Sentiment Radar + auto-flag complaints..." required />
            <button type="submit" className="btn btn-sm btn-primary" data-testid="sync-social-comment-btn">
              <MessageSquareWarning size={13} /> Sync to Sentiment Radar
            </button>
          </form>
          <div style={{ display: 'flex', gap: 8, flexWrap: 'wrap' }}>
            {ov.repeat_complaint_themes.map((t) => (
              <span key={t.theme_tag} className={`pill ${t.open_count > 0 ? 'warn' : 'ok'}`}>
                {t.theme_tag}: {t.count} total ({t.open_count} open)
              </span>
            ))}
          </div>
          <div style={{ overflowX: 'auto' }}>
            <table className="table">
              <thead>
                <tr>
                  <th>Venue</th><th>Channel</th><th>Theme / SLA</th><th>Subject</th><th>Action &amp; Gesture</th><th>Status</th>
                </tr>
              </thead>
              <tbody>
                {ov.complaints.map((c) => (
                  <tr key={c.id}>
                    <td><strong>{c.venue_name}</strong></td>
                    <td className="mono">{c.channel}</td>
                    <td><span className="pill">{c.theme_tag}</span> <span style={{ fontSize: 11 }}>{c.sla_tier}</span></td>
                    <td>{c.subject}</td>
                    <td style={{ fontSize: 12 }}>{c.action_taken || c.follow_up} {c.gesture_offered ? `· ${c.gesture_offered}` : ''}</td>
                    <td>
                      <div style={{ display: 'flex', alignItems: 'center', gap: 6 }}>
                        <span className={`pill ${c.guest_satisfied === 'yes' ? 'ok' : 'warn'}`}>
                          {c.guest_satisfied === 'yes' && <CheckCircle2 size={11} />} {c.guest_satisfied}
                        </span>
                        {c.guest_satisfied !== 'yes' && (
                          <button type="button" className="btn btn-sm" onClick={() => void resolveComplaint(c)}>Resolve</button>
                        )}
                      </div>
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        </div>
      ),
    },
  ];

  return (
    <div style={{ display: 'flex', flexDirection: 'column', gap: 14 }} data-testid="social-autopilot-panel">
      <div className="card card-pad" style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', flexWrap: 'wrap', gap: 10 }}>
        <div>
          <strong style={{ fontSize: 15 }}>Postiz-Style Social Autopilot &amp; Sentiment Sync</strong>
          <div style={{ fontSize: 12, color: 'var(--ink-muted)' }}>
            Clean-room Rust scheduler (replaces 7-container AGPL Postiz stack or bridges via REST) · Total synced post reach: <strong className="num">{ov.total_post_reach.toLocaleString('de-DE')}</strong>
          </div>
        </div>
        <select className="select" style={{ width: 220 }} value={venue} onChange={(e) => setVenue(e.target.value)}>
          <option value="">All Venues</option>
          {venues.map((v) => <option key={v} value={v}>{v}</option>)}
        </select>
      </div>
      <ReorderableSectionGrid scopeKey="social-autopilot" boxes={boxes} reorganiseMode={reorganiseMode} />
    </div>
  );
}
