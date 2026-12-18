import { Moon, PenTool, Search, Sun } from 'lucide-react';
import type { AppRoute, BootstrapPayload, ThemeMode, UxMode } from '../types';
import { type LocaleCode, SUPPORTED_LOCALES, t } from '../i18n';
import { AmbientLifeline } from './AmbientLifeline';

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
  return (
    <div className="topbar-right">
      <AmbientLifeline
        data={data}
        syncConnected={syncConnected}
        syncOpen={syncOpen}
        onSyncOpen={onSyncOpen}
        onSyncClose={onSyncClose}
        onNavigate={onNavigate}
        onRefresh={onRefresh}
        onNotify={onNotify}
      />
      <button type="button" className="cmd-trigger" onClick={onOpenCommand}>
        <Search size={14} />
        <span>{t(locale, 'topbar.search')}</span>
        <kbd>⌘K</kbd>
      </button>
      <div className="seg-toggle topbar-lang-toggle" role="group" aria-label="Language selector">
        {SUPPORTED_LOCALES.map((loc) => (
          <button
            key={loc.code}
            type="button"
            className={`seg-btn ${locale === loc.code ? 'active' : ''}`}
            onClick={() => onLocaleChange(loc.code)}
          >
            {loc.label}
          </button>
        ))}
      </div>
      <button
        type="button"
        className={`btn btn-icon ${inkOpen ? 'btn-primary' : ''}`}
        data-ink-fold-toggle="true"
        onClick={onToggleInk}
        title={t(locale, 'topbar.ink')}
        aria-label={t(locale, 'topbar.ink')}
      >
        <PenTool size={15} />
      </button>
      {!simplifiedVolunteer && (
        <div className="seg-toggle topbar-mode-toggle" title="Switch Owner Simple vs Full Pro Mode">
          <button
            type="button"
            className={`seg-btn ${uxMode === 'simple' ? 'active' : ''}`}
            onClick={() => onUxModeChange('simple')}
          >
            {t(locale, 'topbar.owner')}
          </button>
          <button
            type="button"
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
        title={`Switch to ${theme === 'chalk' ? 'Obsidian' : 'Chalk'}`}
        aria-label="Toggle theme"
      >
        {theme === 'chalk' ? <Moon size={16} /> : <Sun size={16} />}
      </button>
    </div>
  );
}
