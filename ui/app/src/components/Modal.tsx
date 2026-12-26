import { type ReactNode, useEffect, useRef } from 'react';
import { createPortal } from 'react-dom';
import { X } from 'lucide-react';
import { useEscapeKey } from '../hooks/useEscapeKey';

const FOCUSABLE_SEL = 'a[href], button:not([disabled]), input:not([disabled]), select:not([disabled]), textarea:not([disabled]), [tabindex]:not([tabindex="-1"])';

interface ModalProps {
  open: boolean;
  title: ReactNode;
  subtitle?: string;
  ariaLabel: string;
  maxWidth?: number;
  testId?: string;
  disableEscape?: boolean;
  onClose: () => void;
  headerActions?: ReactNode;
  children: ReactNode;
}

export function Modal({
  open,
  title,
  subtitle,
  ariaLabel,
  maxWidth = 600,
  testId,
  disableEscape = false,
  onClose,
  headerActions,
  children,
}: ModalProps) {
  useEscapeKey(open && !disableEscape, onClose);
  const cardRef = useRef<HTMLDivElement | null>(null);

  useEffect(() => {
    if (!open) return;
    const prev = document.activeElement instanceof HTMLElement ? document.activeElement : null;
    cardRef.current?.focus({ preventScroll: true });
    const onTab = (e: KeyboardEvent) => {
      if (e.key !== 'Tab' || !cardRef.current) return;
      const nodes = Array.from(cardRef.current.querySelectorAll<HTMLElement>(FOCUSABLE_SEL))
        .filter((el) => el.offsetParent !== null);
      if (nodes.length === 0) return;
      const first = nodes[0];
      const last = nodes[nodes.length - 1];
      if (e.shiftKey && (document.activeElement === first || document.activeElement === cardRef.current)) {
        e.preventDefault();
        last.focus();
      } else if (!e.shiftKey && document.activeElement === last) {
        e.preventDefault();
        first.focus();
      }
    };
    window.addEventListener('keydown', onTab);
    return () => {
      window.removeEventListener('keydown', onTab);
      prev?.focus({ preventScroll: true });
    };
  }, [open]);

  if (!open) return null;

  return createPortal(
    <div className="modal-backdrop" role="dialog" aria-modal="true" aria-label={ariaLabel}>
      <button type="button" className="modal-scrim" aria-label="Close dialog" onClick={onClose} tabIndex={-1} />
      <div
        ref={cardRef}
        tabIndex={-1}
        className="modal-card organic-sheet"
        style={{ maxWidth, width: '96vw', maxHeight: '92dvh', display: 'flex', flexDirection: 'column', outline: 'none' }}
        data-testid={testId}
      >
        <div className="card-head" style={{ flexWrap: 'wrap' }}>
          <div style={{ minWidth: 0 }}>
            <h3 className="card-title" style={{ margin: 0 }}>{title}</h3>
            {subtitle && (
              <div style={{ fontSize: 12, color: 'var(--ink-muted)', marginTop: 2 }}>{subtitle}</div>
            )}
          </div>
          <div style={{ display: 'flex', alignItems: 'center', gap: 6 }}>
            {headerActions}
            <button type="button" className="btn btn-icon" onClick={onClose} aria-label="Close dialog">
              <X size={16} />
            </button>
          </div>
        </div>
        <div style={{ overflowY: 'auto', flex: 1 }}>{children}</div>
      </div>
    </div>,
    document.body,
  );
}
