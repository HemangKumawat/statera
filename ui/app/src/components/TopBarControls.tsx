import { Suspense, lazy, useEffect, useState } from 'react';
import { Moon, PenTool, Search, Sparkles, Sun } from 'lucide-react';
import type { AppRoute, BootstrapPayload, ThemeMode, UxMode } from '../types';
import { type LocaleCode, SUPPORTED_LOCALES, t } from '../i18n';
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
  const studioRole = data?.session?.role;
  const canStudio = !simplifiedVolunteer && Boolean(
    studioRole === 'owner' || studioRole === 'manager' || studioRole === 'tax_advisor' || studioRole === 'betriebspruefer'
  );
  const canPinStudio = Boolean((studioRole === 'owner' || studioRole === 'manager') && (data?.session?.allowed_venues?.length ?? 0) === 0);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === 'j') {
        if (!canStudio) return;
        e.preventDefault();
        setStudioSurface(null);
        setStudioPrompt('');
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
        onClick={() => { window.dispatchEvent(new CustomEvent('statera:close-studio')); onOpenCommand(); }}
      >
        <Search size={14} />
        <span>{t(locale, 'topbar.search')}</span>
        <kbd>⌘K</kbd>
      </button>
      <div className="seg-toggle topbar-lang-toggle" role="group" aria-label={t(locale, 'auth.languageLabel')}>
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
      {showInk && (
        <button
          type="button"
          aria-pressed={inkOpen}
          className={`btn btn-icon ${inkOpen ? 'btn-primary' : ''}`}
          data-ink-fold-toggle="true"
          onClick={onToggleInk}
          title={t(locale, 'topbar.ink')}
          aria-label={t(locale, 'topbar.ink')}
        >
          <PenTool size={15} />
        </button>
      )}
      {!simplifiedVolunteer && (
        <div className="seg-toggle topbar-mode-toggle" role="group" aria-label={t(locale, 'topbar.modeToggleTitle')} title={t(locale, 'topbar.modeToggleTitle')}>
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
      )}
      <button
        type="button"
        className="btn btn-icon"
        onClick={onToggleTheme}
        title={theme === 'chalk' ? t(locale, 'topbar.switchToObsidian') : t(locale, 'topbar.switchToChalk')}
        aria-label={t(locale, 'topbar.toggleTheme')}
      >
        {theme === 'chalk' ? <Moon size={16} /> : <Sun size={16} />}
      </button>
    </div>
  );
}
