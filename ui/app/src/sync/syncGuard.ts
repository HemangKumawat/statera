import { useCallback, useEffect, useState } from 'react';

export type SyncHealthState = 'online' | 'reconnecting' | 'offline';

export interface SyncGuardSnapshot {
  state: SyncHealthState;
  lastSyncedAt: number;
  strictLock: boolean;
  retryCount: number;
}

const STRICT_STORAGE_KEY = 'statera_strict_sync_lock';

export class SyncOfflineError extends Error {
  constructor(
    message = 'Server unreachable: edits are locked in Read-Only Safe Mode until sync reconnects.'
  ) {
    super(message);
    this.name = 'SyncOfflineError';
  }
}

function readStrictPref(): boolean {
  try {
    return typeof localStorage !== 'undefined' && localStorage.getItem(STRICT_STORAGE_KEY) === '1';
  } catch {
    return false;
  }
}

let currentSnapshot: SyncGuardSnapshot = {
  state: 'online',
  lastSyncedAt: Date.now(),
  strictLock: readStrictPref(),
  retryCount: 0,
};

const listeners = new Set<() => void>();

function emitSnapshot(next: Partial<SyncGuardSnapshot>): void {
  currentSnapshot = { ...currentSnapshot, ...next };
  if (typeof document !== 'undefined' && document.body) {
    if (currentSnapshot.state !== 'online') {
      document.body.dataset.syncLocked = 'true';
    } else {
      delete document.body.dataset.syncLocked;
    }
  }
  for (const fn of listeners) fn();
}

export function getSyncSnapshot(): SyncGuardSnapshot {
  return currentSnapshot;
}

export function isSyncWriteLocked(): boolean {
  return currentSnapshot.state !== 'online';
}

/** Strict transport guard: blocks mutations whenever the server computer is unreachable or reconnecting. */
export function assertSyncWritable(): void {
  if (currentSnapshot.state !== 'online') {
    throw new SyncOfflineError();
  }
}

export function markSyncAlive(): void {
  const wasOffline = currentSnapshot.state !== 'online';
  emitSnapshot({
    state: 'online',
    lastSyncedAt: Date.now(),
    retryCount: 0,
  });
  if (wasOffline && typeof window !== 'undefined') {
    window.dispatchEvent(new CustomEvent('statera:sync-recovered'));
  }
}

export function setStrictSyncLock(enabled: boolean): void {
  try {
    localStorage.setItem(STRICT_STORAGE_KEY, enabled ? '1' : '0');
  } catch {
    // Ignore storage quota errors
  }
  emitSnapshot({ strictLock: enabled });
}

export async function probeServerUp(timeoutMs = 3000): Promise<boolean> {
  if (typeof navigator !== 'undefined' && navigator.onLine === false) {
    return false;
  }
  const ctrl = new AbortController();
  const timer = window.setTimeout(() => ctrl.abort(), timeoutMs);
  try {
    const res = await fetch('/up', {
      method: 'GET',
      cache: 'no-store',
      signal: ctrl.signal,
    });
    if (!res.ok) return false;
    const text = (await res.text()).trim();
    return text === 'ok';
  } catch {
    return false;
  } finally {
    window.clearTimeout(timer);
  }
}

let inFlightProbe: Promise<boolean> | null = null;

/** Verify whether an SSE drop or browser offline event reflects a real unreachable server. */
export async function verifyConnectionOrLock(): Promise<boolean> {
  if (inFlightProbe) return inFlightProbe;
  const run = (async () => {
    if (currentSnapshot.state === 'online') {
      emitSnapshot({ state: 'reconnecting' });
    }
    const up = await probeServerUp(3000);
    if (up) {
      markSyncAlive();
      return true;
    }
    emitSnapshot({
      state: 'offline',
      retryCount: currentSnapshot.retryCount + 1,
    });
    return false;
  })();
  inFlightProbe = run;
  try {
    return await run;
  } finally {
    inFlightProbe = null;
  }
}

export function useSyncGuard(signedIn: boolean, onRecovered: () => void): {
  snapshot: SyncGuardSnapshot;
  retryNow: () => Promise<boolean>;
  setStrict: (enabled: boolean) => void;
} {
  const [snapshot, setSnapshot] = useState<SyncGuardSnapshot>(currentSnapshot);

  useEffect(() => {
    const onSub = () => setSnapshot(currentSnapshot);
    listeners.add(onSub);
    return () => {
      listeners.delete(onSub);
    };
  }, []);

  useEffect(() => {
    const handler = () => onRecovered();
    window.addEventListener('statera:sync-recovered', handler);
    return () => window.removeEventListener('statera:sync-recovered', handler);
  }, [onRecovered]);

  // Listen to browser online/offline transitions
  useEffect(() => {
    if (!signedIn) return;
    const onOffline = () => {
      void verifyConnectionOrLock();
    };
    const onOnline = () => {
      void verifyConnectionOrLock();
    };
    window.addEventListener('offline', onOffline);
    window.addEventListener('online', onOnline);
    return () => {
      window.removeEventListener('offline', onOffline);
      window.removeEventListener('online', onOnline);
    };
  }, [signedIn]);

  // Reset any stale offline lock indicator when signed out
  useEffect(() => {
    if (!signedIn && currentSnapshot.state !== 'online') {
      emitSnapshot({ state: 'online', retryCount: 0 });
    }
  }, [signedIn]);

  // Auto-probe server every 3s while offline/reconnecting until recovered
  useEffect(() => {
    if (!signedIn || snapshot.state === 'online') return;
    const id = window.setInterval(() => {
      void verifyConnectionOrLock();
    }, 3000);
    return () => window.clearInterval(id);
  }, [signedIn, snapshot.state]);

  const retryNow = useCallback(() => verifyConnectionOrLock(), []);
  const setStrict = useCallback((enabled: boolean) => setStrictSyncLock(enabled), []);

  return { snapshot, retryNow, setStrict };
}
