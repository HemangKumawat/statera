import { useEffect, useRef, useState } from 'react';
import {
  Archive,
  ChevronDown,
  Clock,
  FileText,
  Inbox,
  Mail,
  Newspaper,
  RefreshCw,
  ShieldAlert,
  ShieldBan,
  SlidersHorizontal,
} from 'lucide-react';
import type { CalmFilter, CalmMailCounts, TransportsStatus } from '../../types';

interface Props {
  activeFilter: CalmFilter;
  counts: CalmMailCounts;
  focusMode: boolean;
  transports?: TransportsStatus | null;
  canManageMail?: boolean;
  syncingMail?: boolean;
  onSelectFilter: (f: CalmFilter) => void;
  onToggleFocusMode: () => void;
  onSyncMail?: () => void;
  onOpenMailSetup?: () => void;
}

export function CalmMailBar({
  activeFilter,
  counts,
  focusMode,
  transports,
  canManageMail = false,
  syncingMail = false,
  onSelectFilter,
  onToggleFocusMode,
  onSyncMail,
  onOpenMailSetup,
}: Props) {
  const [moreOpen, setMoreOpen] = useState(false);
  const moreRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    if (!moreOpen) return;
    const onDown = (e: MouseEvent) => {
      if (moreRef.current && !moreRef.current.contains(e.target as Node)) setMoreOpen(false);
    };
    const onKey = (e: KeyboardEvent) => {
      if (e.key === 'Escape') setMoreOpen(false);
    };
    window.addEventListener('mousedown', onDown);
    window.addEventListener('keydown', onKey);
    return () => {
      window.removeEventListener('mousedown', onDown);
      window.removeEventListener('keydown', onKey);
    };
  }, [moreOpen]);

  const showPrimarySpam = counts.probable_spam + counts.spam > 0;
  const primaryTabs: Array<{ id: CalmFilter; label: string; count?: number; title?: string; icon: React.ReactNode }> = [
    { id: 'imbox', label: 'Inbox', count: counts.imbox, title: 'Known correspondents, colleagues, bookings & active reply threads', icon: <Inbox size={13} /> },
    { id: 'all', label: 'All Mail', title: 'All non-blocked mail across buckets', icon: <Inbox size={13} /> },
    { id: 'screener', label: 'Screener', count: counts.screener, title: 'First-time unknown senders only: approve or block in 1 click', icon: <SlidersHorizontal size={13} /> },
    { id: 'paper_trail', label: 'Paper Trail', count: counts.paper_trail, title: 'Receipts, invoices & GoBD-archived paperwork', icon: <FileText size={13} /> },
    { id: 'reply_later', label: 'Reply Later', count: counts.reply_later, title: 'Queued for batch Focus & Reply', icon: <Clock size={13} /> },
    ...(showPrimarySpam
      ? [{ id: 'probable_spam' as CalmFilter, label: 'Spam', count: counts.probable_spam + counts.spam, title: 'Auto-filtered phishing, cold pitches & blocked senders', icon: <ShieldAlert size={13} /> }]
      : []),
  ];

  const secondaryTabs: Array<{ id: CalmFilter; label: string; count?: number; icon: React.ReactNode }> = [
    { id: 'the_feed', label: 'The Feed', count: counts.the_feed, icon: <Newspaper size={13} /> },
    { id: 'set_aside', label: 'Set Aside', count: counts.set_aside, icon: <Archive size={13} /> },
    { id: 'bubble_up', label: 'Bubble Up', count: counts.bubble_up, icon: <SlidersHorizontal size={13} /> },
    ...(!showPrimarySpam
      ? [{ id: 'probable_spam' as CalmFilter, label: 'Probable Spam', count: counts.probable_spam, icon: <ShieldAlert size={13} /> }]
      : []),
    { id: 'spam', label: 'Spam (Blocked)', count: counts.spam, icon: <ShieldBan size={13} /> },
  ];

  const activeSecondary = secondaryTabs.find((t) => t.id === activeFilter);
  const mailConnected = Boolean(transports?.imap_configured);

  return (
    <div
      data-testid="calm-mail-bar"
      style={{
        display: 'flex',
        alignItems: 'center',
        justifyContent: 'space-between',
        gap: 8,
        flexWrap: 'wrap',
        padding: '9px 14px',
        marginBottom: 12,
        background: 'var(--surface)',
        border: '1px solid var(--border)',
        borderRadius: 'var(--radius-md)',
        boxShadow: 'var(--shadow-sm)',
      }}
    >
      <div style={{ display: 'flex', gap: 6, flexWrap: 'wrap', alignItems: 'center' }}>
        {primaryTabs.map((tab) => {
          const isActive = activeFilter === tab.id;
          return (
            <button
              key={tab.id}
              type="button"
              aria-pressed={isActive}
              title={tab.title}
              data-testid={`calm-tab-${tab.id}`}
              className={`btn btn-sm ${isActive ? 'btn-primary' : ''}`}
              style={{ minHeight: 30, padding: '4px 11px', fontSize: 12, gap: 6 }}
              onClick={() => onSelectFilter(tab.id)}
            >
              {tab.icon}
              <span>{tab.label}</span>
              {typeof tab.count === 'number' && tab.count > 0 && (
                <span
                  className="badge badge-neutral"
                  style={{
                    fontSize: 10.5,
                    padding: '1px 6px',
                    background: isActive ? 'rgba(255,255,255,0.22)' : undefined,
                    color: isActive ? '#fdfcfa' : undefined,
                  }}
                >
                  {tab.count}
                </span>
              )}
            </button>
          );
        })}

        <div ref={moreRef} style={{ position: 'relative' }}>
          <button
            type="button"
            data-testid="calm-more-filters-btn"
            aria-haspopup="menu"
            aria-expanded={moreOpen}
            className={`btn btn-sm ${activeSecondary ? 'btn-primary' : ''}`}
            style={{ minHeight: 30, padding: '4px 10px', fontSize: 12 }}
            onClick={() => setMoreOpen((v) => !v)}
          >
            <span>{activeSecondary ? activeSecondary.label : 'More'}</span>
            <ChevronDown size={12} />
          </button>
          {moreOpen && (
            <div
              className="organic-popover"
              role="menu"
              style={{
                position: 'absolute',
                top: 'calc(100% + 6px)',
                insetInlineStart: 0,
                minWidth: 200,
                padding: 6,
                zIndex: 60,
                background: 'var(--surface)',
                border: '1px solid var(--border-strong)',
                borderRadius: 'var(--radius-md)',
                boxShadow: 'var(--shadow-lg)',
                display: 'flex',
                flexDirection: 'column',
                gap: 2,
              }}
            >
              {secondaryTabs.map((tab) => (
                <button
                  key={tab.id}
                  type="button"
                  role="menuitemradio"
                  aria-checked={activeFilter === tab.id}
                  data-testid={`calm-tab-${tab.id}`}
                  className={`nav-item ${activeFilter === tab.id ? 'active' : ''}`}
                  style={{ minHeight: 32, padding: '6px 10px', fontSize: 12.5 }}
                  onClick={() => {
                    onSelectFilter(tab.id);
                    setMoreOpen(false);
                  }}
                >
                  {tab.icon}
                  <span>{tab.label}</span>
                  {typeof tab.count === 'number' && tab.count > 0 && (
                    <span className="nav-badge">{tab.count}</span>
                  )}
                </button>
              ))}
            </div>
          )}
        </div>
      </div>

      <div style={{ display: 'flex', alignItems: 'center', gap: 6, flexWrap: 'wrap' }}>
        {(counts.reply_later > 0 || focusMode) && (
          <button
            type="button"
            aria-pressed={focusMode}
            className={`btn btn-sm ${focusMode ? 'btn-primary' : ''}`}
            onClick={onToggleFocusMode}
            data-testid="calm-focus-reply-btn"
          >
            <Clock size={13} />
            {focusMode ? 'Exit Focus' : `Focus & Reply (${counts.reply_later})`}
          </button>
        )}
        {mailConnected && (
          <>
            <span className="badge badge-ok" title={`Mailbox ${transports?.email_address || ''} connected`}>
              <Mail size={11} /> {transports?.email_address || 'Mail connected'}
            </span>
            {onSyncMail && (
              <button type="button" className="btn btn-sm" disabled={syncingMail} onClick={onSyncMail} data-testid="inbox-sync-mail-btn">
                <RefreshCw size={12} /> {syncingMail ? 'Syncing…' : 'Sync'}
              </button>
            )}
            {canManageMail && onOpenMailSetup && (
              <button type="button" className="btn btn-sm" onClick={onOpenMailSetup} data-testid="inbox-mail-settings-btn">
                Settings
              </button>
            )}
          </>
        )}
      </div>
    </div>
  );
}
