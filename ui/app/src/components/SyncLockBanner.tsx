import { useState } from 'react';
import { Lock, RefreshCw, ShieldAlert, Unlock, WifiOff } from 'lucide-react';
import type { SyncGuardSnapshot } from '../sync/syncGuard';

interface Props {
  snapshot: SyncGuardSnapshot;
  onRetryNow: () => Promise<boolean>;
  onToggleStrict: (enabled: boolean) => void;
}

export function SyncLockBanner({ snapshot, onRetryNow, onToggleStrict }: Props) {
  const [probing, setProbing] = useState(false);

  if (snapshot.state === 'online') return null;

  const lastTime = new Date(snapshot.lastSyncedAt).toLocaleTimeString();
  const isOffline = snapshot.state === 'offline';

  const handleRetry = async () => {
    setProbing(true);
    try {
      await onRetryNow();
    } finally {
      setProbing(false);
    }
  };

  if (isOffline && snapshot.strictLock) {
    return (
      <div className="sync-strict-backdrop" role="alertdialog" aria-modal="true" aria-label="Workspace Locked: Sync Disconnected" data-testid="sync-strict-lock-overlay">
        <div className="sync-strict-card">
          <div style={{ display: 'flex', alignItems: 'center', gap: 10, color: 'var(--danger)' }}>
            <ShieldAlert size={24} />
            <h2 style={{ margin: 0, fontSize: 18 }}>Workspace Locked: Sync Disconnected</h2>
          </div>
          <p style={{ margin: '10px 0 0', fontSize: 13.5, color: 'var(--ink-secondary)', lineHeight: 1.5 }}>
            Cannot reach the Statera server computer (last synced at <strong>{lastTime}</strong>).
            Strict Lock is enabled so nobody can act on stale balances or double-book rooms while disconnected.
          </p>
          <div className="mono" style={{ fontSize: 11.5, color: 'var(--ink-muted)', marginTop: 8 }}>
            Auto-retrying every 3s (attempt #{snapshot.retryCount}) · Unlocks and re-syncs automatically once server responds.
          </div>
          <div style={{ display: 'flex', gap: 8, marginTop: 16, flexWrap: 'wrap' }}>
            <button
              type="button"
              className="btn btn-primary"
              disabled={probing}
              onClick={() => void handleRetry()}
              data-testid="sync-retry-btn"
            >
              <RefreshCw size={14} /> {probing ? 'Checking server…' : 'Retry Sync Now'}
            </button>
            <button
              type="button"
              className="btn"
              onClick={() => onToggleStrict(false)}
              data-testid="sync-switch-readonly-btn"
            >
              <Unlock size={14} /> Switch to Read-Only View
            </button>
          </div>
        </div>
      </div>
    );
  }

  return (
    <div
      className={`sync-lock-banner ${isOffline ? 'offline' : 'reconnecting'}`}
      role="alert"
      data-testid="sync-lock-banner"
    >
      <div style={{ display: 'flex', alignItems: 'center', gap: 8, minWidth: 0 }}>
        <WifiOff size={15} style={{ flexShrink: 0 }} />
        <span>
          {isOffline ? (
            <>
              <strong>Server unreachable: Read-Only Safe Mode.</strong> All edits are locked to prevent split-brain conflicts
              (last synced {lastTime} · retrying #{snapshot.retryCount}).
            </>
          ) : (
            <>
              <strong>Reconnecting to server computer…</strong> Checking live sync health.
            </>
          )}
        </span>
      </div>
      <div style={{ display: 'flex', alignItems: 'center', gap: 6, flexShrink: 0 }}>
        <button
          type="button"
          className="btn btn-sm"
          disabled={probing}
          onClick={() => void handleRetry()}
          data-testid="sync-retry-btn"
        >
          <RefreshCw size={12} /> {probing ? 'Checking…' : 'Retry Now'}
        </button>
        {isOffline && (
          <button
            type="button"
            className="btn btn-sm"
            onClick={() => onToggleStrict(true)}
            title="Block reading stale screens until server reconnects"
            data-testid="sync-enable-strict-btn"
          >
            <Lock size={12} /> Strict Lock
          </button>
        )}
      </div>
    </div>
  );
}
