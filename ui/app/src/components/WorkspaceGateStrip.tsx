import { FileStack, Mail } from 'lucide-react';
import type { AppRoute, BootstrapPayload } from '../types';

interface Props {
  data: BootstrapPayload;
  mode: 'overview' | 'inbox';
  onNavigate?: (route: AppRoute) => void;
}

export function WorkspaceGateStrip({ data, mode, onNavigate }: Props) {
  const isOwner = data.session?.role === 'owner' && (data.session?.allowed_venues?.length ?? 0) === 0;
  const hasInboxCrm = Boolean(data.modules?.enabled_ids?.includes('inbox-crm')) && data.transports?.module_enabled !== false;
  const staged = data.intake_summary?.staged ?? 0;
  const mailConnected = hasInboxCrm && Boolean(data.transports?.imap_configured);
  const openMailSetup = () => window.dispatchEvent(new Event('statera:open-mail-setup'));

  if (mode === 'overview' && staged > 0 && onNavigate) {
    return (
      <div className="gate-card warm" data-testid="overview-intake-gate">
        <div style={{ display: 'flex', alignItems: 'center', gap: 10 }}>
          <FileStack size={18} style={{ color: 'var(--warn)', flexShrink: 0 }} />
          <div>
            <strong style={{ fontSize: 13.5 }}>{staged} sorted item{staged === 1 ? '' : 's'} ready for your quick glance</strong>
            <div style={{ fontSize: 12, color: 'var(--ink-muted)' }}>
              Review proposed folders and legal entities before anything enters your books.
            </div>
          </div>
        </div>
        <button type="button" className="btn btn-sm btn-primary" onClick={() => onNavigate('documents')}>
          Review Queue
        </button>
      </div>
    );
  }

  if (hasInboxCrm && !mailConnected && isOwner) {
    return (
      <div
        className="gate-card"
        style={mode === 'inbox' ? { marginBottom: 12 } : undefined}
        data-testid={mode === 'inbox' ? 'inbox-mail-gate' : 'overview-mail-gate'}
      >
        <div style={{ display: 'flex', alignItems: 'center', gap: 11 }}>
          <Mail size={19} style={{ color: 'var(--brand)', flexShrink: 0 }} />
          <div>
            <strong style={{ fontSize: 13.5 }}>Connect your business mailbox in 30 seconds</strong>
            <div style={{ fontSize: 12, color: 'var(--ink-muted)' }}>
              Pull incoming emails into Inbox and auto-file PDF invoices into Documents. Starts in Safe Read &amp; Draft mode so nothing sends until you choose.
            </div>
          </div>
        </div>
        <button type="button" className="btn btn-sm btn-primary" onClick={openMailSetup}>
          Connect Mailbox
        </button>
      </div>
    );
  }

  return null;
}
