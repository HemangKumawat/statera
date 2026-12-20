import { useEffect, useState } from 'react';
import { Code2, Forward, Image as ImageIcon, Maximize2, Minimize2, Reply, ReplyAll, ShieldCheck, StickyNote } from 'lucide-react';
import type { InboxMessage, MailBucket } from '../../types';
import { fmtDateTime } from '../../api';

interface RenderHtmlResponse {
  ok: boolean;
  has_html: boolean;
  html: string;
  has_remote_images: boolean;
  remote_image_count: number;
  stripped_trackers: number;
  remote_loaded: boolean;
  sender_allowed: boolean;
}

interface Props {
  message: InboxMessage;
  senderName: string;
  senderEmail: string;
  senderKey: string;
  bucket: MailBucket;
  senderImagesAllowed: boolean;
  onReply: (m: InboxMessage, mode: 'reply' | 'reply_all' | 'forward') => void;
  onAllowSenderImages: (senderKey: string) => void;
}

const MAX_INLINE_IMAGE_BYTES = 4 * 1024 * 1024;
const AUTH_IMG_SRC_RE = /src=(["'])(\/api\/v3\/inbox\/(?:messages\/\d+\/cid\/[^"'\s>]+|image-proxy\?[^"'\s>]+))\1/gi;

function blobToDataUrl(blob: Blob): Promise<string> {
  return new Promise((resolve, reject) => {
    const reader = new FileReader();
    reader.onloadend = () => {
      if (typeof reader.result === 'string') resolve(reader.result);
      else reject(new Error('non-string data url'));
    };
    reader.onerror = () => reject(reader.error ?? new Error('read failed'));
    reader.readAsDataURL(blob);
  });
}

async function hydrateAuthenticatedImages(html: string, signal: AbortSignal): Promise<string> {
  const urls = new Set<string>();
  AUTH_IMG_SRC_RE.lastIndex = 0;
  let match: RegExpExecArray | null;
  while ((match = AUTH_IMG_SRC_RE.exec(html)) !== null) {
    if (match[2]) urls.add(match[2].replace(/&amp;/g, '&'));
  }
  if (urls.size === 0) return html;

  const resolved = new Map<string, string>();
  await Promise.all(
    Array.from(urls).map(async (rawUrl) => {
      try {
        const res = await fetch(rawUrl, { credentials: 'same-origin', signal });
        if (!res.ok) return;
        const ct = (res.headers.get('content-type') || '').toLowerCase();
        if (!ct.startsWith('image/')) return;
        const blob = await res.blob();
        if (blob.size === 0 || blob.size > MAX_INLINE_IMAGE_BYTES) return;
        const dataUrl = await blobToDataUrl(blob);
        resolved.set(rawUrl, dataUrl);
      } catch {
        // Keep graceful fallback when an individual remote image fails or is aborted.
      }
    }),
  );

  if (resolved.size === 0) return html;
  AUTH_IMG_SRC_RE.lastIndex = 0;
  return html.replace(AUTH_IMG_SRC_RE, (full, quote: string, rawPath: string) => {
    const unescaped = rawPath.replace(/&amp;/g, '&');
    const dataUrl = resolved.get(unescaped);
    return dataUrl ? `src=${quote}${dataUrl}${quote}` : full;
  });
}

function buildSandboxedEmailDoc(innerHtml: string): string {
  return `<!doctype html><html><head><meta charset="utf-8"><base target="_blank"><style>
body{margin:0;padding:10px 12px;font-family:system-ui,-apple-system,Segoe UI,sans-serif;font-size:13.5px;line-height:1.5;color:#1f2321;background:#ffffff;word-break:break-word;}
img{max-width:100%;height:auto;border-radius:6px;}
a{color:#2b6452;}
table{max-width:100%;border-collapse:collapse;}
blockquote{margin:8px 0;padding-left:10px;border-left:2px solid #d4d0c8;color:#5a5d5a;}
.statera-blocked-img{display:inline-block;padding:2px 6px;border-radius:4px;background:#f3f1eb;color:#575955;font-size:11.5px;}
</style></head><body>${innerHtml}</body></html>`;
}

function extractSubject(m: InboxMessage): string {
  if (m.subject && m.subject.trim()) return m.subject.trim();
  const match = m.body.match(/^\[([^\]]{1,200})\]\s*/);
  return match ? match[1].trim() : '';
}

function stripSubjectPrefix(m: InboxMessage): string {
  const subj = extractSubject(m);
  if (subj) {
    const prefix = `[${subj}] `;
    if (m.body.startsWith(prefix)) return m.body.slice(prefix.length);
  }
  return m.body;
}

function estimateIframeHeight(html: string): number {
  const blocks = (html.match(/<(?:p|div|tr|li|br|h[1-6]|blockquote)\b/gi) || []).length;
  const imgs = (html.match(/<img\b/gi) || []).length;
  const textLen = html.replace(/<[^>]+>/g, '').length;
  const raw = 90 + blocks * 22 + imgs * 120 + Math.ceil(textLen / 5);
  return Math.min(480, Math.max(160, raw));
}

export function EmailMessageCard({
  message: m,
  senderName,
  senderEmail,
  senderKey,
  bucket,
  senderImagesAllowed,
  onReply,
  onAllowSenderImages,
}: Props) {
  const isEmail = m.channel.toLowerCase() === 'email';
  const outbound = m.direction === 'outbound';
  const msgType = (m.message_type || '').toLowerCase();
  const isInternalNote = msgType === 'internal_note';
  const isSavedDraft = outbound && (msgType === 'safe_draft' || msgType === 'draft');
  const hasHtml = Boolean(m.body_html && m.body_html.trim().length > 0);
  const [showPlain, setShowPlain] = useState(false);
  const [loadRemote, setLoadRemote] = useState(false);
  const [expanded, setExpanded] = useState(false);
  const [rendered, setRendered] = useState<RenderHtmlResponse | null>(null);
  const [hydratedHtml, setHydratedHtml] = useState<string>('');

  useEffect(() => {
    setShowPlain(false);
    setLoadRemote(false);
    setExpanded(false);
    setRendered(null);
    setHydratedHtml('');
  }, [m.id]);

  useEffect(() => {
    if (!hasHtml || showPlain) return;
    const ctrl = new AbortController();
    const url = `/api/v3/inbox/messages/${m.id}/render?load_remote=${loadRemote ? 1 : 0}`;
    void fetch(url, { credentials: 'same-origin', signal: ctrl.signal })
      .then((r) => (r.ok ? r.json() : null))
      .then(async (body: RenderHtmlResponse | null) => {
        if (ctrl.signal.aborted || !body?.ok) return;
        setRendered(body);
        const safeHtml = await hydrateAuthenticatedImages(body.html, ctrl.signal);
        if (!ctrl.signal.aborted) setHydratedHtml(safeHtml);
      })
      .catch(() => {
        // Fallback smoothly to plain text
      });
    return () => {
      ctrl.abort();
    };
  }, [m.id, hasHtml, showPlain, loadRemote, senderImagesAllowed]);

  const subject = extractSubject(m);
  const plainBody = stripSubjectPrefix(m);
  const safeToTrustSender = bucket === 'imbox' || bucket === 'the_feed' || bucket === 'paper_trail';

  if (isInternalNote) {
    return (
      <article
        data-testid={`note-card-${m.id}`}
        style={{
          alignSelf: 'stretch',
          padding: '10px 14px',
          borderRadius: 'var(--radius-md)',
          background: 'var(--surface-2)',
          color: 'var(--ink)',
          border: '1px dashed var(--draft)',
        }}
      >
        <div style={{ display: 'flex', alignItems: 'center', gap: 6, fontSize: 11.5, color: 'var(--ink-muted)', marginBottom: 4 }}>
          <StickyNote size={13} style={{ color: 'var(--draft)' }} />
          <strong style={{ color: 'var(--ink)' }}>Team Note (Private)</strong>
          <span className="badge badge-neutral" style={{ fontSize: 10 }}>internal only</span>
          <span style={{ marginLeft: 'auto' }}>{fmtDateTime(m.created_at)}</span>
        </div>
        <div style={{ fontSize: 13.5, lineHeight: 1.5, whiteSpace: 'pre-wrap' }}>{plainBody}</div>
      </article>
    );
  }

  if (!isEmail) {
    return (
      <div
        style={{
          alignSelf: outbound ? 'flex-end' : 'flex-start',
          maxWidth: '78%',
          padding: '10px 14px',
          borderRadius: 'var(--radius-md)',
          background: isSavedDraft ? 'var(--draft-fill)' : outbound ? 'var(--brand-fill)' : 'var(--surface)',
          color: outbound ? '#fdfcfa' : 'var(--ink)',
          border: outbound ? 'none' : '1px solid var(--border)',
          boxShadow: 'var(--shadow-sm)',
        }}
      >
        <div style={{ display: 'flex', alignItems: 'center', gap: 8, fontSize: 11, opacity: 0.86, marginBottom: 4 }}>
          <span>{m.channel.toUpperCase()}</span>
          <span>·</span>
          <span>{isSavedDraft ? 'Saved Draft (not sent)' : m.message_type}</span>
          <span style={{ marginLeft: 'auto' }}>{fmtDateTime(m.created_at)}</span>
        </div>
        <div style={{ fontSize: 13.5, whiteSpace: 'pre-wrap' }}>{m.body}</div>
      </div>
    );
  }

  const baseHeight = rendered?.html ? estimateIframeHeight(rendered.html) : 220;
  const iframeHeight = expanded ? 760 : baseHeight;
  const canExpand = hasHtml && !showPlain && baseHeight >= 360;
  const authorLabel = isSavedDraft ? 'You (Saved Draft, not sent)' : outbound ? 'You (Sent)' : senderName;
  const badgeLabel = isSavedDraft ? 'safe draft' : outbound ? 'sent' : (m.imap_folder || 'INBOX');

  return (
    <article
      data-testid={`email-card-${m.id}`}
      style={{
        width: '100%',
        borderRadius: 'var(--radius-md)',
        background: 'var(--surface)',
        color: 'var(--ink)',
        border: isSavedDraft ? '1px solid var(--draft)' : outbound ? '1px solid var(--brand)' : '1px solid var(--border)',
        boxShadow: 'var(--shadow-sm)',
        overflow: 'hidden',
      }}
    >
      <div
        style={{
          padding: '10px 14px',
          background: isSavedDraft ? 'rgba(75, 95, 174, 0.08)' : outbound ? 'var(--brand-soft)' : 'var(--surface-2)',
          borderBottom: '1px solid var(--border)',
          display: 'flex',
          alignItems: 'flex-start',
          justifyContent: 'space-between',
          gap: 10,
          flexWrap: 'wrap',
        }}
      >
        <div style={{ minWidth: 0, flex: 1 }}>
          <div style={{ display: 'flex', alignItems: 'center', gap: 8, flexWrap: 'wrap' }}>
            <strong style={{ fontSize: 13.5 }}>{authorLabel}</strong>
            {!outbound && senderEmail && (
              <span style={{ fontSize: 11.5, color: 'var(--ink-muted)' }}>{senderEmail}</span>
            )}
            <span className="badge badge-neutral" style={{ fontSize: 10 }}>
              {badgeLabel}
            </span>
            <span style={{ fontSize: 11.5, color: 'var(--ink-muted)', marginLeft: 'auto' }}>
              {fmtDateTime(m.created_at)}
            </span>
          </div>
          {subject && (
            <div style={{ fontSize: 13, fontWeight: 600, marginTop: 3 }}>
              {subject}
            </div>
          )}
          {m.cc_addresses && (
            <div style={{ fontSize: 11.5, color: 'var(--ink-muted)', marginTop: 2 }}>
              Cc: {m.cc_addresses}
            </div>
          )}
        </div>

        <div style={{ display: 'flex', alignItems: 'center', gap: 6, flexShrink: 0, flexWrap: 'wrap' }}>
          <button
            type="button"
            className="btn btn-sm"
            data-testid={`email-reply-btn-${m.id}`}
            onClick={() => onReply(m, 'reply')}
          >
            <Reply size={13} /> Reply
          </button>
          {Boolean(m.cc_addresses) && (
            <button
              type="button"
              className="btn btn-sm"
              data-testid={`email-reply-all-btn-${m.id}`}
              onClick={() => onReply(m, 'reply_all')}
            >
              <ReplyAll size={13} /> Reply All
            </button>
          )}
          <button
            type="button"
            className="btn btn-sm"
            data-testid={`email-forward-btn-${m.id}`}
            onClick={() => onReply(m, 'forward')}
          >
            <Forward size={13} /> Forward
          </button>
          {hasHtml && (
            <button
              type="button"
              className="btn btn-sm"
              onClick={() => setShowPlain((v) => !v)}
              title="Switch between rich HTML and plain text"
            >
              <Code2 size={13} /> {showPlain ? 'HTML' : 'Text'}
            </button>
          )}
          {canExpand && (
            <button
              type="button"
              className="btn btn-sm"
              onClick={() => setExpanded((v) => !v)}
              title={expanded ? 'Compact email view' : 'Expand full email view'}
            >
              {expanded ? <Minimize2 size={13} /> : <Maximize2 size={13} />}
              {expanded ? 'Compact' : 'Expand'}
            </button>
          )}
        </div>
      </div>

      {hasHtml && !showPlain && rendered?.has_remote_images && !rendered.remote_loaded && (
        <div
          data-testid={`email-image-gate-${m.id}`}
          style={{
            display: 'flex',
            alignItems: 'center',
            gap: 8,
            flexWrap: 'wrap',
            padding: '8px 14px',
            background: 'var(--surface-2)',
            borderBottom: '1px solid var(--border)',
            fontSize: 12,
          }}
        >
          <ImageIcon size={14} style={{ color: 'var(--brand)', flexShrink: 0 }} />
          <span>
            {rendered.remote_image_count} remote image{rendered.remote_image_count === 1 ? '' : 's'} paused for privacy
            {rendered.stripped_trackers > 0 ? ` (${rendered.stripped_trackers} tracker stripped)` : ''}.
          </span>
          <button
            type="button"
            className="btn btn-sm"
            data-testid={`email-load-images-btn-${m.id}`}
            onClick={() => setLoadRemote(true)}
          >
            Load via privacy proxy
          </button>
          {safeToTrustSender && senderKey && (
            <button
              type="button"
              className="btn btn-sm"
              onClick={() => {
                setLoadRemote(true);
                onAllowSenderImages(senderKey);
              }}
            >
              <ShieldCheck size={12} /> Always for sender
            </button>
          )}
        </div>
      )}

      {hasHtml && !showPlain && (hydratedHtml || rendered?.html) ? (
        <iframe
          sandbox="allow-popups allow-popups-to-escape-sandbox"
          title={subject || `Email ${m.id}`}
          srcDoc={buildSandboxedEmailDoc(hydratedHtml || rendered?.html || '')}
          style={{
            width: '100%',
            height: iframeHeight,
            border: 0,
            display: 'block',
            background: '#ffffff',
          }}
        />
      ) : (
        <div style={{ padding: '12px 14px', fontSize: 13.5, lineHeight: 1.55, whiteSpace: 'pre-wrap' }}>
          {plainBody}
        </div>
      )}
    </article>
  );
}
