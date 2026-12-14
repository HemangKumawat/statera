import { useCallback, useEffect, useMemo, useRef, useState, type ReactNode } from 'react';
import {
  ResponsiveGridLayout,
  useContainerWidth,
  verticalCompactor,
  type Layout,
  type ResponsiveLayouts,
} from 'react-grid-layout';
import { ArrowDown, ArrowUp, GripVertical, Lock, Monitor, RotateCcw, Unlock, Users } from 'lucide-react';
import {
  ADAPTIVE_BREAKPOINTS,
  ADAPTIVE_COLS,
  type ViewportProfile,
  type ViewportTier,
} from '../layout/useViewportProfile';
import { isSyncWriteLocked, verifyConnectionOrLock } from '../sync/syncGuard';

export interface BentoTileSpec {
  id: string;
  title: string;
  badge?: string;
  minW?: number;
  minH?: number;
  render: () => ReactNode;
}

export interface AdaptiveSurfaceBlock {
  id: string;
  type: 'kpi_hero' | 'metric_tile' | 'bar_breakdown' | 'action_list' | 'markdown_brief';
  title: string;
  priority?: number;
  min_cols?: number;
  h?: number;
  props?: Record<string, unknown>;
}

interface StoredSurfacePayload {
  schema_version?: string;
  layouts?: ResponsiveLayouts<ViewportTier>;
  blocks?: AdaptiveSurfaceBlock[];
}

interface Props {
  route: string;
  companyId: number;
  userEmail: string;
  canSaveCompanyLayout: boolean;
  viewport: ViewportProfile;
  tiles: BentoTileSpec[];
  defaultLayouts: ResponsiveLayouts<ViewportTier>;
  syncTick: number;
  syncLocked?: boolean;
  reorganiseMode?: boolean;
  onNotify?: (msg: string, isError?: boolean) => void;
}

function renderGeneratedBlock(block: AdaptiveSurfaceBlock): ReactNode {
  const p = block.props ?? {};
  if (block.type === 'kpi_hero' || block.type === 'metric_tile') {
    return (
      <div style={{ display: 'flex', flexDirection: 'column', gap: 6 }}>
        <div className="adaptive-kpi-value num">{String(p.value ?? '—')}</div>
        {p.subtitle ? <div style={{ fontSize: 12, color: 'var(--ink-muted)' }}>{String(p.subtitle)}</div> : null}
        {p.detail ? <div style={{ fontSize: 12.5, color: 'var(--ink-secondary)' }}>{String(p.detail)}</div> : null}
      </div>
    );
  }
  if (block.type === 'bar_breakdown') {
    const items = Array.isArray(p.items) ? (p.items as Array<Record<string, unknown>>) : [];
    return (
      <div style={{ display: 'flex', flexDirection: 'column', gap: 8 }}>
        {items.map((it, idx) => (
          <div key={idx} style={{ display: 'flex', flexDirection: 'column', gap: 4 }}>
            <div style={{ display: 'flex', justifyContent: 'space-between', fontSize: 12 }}>
              <span>{String(it.label ?? '')}</span>
              <strong className="num">{String(it.value_text ?? '')}</strong>
            </div>
            <div className="meter-track">
              <div
                className={`meter-fill ${String(it.tone ?? '')}`}
                style={{ width: `${Math.min(100, Math.max(2, Number(it.pct ?? 0)))}%` }}
              />
            </div>
          </div>
        ))}
      </div>
    );
  }
  if (block.type === 'action_list') {
    const items = Array.isArray(p.items) ? (p.items as Array<Record<string, unknown>>) : [];
    return (
      <div style={{ display: 'flex', flexDirection: 'column', gap: 6 }}>
        {items.map((it, idx) => (
          <div
            key={idx}
            style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', fontSize: 12.5 }}
          >
            <span>{String(it.label ?? '')}</span>
            {it.badge ? <span className={`badge badge-${String(it.tone ?? 'info')}`}>{String(it.badge)}</span> : null}
          </div>
        ))}
      </div>
    );
  }
  return (
    <div className="prose-cap" style={{ fontSize: 13, whiteSpace: 'pre-wrap', lineHeight: 1.55 }}>
      {String(p.body ?? '')}
    </div>
  );
}

export function AdaptiveBentoGrid({
  route,
  companyId,
  userEmail,
  canSaveCompanyLayout,
  viewport,
  tiles,
  defaultLayouts,
  syncTick,
  syncLocked = false,
  reorganiseMode = false,
  onNotify,
}: Props) {
  const { width, containerRef, mounted } = useContainerWidth({ measureBeforeMount: true });
  const safeWidth = Math.max(280, Math.min(width || viewport.width, viewport.width));
  const [layouts, setLayouts] = useState<ResponsiveLayouts<ViewportTier>>(defaultLayouts);
  const [generatedBlocks, setGeneratedBlocks] = useState<AdaptiveSurfaceBlock[]>([]);
  const [locked, setLocked] = useState(false);
  const effectiveLocked = (locked && !reorganiseMode) || syncLocked;
  const [scope, setScope] = useState<'user' | 'company'>('user');
  const [syncState, setSyncState] = useState<'synced' | 'saving' | 'default'>('default');
  const saveTimerRef = useRef<number | null>(null);
  const hydratingRef = useRef(true);

  useEffect(() => {
    if (reorganiseMode) setLocked(false);
  }, [reorganiseMode]);

  const activeTier: ViewportTier = useMemo(() => {
    if (safeWidth >= ADAPTIVE_BREAKPOINTS.superwide) return 'superwide';
    if (safeWidth >= ADAPTIVE_BREAKPOINTS.ultrawide) return 'ultrawide';
    if (safeWidth >= ADAPTIVE_BREAKPOINTS.wide) return 'wide';
    if (safeWidth >= ADAPTIVE_BREAKPOINTS.lg) return 'lg';
    if (safeWidth >= ADAPTIVE_BREAKPOINTS.md) return 'md';
    return 'sm';
  }, [safeWidth]);
  const activeCols = ADAPTIVE_COLS[activeTier];

  const localKey = `statera_bento_v1:${companyId}:${userEmail}:${scope}:${route}`;

  const loadRemoteSurface = useCallback(async () => {
    hydratingRef.current = true;
    try {
      const res = await fetch(`/api/v3/ui/surfaces/${encodeURIComponent(route)}?scope=${scope}`, {
        credentials: 'same-origin',
      });
      if (res.ok) {
        const body = (await res.json()) as {
          ok?: boolean;
          surface?: { surface?: StoredSurfacePayload } | null;
        };
        const payload = body.surface?.surface;
        if (payload && (payload.layouts || Array.isArray(payload.blocks))) {
          setLayouts(payload.layouts ? { ...defaultLayouts, ...payload.layouts } : defaultLayouts);
          setGeneratedBlocks(Array.isArray(payload.blocks) ? payload.blocks : []);
          setSyncState('synced');
          window.setTimeout(() => {
            hydratingRef.current = false;
          }, 120);
          return;
        }
        // Server explicitly confirmed no saved surface (e.g. another computer ran Reset): clear stale local cache
        try { localStorage.removeItem(localKey); } catch { /* ignore */ }
        setLayouts(defaultLayouts);
        setGeneratedBlocks([]);
        setSyncState('default');
        window.setTimeout(() => { hydratingRef.current = false; }, 120);
        return;
      }
    } catch {
      // Fall back to local cache / built-in adaptive default
    }
    try {
      const cached = localStorage.getItem(localKey);
      if (cached) {
        const parsed = JSON.parse(cached) as ResponsiveLayouts<ViewportTier>;
        setLayouts({ ...defaultLayouts, ...parsed });
        setSyncState('synced');
      } else {
        setLayouts(defaultLayouts);
        setSyncState('default');
      }
    } catch {
      setLayouts(defaultLayouts);
      setSyncState('default');
    }
    setGeneratedBlocks([]);
    window.setTimeout(() => {
      hydratingRef.current = false;
    }, 120);
  }, [defaultLayouts, localKey, route, scope]);

  useEffect(() => {
    void loadRemoteSurface();
  }, [loadRemoteSurface, syncTick]);

  useEffect(() => {
    return () => {
      if (saveTimerRef.current) window.clearTimeout(saveTimerRef.current);
    };
  }, []);

  const persistLayouts = useCallback(
    (nextLayouts: ResponsiveLayouts<ViewportTier>) => {
      if (isSyncWriteLocked()) return;
      try {
        localStorage.setItem(localKey, JSON.stringify(nextLayouts));
      } catch {
        // Ignore storage quota errors
      }
      if (saveTimerRef.current) window.clearTimeout(saveTimerRef.current);
      setSyncState('saving');
      saveTimerRef.current = window.setTimeout(() => {
        if (isSyncWriteLocked()) {
          setSyncState('default');
          return;
        }
        void (async () => {
          try {
            const res = await fetch(`/api/v3/ui/surfaces/${encodeURIComponent(route)}`, {
              method: 'PUT',
              credentials: 'same-origin',
              headers: { 'Content-Type': 'application/json' },
              body: JSON.stringify({
                scope,
                surface: {
                  schema_version: 'statera.adaptive.v1',
                  layouts: nextLayouts,
                  blocks: generatedBlocks,
                },
              }),
            });
            setSyncState(res.ok ? 'synced' : 'default');
            if (!res.ok && res.status >= 500) void verifyConnectionOrLock();
          } catch {
            setSyncState('default');
            void verifyConnectionOrLock();
          }
        })();
      }, 450);
    },
    [generatedBlocks, localKey, route, scope]
  );

  const handleLayoutChange = (_current: Layout, allLayouts: ResponsiveLayouts<string>) => {
    const typed = allLayouts as ResponsiveLayouts<ViewportTier>;
    setLayouts(typed);
    if (!hydratingRef.current) {
      persistLayouts(typed);
    }
  };

  const resetLayout = async () => {
    if (isSyncWriteLocked()) {
      onNotify?.('Cannot reset synced layout while server is unreachable (Read-Only Safe Mode).', true);
      return;
    }
    hydratingRef.current = true;
    localStorage.removeItem(localKey);
    setLayouts(defaultLayouts);
    setGeneratedBlocks([]);
    setSyncState('default');
    try {
      const res = await fetch(`/api/v3/ui/surfaces/${encodeURIComponent(route)}?scope=${scope}`, {
        method: 'DELETE',
        credentials: 'same-origin',
      });
      if (!res.ok) throw new Error(`Reset failed (${res.status})`);
      onNotify?.('Layout snapped back to adaptive default and synced');
    } catch (err) {
      onNotify?.(err instanceof Error ? err.message : 'Layout reset failed to sync', true);
    } finally {
      window.setTimeout(() => {
        hydratingRef.current = false;
      }, 120);
    }
  };

  const allTiles = useMemo<BentoTileSpec[]>(() => {
    const extras: BentoTileSpec[] = generatedBlocks.map((b) => ({
      id: `ai-${b.id}`,
      title: b.title,
      badge: 'AI Surface',
      minW: b.min_cols ?? 4,
      minH: b.h ?? 4,
      render: () => renderGeneratedBlock(b),
    }));
    return [...tiles, ...extras];
  }, [generatedBlocks, tiles]);

  const mergedLayouts = useMemo<ResponsiveLayouts<ViewportTier>>(() => {
    const out: ResponsiveLayouts<ViewportTier> = { ...defaultLayouts, ...layouts };
    const tiers: ViewportTier[] = ['superwide', 'ultrawide', 'wide', 'lg', 'md', 'sm'];
    for (const tier of tiers) {
      const cols = ADAPTIVE_COLS[tier];
      const existing = [...(out[tier] ?? defaultLayouts[tier] ?? [])];
      for (const tile of allTiles) {
        if (!existing.some((item) => item.i === tile.id)) {
          const w = Math.min(cols, Math.max(tile.minW ?? 4, Math.floor(cols / 2)));
          existing.push({ i: tile.id, x: 0, y: 999, w, h: tile.minH ?? 5, minW: 3, minH: 3 });
        }
      }
      out[tier] = existing;
    }
    return out;
  }, [allTiles, defaultLayouts, layouts]);

  const nudgeTile = (tileId: string, delta: -1 | 1) => {
    if (effectiveLocked) return;
    const cur = [...(mergedLayouts[activeTier] ?? [])].sort((a, b) => (a.y - b.y) || (a.x - b.x));
    const idx = cur.findIndex((it) => it.i === tileId);
    const target = idx + delta;
    if (idx < 0 || target < 0 || target >= cur.length) return;
    const a = cur[idx];
    const b = cur[target];
    const nextTier = cur.map((it) => {
      if (it.i === a.i) return { ...it, x: b.x, y: b.y };
      if (it.i === b.i) return { ...it, x: a.x, y: a.y };
      return it;
    });
    const nextAll: ResponsiveLayouts<ViewportTier> = { ...mergedLayouts, [activeTier]: nextTier };
    setLayouts(nextAll);
    persistLayouts(nextAll);
  };

  return (
    <div style={{ display: 'flex', flexDirection: 'column', gap: 12 }}>
      <div className="bento-toolbar" data-testid="adaptive-bento-toolbar">
        <div className="bento-toolbar-group">
          <span className="badge badge-info" title="Live screen geometry & auto-snap column count">
            <Monitor size={12} />
            {viewport.width}×{viewport.height} · {viewport.aspectLabel} · {activeCols} cols
          </span>
          <span style={{ color: 'var(--ink-muted)' }}>
            {reorganiseMode
              ? 'Rearrange Mode ON — drag any card handle or tap arrows to snap-reorder & sync'
              : 'Drag any header grip to snap modules around each other · resize bottom-right corner'}
          </span>
        </div>
        <div className="bento-toolbar-group">
          {canSaveCompanyLayout && (
            <div className="seg-toggle" title="Sync layout for yourself across computers or for the whole team">
              <button
                type="button"
                className={`seg-btn ${scope === 'user' ? 'active' : ''}`}
                onClick={() => setScope('user')}
              >
                My Devices
              </button>
              <button
                type="button"
                className={`seg-btn ${scope === 'company' ? 'active' : ''}`}
                onClick={() => setScope('company')}
              >
                <Users size={11} style={{ marginRight: 4, verticalAlign: '-1px' }} />
                Team
              </button>
            </div>
          )}
          <span className={`badge ${syncState === 'synced' ? 'badge-ok' : syncState === 'saving' ? 'badge-warn' : ''}`}>
            {syncState === 'synced' ? 'Synced across computers' : syncState === 'saving' ? 'Syncing…' : 'Auto-Snap'}
          </span>
          <button
            type="button"
            className="btn btn-sm"
            disabled={syncLocked}
            onClick={() => setLocked((v) => !v)}
            title={effectiveLocked ? 'Unlock drag & resize' : 'Lock tile positions'}
          >
            {effectiveLocked ? <Lock size={12} /> : <Unlock size={12} />}
            {syncLocked ? 'Sync Locked' : locked ? 'Locked' : 'Free Snap'}
          </button>
          <button type="button" className="btn btn-sm" disabled={syncLocked} onClick={() => void resetLayout()}>
            <RotateCcw size={12} />
            Reset
          </button>
        </div>
      </div>

      <div ref={containerRef} className="bento-grid-wrap">
        {mounted && (
          <ResponsiveGridLayout
            width={safeWidth}
            breakpoints={ADAPTIVE_BREAKPOINTS}
            cols={ADAPTIVE_COLS}
            layouts={mergedLayouts}
            rowHeight={42}
            margin={[14, 14]}
            containerPadding={[0, 0]}
            compactor={verticalCompactor}
            dragConfig={{
              enabled: !effectiveLocked,
              bounded: false,
              handle: '.bento-drag-handle',
              threshold: 4,
            }}
            resizeConfig={{
              enabled: !effectiveLocked,
              handles: ['se'],
            }}
            onLayoutChange={handleLayoutChange}
          >
            {allTiles.map((tile) => (
              <div key={tile.id} className={`bento-tile ${effectiveLocked ? '' : 'editable'} ${reorganiseMode ? 'reorganising' : ''}`} data-bento-tile={tile.id}>
                <div className="bento-tile-bar">
                  <div className="bento-drag-handle" title="Drag to rearrange and auto-snap">
                    {!effectiveLocked && <GripVertical size={13} />}
                    <span style={{ overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }}>
                      {tile.title}
                    </span>
                  </div>
                  <div style={{ display: 'flex', alignItems: 'center', gap: 4 }}>
                    {reorganiseMode && !effectiveLocked && (
                      <>
                        <button type="button" className="btn btn-sm btn-icon" onClick={() => nudgeTile(tile.id, -1)} aria-label={`Move ${tile.title} up`}><ArrowUp size={11} /></button>
                        <button type="button" className="btn btn-sm btn-icon" onClick={() => nudgeTile(tile.id, 1)} aria-label={`Move ${tile.title} down`}><ArrowDown size={11} /></button>
                      </>
                    )}
                    {tile.badge && <span className="badge">{tile.badge}</span>}
                  </div>
                </div>
                <div className="bento-tile-body">{tile.render()}</div>
              </div>
            ))}
          </ResponsiveGridLayout>
        )}
      </div>
    </div>
  );
}
