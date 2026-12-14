/**
 * Pure in-RAM ±1-hour client diagnostic ring buffer (0 bytes SSD / 0 localStorage / 0 IndexedDB).
 * Runs ONLY while the opt-in `voice-blackbox` module is enabled for the active company.
 */

export interface ClientRingLogEntry {
  epochMs: number;
  ts: string;
  kind: 'route' | 'api' | 'error' | 'console' | 'viewport' | 'action';
  summary: string;
  meta?: Record<string, string | number | boolean>;
}

interface PostWindowWatcher {
  reportId: number;
  startedAtMs: number;
  untilMs: number;
  timerId: number;
  periodicId: number;
}

const ONE_HOUR_MS = 3_600_000;
const MAX_ENTRIES = 2_000;

class ClientBlackboxRingLog {
  private entries: ClientRingLogEntry[] = [];
  private watchers: PostWindowWatcher[] = [];
  private active = false;
  private origFetch: typeof window.fetch | null = null;
  private origConsoleError: typeof console.error | null = null;
  private origConsoleWarn: typeof console.warn | null = null;
  private onErrorHandler: ((ev: ErrorEvent) => void) | null = null;
  private onRejectionHandler: ((ev: PromiseRejectionEvent) => void) | null = null;
  private onPageHideHandler: (() => void) | null = null;

  start(): void {
    if (this.active || typeof window === 'undefined') return;
    this.active = true;

    this.onErrorHandler = (ev: ErrorEvent) => {
      this.push('error', ev.message || 'Uncaught error', {
        file: ev.filename?.slice(-64) || '',
        line: ev.lineno || 0,
      });
    };
    window.addEventListener('error', this.onErrorHandler);

    this.onRejectionHandler = (ev: PromiseRejectionEvent) => {
      this.push('error', `Unhandled rejection: ${String(ev.reason).slice(0, 140)}`);
    };
    window.addEventListener('unhandledrejection', this.onRejectionHandler);

    this.origConsoleError = console.error;
    console.error = (...args: unknown[]) => {
      this.push('console', `ERR ${args.map((a) => String(a)).join(' ').slice(0, 160)}`);
      this.origConsoleError?.apply(console, args);
    };

    this.origConsoleWarn = console.warn;
    console.warn = (...args: unknown[]) => {
      this.push('console', `WARN ${args.map((a) => String(a)).join(' ').slice(0, 160)}`);
      this.origConsoleWarn?.apply(console, args);
    };

    this.origFetch = window.fetch.bind(window);
    const baseFetch = this.origFetch;
    window.fetch = async (input: RequestInfo | URL, init?: RequestInit): Promise<Response> => {
      const rawUrl = typeof input === 'string' ? input : input instanceof URL ? input.pathname : input.url;
      const cleanPath = rawUrl.split('?')[0].slice(0, 120);
      const method = (init?.method || 'GET').toUpperCase();
      const t0 = performance.now();
      try {
        const res = await baseFetch(input, init);
        if (!cleanPath.includes('/api/v3/blackbox/')) {
          this.push('api', `${method} ${cleanPath} -> ${res.status}`, {
            status: res.status,
            ms: Math.round(performance.now() - t0),
          });
        }
        return res;
      } catch (err) {
        this.push('api', `${method} ${cleanPath} -> NETWORK_ERR`, {
          ms: Math.round(performance.now() - t0),
        });
        throw err;
      }
    };

    this.onPageHideHandler = () => {
      for (const w of [...this.watchers]) {
        this.flushWatcher(w, true);
      }
    };
    window.addEventListener('pagehide', this.onPageHideHandler);
  }

  stop(): void {
    if (!this.active || typeof window === 'undefined') return;
    this.active = false;
    if (this.onErrorHandler) window.removeEventListener('error', this.onErrorHandler);
    if (this.onRejectionHandler) window.removeEventListener('unhandledrejection', this.onRejectionHandler);
    if (this.onPageHideHandler) window.removeEventListener('pagehide', this.onPageHideHandler);
    if (this.origConsoleError) console.error = this.origConsoleError;
    if (this.origConsoleWarn) console.warn = this.origConsoleWarn;
    if (this.origFetch) window.fetch = this.origFetch;
    for (const w of this.watchers) {
      window.clearTimeout(w.timerId);
      window.clearInterval(w.periodicId);
    }
    this.watchers = [];
    this.entries = [];
  }

  push(kind: ClientRingLogEntry['kind'], summary: string, meta?: Record<string, string | number | boolean>): void {
    if (!this.active) return;
    const now = Date.now();
    const cutoff = now - ONE_HOUR_MS;
    while (this.entries.length > 0 && this.entries[0].epochMs < cutoff) {
      this.entries.shift();
    }
    if (this.entries.length >= MAX_ENTRIES) {
      this.entries.shift();
    }
    this.entries.push({
      epochMs: now,
      ts: new Date(now).toISOString(),
      kind,
      summary: summary.slice(0, 200),
      meta,
    });
  }

  snapshotPreHour(nowMs = Date.now()): ClientRingLogEntry[] {
    const start = nowMs - ONE_HOUR_MS;
    return this.entries.filter((e) => e.epochMs >= start && e.epochMs <= nowMs);
  }

  registerPostHourWatcher(reportId: number, startedAtMs = Date.now()): void {
    if (!this.active || typeof window === 'undefined') return;
    const untilMs = startedAtMs + ONE_HOUR_MS;
    const periodicId = window.setInterval(() => {
      const target = this.watchers.find((w) => w.reportId === reportId);
      if (target) this.sendPostSlice(target, false);
    }, 300_000);
    const timerId = window.setTimeout(() => {
      const target = this.watchers.find((w) => w.reportId === reportId);
      if (target) this.flushWatcher(target, false);
    }, ONE_HOUR_MS);
    this.watchers.push({ reportId, startedAtMs, untilMs, timerId, periodicId });
  }

  private sendPostSlice(w: PostWindowWatcher, keepalive: boolean): void {
    let slice = this.entries.filter((e) => e.epochMs >= w.startedAtMs && e.epochMs <= w.untilMs);
    if (keepalive && slice.length > 180) {
      // Browser fetch keepalive enforces a 64 KiB body cap — keep newest entries under ~50 KiB
      slice = slice.slice(-180);
    }
    const fetchFn = this.origFetch ?? window.fetch.bind(window);
    void fetchFn(`/api/v3/blackbox/reports/${w.reportId}/post-logs`, {
      method: 'POST',
      credentials: 'same-origin',
      keepalive,
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ post_client_logs: slice }),
    }).catch(() => {
      // Best-effort post-window flush
    });
  }

  private flushWatcher(w: PostWindowWatcher, keepalive: boolean): void {
    window.clearTimeout(w.timerId);
    window.clearInterval(w.periodicId);
    this.watchers = this.watchers.filter((x) => x.reportId !== w.reportId);
    this.sendPostSlice(w, keepalive);
  }

  approxRamBytes(): number {
    return this.entries.reduce((sum, e) => sum + 96 + e.summary.length * 2, 0);
  }

  count(): number {
    return this.entries.length;
  }
}

export const clientBlackboxLog = new ClientBlackboxRingLog();
