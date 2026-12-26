import { createContext, useCallback, useEffect, useState } from 'react';
import { deleteJson, getJson, patchJson, postJson } from '../api';
import type { AppRoute } from '../types';

export interface OpenUiActionEvent {
  type?: string;
  params?: Record<string, unknown>;
  orderedValues?: string[];
  humanFriendlyMessage?: string;
}

/** Provides an awaitable action executor to OpenUI components like `QuickActionForm`. */
export const OpenUiFormExecutorContext = createContext<((ev: OpenUiActionEvent) => Promise<void>) | null>(null);

export interface SavedOpenUiSurface {
  id: string;
  title: string;
  prompt: string;
  openui_code: string;
  pin_overview?: boolean;
  pin_sidebar?: boolean;
}

const CHANGED_EVENT = 'statera:openui-surfaces-changed';
export const OPEN_STUDIO_EVENT = 'statera:open-studio-surface';

export function emitOpenUiSurfacesChanged(): void {
  window.dispatchEvent(new CustomEvent(CHANGED_EVENT));
}

export interface OpenStudioDetail {
  surface?: SavedOpenUiSurface | null;
  prompt?: string;
}

export function requestOpenStudioSurface(surface?: SavedOpenUiSurface | null, prompt?: string): void {
  const detail: OpenStudioDetail = { surface: surface ?? null, prompt: prompt ?? '' };
  window.dispatchEvent(new CustomEvent(OPEN_STUDIO_EVENT, { detail }));
}

export function useSavedOpenUiSurfaces(signedIn: boolean, companyId: number, syncTick: number) {
  const [surfaces, setSurfaces] = useState<SavedOpenUiSurface[]>([]);
  const [loadError, setLoadError] = useState('');

  useEffect(() => {
    setSurfaces([]);
  }, [signedIn, companyId]);

  const reload = useCallback(async () => {
    if (!signedIn || companyId <= 0) {
      setSurfaces([]);
      return;
    }
    try {
      const res = await getJson<{ ok: boolean; surfaces?: SavedOpenUiSurface[] }>('/api/v3/ai/generative-ui/saved');
      setSurfaces(Array.isArray(res.surfaces) ? res.surfaces : []);
      setLoadError('');
    } catch (err) {
      setLoadError(err instanceof Error ? err.message : String(err));
    }
  }, [signedIn, companyId]);

  useEffect(() => {
    void reload();
  }, [reload, syncTick]);

  useEffect(() => {
    const onChanged = () => void reload();
    const onTopic = (ev: Event) => {
      const topic = (ev as CustomEvent<string>).detail;
      if (topic === 'ui_surface' || topic === 'reconnect') void reload();
    };
    window.addEventListener(CHANGED_EVENT, onChanged);
    window.addEventListener('statera:live-topic', onTopic);
    return () => {
      window.removeEventListener(CHANGED_EVENT, onChanged);
      window.removeEventListener('statera:live-topic', onTopic);
    };
  }, [reload]);

  const pinSurface = useCallback(
    async (input: { title: string; prompt: string; openui_code: string; pin_overview?: boolean; pin_sidebar?: boolean }) => {
      const res = await postJson<{ ok: boolean; surface?: SavedOpenUiSurface }>('/api/v3/ai/generative-ui/saved', input);
      emitOpenUiSurfacesChanged();
      return res.surface ?? null;
    },
    [],
  );

  const togglePin = useCallback(
    async (id: string, patch: { pin_overview?: boolean; pin_sidebar?: boolean; title?: string }) => {
      const res = await patchJson<{ ok: boolean; surface?: SavedOpenUiSurface }>(
        `/api/v3/ai/generative-ui/saved/${encodeURIComponent(id)}`,
        patch,
      );
      emitOpenUiSurfacesChanged();
      return res.surface ?? null;
    },
    [],
  );

  const removeSurface = useCallback(async (id: string) => {
    await deleteJson<{ ok: boolean }>(`/api/v3/ai/generative-ui/saved/${encodeURIComponent(id)}`);
    emitOpenUiSurfacesChanged();
  }, []);

  return { surfaces, loadError, reload, pinSurface, togglePin, removeSurface };
}

export interface OpenUiActionHandlers {
  onNavigate: (route: AppRoute) => void;
  onRefresh: () => Promise<void>;
  onNotify: (msg: string, isError?: boolean) => void;
  onOpenMailbox?: () => void;
  onRunPrompt?: (prompt: string) => Promise<void> | void;
  onCloseDrawer?: () => void;
  defaultVenue?: string;
}

export async function executeOpenUiAction(
  ev: OpenUiActionEvent,
  h: OpenUiActionHandlers,
): Promise<void> {
  const act = (ev.type || '').trim();
  if (act === 'open_mailbox') {
    h.onOpenMailbox?.();
    return;
  }
  if (act.startsWith('navigate:')) {
    const target = act.slice(9) as AppRoute;
    h.onNavigate(target);
    if (ev.params && typeof ev.params.guests === 'number') {
      h.onNotify(`Opened ${target} (${ev.params.guests} guests quoted)`);
    }
    h.onCloseDrawer?.();
    return;
  }
  if (act.startsWith('prompt:')) {
    await h.onRunPrompt?.(act.slice(7));
    return;
  }

  const p = ev.params ?? {};
  const vals = Array.isArray(ev.orderedValues) && ev.orderedValues.length > 0
    ? ev.orderedValues.map((v) => String(v ?? '').trim())
    : Object.values(p).map((v) => String(v ?? '').trim());
  const firstVal = vals[0] || String(ev.humanFriendlyMessage ?? '').trim() || 'Workspace entry';
  const secondVal = vals[1] || '';
  const thirdVal = vals[2] || '';

  if (act === 'create_task') {
    const venue = h.defaultVenue && h.defaultVenue !== 'ALL' ? h.defaultVenue : 'Main Venue';
    await postJson('/api/v2/projects/tasks', { title: firstVal, description: secondVal, venue_name: venue });
    h.onNotify(`Created task '${firstVal}'`);
    await h.onRefresh();
    return;
  }
  if (act === 'create_contact') {
    const email = String(p.Email ?? p['E-Mail'] ?? (secondVal.includes('@') ? secondVal : '')).trim();
    const phone = String(p.Phone ?? p.Telefon ?? (!secondVal.includes('@') ? secondVal : thirdVal)).trim();
    await postJson('/api/v2/contacts', {
      name: firstVal,
      email,
      phone,
      preferred_venue: h.defaultVenue && h.defaultVenue !== 'ALL' ? h.defaultVenue : '',
      notes: thirdVal,
    });
    h.onNotify(`Added contact '${firstVal}'`);
    await h.onRefresh();
    return;
  }
  if (act === 'create_note') {
    await postJson('/api/v3/agent/notes', {
      kind: 'idea',
      area: 'general',
      severity: 'normal',
      title: firstVal,
      body_md: secondVal || firstVal,
    });
    h.onNotify(`Saved note '${firstVal}'`);
    await h.onRefresh();
    return;
  }
}

/** Live RBAC-scoped data tool provider for OpenUI Lang `Query()` expressions. */
export const stateraOpenUiToolProvider: Record<string, (args: Record<string, unknown>) => Promise<unknown>> = {
  async workspace_section(args: Record<string, unknown> = {}) {
    const section = String(args.section ?? 'banquet_bookings').replace(/[^a-z_]/gi, '');
    const limit = Math.min(50, Math.max(1, Number(args.limit ?? 12) || 12));
    return getJson(`/api/v3/workspace/${encodeURIComponent(section)}?limit=${limit}`);
  },
  async search_workspace(args: Record<string, unknown> = {}) {
    const q = String(args.q ?? '').trim();
    return getJson(`/api/v3/search?q=${encodeURIComponent(q)}&limit=12`);
  },
  async live_pulse() {
    return getJson('/api/v3/ops/live-pulse');
  },
};
