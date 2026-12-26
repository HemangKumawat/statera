import { useEffect, useMemo, useRef, useState } from 'react';
import { createPortal } from 'react-dom';
import { Pin, PinOff, Plus, RotateCcw, X } from 'lucide-react';
import type { AppRoute, BootstrapPayload } from '../types';
import { type LocaleCode, localeDir } from '../i18n';
import type { NavItemSpec } from '../routes';
import { hashStorageTag } from '../views/inbox/inboxDrafts';
import { useEscapeKey } from '../hooks/useEscapeKey';

interface Props {
  companyId: number;
  userEmail: string;
  data: BootstrapPayload | null;
  route: AppRoute;
  locale: LocaleCode;
  allowedRoutes?: string[];
  navGroups: Array<{ label: string; items: NavItemSpec[] }>;
  onNavigate: (route: AppRoute) => void;
}

const DEFAULT_PRIORITY: readonly AppRoute[] = [
  'overview',
  'inbox',
  'pos',
  'banquet',
  'accounting',
  'documents',
  'projects',
  'ngo',
  'science',
  'contacts',
  'pipeline',
];

function loadPinned(storageKey: string): AppRoute[] | null {
  try {
    const raw = localStorage.getItem(storageKey);
    if (!raw) return null;
    const parsed = JSON.parse(raw);
    if (!Array.isArray(parsed)) return null;
    return parsed.filter((x): x is AppRoute => typeof x === 'string');
  } catch {
    return null;
  }
}

function savePinned(storageKey: string, routes: AppRoute[]): void {
  try {
    localStorage.setItem(storageKey, JSON.stringify(routes));
  } catch {
    // Restricted storage environment
  }
}

export function QuickToolsBar({
  companyId,
  userEmail,
  data,
  route,
  locale,
  allowedRoutes,
  navGroups,
  onNavigate,
}: Props) {
  const storageKey = `statera_quick_tools_v1:${companyId}:${hashStorageTag(userEmail)}`;
  const [customPins, setCustomPins] = useState<AppRoute[] | null>(() => loadPinned(storageKey));
  const [pickerOpen, setPickerOpen] = useState(false);
  const [pickerPos, setPickerPos] = useState<{ top: number; insetInlineEnd: number }>({ top: 96, insetInlineEnd: 16 });
  const btnRef = useRef<HTMLButtonElement>(null);
  const sheetRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    setCustomPins(loadPinned(storageKey));
    setPickerOpen(false);
  }, [storageKey]);

  useEscapeKey(pickerOpen, () => setPickerOpen(false));

  useEffect(() => {
    if (!pickerOpen) return;
    const isRtl = localeDir(locale) === 'rtl';
    const syncPos = () => {
      const rect = btnRef.current?.getBoundingClientRect();
      if (!rect) return;
      const sheetW = Math.min(300, window.innerWidth - 24);
      const maxEdge = Math.max(12, window.innerWidth - sheetW - 12);
      const endOffset = isRtl ? Math.round(rect.left) : Math.round(window.innerWidth - rect.right);
      setPickerPos({
        top: Math.round(rect.bottom + 6),
        insetInlineEnd: Math.min(maxEdge, Math.max(12, endOffset)),
      });
    };
    syncPos();
    const rafId = window.requestAnimationFrame(syncPos);
    const onDown = (e: MouseEvent) => {
      const target = e.target as Node;
      if (!btnRef.current?.contains(target) && !sheetRef.current?.contains(target)) {
        setPickerOpen(false);
      }
    };
    window.addEventListener('resize', syncPos);
    window.addEventListener('scroll', syncPos, true);
    window.addEventListener('mousedown', onDown);
    return () => {
      window.cancelAnimationFrame(rafId);
      window.removeEventListener('resize', syncPos);
      window.removeEventListener('scroll', syncPos, true);
      window.removeEventListener('mousedown', onDown);
    };
  }, [pickerOpen, locale]);

  const effectiveAllowed = allowedRoutes ?? data?.modules?.allowed_routes;

  const availableItems = useMemo(() => {
    const seen = new Set<AppRoute>();
    const list: NavItemSpec[] = [];
    for (const g of navGroups) {
      for (const item of g.items) {
        if (seen.has(item.route)) continue;
        if (effectiveAllowed && !effectiveAllowed.includes(item.route)) continue;
        seen.add(item.route);
        list.push(item);
      }
    }
    return list;
  }, [navGroups, effectiveAllowed]);

  const itemMap = useMemo(() => new Map(availableItems.map((it) => [it.route, it])), [availableItems]);

  const defaultPins = useMemo(() => {
    const picked: AppRoute[] = [];
    for (const r of DEFAULT_PRIORITY) {
      if (itemMap.has(r) && picked.length < 5) picked.push(r);
    }
    for (const it of availableItems) {
      if (!picked.includes(it.route) && picked.length < 4) picked.push(it.route);
    }
    return picked;
  }, [availableItems, itemMap]);

  const activePins = useMemo(() => {
    const base = customPins ?? defaultPins;
    return base.filter((r, i) => base.indexOf(r) === i && itemMap.has(r));
  }, [customPins, defaultPins, itemMap]);

  if (!data || availableItems.length === 0) return null;

  const updatePins = (next: AppRoute[]) => {
    const clean = next.filter((r, i) => next.indexOf(r) === i && itemMap.has(r));
    setCustomPins(clean);
    savePinned(storageKey, clean);
  };

  const togglePin = (target: AppRoute) => {
    const base = customPins ?? activePins;
    if (base.includes(target)) {
      updatePins(base.filter((r) => r !== target));
    } else {
      updatePins([...base, target]);
    }
  };

  const resetDefaults = () => {
    try { localStorage.removeItem(storageKey); } catch { /* restricted storage */ }
    setCustomPins(null);
  };

  const currentUnpinned = itemMap.has(route) && !activePins.includes(route);

  return (
    <div className="quick-tools-bar" role="region" aria-label="Quick tools" data-testid="quick-tools-bar">
      <div className="quick-tools-scroll">
        {activePins.map((r) => {
          const spec = itemMap.get(r);
          if (!spec) return null;
          const active = route === r;
          return (
            <button
              key={r}
              type="button"
              aria-current={active ? 'page' : undefined}
              className={`quick-tool-chip ${active ? 'active' : ''}`}
              onClick={() => onNavigate(r)}
            >
              <spec.Icon size={13} />
              <span>{spec.label}</span>
            </button>
          );
        })}
        {currentUnpinned && (
          <button
            type="button"
            className="quick-tool-chip quick-tool-pin-now"
            onClick={() => togglePin(route)}
            title={`Pin ${itemMap.get(route)?.label ?? route} to quick tools`}
          >
            <Pin size={12} />
            <span>Pin {itemMap.get(route)?.label}</span>
          </button>
        )}
      </div>

      <button
        ref={btnRef}
        type="button"
        className={`quick-tool-chip ${pickerOpen ? 'active' : ''}`}
        aria-label="Pin or unpin quick tools"
        aria-expanded={pickerOpen}
        aria-haspopup="dialog"
        data-testid="quick-tools-customize-btn"
        onClick={() => setPickerOpen((v) => !v)}
      >
        <Plus size={12} />
        <span>Pin</span>
      </button>

      {pickerOpen && createPortal(
        <div
          ref={sheetRef}
          className="prefs-popover organic-popover"
          style={{ top: pickerPos.top, insetInlineEnd: pickerPos.insetInlineEnd, width: 'min(300px, calc(100vw - 24px))' }}
          role="dialog"
          aria-modal="false"
          aria-label="Customize quick tools"
          data-testid="quick-tools-popover"
        >
          <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', paddingBottom: 8, borderBottom: '1px solid var(--border)' }}>
            <strong style={{ fontSize: 12.5 }}>Quick Tools Ribbon</strong>
            <div style={{ display: 'flex', gap: 4 }}>
              <button type="button" className="btn btn-sm" onClick={resetDefaults} title="Reset to default pins">
                <RotateCcw size={11} /> Reset
              </button>
              <button type="button" className="btn btn-icon" style={{ minWidth: 28, minHeight: 28 }} onClick={() => setPickerOpen(false)} aria-label="Close quick tools picker">
                <X size={13} />
              </button>
            </div>
          </div>
          <div style={{ display: 'flex', flexDirection: 'column', gap: 4, maxHeight: 300, overflowY: 'auto', paddingTop: 6 }}>
            {availableItems.map((it) => {
              const isPinned = activePins.includes(it.route);
              return (
                <button
                  key={it.route}
                  type="button"
                  aria-pressed={isPinned}
                  className={`nav-item ${isPinned ? 'active' : ''}`}
                  style={{ minHeight: 32, padding: '5px 8px', fontSize: 12.5 }}
                  onClick={() => togglePin(it.route)}
                >
                  <it.Icon size={14} />
                  <span style={{ flex: 1, overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }}>{it.label}</span>
                  {isPinned ? <PinOff size={12} /> : <Pin size={12} style={{ opacity: 0.55 }} />}
                </button>
              );
            })}
          </div>
        </div>,
        document.body
      )}
    </div>
  );
}
