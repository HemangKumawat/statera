import { useState } from 'react';
import { Check, Code2, Copy, ExternalLink, Save } from 'lucide-react';
import type { SupportWidgetConfig } from '../../types';
import { postJson } from '../../api';

interface Props {
  config: SupportWidgetConfig;
  onReload: () => Promise<void>;
  onNotify: (msg: string, isError?: boolean) => void;
}

export function SupportWidgetStudio({ config, onReload, onNotify }: Props) {
  const [brandTitle, setBrandTitle] = useState(config.brand_title);
  const [welcome, setWelcome] = useState(config.welcome_message);
  const [accent, setAccent] = useState(config.accent_color);
  const [themeMode, setThemeMode] = useState(config.theme_mode);
  const [position, setPosition] = useState(config.position);
  const [includePaths, setIncludePaths] = useState(config.include_paths.join(', '));
  const [excludePaths, setExcludePaths] = useState(config.exclude_paths.join(', '));
  const [customDomain, setCustomDomain] = useState(config.custom_domain);
  const [aiAutoReply, setAiAutoReply] = useState(config.ai_auto_reply);
  const [bookingActions, setBookingActions] = useState(config.booking_actions_enabled);
  const [saving, setSaving] = useState(false);
  const [copied, setCopied] = useState(false);
  const [iframeKey, setIframeKey] = useState(1);

  const origin = window.location.origin;
  const snippet = `<script src="${origin}/w.js" data-public-key="${config.public_key}" async></script>`;

  const saveConfig = async (e: React.FormEvent) => {
    e.preventDefault();
    setSaving(true);
    try {
      await postJson('/api/v3/support/config', {
        brand_title: brandTitle.trim(),
        welcome_message: welcome.trim(),
        accent_color: accent.trim(),
        theme_mode: themeMode,
        position,
        logo_url: config.logo_url,
        include_paths: includePaths.split(',').map((s) => s.trim()).filter(Boolean),
        exclude_paths: excludePaths.split(',').map((s) => s.trim()).filter(Boolean),
        ai_auto_reply: aiAutoReply,
        booking_actions_enabled: bookingActions,
        custom_domain: customDomain.trim(),
        portal_enabled: true,
      });
      setIframeKey((k) => k + 1);
      onNotify('Widget configuration saved & live iframe refreshed');
      await onReload();
    } catch (err) {
      onNotify(String(err), true);
    } finally {
      setSaving(false);
    }
  };

  const copySnippet = () => {
    void navigator.clipboard?.writeText(snippet);
    setCopied(true);
    onNotify('1-line embed <script> copied to clipboard');
    window.setTimeout(() => setCopied(false), 2000);
  };

  return (
    <div className="kpi-grid">
      {/* Left: Branding, Visibility Rules & 1-Line Embed */}
      <form onSubmit={saveConfig} className="card card-pad col-7" style={{ display: 'flex', flexDirection: 'column', gap: 12 }}>
        <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', flexWrap: 'wrap', gap: 8 }}>
          <strong style={{ fontSize: 15 }}>Widget Studio & 1-Line Website Embed</strong>
          <span className="badge badge-ok">Embedded Rust Asset · Zero CDN</span>
        </div>

        <div style={{ padding: 12, borderRadius: 'var(--radius-sm)', background: 'var(--surface-2)', border: '1px solid var(--border)' }}>
          <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', marginBottom: 6 }}>
            <span style={{ fontSize: 12, fontWeight: 700, display: 'flex', alignItems: 'center', gap: 5 }}>
              <Code2 size={13} /> Drop this 1 line onto your website (e.g. your-domain.de):
            </span>
            <button type="button" className="btn btn-sm" onClick={copySnippet}>
              {copied ? <><Check size={12} /> Copied</> : <><Copy size={12} /> Copy</>}
            </button>
          </div>
          <code style={{ display: 'block', fontSize: 11.5, wordBreak: 'break-all', color: 'var(--brand)' }}>{snippet}</code>
        </div>

        <div style={{ display: 'grid', gridTemplateColumns: '1fr 120px 130px', gap: 8 }}>
          <label style={{ fontSize: 12 }}>
            Brand Title
            <input className="input" value={brandTitle} onChange={(e) => setBrandTitle(e.target.value)} />
          </label>
          <label style={{ fontSize: 12 }}>
            Accent
            <input className="input" type="color" style={{ height: 36, padding: 3 }} value={accent} onChange={(e) => setAccent(e.target.value)} />
          </label>
          <label style={{ fontSize: 12 }}>
            Theme
            <select className="select" aria-label="Support widget theme" value={themeMode} onChange={(e) => setThemeMode(e.target.value)}>
              <option value="chalk">Chalk (Light)</option>
              <option value="obsidian">Obsidian (Dark)</option>
            </select>
          </label>
        </div>

        <label style={{ fontSize: 12 }}>
          Welcome Message
          <textarea className="input" rows={2} value={welcome} onChange={(e) => setWelcome(e.target.value)} />
        </label>

        <div style={{ display: 'grid', gridTemplateColumns: '1fr 1fr 140px', gap: 8 }}>
          <label style={{ fontSize: 12 }}>
            Include Paths (glob, empty = all)
            <input className="input" placeholder="/menu*, /events*" value={includePaths} onChange={(e) => setIncludePaths(e.target.value)} />
          </label>
          <label style={{ fontSize: 12 }}>
            Exclude Paths (glob)
            <input className="input" placeholder="/admin*, /checkout*" value={excludePaths} onChange={(e) => setExcludePaths(e.target.value)} />
          </label>
          <label style={{ fontSize: 12 }}>
            Corner Position
            <select className="select" aria-label="Support widget corner position" value={position} onChange={(e) => setPosition(e.target.value)}>
              <option value="bottom-right">Bottom Right</option>
              <option value="bottom-left">Bottom Left</option>
            </select>
          </label>
        </div>

        <label style={{ fontSize: 12 }}>
          Custom Support Portal Domain (Host-Header-Locked)
          <input className="input" placeholder="support.yourbusiness.de" value={customDomain} onChange={(e) => setCustomDomain(e.target.value)} />
        </label>

        <div style={{ display: 'flex', gap: 16, flexWrap: 'wrap', fontSize: 13 }}>
          <label style={{ display: 'flex', alignItems: 'center', gap: 6, cursor: 'pointer' }}>
            <input type="checkbox" checked={aiAutoReply} onChange={(e) => setAiAutoReply(e.target.checked)} />
            AI Grounded Auto-Reply (uses your indexed Knowledge Base)
          </label>
          <label style={{ display: 'flex', alignItems: 'center', gap: 6, cursor: 'pointer' }}>
            <input type="checkbox" checked={bookingActions} onChange={(e) => setBookingActions(e.target.checked)} />
            6-Digit OTP Live Booking Reschedule & Order Lookup
          </label>
        </div>

        <div style={{ display: 'flex', gap: 8 }}>
          <button type="submit" className="btn btn-primary" disabled={saving}>
            <Save size={14} /> Save & Refresh Live Widget
          </button>
          <a className="btn" href={`/widget/${config.public_key}`} target="_blank" rel="noopener noreferrer">
            <ExternalLink size={14} /> Open Standalone Widget
          </a>
        </div>
      </form>

      {/* Right: Live Interactive Embedded Widget Iframe Preview */}
      <div className="card card-pad col-5" style={{ display: 'flex', flexDirection: 'column', gap: 8 }}>
        <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between' }}>
          <strong style={{ fontSize: 14 }}>Live Interactive Widget Sandbox</strong>
          <span className="badge badge-info">Sandboxed Preview · Live Updates</span>
        </div>
        <div style={{ fontSize: 12, color: 'var(--ink-muted)' }}>
          Try asking about <em>opening hours</em>, <em>parking</em>, <em>events</em>, or <em>reschedule a booking</em> (triggers email verification code).
        </div>
        <iframe
          key={iframeKey}
          src={`/widget/${encodeURIComponent(config.public_key)}`}
          sandbox="allow-scripts allow-same-origin allow-forms allow-popups allow-popups-to-escape-sandbox"
          title="Statera Support Widget Live Preview"
          style={{ width: '100%', height: 500, border: '1px solid var(--border)', borderRadius: 12, background: 'var(--surface)' }}
        />
      </div>
    </div>
  );
}
