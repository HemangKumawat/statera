import { Archive, BellRing, Check, Clock, FileText, Newspaper, ShieldBan, Undo2 } from 'lucide-react';
import type { CalmWorkflowFlag, MailBucket } from '../../types';

interface Props {
  senderKey: string;
  currentBucket: MailBucket;
  currentFlag: CalmWorkflowFlag;
  isHumanBlocked: boolean;
  latestMessageId: number | null;
  busy: boolean;
  onScreen: (bucket: 'imbox' | 'the_feed' | 'paper_trail') => void;
  onToggleBlock: (block: boolean) => void;
  onWorkflow: (flag: CalmWorkflowFlag) => void;
}

const BUCKET_LABELS: Record<MailBucket, string> = {
  screener: 'Screener',
  imbox: 'Inbox',
  the_feed: 'The Feed',
  paper_trail: 'Paper Trail (GoBD)',
  probable_spam: 'Probable Spam',
  spam: 'Spam (Blocked)',
};

export function CalmMailActions({
  senderKey,
  currentBucket,
  currentFlag,
  isHumanBlocked,
  latestMessageId,
  busy,
  onScreen,
  onToggleBlock,
  onWorkflow,
}: Props) {
  return (
    <div
      data-testid="calm-mail-actions"
      style={{
        display: 'flex',
        alignItems: 'center',
        justifyContent: 'space-between',
        flexWrap: 'wrap',
        gap: 6,
        padding: '7px 14px',
        borderBottom: '1px solid var(--border)',
        background:
          currentBucket === 'probable_spam'
            ? 'var(--warn-soft)'
            : currentBucket === 'spam'
              ? 'var(--danger-soft)'
              : 'var(--surface-2)',
      }}
    >
      <div style={{ display: 'flex', alignItems: 'center', gap: 5, flexWrap: 'wrap' }}>
        <span className="badge badge-info" data-testid="calm-current-bucket">
          {BUCKET_LABELS[currentBucket]}
        </span>
        <button
          type="button"
          className="btn btn-sm"
          style={{ minHeight: 26, padding: '2px 8px', fontSize: 11.5 }}
          disabled={busy}
          data-testid="calm-screen-imbox"
          onClick={() => onScreen('imbox')}
          title={`Approve ${senderKey} into Inbox`}
        >
          <Check size={12} /> Inbox
        </button>
        <button
          type="button"
          className="btn btn-sm"
          style={{ minHeight: 26, padding: '2px 8px', fontSize: 11.5 }}
          disabled={busy}
          data-testid="calm-screen-feed"
          onClick={() => onScreen('the_feed')}
          title="Route sender to The Feed"
        >
          <Newspaper size={12} /> Feed
        </button>
        <button
          type="button"
          className="btn btn-sm"
          style={{ minHeight: 26, padding: '2px 8px', fontSize: 11.5 }}
          disabled={busy}
          data-testid="calm-screen-paper"
          onClick={() => onScreen('paper_trail')}
          title="Route receipts and invoices to GoBD Paper Trail"
        >
          <FileText size={12} /> Paper Trail
        </button>

        {isHumanBlocked ? (
          <button
            type="button"
            className="btn btn-sm"
            style={{ minHeight: 26, padding: '2px 8px', fontSize: 11.5 }}
            disabled={busy}
            data-testid="calm-unblock-sender"
            onClick={() => onToggleBlock(false)}
          >
            <Undo2 size={12} /> Unblock
          </button>
        ) : (
          <button
            type="button"
            className="btn btn-sm"
            disabled={busy}
            data-testid="calm-block-sender"
            style={{ minHeight: 26, padding: '2px 8px', fontSize: 11.5, color: 'var(--danger)' }}
            onClick={() => onToggleBlock(true)}
            title="Move existing and future mail from this sender to searchable Spam"
          >
            <ShieldBan size={12} /> Block
          </button>
        )}
      </div>

      {latestMessageId !== null && (
        <div style={{ display: 'flex', alignItems: 'center', gap: 5, flexWrap: 'wrap' }}>
          <button
            type="button"
            aria-pressed={currentFlag === 'reply_later'}
            className={`btn btn-sm ${currentFlag === 'reply_later' ? 'btn-primary' : ''}`}
            style={{ minHeight: 26, padding: '2px 8px', fontSize: 11.5 }}
            disabled={busy}
            data-testid="calm-wf-reply-later"
            onClick={() => onWorkflow(currentFlag === 'reply_later' ? 'none' : 'reply_later')}
          >
            <Clock size={12} /> Reply Later
          </button>
          <button
            type="button"
            aria-pressed={currentFlag === 'set_aside'}
            className={`btn btn-sm ${currentFlag === 'set_aside' ? 'btn-primary' : ''}`}
            disabled={busy}
            data-testid="calm-wf-set-aside"
            onClick={() => onWorkflow(currentFlag === 'set_aside' ? 'none' : 'set_aside')}
          >
            <Archive size={12} /> Set Aside
          </button>
          <button
            type="button"
            aria-pressed={currentFlag === 'bubble_up'}
            className={`btn btn-sm ${currentFlag === 'bubble_up' ? 'btn-primary' : ''}`}
            disabled={busy}
            data-testid="calm-wf-bubble-up"
            onClick={() => onWorkflow(currentFlag === 'bubble_up' ? 'none' : 'bubble_up')}
          >
            <BellRing size={12} /> Bubble Up
          </button>
        </div>
      )}
    </div>
  );
}
