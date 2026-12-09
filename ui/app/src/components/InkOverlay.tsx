import { useCallback, useEffect, useRef, useState } from 'react';
import { Eraser, Highlighter, PenTool, RotateCcw, Save, Trash2, X } from 'lucide-react';
import { type LocaleCode, t } from '../i18n';

export interface InkPoint {
  x: number;
  y: number;
}

export interface InkStroke {
  tool: 'pen' | 'highlighter' | 'eraser';
  color: string;
  width: number;
  points: InkPoint[];
}

interface InkOverlayProps {
  scopeKey: string;
  open: boolean;
  locale: LocaleCode;
  onClose: () => void;
  onSaved?: (count: number) => void;
}

export function InkOverlay({ scopeKey, open, locale, onClose, onSaved }: InkOverlayProps) {
  const canvasRef = useRef<HTMLCanvasElement | null>(null);
  const [tool, setTool] = useState<'pen' | 'highlighter' | 'eraser'>('pen');
  const [strokes, setStrokes] = useState<InkStroke[]>([]);
  const [drawing, setDrawing] = useState(false);
  const [saving, setSaving] = useState(false);
  const [statusMsg, setStatusMsg] = useState('');

  const redraw = useCallback((list: InkStroke[]) => {
    const canvas = canvasRef.current;
    if (!canvas) return;
    const ctx = canvas.getContext('2d');
    if (!ctx) return;
    ctx.clearRect(0, 0, canvas.width, canvas.height);
    for (const s of list) {
      if (s.points.length === 0) continue;
      ctx.save();
      ctx.lineCap = 'round';
      ctx.lineJoin = 'round';
      ctx.lineWidth = s.width;
      if (s.tool === 'eraser') {
        ctx.globalCompositeOperation = 'destination-out';
        ctx.strokeStyle = 'rgba(0,0,0,1)';
      } else {
        ctx.globalCompositeOperation = 'source-over';
        ctx.strokeStyle = s.color;
      }
      ctx.beginPath();
      ctx.moveTo(s.points[0].x, s.points[0].y);
      for (let i = 1; i < s.points.length; i++) {
        ctx.lineTo(s.points[i].x, s.points[i].y);
      }
      if (s.points.length === 1) {
        ctx.lineTo(s.points[0].x + 0.5, s.points[0].y + 0.5);
      }
      ctx.stroke();
      ctx.restore();
    }
  }, []);

  useEffect(() => {
    if (!open) return;
    let active = true;
    const encoded = encodeURIComponent(scopeKey);
    fetch(`/api/v3/ink/${encoded}`, { credentials: 'same-origin' })
      .then((r) => (r.ok ? r.json() : null))
      .then((data: { annotation?: { strokes_json?: string } } | null) => {
        if (!active) return;
        const raw = data?.annotation?.strokes_json ?? '[]';
        try {
          const parsed = JSON.parse(raw) as InkStroke[];
          setStrokes(Array.isArray(parsed) ? parsed : []);
        } catch {
          setStrokes([]);
        }
      })
      .catch(() => {
        if (active) setStrokes([]);
      });
    return () => {
      active = false;
    };
  }, [open, scopeKey]);

  useEffect(() => {
    if (!open) return;
    const canvas = canvasRef.current;
    if (!canvas) return;
    canvas.width = Math.max(window.innerWidth, 640);
    canvas.height = Math.max(window.innerHeight, 480);
    redraw(strokes);
  }, [open, strokes, redraw]);

  const persistStrokes = useCallback(
    async (next: InkStroke[]) => {
      setSaving(true);
      try {
        const res = await fetch(`/api/v3/ink/${encodeURIComponent(scopeKey)}`, {
          method: 'POST',
          credentials: 'same-origin',
          headers: { 'Content-Type': 'application/json' },
          body: JSON.stringify({ strokes_json: JSON.stringify(next) }),
        });
        if (res.ok) {
          setStatusMsg(t(locale, 'ink.saved', { count: next.length }));
          onSaved?.(next.length);
        }
      } finally {
        setSaving(false);
      }
    },
    [scopeKey, locale, onSaved]
  );

  const getPos = (e: React.PointerEvent<HTMLCanvasElement>): InkPoint => {
    const rect = e.currentTarget.getBoundingClientRect();
    return {
      x: Math.round((e.clientX - rect.left) * 10) / 10,
      y: Math.round((e.clientY - rect.top) * 10) / 10,
    };
  };

  const handlePointerDown = (e: React.PointerEvent<HTMLCanvasElement>) => {
    e.currentTarget.setPointerCapture(e.pointerId);
    const pt = getPos(e);
    const color =
      tool === 'highlighter' ? 'rgba(250, 204, 21, 0.42)' : tool === 'eraser' ? '#000000' : '#1d4ed8';
    const width = tool === 'highlighter' ? 18 : tool === 'eraser' ? 22 : 3;
    setDrawing(true);
    setStrokes((prev) => [...prev, { tool, color, width, points: [pt] }]);
  };

  const handlePointerMove = (e: React.PointerEvent<HTMLCanvasElement>) => {
    if (!drawing) return;
    const pt = getPos(e);
    setStrokes((prev) => {
      if (prev.length === 0) return prev;
      const copy = prev.slice();
      const last = copy[copy.length - 1];
      copy[copy.length - 1] = { ...last, points: [...last.points, pt] };
      return copy;
    });
  };

  const handlePointerUp = () => {
    if (!drawing) return;
    setDrawing(false);
    void persistStrokes(strokes);
  };

  if (!open) return null;

  return (
    <div
      data-ink-fold={scopeKey}
      role="region"
      aria-label="Ink annotation canvas"
      style={{
        position: 'fixed',
        inset: 0,
        zIndex: 90,
        pointerEvents: 'auto',
        background: 'rgba(15, 23, 42, 0.04)',
      }}
    >
      <div
        style={{
          position: 'fixed',
          top: 14,
          left: '50%',
          transform: 'translateX(-50%)',
          zIndex: 95,
          display: 'flex',
          alignItems: 'center',
          gap: 6,
          padding: '6px 10px',
          borderRadius: 999,
          background: 'var(--surface-raised, #fff)',
          border: '1px solid var(--border, #cbd5e1)',
          boxShadow: '0 8px 24px rgba(0,0,0,0.14)',
        }}
      >
        <button type="button" className={`seg-btn ${tool === 'pen' ? 'active' : ''}`} onClick={() => setTool('pen')} aria-label={t(locale, 'ink.pen')}>
          <PenTool size={14} /> {t(locale, 'ink.pen')}
        </button>
        <button type="button" className={`seg-btn ${tool === 'highlighter' ? 'active' : ''}`} onClick={() => setTool('highlighter')} aria-label={t(locale, 'ink.highlighter')}>
          <Highlighter size={14} /> {t(locale, 'ink.highlighter')}
        </button>
        <button type="button" className={`seg-btn ${tool === 'eraser' ? 'active' : ''}`} onClick={() => setTool('eraser')} aria-label={t(locale, 'ink.eraser')}>
          <Eraser size={14} /> {t(locale, 'ink.eraser')}
        </button>
        <button
          type="button"
          className="btn btn-icon"
          onClick={() => {
            const next = strokes.slice(0, -1);
            setStrokes(next);
            void persistStrokes(next);
          }}
          aria-label={t(locale, 'ink.undo')}
        >
          <RotateCcw size={14} />
        </button>
        <button
          type="button"
          className="btn btn-icon"
          onClick={() => {
            setStrokes([]);
            void persistStrokes([]);
          }}
          aria-label={t(locale, 'ink.clear')}
        >
          <Trash2 size={14} />
        </button>
        <button
          type="button"
          className="btn btn-primary"
          disabled={saving}
          onClick={() => void persistStrokes(strokes)}
          aria-label={t(locale, 'ink.save')}
        >
          <Save size={14} /> {t(locale, 'ink.save')}
        </button>
        {statusMsg && (
          <span className="mono" style={{ fontSize: 11, color: 'var(--ink-muted)' }} data-testid="ink-status">
            {statusMsg}
          </span>
        )}
        <button type="button" className="btn btn-icon" onClick={onClose} aria-label={t(locale, 'ink.close')}>
          <X size={14} />
        </button>
      </div>
      <canvas
        ref={canvasRef}
        data-testid="ink-canvas"
        onPointerDown={handlePointerDown}
        onPointerMove={handlePointerMove}
        onPointerUp={handlePointerUp}
        style={{ width: '100%', height: '100%', cursor: 'crosshair', touchAction: 'none' }}
      />
    </div>
  );
}
