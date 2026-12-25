import { useCallback, useEffect, useRef, useState } from 'react';
import { AlertTriangle, CheckCircle2, MessageSquareWarning, Send, ShieldCheck, SlidersHorizontal, Upload } from 'lucide-react';
import { getJson, humanizeEnum, postJson } from '../../api';
import { ReorderableSectionGrid, type ReorderableBox } from '../../components/ReorderableSectionGrid';
import { SocialBridgeConnectForm } from './SocialBridgeConnectForm';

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
  isHospitality?: boolean;
  reorganiseMode?: boolean;
  onNotify: (msg: string, isError?: boolean) => void;
}

function providerLabel(provider: string): string {
  if (provider === 'social_bridge') return 'External Social Bridge';
  if (provider === 'direct_api') return 'Direct API';
  if (provider === 'manual_handoff') return 'Manual Handoff';
  return provider.replaceAll('_', ' ');
}

export function SocialAutopilotPanel({ venues, isHospitality = false, reorganiseMode = false, onNotify }: Props) {
  const [venue, setVenue] = useState('');
  const [ov, setOv] = useState<SocialOverview | null>(null);
  const [loading, setLoading] = useState(true);
  const [loadErr, setLoadErr] = useState('');
  const [platform, setPlatform] = useState('instagram');
  const [selectedChannelId, setSelectedChannelId] = useState<number>(0);
  const [newChHandle, setNewChHandle] = useState('');
  const [newChProvider, setNewChProvider] = useState('social_bridge');
  const [copyText, setCopyText] = useState('');
  const [mediaRef, setMediaRef] = useState('');
  const [imageAlt, setImageAlt] = useState('');
  const [uploadingMedia, setUploadingMedia] = useState(false);
  const [scheduledAt, setScheduledAt] = useState(() => new Date(Date.now() + 86_400_000).toISOString().slice(0, 16));
  const mediaInputRef = useRef<HTMLInputElement | null>(null);
  const [pubUrl, setPubUrl] = useState<Record<number, string>>({});
  const [pubReach, setPubReach] = useState<Record<number, string>>({});
  const [commentAuthor, setCommentAuthor] = useState('Community Follower');
  const [commentText, setCommentText] = useState('');

  useEffect(() => {
    if (venue && !venues.includes(venue)) setVenue('');
  }, [venues, venue]);

  useEffect(() => {
    if (selectedChannelId !== 0 && ov && !ov.channels.some((c) => c.id === selectedChannelId)) {
      setSelectedChannelId(0);
    }
  }, [ov, selectedChannelId]);

  const abortRef = useRef<AbortController | null>(null);

  const load = useCallback(async () => {
    abortRef.current?.abort();
    const controller = new AbortController();
    abortRef.current = controller;
    setLoading(true);
    setLoadErr('');
    setOv(null);
    try {
      const q = venue ? `?venue=${encodeURIComponent(venue)}` : '';
      const res = await getJson<{ overview: SocialOverview }>(`/api/v3/social-autopilot/overview${q}`, { signal: controller.signal });
      if (!controller.signal.aborted) setOv(res.overview);
    } catch (e) {
      if (controller.signal.aborted) return;
      const msg = e instanceof Error ? e.message : String(e);
      setLoadErr(msg);
      onNotify(msg, true);
    } finally {
      if (!controller.signal.aborted) setLoading(false);
    }
  }, [venue, onNotify]);

  useEffect(() => {
    void load();
    const onTopic = (ev: Event) => {
      const t = (ev as CustomEvent<string>).detail;
      if (t === 'social_autopilot' || t === 'marketing' || t === 'reconnect') void load();
    };
    window.addEventListener('statera:live-topic', onTopic);
    return () => {
      abortRef.current?.abort();
      window.removeEventListener('statera:live-topic', onTopic);
    };
  }, [load]);

  const connectChannel = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!newChHandle.trim()) return;
    try {
      await postJson('/api/v3/social-autopilot/channels', {
        venue_name: venue || venues[0] || 'Main Location',
        platform,
        handle: newChHandle.trim(),
        provider: newChProvider,
        status: 'connected',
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
        venue_name: venue || ch.venue_name || venues[0] || 'Main Location',
        platform: ch.platform || platform,
        copy_text: copyText,
        media_ref: mediaRef,
        image_alt: imageAlt,
        scheduled_at: scheduledAt,
      });
      setCopyText('');
      onNotify(`Draft #${res.post_id} locked with fingerprint ${res.content_fingerprint.slice(0, 12)}`);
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
      onNotify(`Post #${post.id} approved -> ${humanizeEnum(res.status)}`);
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
        action_taken: c.action_taken || (isHospitality ? 'Owner followed up with guest' : 'Owner followed up with contact'),
        gesture_offered: c.gesture_offered || (isHospitality ? 'Personal apology + voucher' : 'Direct response + resolution'),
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
          venue_name: venue || venues[0] || 'Main Location',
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
  if (!ov) {
    return (
      <div role="alert" className="card card-pad" style={{ display: 'flex', flexDirection: 'column', gap: 10 }}>
        <strong>Social Autopilot unavailable</strong>
        <span style={{ fontSize: 12.5, color: 'var(--ink-muted)' }}>{loadErr || 'Could not load channels.'}</span>
        <div><button type="button" className="btn btn-sm btn-primary" onClick={() => void load()}>Retry</button></div>
      </div>
    );
  }

  const boxes: ReorderableBox[] = [
    {
      id: 'channels',
      title: 'Connected Channels & Publishing Bridge',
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
                <div style={{ fontWeight: 700, fontSize: 13.5 }}>{ch.handle} <span className="pill">{ch.platform}</span> <span className="pill">{providerLabel(ch.provider)}</span></div>
                <div style={{ fontSize: 12, color: 'var(--ink-muted)', marginTop: 2 }}>
                  {ch.venue_name} · Followers: {ch.followers_count !== null ? ch.followers_count.toLocaleString('de-DE') : `n/a (${humanizeEnum(ch.missing_reason || 'not_connected')})`}
                </div>
              </div>
              <div style={{ textAlign: 'end', fontSize: 11.5 }}>
                <span className={`pill ${ch.status === 'connected' ? 'ok' : 'warn'}`}>{humanizeEnum(ch.status)}</span>
                {ch.stale_48h && <div style={{ color: 'var(--warn)', marginTop: 3 }}>Idle ≥ 48h</div>}
              </div>
            </div>
          ))}
          <form onSubmit={connectChannel} style={{ display: 'flex', gap: 6, flexWrap: 'wrap', paddingTop: 6, borderTop: '1px solid var(--border)' }}>
            <input className="input" style={{ flex: 1, minWidth: 140 }} value={newChHandle} onChange={(e) => setNewChHandle(e.target.value)} aria-label="@handle or page name" placeholder="@handle or page name" required />
            <select className="select" aria-label="Publishing provider" style={{ width: 135 }} value={newChProvider} onChange={(e) => setNewChProvider(e.target.value)}>
              <option value="social_bridge">External Social API Bridge</option>
              <option value="direct_api">Direct API</option>
              <option value="manual_handoff">Manual Handoff</option>
            </select>
            <button type="submit" className="btn btn-sm btn-primary">Connect Channel</button>
          </form>
          <SocialBridgeConnectForm onConnected={() => void load()} onNotify={onNotify} />
        </div>
      ),
    },
    {
      id: 'composer',
      title: 'Draft & Schedule Post (Content-Locked Approval)',
      badge: platform === 'x' ? `${copyText.length}/280` : `${copyText.length}/2200`,
      span: 'half',
      render: () => (
        <form onSubmit={draftPost} style={{ display: 'flex', flexDirection: 'column', gap: 10 }}>
          <div style={{ display: 'grid', gridTemplateColumns: '1fr 1fr', gap: 8 }}>
            <select className="select" aria-label="Target social channel" value={selectedChannelId} onChange={(e) => {
              const cid = Number(e.target.value);
              setSelectedChannelId(cid);
              const found = ov.channels.find((c) => c.id === cid);
              if (found) setPlatform(found.platform);
            }}>
              <option value={0}>Auto channel ({platform})</option>
              {ov.channels.map((c) => <option key={c.id} value={c.id}>{c.handle} ({c.platform})</option>)}
            </select>
            <select className="select" aria-label="Target social platform" value={platform} onChange={(e) => setPlatform(e.target.value)}>
              <option value="instagram">Instagram (Media + Alt Req)</option>
              <option value="facebook">Facebook (Meta / Social Bridge)</option>
              <option value="gbp">Google Business Profile</option>
              <option value="x">X / Twitter (280 char cap)</option>
              <option value="tiktok">TikTok</option>
            </select>
          </div>
          <input className="input" type="datetime-local" value={scheduledAt.slice(0, 16)} onChange={(e) => setScheduledAt(e.target.value)} aria-label="Schedule date and time" />
          <textarea className="input" rows={3} value={copyText} onChange={(e) => setCopyText(e.target.value)} aria-label="Write bilingual post copy: any edit automatically resets approval to draft" placeholder="Write bilingual post copy: any edit automatically resets approval to draft..." required />
          <div style={{ display: 'flex', gap: 8, flexWrap: 'wrap', alignItems: 'center' }}>
            <input ref={mediaInputRef} type="file" accept="image/png,image/jpeg,image/webp,image/gif" style={{ display: 'none' }} aria-label="Upload social post image" onChange={async (e) => {
              const f = e.target.files?.[0];
              e.target.value = '';
              if (!f) return;
              setUploadingMedia(true);
              try {
                const r = await fetch('/api/v3/social-autopilot/media', { method: 'POST', credentials: 'same-origin', body: await f.arrayBuffer() });
                const j = await r.json() as { ok?: boolean; media_url?: string; error?: string };
                if (!r.ok || !j.media_url) throw new Error(j.error || `Upload failed (${r.status})`);
                setMediaRef(j.media_url);
                if (!imageAlt.trim()) setImageAlt(f.name.replace(/\.[^.]+$/, ''));
                onNotify(`Uploaded image '${f.name}'`);
              } catch (err) { onNotify(err instanceof Error ? err.message : String(err), true); } finally { setUploadingMedia(false); }
            }} />
            <button type="button" className="btn btn-sm" disabled={uploadingMedia} onClick={() => mediaInputRef.current?.click()}>
              <Upload size={12} /> {uploadingMedia ? 'Uploading…' : mediaRef ? 'Change Photo' : 'Upload Photo'}
            </button>
            {mediaRef && <span className="pill ok" style={{ maxWidth: 180, overflow: 'hidden', textOverflow: 'ellipsis' }}>Photo attached</span>}
            <input className="input" style={{ flex: 1, minWidth: 160 }} value={imageAlt} onChange={(e) => setImageAlt(e.target.value)} aria-label="Accessible image alt text" placeholder="Image description (alt text)" />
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
                <span className={`pill ${p.status === 'published' ? 'ok' : p.status === 'scheduled' ? 'info' : 'warn'}`}>{humanizeEnum(p.status)}</span>
              </div>
              <p style={{ margin: 0, fontSize: 13, lineHeight: 1.45 }}>{p.copy_text}</p>
              <div className="mono" style={{ fontSize: 11, color: 'var(--ink-muted)' }}>
                v{p.version} · Lock {p.content_fingerprint.slice(0, 14)} · {p.reach_count !== null ? `Reach ${p.reach_count.toLocaleString('de-DE')}` : humanizeEnum(p.missing_metrics_reason)}
              </div>
              <div style={{ display: 'flex', gap: 6, flexWrap: 'wrap' }}>
                {p.status === 'draft' && (
                  <button type="button" className="btn btn-sm btn-primary" onClick={() => void approvePost(p)}>
                    <ShieldCheck size={12} /> Approve Fingerprint
                  </button>
                )}
                {(p.status === 'approved' || p.status === 'scheduled' || p.status === 'published') && (
                  <div style={{ display: 'flex', flexDirection: 'column', gap: 6, width: '100%' }}>
                    <button type="button" className="btn btn-sm btn-primary" style={{ alignSelf: 'flex-start' }} onClick={() => void publishPost(p)}>
                      <Send size={12} /> {p.status === 'published' ? 'Sync Reach' : 'Publish via Social Bridge'}
                    </button>
                    <details style={{ fontSize: 11.5 }}>
                      <summary style={{ cursor: 'pointer', color: 'var(--ink-muted)' }}>Posted manually? Log link &amp; reach</summary>
                      <div style={{ display: 'flex', gap: 6, flexWrap: 'wrap', marginTop: 6 }}>
                        <input className="input" aria-label={`Live post URL for post #${p.id}`} style={{ flex: 1, minWidth: 140 }} placeholder="https://instagram.com/p/..." value={pubUrl[p.id] ?? ''} onChange={(e) => setPubUrl((m) => ({ ...m, [p.id]: e.target.value }))} />
                        <input className="input" aria-label={`Reach count for post #${p.id}`} style={{ width: 90 }} type="number" min={0} placeholder="Reach" value={pubReach[p.id] ?? (p.reach_count ?? '')} onChange={(e) => setPubReach((m) => ({ ...m, [p.id]: e.target.value }))} />
                        <button type="button" className="btn btn-sm" onClick={() => void publishPost(p)}>Save</button>
                      </div>
                    </details>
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
                {humanizeEnum(t.theme_tag)}: {t.count} total ({t.open_count} open)
              </span>
            ))}
          </div>
          <div style={{ overflowX: 'auto' }}>
            <table className="table">
              <thead>
                <tr>
                  <th>{isHospitality ? 'Venue' : 'Location'}</th><th>Channel</th><th>Theme / SLA</th><th>Subject</th><th>Action &amp; Gesture</th><th>Status</th>
                </tr>
              </thead>
              <tbody>
                {ov.complaints.map((c) => (
                  <tr key={c.id}>
                    <td><strong>{c.venue_name}</strong></td>
                    <td>{humanizeEnum(c.channel)}</td>
                    <td><span className="pill">{humanizeEnum(c.theme_tag)}</span> <span style={{ fontSize: 11 }}>{humanizeEnum(c.sla_tier)}</span></td>
                    <td>{c.subject}</td>
                    <td style={{ fontSize: 12 }}>{c.action_taken || c.follow_up} {c.gesture_offered ? `· ${c.gesture_offered}` : ''}</td>
                    <td>
                      <div style={{ display: 'flex', alignItems: 'center', gap: 6 }}>
                        <span className={`pill ${c.guest_satisfied === 'yes' ? 'ok' : 'warn'}`}>
                          {c.guest_satisfied === 'yes' && <CheckCircle2 size={11} />} {humanizeEnum(c.guest_satisfied)}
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
          <strong style={{ fontSize: 15 }}>Social Scheduler &amp; Sentiment Sync</strong>
          <div style={{ fontSize: 12, color: 'var(--ink-muted)' }}>
            Built-in social scheduler with optional external publishing bridge · Total synced post reach: <strong className="num">{ov.total_post_reach.toLocaleString('de-DE')}</strong>
          </div>
        </div>
        <select className="select" aria-label="Filter location" style={{ width: 220 }} value={venue} onChange={(e) => setVenue(e.target.value)}>
          <option value="">All Locations</option>
          {venues.map((v) => <option key={v} value={v}>{v}</option>)}
        </select>
      </div>
      <ReorderableSectionGrid scopeKey="social-autopilot" boxes={boxes} reorganiseMode={reorganiseMode} />
    </div>
  );
}
