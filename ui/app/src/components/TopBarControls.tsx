import { Moon, PenTool, Search, Sun } from 'lucide-react';
import type { ThemeMode, UxMode } from '../types';
import { type LocaleCode, SUPPORTED_LOCALES, t } from '../i18n';
import { LiveSyncControls } from './LiveSyncModal';

interface TopBarControlsProps {
  locale: LocaleCode;
  onLocaleChange: (loc: LocaleCode) => void;
  uxMode: UxMode;
  onUxModeChange: (m: UxMode) => void;
  theme: ThemeMode;
  onToggleTheme: () => void;
  inkOpen: boolean;
  onToggleInk: () => void;
  onOpenCommand: () => void;
  syncConnected: boolean;
  syncOpen: boolean;
  onSyncOpen: () => void;
  onSyncClose: () => void;
  onNotify: (msg: string, isError?: boolean) => void;
}

export function TopBarControls({
  locale,
  onLocaleChange,
  uxMode,
  onUxModeChange,
  theme,
  onToggleTheme,
  inkOpen,
  onToggleInk,
  onOpenCommand,
  syncConnected,
  syncOpen,
  onSyncOpen,
  onSyncClose,
  onNotify,
}: TopBarControlsProps) {
  return (
    <div className="topbar-right">
      <LiveSyncControls
        open={syncOpen}
        connected={syncConnected}
        onOpen={onSyncOpen}
        onClose={onSyncClose}
        onNotify={onNotify}
      />
      <button type="button" className="cmd-trigger" onClick={onOpenCommand}>
        <Search size={14} />
        <span>{t(locale, 'topbar.search')}</span>
        <kbd>⌘K</kbd>
      </button>
      <div className="seg-toggle" role="group" aria-label="Language selector">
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
      <div className="seg-toggle" title="Switch Owner Simple vs Full Pro Mode">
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
