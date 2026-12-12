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
  imbox: 'Imbox',
  the_feed: 'The Feed',
  paper_trail: 'Paper Trail (GoBD)',
  probable_spam: 'Probable Spam (Not Blocked)',
  spam: 'Spam (Human Blocked)',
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
        flexDirection: 'column',
        gap: 8,
        padding: '10px 16px',
        borderBottom: '1px solid var(--border)',
        background:
          currentBucket === 'probable_spam'
            ? 'rgba(217, 119, 6, 0.08)'
            : currentBucket === 'spam'
              ? 'rgba(220, 38, 38, 0.08)'
              : 'var(--surface-2)',
      }}
    >
      <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', flexWrap: 'wrap', gap: 8 }}>
        <div style={{ display: 'flex', alignItems: 'center', gap: 8, flexWrap: 'wrap' }}>
          <span className="badge badge-info" data-testid="calm-current-bucket">
            {BUCKET_LABELS[currentBucket]}
          </span>
          <span style={{ fontSize: 12, color: 'var(--ink-muted)' }}>
            Sender: <strong>{senderKey}</strong>
            {currentBucket === 'probable_spam' &&
              ' · Suspected cold pitch — never auto-blocked unless you click Block'}
          </span>
        </div>

        <div style={{ display: 'flex', gap: 6, flexWrap: 'wrap' }}>
          <button
            type="button"
            className="btn btn-sm"
            disabled={busy}
            data-testid="calm-screen-imbox"
            onClick={() => onScreen('imbox')}
            title="Approve sender into Imbox"
          >
            <Check size={12} /> Imbox
          </button>
          <button
            type="button"
            className="btn btn-sm"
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
            disabled={busy}
            data-testid="calm-screen-paper"
            onClick={() => onScreen('paper_trail')}
            title="Route receipts/invoices to GoBD Paper Trail"
          >
            <FileText size={12} /> Paper Trail
          </button>

          {isHumanBlocked ? (
            <button
              type="button"
              className="btn btn-sm"
              disabled={busy}
              data-testid="calm-unblock-sender"
              onClick={() => onToggleBlock(false)}
            >
              <Undo2 size={12} /> Unblock → Imbox
            </button>
          ) : (
            <button
              type="button"
              className="btn btn-sm"
              disabled={busy}
              data-testid="calm-block-sender"
              style={{ color: 'var(--danger)' }}
              onClick={() => onToggleBlock(true)}
              title="Move existing and all future incoming mail from this sender to searchable Spam"
            >
              <ShieldBan size={12} /> Block → Spam
            </button>
          )}
        </div>
      </div>

      {latestMessageId !== null && (
        <div style={{ display: 'flex', alignItems: 'center', gap: 6, flexWrap: 'wrap' }}>
          <span style={{ fontSize: 11.5, color: 'var(--ink-muted)' }}>Calm Stack:</span>
          <button
            type="button"
            className={`btn btn-sm ${currentFlag === 'reply_later' ? 'btn-primary' : ''}`}
            disabled={busy}
            data-testid="calm-wf-reply-later"
            onClick={() => onWorkflow(currentFlag === 'reply_later' ? 'none' : 'reply_later')}
          >
            <Clock size={12} /> Reply Later
          </button>
          <button
            type="button"
            className={`btn btn-sm ${currentFlag === 'set_aside' ? 'btn-primary' : ''}`}
            disabled={busy}
            data-testid="calm-wf-set-aside"
            onClick={() => onWorkflow(currentFlag === 'set_aside' ? 'none' : 'set_aside')}
          >
            <Archive size={12} /> Set Aside
          </button>
          <button
            type="button"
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
