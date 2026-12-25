import { Suspense, lazy, useEffect, useState } from 'react';
import { Moon, PenTool, Search, Sparkles, Sun } from 'lucide-react';
import type { AppRoute, BootstrapPayload, ThemeMode, UxMode } from '../types';
import { type LocaleCode, SUPPORTED_LOCALES, t } from '../i18n';
import { AmbientLifeline } from './AmbientLifeline';

const GenerativeStudioDrawer = lazy(() =>
  import('./GenerativeStudioDrawer').then((m) => ({ default: m.GenerativeStudioDrawer })),
);

interface TopBarControlsProps {
  data: BootstrapPayload | null;
  locale: LocaleCode;
  onLocaleChange: (loc: LocaleCode) => void;
  uxMode: UxMode;
  onUxModeChange: (m: UxMode) => void;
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

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === 'j') {
        e.preventDefault();
        setStudioOpen((v) => !v);
      }
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, []);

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
      {!simplifiedVolunteer && (
        <button
          type="button"
          className="btn btn-sm btn-primary"
          onClick={() => setStudioOpen(true)}
          data-testid="openui-studio-trigger"
          title="Ask Statera or build an interactive mini-tool (⌘J)"
        >
          <Sparkles size={13} />
          <span>Ask &amp; Build</span>
        </button>
      )}
      {studioOpen && (
        <Suspense fallback={null}>
          <GenerativeStudioDrawer
            open={studioOpen}
            onClose={() => setStudioOpen(false)}
            onNavigate={onNavigate}
            onRefresh={onRefresh}
            onNotify={onNotify}
          />
        </Suspense>
      )}
      <button type="button" className="cmd-trigger" onClick={onOpenCommand}>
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
