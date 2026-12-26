import { useEffect, useRef } from 'react';
import { Keyboard } from 'lucide-react';
import type { AppRoute } from '../types';
import { Modal } from './Modal';

const CHORD_ROUTES: Record<string, AppRoute> = {
  o: 'overview',
  i: 'inbox',
  a: 'accounting',
  b: 'banquet',
  d: 'documents',
  p: 'pos',
  c: 'contacts',
  t: 'trust',
};

function isEditableTarget(el: EventTarget | null): boolean {
  if (!(el instanceof HTMLElement)) return false;
  const tag = el.tagName;
  return tag === 'INPUT' || tag === 'TEXTAREA' || tag === 'SELECT' || el.isContentEditable;
}

export function useWorkspaceShortcuts(opts: {
  enabled: boolean;
  helpOpen?: boolean;
  allowedRoutes?: string[];
  onNavigate: (r: AppRoute) => void;
  onToggleHelp: () => void;
}): void {
  const { enabled, helpOpen = false, allowedRoutes, onNavigate, onToggleHelp } = opts;
  const pendingGRef = useRef<number>(0);

  useEffect(() => {
    if (!enabled) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.metaKey || e.ctrlKey || e.altKey) return;
      if (isEditableTarget(e.target)) return;
      const modalOpen = Boolean(document.querySelector('.modal-backdrop[aria-modal="true"]'));
      if (e.key === '?') {
        if (modalOpen && !helpOpen) return;
        e.preventDefault();
        pendingGRef.current = 0;
        onToggleHelp();
        return;
      }
      if (modalOpen) {
        pendingGRef.current = 0;
        return;
      }
      const lower = e.key.toLowerCase();
      const now = Date.now();
      if (pendingGRef.current > 0 && now - pendingGRef.current < 900) {
        pendingGRef.current = 0;
        const target = CHORD_ROUTES[lower];
        if (target && (!allowedRoutes || allowedRoutes.includes(target))) {
          e.preventDefault();
          onNavigate(target);
        }
        return;
      }
      if (lower === 'g') {
        pendingGRef.current = now;
      }
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [enabled, helpOpen, allowedRoutes, onNavigate, onToggleHelp]);
}

const SHORTCUT_ROWS: Array<{ keys: string[]; label: string }> = [
  { keys: ['⌘', 'K'], label: 'Open Command Palette & global search' },
  { keys: ['⌘', 'J'], label: 'Open Ask & Build Studio (Generative UI)' },
  { keys: ['?'], label: 'Toggle this Keyboard Shortcuts reference' },
  { keys: ['G', 'O'], label: 'Go to Overview Dashboard' },
  { keys: ['G', 'I'], label: 'Go to Unified Inbox' },
  { keys: ['G', 'A'], label: 'Go to Accounting & Tax' },
  { keys: ['G', 'D'], label: 'Go to Documents Vault' },
  { keys: ['G', 'B'], label: 'Go to Banquet & Events' },
  { keys: ['G', 'P'], label: 'Go to POS & Floorplan' },
  { keys: ['G', 'C'], label: 'Go to Contacts' },
  { keys: ['G', 'T'], label: 'Go to Settings, Backups & Audit' },
  { keys: ['Esc'], label: 'Close active dialog or drawer' },
];

export function KeyboardShortcutsModal({ open, onClose }: { open: boolean; onClose: () => void }) {
  return (
    <Modal
      open={open}
      onClose={onClose}
      ariaLabel="Keyboard Shortcuts"
      maxWidth={520}
      testId="keyboard-shortcuts-modal"
      title={
        <span style={{ display: 'inline-flex', alignItems: 'center', gap: 8 }}>
          <Keyboard size={16} style={{ color: 'var(--brand)' }} /> Keyboard Shortcuts
        </span>
      }
      subtitle="Navigate Statera rapidly without touching the mouse (disabled while typing in inputs)"
    >
      <div className="card-pad" style={{ display: 'flex', flexDirection: 'column', gap: 8 }}>
        {SHORTCUT_ROWS.map((row) => (
          <div
            key={row.label}
            style={{
              display: 'flex',
              alignItems: 'center',
              justifyContent: 'space-between',
              gap: 12,
              padding: '7px 10px',
              borderRadius: 'var(--radius-sm)',
              background: 'var(--surface-2)',
              fontSize: 13,
            }}
          >
            <span>{row.label}</span>
            <span style={{ display: 'inline-flex', alignItems: 'center', gap: 4 }}>
              {row.keys.map((k, idx) => (
                <kbd
                  key={`${row.label}-${idx}`}
                  className="mono"
                  style={{
                    padding: '2px 7px',
                    borderRadius: 6,
                    border: '1px solid var(--border)',
                    background: 'var(--surface)',
                    fontSize: 11.5,
                    fontWeight: 700,
                  }}
                >
                  {k}
                </kbd>
              ))}
            </span>
          </div>
        ))}
      </div>
    </Modal>
  );
}
