import { Suspense, lazy, useEffect, useRef, useState } from 'react';
import { createPortal } from 'react-dom';
import { Moon, PenTool, Search, SlidersHorizontal, Sparkles, Sun } from 'lucide-react';
import type { AppRoute, BootstrapPayload, ThemeMode, UxMode } from '../types';
import { type LocaleCode, SUPPORTED_LOCALES, localeDir, t } from '../i18n';
import { useEscapeKey } from '../hooks/useEscapeKey';
import { AmbientLifeline } from './AmbientLifeline';
import { OPEN_STUDIO_EVENT, type OpenStudioDetail, type SavedOpenUiSurface } from '../openui/useOpenUiStudio';

const GenerativeStudioDrawer = lazy(() =>
  import('./GenerativeStudioDrawer').then((m) => ({ default: m.GenerativeStudioDrawer })),
);

interface TopBarControlsProps {
  data: BootstrapPayload | null;
  locale: LocaleCode;
  onLocaleChange: (loc: LocaleCode) => void;
  uxMode: UxMode;
  onUxModeChange: (m: UxMode) => void;
  selectedVenue?: string;
  simplifiedVolunteer?: boolean;
  theme: ThemeMode;
  onToggleTheme: () => void;
  inkOpen: boolean;
  showInk?: boolean;
  onToggleInk: () => void;
  onOpenCommand: () => void;
  syncConnected: boolean;
  syncOpen: boolean;
  onSyncOpen: () => void;
  onSyncClose: () => void;
  onNavigate: (route: AppRoute) => void;
  onRefresh: () => Promise<void>;
  onNotify: (msg: string, isError?: boolean) => void;
}

export function TopBarControls({
  data,
  locale,
  onLocaleChange,
  uxMode,
  onUxModeChange,
  selectedVenue,
  simplifiedVolunteer = false,
  theme,
  onToggleTheme,
  inkOpen,
  showInk = true,
  onToggleInk,
  onOpenCommand,
  syncConnected,
  syncOpen,
  onSyncOpen,
  onSyncClose,
  onNavigate,
  onRefresh,
  onNotify,
}: TopBarControlsProps) {
  const [studioOpen, setStudioOpen] = useState(false);
  const [studioSurface, setStudioSurface] = useState<SavedOpenUiSurface | null>(null);
  const [studioPrompt, setStudioPrompt] = useState<string>('');
  const [prefsOpen, setPrefsOpen] = useState(false);
  const [prefsPos, setPrefsPos] = useState<{ top: number; insetInlineEnd: number }>({ top: 64, insetInlineEnd: 20 });
  const prefsBtnRef = useRef<HTMLButtonElement>(null);
  const prefsSheetRef = useRef<HTMLDivElement>(null);

  const studioRole = data?.session?.role;
  const canStudio = !simplifiedVolunteer && Boolean(
    studioRole === 'owner' || studioRole === 'manager' || studioRole === 'tax_advisor' || studioRole === 'betriebspruefer'
  );
  const canPinStudio = Boolean((studioRole === 'owner' || studioRole === 'manager') && (data?.session?.allowed_venues?.length ?? 0) === 0);

  useEscapeKey(prefsOpen, () => setPrefsOpen(false));

  useEffect(() => {
    if (!prefsOpen) return;
    const isRtl = localeDir(locale) === 'rtl';
    const syncPos = () => {
      const rect = prefsBtnRef.current?.getBoundingClientRect();
      if (!rect) return;
      const sheetW = Math.min(316, window.innerWidth - 24);
      const maxEdge = Math.max(12, window.innerWidth - sheetW - 12);
      const endOffset = isRtl ? Math.round(rect.left) : Math.round(window.innerWidth - rect.right);
      setPrefsPos({
        top: Math.round(rect.bottom + 8),
        insetInlineEnd: Math.min(maxEdge, Math.max(12, endOffset)),
      });
    };
    syncPos();
    const rafId = window.requestAnimationFrame(syncPos);
    const onDown = (e: MouseEvent) => {
      const target = e.target as Node;
      if (!prefsBtnRef.current?.contains(target) && !prefsSheetRef.current?.contains(target)) {
        setPrefsOpen(false);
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
  }, [prefsOpen, locale]);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === 'j') {
        if (!canStudio) return;
        e.preventDefault();
        setStudioSurface(null);
        setStudioPrompt('');
        setPrefsOpen(false);
        setStudioOpen((v) => {
          if (!v) window.dispatchEvent(new CustomEvent('statera:close-cmd'));
          return !v;
        });
      }
    };
    const onOpenSurface = (ev: Event) => {
      if (!canStudio) return;
      const raw = (ev as CustomEvent<OpenStudioDetail | SavedOpenUiSurface | null>).detail;
      const surf = raw && 'surface' in raw ? (raw.surface ?? null) : (raw as SavedOpenUiSurface | null);
      const prm = raw && 'prompt' in raw && typeof raw.prompt === 'string' ? raw.prompt : '';
      setStudioSurface(surf);
      setStudioPrompt(prm);
      setPrefsOpen(false);
      window.dispatchEvent(new CustomEvent('statera:close-cmd'));
      setStudioOpen(true);
    };
    const onCloseStudio = () => setStudioOpen(false);
    window.addEventListener('keydown', onKey);
    window.addEventListener(OPEN_STUDIO_EVENT, onOpenSurface);
    window.addEventListener('statera:close-studio', onCloseStudio);
    return () => {
      window.removeEventListener('keydown', onKey);
      window.removeEventListener(OPEN_STUDIO_EVENT, onOpenSurface);
      window.removeEventListener('statera:close-studio', onCloseStudio);
    };
  }, [canStudio]);

  return (
    <div className="topbar-right">
      <AmbientLifeline
        data={data}
        locale={locale}
        syncConnected={syncConnected}
        syncOpen={syncOpen}
        onSyncOpen={onSyncOpen}
        onSyncClose={onSyncClose}
        onNavigate={onNavigate}
        onRefresh={onRefresh}
        onNotify={onNotify}
      />
      {canStudio && (
        <button
          type="button"
          className="btn btn-sm btn-primary"
          onClick={() => {
            setStudioSurface(null);
            setStudioPrompt('');
            setPrefsOpen(false);
            window.dispatchEvent(new CustomEvent('statera:close-cmd'));
            setStudioOpen(true);
          }}
          data-testid="openui-studio-trigger"
          title="Ask Statera or build an interactive mini-tool (⌘J)"
        >
          <Sparkles size={13} />
          <span>Ask &amp; Build</span>
        </button>
      )}
      {canStudio && studioOpen && (
        <Suspense fallback={null}>
          <GenerativeStudioDrawer
            open={studioOpen}
            companyId={data?.company.id ?? 1}
            canPin={canPinStudio}
            defaultVenue={selectedVenue}
            enabledModules={data?.modules?.enabled_ids}
            allowedRoutes={data?.modules?.allowed_routes}
            initialSurface={studioSurface}
            initialPrompt={studioPrompt}
            onClose={() => { setStudioOpen(false); setStudioSurface(null); setStudioPrompt(''); }}
            onNavigate={onNavigate}
            onRefresh={onRefresh}
            onNotify={onNotify}
          />
        </Suspense>
      )}
      <button
        type="button"
        className="cmd-trigger"
        aria-label={t(locale, 'topbar.search')}
        onClick={() => { setPrefsOpen(false); window.dispatchEvent(new CustomEvent('statera:close-studio')); onOpenCommand(); }}
      >
        <Search size={14} />
        <span>{t(locale, 'topbar.search')}</span>
        <kbd>⌘K</kbd>
      </button>
      <button
        ref={prefsBtnRef}
        type="button"
        className={`btn btn-icon ${prefsOpen || inkOpen ? 'btn-primary' : ''}`}
        aria-label="Workspace preferences"
        aria-expanded={prefsOpen}
        aria-haspopup="dialog"
        title="Language, mode, theme & ink notes"
        data-testid="topbar-prefs-trigger"
        onClick={() => setPrefsOpen((v) => !v)}
      >
        <SlidersHorizontal size={15} />
      </button>

      {prefsOpen && createPortal(
        <div
          ref={prefsSheetRef}
          className="prefs-popover organic-popover"
          style={{ top: prefsPos.top, insetInlineEnd: prefsPos.insetInlineEnd }}
          role="dialog"
          aria-modal="false"
          aria-label="Workspace preferences"
          data-testid="topbar-prefs-popover"
        >
          <div className="prefs-row">
            <span className="prefs-label">{t(locale, 'auth.languageLabel')}</span>
            <div className="seg-toggle" role="group" aria-label={t(locale, 'auth.languageLabel')}>
              {SUPPORTED_LOCALES.map((loc) => (
                <button
                  key={loc.code}
                  type="button"
                  aria-pressed={locale === loc.code}
                  className={`seg-btn ${locale === loc.code ? 'active' : ''}`}
                  onClick={() => onLocaleChange(loc.code)}
                >
                  {loc.label}
                </button>
              ))}
            </div>
          </div>

          {!simplifiedVolunteer && (
            <div className="prefs-row">
              <span className="prefs-label">{t(locale, 'topbar.modeToggleTitle')}</span>
              <div className="seg-toggle" role="group" aria-label={t(locale, 'topbar.modeToggleTitle')}>
                <button
                  type="button"
                  aria-pressed={uxMode === 'simple'}
                  className={`seg-btn ${uxMode === 'simple' ? 'active' : ''}`}
                  onClick={() => onUxModeChange('simple')}
                >
                  {t(locale, 'topbar.owner')}
                </button>
                <button
                  type="button"
                  aria-pressed={uxMode === 'pro'}
                  className={`seg-btn ${uxMode === 'pro' ? 'active' : ''}`}
                  onClick={() => onUxModeChange('pro')}
                >
                  {t(locale, 'topbar.pro')}
                </button>
              </div>
            </div>
          )}

          <div className="prefs-row">
            <span className="prefs-label">{t(locale, 'topbar.toggleTheme')}</span>
            <div className="seg-toggle" role="group" aria-label={t(locale, 'topbar.toggleTheme')}>
              <button
                type="button"
                aria-pressed={theme === 'chalk'}
                className={`seg-btn ${theme === 'chalk' ? 'active' : ''}`}
                onClick={() => { if (theme !== 'chalk') onToggleTheme(); }}
              >
                <Sun size={12} style={{ marginInlineEnd: 4, verticalAlign: '-1px' }} />
                Chalk
              </button>
              <button
                type="button"
                aria-pressed={theme === 'obsidian'}
                className={`seg-btn ${theme === 'obsidian' ? 'active' : ''}`}
                onClick={() => { if (theme !== 'obsidian') onToggleTheme(); }}
              >
                <Moon size={12} style={{ marginInlineEnd: 4, verticalAlign: '-1px' }} />
                Obsidian
              </button>
            </div>
          </div>

          {showInk && (
            <div className="prefs-row">
              <span className="prefs-label">{t(locale, 'topbar.ink')}</span>
              <button
                type="button"
                aria-pressed={inkOpen}
                className={`btn btn-sm ${inkOpen ? 'btn-primary' : ''}`}
                data-ink-fold-toggle="true"
                onClick={() => { onToggleInk(); setPrefsOpen(false); }}
              >
                <PenTool size={13} />
                <span>{inkOpen ? 'Hide Ink' : t(locale, 'topbar.ink')}</span>
              </button>
            </div>
          )}
        </div>,
        document.body
      )}
    </div>
  );
}
