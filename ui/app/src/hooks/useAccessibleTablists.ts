import { useEffect } from 'react';

let panelSeq = 0;

const NON_PANEL_TAGS = new Set([
  'BUTTON', 'A', 'INPUT', 'SELECT', 'TEXTAREA', 'LABEL', 'NAV', 'HEADER', 'FOOTER', 'SCRIPT', 'STYLE', 'DIALOG', 'HR',
]);
const NON_PANEL_ROLES = new Set([
  'tablist', 'tab', 'toolbar', 'alert', 'status', 'button', 'navigation', 'banner', 'dialog', 'group', 'menu', 'menubar', 'search', 'complementary',
]);
const CONTROL_TAGS = new Set(['BUTTON', 'A', 'INPUT', 'SELECT', 'TEXTAREA', 'LABEL', 'SVG']);

function isControlOnlyCluster(el: HTMLElement): boolean {
  if (el.matches('.btn, .seg-toggle, .tabs, .toolbar, .alert, .banner, .badge, .pill, .view-head, .topbar')) return true;
  if (el.querySelector('table, form, pre, h1, h2, h3, h4, section, article, .card, .kpi-grid, .table-wrap')) return false;
  const kids = Array.from(el.children);
  if (kids.length === 0) return false;
  return kids.every((k) => {
    if (CONTROL_TAGS.has(k.tagName)) return true;
    const h = k as HTMLElement;
    return h.matches('.btn, .badge, .pill, .seg-toggle, .select, .input') || (h.children.length > 0 && Array.from(h.children).every((c) => CONTROL_TAGS.has(c.tagName)));
  });
}

function isValidPanelCandidate(el: HTMLElement | null): el is HTMLElement {
  if (!el || !el.isConnected) return false;
  if (NON_PANEL_TAGS.has(el.tagName)) return false;
  const role = el.getAttribute('role');
  if (role && role !== 'tabpanel' && NON_PANEL_ROLES.has(role)) return false;
  if (el.hasAttribute('data-statera-chrome')) return false;
  if (role === 'tabpanel') return true;
  if (isControlOnlyCluster(el)) return false;
  return true;
}

function isHorizontalHeaderRow(el: HTMLElement | null): boolean {
  if (!el || el === document.body || el.tagName === 'MAIN') return false;
  const st = window.getComputedStyle(el);
  return (st.display === 'flex' || st.display === 'inline-flex') && !st.flexDirection.startsWith('column');
}

function scanNextSiblings(start: HTMLElement | null, explicitOnly: boolean): HTMLElement | null {
  let cur = start;
  while (cur) {
    if (explicitOnly) {
      if (cur.getAttribute('role') === 'tabpanel' && cur.isConnected) return cur;
    } else if (isValidPanelCandidate(cur)) {
      return cur;
    }
    cur = cur.nextElementSibling as HTMLElement | null;
  }
  return null;
}

function findTabpanelFor(tablist: HTMLElement, tabs: HTMLElement[]): HTMLElement | null {
  for (const tab of tabs) {
    const ctrl = tab.getAttribute('aria-controls');
    if (ctrl) {
      const el = document.getElementById(ctrl);
      if (isValidPanelCandidate(el)) return el;
    }
  }
  const inFlexRow = isHorizontalHeaderRow(tablist.parentElement);
  const scanRoots: (HTMLElement | null)[] = inFlexRow
    ? [tablist.parentElement?.nextElementSibling as HTMLElement | null, tablist.parentElement?.parentElement?.nextElementSibling as HTMLElement | null]
    : [tablist.nextElementSibling as HTMLElement | null, tablist.parentElement?.nextElementSibling as HTMLElement | null];

  for (const explicitOnly of [true, false]) {
    for (const root of scanRoots) {
      const hit = scanNextSiblings(root, explicitOnly);
      if (hit) return hit;
    }
  }
  return null;
}

function syncTablist(tablist: HTMLElement): void {
  const tabs = Array.from(tablist.querySelectorAll<HTMLElement>('[role="tab"]'));
  if (tabs.length === 0) return;

  let activeIdx = tabs.findIndex((el) => el.getAttribute('aria-selected') === 'true');
  if (activeIdx < 0) activeIdx = 0;

  let panel = tablist.dataset.stateraPanelId
    ? document.getElementById(tablist.dataset.stateraPanelId)
    : null;
  if (!isValidPanelCandidate(panel)) {
    panel = findTabpanelFor(tablist, tabs);
    if (panel) {
      if (!panel.id) panel.id = `statera-tabpanel-${++panelSeq}`;
      if (!panel.getAttribute('role')) panel.setAttribute('role', 'tabpanel');
      tablist.dataset.stateraPanelId = panel.id;
    } else {
      delete tablist.dataset.stateraPanelId;
    }
  }

  tabs.forEach((tab, idx) => {
    const isActive = idx === activeIdx;
    const wantTabIndex = isActive ? '0' : '-1';
    if (tab.getAttribute('tabindex') !== wantTabIndex) {
      tab.setAttribute('tabindex', wantTabIndex);
    }
    if (!tab.id) tab.id = `statera-tab-${++panelSeq}`;
    if (panel) {
      if (tab.getAttribute('aria-controls') !== panel.id) {
        tab.setAttribute('aria-controls', panel.id);
      }
      if (isActive && panel.getAttribute('aria-labelledby') !== tab.id) {
        panel.setAttribute('aria-labelledby', tab.id);
      }
    } else if (tab.getAttribute('aria-controls')?.startsWith('statera-tabpanel-')) {
      tab.removeAttribute('aria-controls');
    }
  });
}

function syncAllTablists(): void {
  document.querySelectorAll<HTMLElement>('[role="tablist"]').forEach(syncTablist);
}

/**
 * Global WAI-ARIA Tabs Pattern controller (`BFSG` / `WCAG 4.1.2`):
 * - RTL-aware `ArrowLeft` / `ArrowRight` + `Home` / `End` keyboard navigation across every `[role="tablist"]`
 * - Roving `tabIndex` (`0` on active tab, `-1` on inactive tabs)
 * - Automatic `aria-controls` / `role="tabpanel"` / `aria-labelledby` linkage
 */
export function useAccessibleTablists(): void {
  useEffect(() => {
    syncAllTablists();

    const onKeyDown = (e: KeyboardEvent) => {
      if (!['ArrowLeft', 'ArrowRight', 'Home', 'End'].includes(e.key)) return;
      const target = e.target as HTMLElement | null;
      const tab = target?.closest<HTMLElement>('[role="tab"]');
      const tablist = tab?.closest<HTMLElement>('[role="tablist"]');
      if (!tab || !tablist) return;

      const tabs = Array.from(tablist.querySelectorAll<HTMLElement>('[role="tab"]')).filter(
        (el) => !(el as HTMLButtonElement).disabled && el.getAttribute('aria-disabled') !== 'true'
      );
      if (tabs.length < 2) return;
      const cur = tabs.indexOf(tab);
      if (cur < 0) return;

      const isRtl = document.documentElement.dir === 'rtl';
      let next = cur;
      if (e.key === 'Home') next = 0;
      else if (e.key === 'End') next = tabs.length - 1;
      else if (e.key === 'ArrowRight') next = (cur + (isRtl ? -1 : 1) + tabs.length) % tabs.length;
      else if (e.key === 'ArrowLeft') next = (cur + (isRtl ? 1 : -1) + tabs.length) % tabs.length;

      e.preventDefault();
      const dest = tabs[next];
      dest.focus();
      dest.click();
    };

    let raf = 0;
    const scheduleSync = () => {
      if (raf) return;
      raf = window.requestAnimationFrame(() => {
        raf = 0;
        syncAllTablists();
      });
    };

    const obs = new MutationObserver(scheduleSync);
    obs.observe(document.body, {
      childList: true,
      subtree: true,
      attributes: true,
      attributeFilter: ['aria-selected', 'role'],
    });
    document.addEventListener('keydown', onKeyDown);

    return () => {
      if (raf) window.cancelAnimationFrame(raf);
      obs.disconnect();
      document.removeEventListener('keydown', onKeyDown);
    };
  }, []);
}
