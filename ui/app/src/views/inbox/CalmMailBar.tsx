import {
  Archive,
  Clock,
  FileText,
  Inbox,
  Newspaper,
  Radio,
  ShieldAlert,
  ShieldBan,
  Sparkles,
} from 'lucide-react';
import type { CalmFilter, CalmMailCounts } from '../../types';

interface Props {
  activeFilter: CalmFilter;
  counts: CalmMailCounts;
  mailRev: number;
  focusMode: boolean;
  onSelectFilter: (f: CalmFilter) => void;
  onToggleFocusMode: () => void;
}

export function CalmMailBar({
  activeFilter,
  counts,
  mailRev,
  focusMode,
  onSelectFilter,
  onToggleFocusMode,
}: Props) {
  const tabs: Array<{ id: CalmFilter; label: string; count?: number; icon: React.ReactNode; tone?: string }> = [
    { id: 'all', label: 'All Mail', icon: <Inbox size={13} /> },
    { id: 'screener', label: 'Screener', count: counts.screener, icon: <Sparkles size={13} /> },
    { id: 'imbox', label: 'Imbox', count: counts.imbox, icon: <Inbox size={13} /> },
    { id: 'the_feed', label: 'The Feed', count: counts.the_feed, icon: <Newspaper size={13} /> },
    { id: 'paper_trail', label: 'Paper Trail', count: counts.paper_trail, icon: <FileText size={13} /> },
    { id: 'reply_later', label: 'Reply Later', count: counts.reply_later, icon: <Clock size={13} /> },
    { id: 'set_aside', label: 'Set Aside', count: counts.set_aside, icon: <Archive size={13} /> },
    { id: 'bubble_up', label: 'Bubble Up', count: counts.bubble_up, icon: <Sparkles size={13} /> },
    {
      id: 'probable_spam',
      label: 'Probable Spam',
      count: counts.probable_spam,
      icon: <ShieldAlert size={13} />,
      tone: 'warn',
    },
    {
      id: 'spam',
      label: 'Spam (Blocked)',
      count: counts.spam,
      icon: <ShieldBan size={13} />,
      tone: 'danger',
    },
  ];

  return (
    <div
      data-testid="calm-mail-bar"
      style={{
        display: 'flex',
        alignItems: 'center',
        justifyContent: 'space-between',
        gap: 8,
        flexWrap: 'wrap',
        padding: '10px 14px',
        marginBottom: 12,
        background: 'var(--surface)',
        border: '1px solid var(--border)',
        borderRadius: 'var(--radius-md)',
      }}
    >
      <div style={{ display: 'flex', gap: 6, flexWrap: 'wrap', alignItems: 'center' }}>
        {tabs.map((tab) => {
          const isActive = activeFilter === tab.id;
          return (
            <button
              key={tab.id}
              type="button"
              data-testid={`calm-tab-${tab.id}`}
              className={`btn btn-sm ${isActive ? 'btn-primary' : ''}`}
              style={{
                minHeight: 30,
                padding: '4px 10px',
                fontSize: 12,
                gap: 6,
                borderColor:
                  !isActive && tab.tone === 'warn' && (tab.count ?? 0) > 0
                    ? 'var(--warn, #d97706)'
                    : undefined,
              }}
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
                    background: isActive ? 'rgba(255,255,255,0.2)' : undefined,
                    color: isActive ? '#ffffff' : undefined,
                  }}
                >
                  {tab.count}
                </span>
              )}
            </button>
          );
        })}
      </div>

      <div style={{ display: 'flex', alignItems: 'center', gap: 8 }}>
        {counts.reply_later > 0 && (
          <button
            type="button"
            className={`btn btn-sm ${focusMode ? 'btn-primary' : ''}`}
            onClick={onToggleFocusMode}
            data-testid="calm-focus-reply-btn"
          >
            <Clock size={13} />
            {focusMode ? 'Exit Focus & Reply' : `Focus & Reply (${counts.reply_later})`}
          </button>
        )}
        <span
          className="badge badge-ok"
          data-testid="calm-live-sync-badge"
          title="Constantly synced across all connected machines via live SSE"
          style={{ display: 'inline-flex', alignItems: 'center', gap: 5, fontSize: 11 }}
        >
          <Radio size={11} />
          Live Synced · rev #{mailRev}
        </span>
      </div>
    </div>
  );
}
