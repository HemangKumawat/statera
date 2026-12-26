import { type ReactNode, useCallback, useEffect, useRef, useState, useSyncExternalStore } from 'react';
import { ArrowDown, ArrowUp, GripVertical, RotateCcw } from 'lucide-react';
import { getJson, putJson } from '../api';
import { getUiStorageScope, subscribeUiStorageScope } from '../views/inbox/inboxDrafts';
import { isSyncWriteLocked } from '../sync/syncGuard';

export interface ReorderableBox {
  id: string;
  title: string;
  badge?: string;
  span?: 'full' | 'half';
  render: () => ReactNode;
}

interface Props {
  scopeKey: string;
  boxes: ReorderableBox[];
  reorganiseMode?: boolean;
  onNotify?: (msg: string, isError?: boolean) => void;
}

export function ReorderableSectionGrid({ scopeKey, boxes, reorganiseMode = false, onNotify }: Props) {
  const defaultOrder = boxes.map((b) => b.id);
  const uiScope = useSyncExternalStore(subscribeUiStorageScope, getUiStorageScope, getUiStorageScope);
  const storageKey = `statera_card_order:${uiScope}:${scopeKey}`;
  const [syncRev, setSyncRev] = useState(0);
  const readLocalOrder = useCallback((key: string, fallback: string[]) => {
    try {
      const raw = localStorage.getItem(key);
      if (raw) {
        const parsed = JSON.parse(raw) as string[];
        if (Array.isArray(parsed) && parsed.length > 0) return parsed;
      }
    } catch {
      // ignore
    }
    return fallback;
  }, []);
  const [order, setOrder] = useState<string[]>(() => readLocalOrder(storageKey, defaultOrder));
  const [dragId, setDragId] = useState<string | null>(null);
  const [overId, setOverId] = useState<string | null>(null);
  const saveRef = useRef<number | null>(null);
  const defaultOrderRef = useRef<string[]>(defaultOrder);
  defaultOrderRef.current = defaultOrder;

  useEffect(() => {
    if (saveRef.current) {
      window.clearTimeout(saveRef.current);
      saveRef.current = null;
    }
    setOrder(readLocalOrder(storageKey, defaultOrderRef.current));
    return () => {
      if (saveRef.current) {
        window.clearTimeout(saveRef.current);
        saveRef.current = null;
      }
    };
  }, [storageKey, readLocalOrder]);

  useEffect(() => {
    const onTopic = (ev: Event) => {
      const topic = (ev as CustomEvent<string>).detail;
      if (topic === 'ui_surface' || topic === 'reconnect') setSyncRev((n) => n + 1);
    };
    window.addEventListener('statera:live-topic', onTopic);
    return () => window.removeEventListener('statera:live-topic', onTopic);
  }, []);

  useEffect(() => {
    const ac = new AbortController();
    getJson<{ surface?: { surface?: { order?: string[] } } | null }>(
      `/api/v3/ui/surfaces/cards_${encodeURIComponent(scopeKey)}`,
      { signal: ac.signal }
    )
      .then((res) => {
        const ord = res.surface?.surface?.order;
        if (!ac.signal.aborted && Array.isArray(ord) && ord.length > 0) {
          setOrder(ord);
        }
      })
      .catch((err) => {
        if (!ac.signal.aborted && err instanceof Error && err.name !== 'AbortError') {
          onNotify?.(`Could not load saved section order: ${err.message}`, true);
        }
      });
    return () => { ac.abort(); };
  }, [scopeKey, syncRev, uiScope, onNotify]);

  const persistOrder = useCallback(
    (next: string[]) => {
      if (isSyncWriteLocked()) return;
      try {
        localStorage.setItem(storageKey, JSON.stringify(next));
      } catch {
        // ignore
      }
      if (saveRef.current) window.clearTimeout(saveRef.current);
      saveRef.current = window.setTimeout(() => {
        putJson(`/api/v3/ui/surfaces/cards_${encodeURIComponent(scopeKey)}`, {
          scope: 'user',
          surface: { order: next },
        }).catch((err) => {
          onNotify?.(`Could not save section order: ${err instanceof Error ? err.message : String(err)}`, true);
        });
      }, 400);
    },
    [scopeKey, storageKey, onNotify]
  );

  // Merge saved order with any newly added boxes
  const mergedOrder = [
    ...order.filter((id) => defaultOrder.includes(id)),
    ...defaultOrder.filter((id) => !order.includes(id)),
  ];

  const moveBox = (fromId: string, toId: string) => {
    if (isSyncWriteLocked() || fromId === toId) return;
    const next = [...mergedOrder];
    const fi = next.indexOf(fromId);
    const ti = next.indexOf(toId);
    if (fi < 0 || ti < 0) return;
    const [item] = next.splice(fi, 1);
    next.splice(ti, 0, item);
    setOrder(next);
    persistOrder(next);
  };

  const nudge = (id: string, delta: -1 | 1) => {
    if (isSyncWriteLocked()) return;
    const next = [...mergedOrder];
    const i = next.indexOf(id);
    const target = i + delta;
    if (i < 0 || target < 0 || target >= next.length) return;
    [next[i], next[target]] = [next[target], next[i]];
    setOrder(next);
    persistOrder(next);
  };

  const boxMap = new Map(boxes.map((b) => [b.id, b]));

  return (
    <div className="reorderable-wrap" data-reorganise={reorganiseMode ? 'true' : undefined}>
      {reorganiseMode && (
        <div className="reorderable-banner">
          <span>Drag any card handle or use arrows to snap-reorder boxes: synced across devices.</span>
          <button
            type="button"
            className="btn btn-sm"
            onClick={() => {
              setOrder(defaultOrder);
              persistOrder(defaultOrder);
            }}
          >
            <RotateCcw size={12} /> Reset Order
          </button>
        </div>
      )}
      <div className="reorderable-grid">
        {mergedOrder.map((id, idx) => {
          const box = boxMap.get(id);
          if (!box) return null;
          const isOver = overId === id && dragId !== null && dragId !== id;
          return (
            <section
              key={box.id}
              data-card-id={box.id}
              draggable={reorganiseMode}
              onDragStart={() => setDragId(box.id)}
              onDragOver={(e) => {
                if (!reorganiseMode) return;
                e.preventDefault();
                setOverId(box.id);
              }}
              onDrop={(e) => {
                if (!reorganiseMode || !dragId) return;
                e.preventDefault();
                moveBox(dragId, box.id);
                setDragId(null);
                setOverId(null);
              }}
              onDragEnd={() => {
                setDragId(null);
                setOverId(null);
              }}
              className={`card card-pad reorderable-box ${box.span === 'half' ? 'span-half' : 'span-full'} ${isOver ? 'drop-target' : ''}`}
            >
              <div className="reorderable-box-head">
                <div style={{ display: 'flex', alignItems: 'center', gap: 8, minWidth: 0 }}>
                  <span
                    className={`reorder-handle ${reorganiseMode ? 'active' : ''}`}
                    title="Drag card to reorder"
                  >
                    <GripVertical size={14} />
                  </span>
                  <h3 className="card-title" style={{ margin: 0 }}>{box.title}</h3>
                  {box.badge && <span className="pill">{box.badge}</span>}
                </div>
                {reorganiseMode && (
                  <div style={{ display: 'flex', gap: 4 }}>
                    <button
                      type="button"
                      className="btn btn-sm btn-icon"
                      disabled={idx === 0}
                      onClick={() => nudge(box.id, -1)}
                      aria-label={`Move ${box.title} up`}
                    >
                      <ArrowUp size={12} />
                    </button>
                    <button
                      type="button"
                      className="btn btn-sm btn-icon"
                      disabled={idx === mergedOrder.length - 1}
                      onClick={() => nudge(box.id, 1)}
                      aria-label={`Move ${box.title} down`}
                    >
                      <ArrowDown size={12} />
                    </button>
                  </div>
                )}
              </div>
              <div style={{ marginTop: 12 }}>{box.render()}</div>
            </section>
          );
        })}
      </div>
    </div>
  );
}
