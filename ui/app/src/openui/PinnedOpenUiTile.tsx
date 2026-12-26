import { useState } from 'react';
import { Renderer } from '@openuidev/react-lang';
import { ExternalLink, X } from 'lucide-react';
import type { AppRoute } from '../types';
import { stateraOpenUiLibrary } from './stateraLibrary';
import {
  OpenUiFormExecutorContext,
  type OpenUiActionEvent,
  type SavedOpenUiSurface,
  executeOpenUiAction,
  requestOpenStudioSurface,
  stateraOpenUiToolProvider,
} from './useOpenUiStudio';
import { MailboxSetupModal } from '../components/MailboxSetupModal';

interface Props {
  surface: SavedOpenUiSurface;
  defaultVenue?: string;
  onUnpin: (id: string) => Promise<void>;
  onNavigate: (route: AppRoute) => void;
  onRefresh: () => Promise<void>;
  onNotify: (msg: string, isError?: boolean) => void;
}

export function PinnedOpenUiTile({ surface, defaultVenue, onUnpin, onNavigate, onRefresh, onNotify }: Props) {
  const [mailboxOpen, setMailboxOpen] = useState(false);

  const runAction = async (ev: OpenUiActionEvent) => {
    await executeOpenUiAction(ev, {
      onNavigate,
      onRefresh,
      onNotify,
      onOpenMailbox: () => setMailboxOpen(true),
      onRunPrompt: (nextPrompt) => requestOpenStudioSurface(null, nextPrompt),
      defaultVenue,
    });
  };

  return (
    <div data-testid={`pinned-openui-tile-${surface.id}`} style={{ display: 'flex', flexDirection: 'column', gap: 8 }}>
      <div style={{ display: 'flex', justifyContent: 'flex-end', gap: 6 }}>
        <button
          type="button"
          className="btn btn-sm"
          style={{ minHeight: 26, padding: '2px 8px', fontSize: 11.5 }}
          onClick={() => requestOpenStudioSurface(surface)}
        >
          <ExternalLink size={11} /> Edit in Studio
        </button>
        <button
          type="button"
          className="btn btn-sm"
          style={{ minHeight: 26, padding: '2px 7px', fontSize: 11.5 }}
          aria-label={`Unpin ${surface.title} from Dashboard`}
          onClick={() => void onUnpin(surface.id)}
        >
          <X size={11} /> Unpin
        </button>
      </div>
      <OpenUiFormExecutorContext.Provider value={runAction}>
        <Renderer
          response={surface.openui_code}
          library={stateraOpenUiLibrary}
          toolProvider={stateraOpenUiToolProvider}
          onAction={(ev) => {
            void runAction(ev).catch((err) => onNotify(err instanceof Error ? err.message : String(err), true));
          }}
          publishObservability={false}
        />
      </OpenUiFormExecutorContext.Provider>
      <MailboxSetupModal open={mailboxOpen} onClose={() => setMailboxOpen(false)} onRefresh={onRefresh} onNotify={onNotify} />
    </div>
  );
}
