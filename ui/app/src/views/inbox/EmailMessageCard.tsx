import { useEffect, useState } from 'react';
import { Code2, Forward, Image as ImageIcon, Reply, ReplyAll, ShieldCheck } from 'lucide-react';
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

function buildSandboxedEmailDoc(innerHtml: string): string {
  return `<!doctype html><html><head><meta charset="utf-8"><style>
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
  if (m.subject && m.subject.trim()) {
    const prefix = `[${m.subject.trim()}] `;
    return m.body.startsWith(prefix) ? m.body.slice(prefix.length) : m.body;
  }
  return m.body;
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
  const hasHtml = Boolean(m.body_html && m.body_html.trim().length > 0);
  const [showPlain, setShowPlain] = useState(false);
  const [loadRemote, setLoadRemote] = useState(false);
  const [rendered, setRendered] = useState<RenderHtmlResponse | null>(null);

  useEffect(() => {
    setShowPlain(false);
    setLoadRemote(false);
    setRendered(null);
  }, [m.id]);

  useEffect(() => {
    if (!hasHtml || showPlain) return;
    let active = true;
    const url = `/api/v3/inbox/messages/${m.id}/render?load_remote=${loadRemote ? 1 : 0}`;
    void fetch(url, { credentials: 'same-origin' })
      .then((r) => (r.ok ? r.json() : null))
      .then((body: RenderHtmlResponse | null) => {
        if (active && body?.ok) setRendered(body);
      })
      .catch(() => {
        // Fallback smoothly to plain text
      });
    return () => {
      active = false;
    };
  }, [m.id, hasHtml, showPlain, loadRemote, senderImagesAllowed]);

  const subject = extractSubject(m);
  const plainBody = stripSubjectPrefix(m);
  const safeToTrustSender = bucket === 'imbox' || bucket === 'the_feed' || bucket === 'paper_trail';

  if (!isEmail) {
    return (
      <div
        style={{
          alignSelf: outbound ? 'flex-end' : 'flex-start',
          maxWidth: '78%',
          padding: '10px 14px',
          borderRadius: 'var(--radius-md)',
          background: outbound ? 'var(--brand-fill)' : 'var(--surface)',
          color: outbound ? '#fdfcfa' : 'var(--ink)',
          border: outbound ? 'none' : '1px solid var(--border)',
          boxShadow: 'var(--shadow-sm)',
        }}
      >
        <div style={{ display: 'flex', alignItems: 'center', gap: 8, fontSize: 11, opacity: 0.82, marginBottom: 4 }}>
          <span>{m.channel.toUpperCase()}</span>
          <span>·</span>
          <span>{m.message_type}</span>
          <span style={{ marginLeft: 'auto' }}>{fmtDateTime(m.created_at)}</span>
        </div>
        <div style={{ fontSize: 13.5, whiteSpace: 'pre-wrap' }}>{m.body}</div>
      </div>
    );
  }

  const iframeHeight = Math.min(540, Math.max(180, Math.ceil((rendered?.html.length ?? 600) / 16)));

  return (
    <article
      data-testid={`email-card-${m.id}`}
      style={{
        width: '100%',
        borderRadius: 'var(--radius-md)',
        background: 'var(--surface)',
        color: 'var(--ink)',
        border: outbound ? '1px solid var(--brand)' : '1px solid var(--border)',
        boxShadow: 'var(--shadow-sm)',
        overflow: 'hidden',
      }}
    >
      <div
        style={{
          padding: '10px 14px',
          background: outbound ? 'var(--brand-soft)' : 'var(--surface-2)',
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
            <strong style={{ fontSize: 13.5 }}>
              {outbound ? 'You (Sent)' : senderName}
            </strong>
            {!outbound && senderEmail && (
              <span style={{ fontSize: 11.5, color: 'var(--ink-muted)' }}>{senderEmail}</span>
            )}
            <span className="badge badge-neutral" style={{ fontSize: 10 }}>
              {outbound ? m.message_type : (m.imap_folder || 'INBOX')}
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

      {hasHtml && !showPlain && rendered?.html ? (
        <iframe
          sandbox=""
          title={subject || `Email ${m.id}`}
          srcDoc={buildSandboxedEmailDoc(rendered.html)}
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
