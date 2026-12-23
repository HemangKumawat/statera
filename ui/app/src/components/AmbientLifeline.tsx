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
import { type LocaleCode, localeDir, t } from '../i18n';
import { postJson } from '../api';
import { LiveSyncControls } from './LiveSyncModal';
import { MailboxSetupModal } from './MailboxSetupModal';

interface Props {
  data: BootstrapPayload | null;
  locale?: LocaleCode;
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
  locale = 'en',
  syncConnected,
  syncOpen,
  onSyncOpen,
  onSyncClose,
  onNavigate,
  onRefresh,
  onNotify,
}: Props) {
  const [sheetOpen, setSheetOpen] = useState(false);
  const [sheetPos, setSheetPos] = useState<{ top: number; insetInlineEnd: number }>({ top: 96, insetInlineEnd: 24 });
  const [mailModalOpen, setMailModalOpen] = useState(false);
  const [syncingMail, setSyncingMail] = useState(false);
  const wrapRef = useRef<HTMLDivElement>(null);
  const sheetRef = useRef<HTMLDivElement>(null);

  const tr = data?.transports;
  const allowedRoutes = data?.modules?.allowed_routes;
  const canDocs = !allowedRoutes || allowedRoutes.includes('documents');
  const canAccounting = !allowedRoutes || allowedRoutes.includes('accounting');
  const hasInboxCrm = Boolean(data?.modules?.enabled_ids?.includes('inbox-crm')) && tr?.module_enabled !== false;
  const intake = data?.intake_summary;
  const staged = intake?.staged ?? 0;
  const mailConnected = hasInboxCrm && Boolean(tr?.imap_configured);
  const mailLiveSend = hasInboxCrm && tr?.send_mode === 'live_send';
  const mailError = hasInboxCrm && tr?.last_sync_status === 'error' && Boolean(tr?.last_sync_error);
  const isOwner = data?.session?.role === 'owner' && (data?.session?.allowed_venues?.length ?? 0) === 0;
  const unmatchedBank = data?.kpis?.unmatched_bank_count ?? 0;
  const outboxPending = tr?.outbox_pending ?? 0;

  useEffect(() => {
    if (!hasInboxCrm) {
      setMailModalOpen(false);
      return;
    }
    const onOpenMail = () => {
      setSheetOpen(false);
      setMailModalOpen(true);
    };
    window.addEventListener('statera:open-mail-setup', onOpenMail);
    return () => window.removeEventListener('statera:open-mail-setup', onOpenMail);
  }, [hasInboxCrm]);

  useEffect(() => {
    if (!sheetOpen) return;
    const isRtl = localeDir(locale) === 'rtl';
    const syncPos = () => {
      const rect = wrapRef.current?.getBoundingClientRect();
      if (!rect) return;
      const sheetW = Math.min(376, window.innerWidth - 24);
      const maxEdge = Math.max(12, window.innerWidth - sheetW - 12);
      const endOffset = isRtl ? Math.round(rect.left) : Math.round(window.innerWidth - rect.right);
      setSheetPos({
        top: Math.round(rect.bottom + 8),
        insetInlineEnd: Math.min(maxEdge, Math.max(12, endOffset)),
      });
    };
    syncPos();
    const rafId = window.requestAnimationFrame(syncPos);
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
      window.cancelAnimationFrame(rafId);
      window.removeEventListener('resize', syncPos);
      window.removeEventListener('scroll', syncPos, true);
      window.removeEventListener('mousedown', onDown);
      window.removeEventListener('keydown', onKey);
    };
  }, [sheetOpen, locale]);

  let tone: 'ok' | 'warn' | 'danger' | 'syncing' = 'ok';
  let pillLabel = t(locale, 'lifeline.allSynced');
  if (!syncConnected) {
    tone = 'danger';
    pillLabel = t(locale, 'lifeline.reconnecting');
  } else if (syncingMail) {
    tone = 'syncing';
    pillLabel = t(locale, 'lifeline.syncingMail');
  } else if (mailError) {
    tone = 'danger';
    pillLabel = t(locale, 'lifeline.mailNeedsLook');
  } else if (staged > 0) {
    tone = 'warn';
    pillLabel = t(locale, 'lifeline.itemsToReview', { count: staged });
  } else if (mailConnected) {
    pillLabel = mailLiveSend ? t(locale, 'lifeline.syncedLive') : t(locale, 'lifeline.syncedSafe');
  } else {
    pillLabel = t(locale, 'lifeline.allSynced');
  }

  const handleQuickMailSync = async () => {
    setSyncingMail(true);
    try {
      const res = await postJson<{ imported?: number; attachments_archived?: number }>(
        '/api/v3/transports/imap/sync',
        {}
      );
      onNotify(t(locale, 'lifeline.mailSynced', { imported: res.imported ?? 0, attachments: res.attachments_archived ?? 0 }));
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
          title={t(locale, 'lifeline.pillTitle')}
        >
          <span className={`lifeline-dot ${tone}`} aria-hidden="true" />
          <span>{pillLabel}</span>
        </button>

        {sheetOpen && createPortal(
          <div
            ref={sheetRef}
            className="lifeline-sheet organic-popover"
            style={{ top: sheetPos.top, insetInlineEnd: sheetPos.insetInlineEnd }}
            data-testid="ambient-lifeline-sheet"
            role="dialog"
            aria-modal="false"
            aria-label={t(locale, 'lifeline.title')}
          >
            <div className="lifeline-sheet-head">
              <div>
                <div style={{ fontWeight: 700, fontSize: 13.5 }}>{t(locale, 'lifeline.title')}</div>
                <div style={{ fontSize: 11.5, color: 'var(--ink-muted)' }}>
                  {t(locale, 'lifeline.subtitle')}
                </div>
              </div>
              <span className={`badge ${syncConnected ? 'badge-ok' : 'badge-danger'}`}>
                {syncConnected ? t(locale, 'lifeline.live') : t(locale, 'lifeline.offline')}
              </span>
            </div>

            {/* 1. Mailbox & Auto-Sync (only when inbox-crm is active) */}
            {hasInboxCrm && (
            <div className="lifeline-row">
              <div style={{ minWidth: 0 }}>
                <div className="lifeline-row-title">
                  <Mail size={14} style={{ color: mailError ? 'var(--danger)' : mailConnected ? 'var(--ok)' : 'var(--warn)' }} />
                  <span>{t(locale, 'lifeline.mailboxTitle')}</span>
                </div>
                <div className="lifeline-row-sub">
                  {mailConnected ? (
                    <>
                      <strong>{tr?.email_address || t(locale, 'lifeline.connected')}</strong> · {mailLiveSend ? t(locale, 'lifeline.liveSendActive') : t(locale, 'lifeline.safeReadDraft')}
                      {mailError && <div style={{ color: 'var(--danger)', marginTop: 2 }}>{tr?.last_sync_error}</div>}
                    </>
                  ) : (
                    t(locale, 'lifeline.mailNotConnected')
                  )}
                </div>
              </div>
              <div style={{ display: 'flex', gap: 5, flexShrink: 0 }}>
                {mailConnected && (
                  <button type="button" className="btn btn-sm" disabled={syncingMail} onClick={() => void handleQuickMailSync()} title={t(locale, 'lifeline.syncNow')} aria-label={t(locale, 'lifeline.syncNow')}>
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
                    {mailConnected ? t(locale, 'lifeline.settings') : t(locale, 'lifeline.connect')}
                  </button>
                )}
              </div>
            </div>
            )}

            {/* 2. Smart Data Sorter / Intake Queue */}
            {canDocs && (
            <div className="lifeline-row">
              <div style={{ minWidth: 0 }}>
                <div className="lifeline-row-title">
                  <FileStack size={14} style={{ color: staged > 0 ? 'var(--warn)' : 'var(--ok)' }} />
                  <span>{t(locale, 'lifeline.sorterTitle')}</span>
                </div>
                <div className="lifeline-row-sub">
                  {staged > 0
                    ? t(locale, 'lifeline.sorterStaged', { count: staged, ready: intake?.high_confidence ?? 0 })
                    : t(locale, 'lifeline.sorterCaughtUp')}
                </div>
              </div>
              <button
                type="button"
                className={`btn btn-sm ${staged > 0 ? 'btn-primary' : ''}`}
                data-testid="lifeline-open-intake-btn"
                onClick={() => { setSheetOpen(false); onNavigate('documents'); }}
              >
                {staged > 0 ? t(locale, 'lifeline.review') : t(locale, 'lifeline.docs')} <ArrowRight size={11} className="rtl-flip" />
              </button>
            </div>
            )}

            {/* 3. Bank & Ledger */}
            {canAccounting && (
            <div className="lifeline-row">
              <div style={{ minWidth: 0 }}>
                <div className="lifeline-row-title">
                  <CreditCard size={14} style={{ color: unmatchedBank > 0 ? 'var(--warn)' : 'var(--ok)' }} />
                  <span>{t(locale, 'lifeline.bankTitle')}</span>
                </div>
                <div className="lifeline-row-sub">
                  {unmatchedBank > 0
                    ? t(locale, 'lifeline.bankUnmatched', { count: unmatchedBank })
                    : t(locale, 'lifeline.bankAllMatched')}
                </div>
              </div>
              <button
                type="button"
                className="btn btn-sm"
                onClick={() => { setSheetOpen(false); onNavigate('accounting'); }}
              >
                {t(locale, 'lifeline.open')}
              </button>
            </div>
            )}

            {/* 4. Outbound Safety Gate (only when inbox-crm is active) */}
            {hasInboxCrm && (
            <div className="lifeline-row">
              <div style={{ minWidth: 0 }}>
                <div className="lifeline-row-title">
                  {mailLiveSend ? <Send size={14} style={{ color: 'var(--brand)' }} /> : <ShieldCheck size={14} style={{ color: 'var(--draft)' }} />}
                  <span>{t(locale, 'lifeline.safetyTitle')}</span>
                </div>
                <div className="lifeline-row-sub">
                  {mailLiveSend
                    ? (outboxPending > 0 ? t(locale, 'lifeline.safetyLiveQueued', { count: outboxPending }) : t(locale, 'lifeline.safetyLive'))
                    : (outboxPending > 0 ? t(locale, 'lifeline.safetyDraftQueued', { count: outboxPending }) : t(locale, 'lifeline.safetyDraft'))}
                </div>
              </div>
            </div>
            )}

            {/* 5. Connected Computers */}
            <div className="lifeline-row">
              <div style={{ minWidth: 0 }}>
                <div className="lifeline-row-title">
                  <Laptop size={14} style={{ color: 'var(--brand)' }} />
                  <span>{t(locale, 'lifeline.devicesTitle')}</span>
                </div>
                <div className="lifeline-row-sub">
                  {syncConnected
                    ? t(locale, 'lifeline.devicesLive')
                    : t(locale, 'lifeline.devicesOffline')}
                </div>
              </div>
              <button
                type="button"
                className="btn btn-sm"
                onClick={() => { setSheetOpen(false); onSyncOpen(); }}
              >
                {t(locale, 'lifeline.devicesBtn')}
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

      {hasInboxCrm && (
        <MailboxSetupModal
          open={mailModalOpen}
          onClose={() => setMailModalOpen(false)}
          onRefresh={onRefresh}
          onNotify={onNotify}
        />
      )}
    </>
  );
}
