import { useEffect, useRef, useState } from 'react';
import { createPortal } from 'react-dom';
import {
  ArrowRight,
  CreditCard,
  FileStack,
  Laptop,
  Mail,
  RefreshCw,
  Send,
  ShieldCheck,
} from 'lucide-react';
import type { AppRoute, BootstrapPayload } from '../types';
import { postJson } from '../api';
import { LiveSyncControls } from './LiveSyncModal';
import { MailboxSetupModal } from './MailboxSetupModal';

interface Props {
  data: BootstrapPayload | null;
  syncConnected: boolean;
  syncOpen: boolean;
  onSyncOpen: () => void;
  onSyncClose: () => void;
  onNavigate: (route: AppRoute) => void;
  onRefresh: () => Promise<void>;
  onNotify: (msg: string, isError?: boolean) => void;
}

export function AmbientLifeline({
  data,
  syncConnected,
  syncOpen,
  onSyncOpen,
  onSyncClose,
  onNavigate,
  onRefresh,
  onNotify,
}: Props) {
  const [sheetOpen, setSheetOpen] = useState(false);
  const [sheetPos, setSheetPos] = useState<{ top: number; right: number }>({ top: 96, right: 24 });
  const [mailModalOpen, setMailModalOpen] = useState(false);
  const [syncingMail, setSyncingMail] = useState(false);
  const wrapRef = useRef<HTMLDivElement>(null);
  const sheetRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    const onOpenMail = () => {
      setSheetOpen(false);
      setMailModalOpen(true);
    };
    window.addEventListener('statera:open-mail-setup', onOpenMail);
    return () => window.removeEventListener('statera:open-mail-setup', onOpenMail);
  }, []);

  useEffect(() => {
    if (!sheetOpen) return;
    const syncPos = () => {
      const rect = wrapRef.current?.getBoundingClientRect();
      if (!rect) return;
      const sheetW = Math.min(376, window.innerWidth - 24);
      const maxRight = Math.max(12, window.innerWidth - sheetW - 12);
      setSheetPos({
        top: Math.round(rect.bottom + 8),
        right: Math.min(maxRight, Math.max(12, Math.round(window.innerWidth - rect.right))),
      });
    };
    syncPos();
    const onDown = (e: MouseEvent) => {
      const target = e.target as Node;
      if (!wrapRef.current?.contains(target) && !sheetRef.current?.contains(target)) {
        setSheetOpen(false);
      }
    };
    const onKey = (e: KeyboardEvent) => {
      if (e.key === 'Escape') setSheetOpen(false);
    };
    window.addEventListener('resize', syncPos);
    window.addEventListener('scroll', syncPos, true);
    window.addEventListener('mousedown', onDown);
    window.addEventListener('keydown', onKey);
    return () => {
      window.removeEventListener('resize', syncPos);
      window.removeEventListener('scroll', syncPos, true);
      window.removeEventListener('mousedown', onDown);
      window.removeEventListener('keydown', onKey);
    };
  }, [sheetOpen]);

  const tr = data?.transports;
  const intake = data?.intake_summary;
  const staged = intake?.staged ?? 0;
  const mailConnected = Boolean(tr?.imap_configured);
  const mailLiveSend = tr?.send_mode === 'live_send';
  const mailError = tr?.last_sync_status === 'error' && Boolean(tr?.last_sync_error);
  const isOwner = data?.session?.role === 'owner' && (data?.session?.allowed_venues?.length ?? 0) === 0;
  const unmatchedBank = data?.kpis?.unmatched_bank_count ?? 0;
  const outboxPending = tr?.outbox_pending ?? 0;

  let tone: 'ok' | 'warn' | 'danger' | 'syncing' = 'ok';
  let pillLabel = 'All synced';
  if (!syncConnected) {
    tone = 'danger';
    pillLabel = 'Reconnecting…';
  } else if (syncingMail) {
    tone = 'syncing';
    pillLabel = 'Syncing mail…';
  } else if (mailError) {
    tone = 'danger';
    pillLabel = 'Mail needs a look';
  } else if (staged > 0) {
    tone = 'warn';
    pillLabel = `${staged} item${staged === 1 ? '' : 's'} to review`;
  } else if (mailConnected) {
    pillLabel = mailLiveSend ? 'Synced · Mail live' : 'Synced · Safe Draft';
  } else {
    pillLabel = 'All synced';
  }

  const handleQuickMailSync = async () => {
    setSyncingMail(true);
    try {
      const res = await postJson<{ imported?: number; attachments_archived?: number }>(
        '/api/v3/transports/imap/sync',
        {}
      );
      onNotify(`Mail synced — ${res.imported ?? 0} new emails, ${res.attachments_archived ?? 0} attachments filed`);
      await onRefresh();
    } catch (err) {
      onNotify(err instanceof Error ? err.message : String(err), true);
    } finally {
      setSyncingMail(false);
    }
  };

  return (
    <>
      <div className="lifeline-wrap" ref={wrapRef}>
        <button
          type="button"
          className={`lifeline-pill ${tone === 'warn' ? 'tone-warn' : tone === 'danger' ? 'tone-danger' : ''}`}
          data-testid="ambient-lifeline-pill"
          aria-expanded={sheetOpen}
          onClick={() => setSheetOpen((v) => !v)}
          title="Background sync, mailbox, smart intake & connected devices"
        >
          <span className={`lifeline-dot ${tone}`} aria-hidden="true" />
          <span>{pillLabel}</span>
        </button>

        {sheetOpen && createPortal(
          <div
            ref={sheetRef}
            className="lifeline-sheet organic-popover"
            style={{ top: sheetPos.top, right: sheetPos.right }}
            data-testid="ambient-lifeline-sheet"
            role="dialog"
            aria-label="Live background activity"
          >
            <div className="lifeline-sheet-head">
              <div>
                <div style={{ fontWeight: 700, fontSize: 13.5 }}>Background Activity</div>
                <div style={{ fontSize: 11.5, color: 'var(--ink-muted)' }}>
                  Everything running quietly behind your workspace
                </div>
              </div>
              <span className={`badge ${syncConnected ? 'badge-ok' : 'badge-danger'}`}>
                {syncConnected ? 'Live' : 'Offline'}
              </span>
            </div>

            {/* 1. Mailbox & Auto-Sync */}
            <div className="lifeline-row">
              <div style={{ minWidth: 0 }}>
                <div className="lifeline-row-title">
                  <Mail size={14} style={{ color: mailError ? 'var(--danger)' : mailConnected ? 'var(--ok)' : 'var(--warn)' }} />
                  <span>Mailbox &amp; Attachments</span>
                </div>
                <div className="lifeline-row-sub">
                  {mailConnected ? (
                    <>
                      <strong>{tr?.email_address || 'Connected'}</strong> · {mailLiveSend ? 'Live Send active' : 'Safe Read & Draft mode'}
                      {mailError && <div style={{ color: 'var(--danger)', marginTop: 2 }}>{tr?.last_sync_error}</div>}
                    </>
                  ) : (
                    'Not connected yet — link IMAP/SMTP to sync emails & auto-file PDF invoices.'
                  )}
                </div>
              </div>
              <div style={{ display: 'flex', gap: 5, flexShrink: 0 }}>
                {mailConnected && (
                  <button type="button" className="btn btn-sm" disabled={syncingMail} onClick={() => void handleQuickMailSync()} title="Sync mailbox now" aria-label="Sync mailbox now">
                    <RefreshCw size={12} />
                  </button>
                )}
                {isOwner && (
                  <button
                    type="button"
                    className={`btn btn-sm ${mailConnected ? '' : 'btn-primary'}`}
                    data-testid="lifeline-connect-mail-btn"
                    onClick={() => { setSheetOpen(false); setMailModalOpen(true); }}
                  >
                    {mailConnected ? 'Settings' : 'Connect'}
                  </button>
                )}
              </div>
            </div>

            {/* 2. Smart Data Sorter / Intake Queue */}
            <div className="lifeline-row">
              <div style={{ minWidth: 0 }}>
                <div className="lifeline-row-title">
                  <FileStack size={14} style={{ color: staged > 0 ? 'var(--warn)' : 'var(--ok)' }} />
                  <span>Smart Data Sorter</span>
                </div>
                <div className="lifeline-row-sub">
                  {staged > 0
                    ? `${staged} item${staged === 1 ? '' : 's'} paused for your glance (${intake?.high_confidence ?? 0} ready for 1-click filing).`
                    : 'All caught up — imported files and email attachments sort automatically.'}
                </div>
              </div>
              <button
                type="button"
                className={`btn btn-sm ${staged > 0 ? 'btn-primary' : ''}`}
                data-testid="lifeline-open-intake-btn"
                onClick={() => { setSheetOpen(false); onNavigate('documents'); }}
              >
                {staged > 0 ? 'Review' : 'Docs'} <ArrowRight size={11} />
              </button>
            </div>

            {/* 3. Bank & Ledger */}
            <div className="lifeline-row">
              <div style={{ minWidth: 0 }}>
                <div className="lifeline-row-title">
                  <CreditCard size={14} style={{ color: unmatchedBank > 0 ? 'var(--warn)' : 'var(--ok)' }} />
                  <span>Bank &amp; Ledger</span>
                </div>
                <div className="lifeline-row-sub">
                  {unmatchedBank > 0
                    ? `${unmatchedBank} bank movement${unmatchedBank === 1 ? '' : 's'} waiting to reconcile · Ledger balanced.`
                    : 'All bank lines reconciled · Ledger balanced.'}
                </div>
              </div>
              <button
                type="button"
                className="btn btn-sm"
                onClick={() => { setSheetOpen(false); onNavigate('accounting'); }}
              >
                Open <ArrowRight size={11} />
              </button>
            </div>

            {/* 4. Outbound Safety Gate */}
            <div className="lifeline-row">
              <div style={{ minWidth: 0 }}>
                <div className="lifeline-row-title">
                  {mailLiveSend ? <Send size={14} style={{ color: 'var(--brand)' }} /> : <ShieldCheck size={14} style={{ color: 'var(--draft)' }} />}
                  <span>Outbound Safety Gate</span>
                </div>
                <div className="lifeline-row-sub">
                  {mailLiveSend
                    ? `Live email delivery active${outboxPending > 0 ? ` · ${outboxPending} queued` : ''}.`
                    : `Safe Draft mode — replies stay inside Statera${outboxPending > 0 ? ` · ${outboxPending} draft${outboxPending === 1 ? '' : 's'} logged` : ''}.`}
                </div>
              </div>
            </div>

            {/* 5. Connected Computers */}
            <div className="lifeline-row">
              <div style={{ minWidth: 0 }}>
                <div className="lifeline-row-title">
                  <Laptop size={14} style={{ color: 'var(--brand)' }} />
                  <span>Connected Devices</span>
                </div>
                <div className="lifeline-row-sub">
                  {syncConnected
                    ? 'Changes sync live to your other computers & phones on LAN / Tailscale.'
                    : 'Waiting for connection to your Statera server…'}
                </div>
              </div>
              <button
                type="button"
                className="btn btn-sm"
                onClick={() => { setSheetOpen(false); onSyncOpen(); }}
              >
                Devices <ArrowRight size={11} />
              </button>
            </div>
          </div>,
          document.body
        )}
      </div>

      <LiveSyncControls
        open={syncOpen}
        connected={syncConnected}
        hideTrigger
        onOpen={onSyncOpen}
        onClose={onSyncClose}
        onNotify={onNotify}
      />

      <MailboxSetupModal
        open={mailModalOpen}
        onClose={() => setMailModalOpen(false)}
        onRefresh={onRefresh}
        onNotify={onNotify}
      />
    </>
  );
}
