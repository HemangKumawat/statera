/**
 * Statera Static Site Interactivity (Zero dependencies, accessible tabs, theme toggle, clipboard copy).
 */
(() => {
  const THEME_KEY = 'statera_site_theme';
  const root = document.documentElement;

  function applyTheme(theme) {
    const clean = theme === 'obsidian' ? 'obsidian' : 'chalk';
    root.setAttribute('data-theme', clean);
    try {
      localStorage.setItem(THEME_KEY, clean);
    } catch {
      // Ignore storage errors in restricted private browsing modes.
    }
    document.querySelectorAll('[data-theme-btn]').forEach((btn) => {
      const isMatch = btn.getAttribute('data-theme-btn') === clean;
      btn.setAttribute('aria-pressed', String(isMatch));
    });
  }

  let initialTheme = 'chalk';
  try {
    const saved = localStorage.getItem(THEME_KEY);
    if (saved === 'chalk' || saved === 'obsidian') {
      initialTheme = saved;
    } else if (window.matchMedia && window.matchMedia('(prefers-color-scheme: dark)').matches) {
      initialTheme = 'obsidian';
    }
  } catch {
    // Fallback to Chalk.
  }
  applyTheme(initialTheme);

  document.querySelectorAll('[data-theme-btn]').forEach((btn) => {
    btn.addEventListener('click', () => {
      applyTheme(btn.getAttribute('data-theme-btn'));
    });
  });

  function wireTabGroup(groupEl) {
    const tabs = Array.from(groupEl.querySelectorAll('[role="tab"]'));
    const panels = tabs
      .map((t) => document.getElementById(t.getAttribute('aria-controls') || ''))
      .filter(Boolean);

    function activate(targetTab, focusTab = false) {
      tabs.forEach((tab) => {
        const selected = tab === targetTab;
        tab.setAttribute('aria-selected', String(selected));
        tab.setAttribute('tabindex', selected ? '0' : '-1');
      });
      const panelId = targetTab.getAttribute('aria-controls');
      panels.forEach((panel) => {
        panel.hidden = panel.id !== panelId;
      });
      if (focusTab) targetTab.focus();
    }

    tabs.forEach((tab, idx) => {
      tab.addEventListener('click', () => activate(tab, false));
      tab.addEventListener('keydown', (e) => {
        if (e.key === 'ArrowRight') {
          e.preventDefault();
          activate(tabs[(idx + 1) % tabs.length], true);
        } else if (e.key === 'ArrowLeft') {
          e.preventDefault();
          activate(tabs[(idx - 1 + tabs.length) % tabs.length], true);
        } else if (e.key === 'Home') {
          e.preventDefault();
          activate(tabs[0], true);
        } else if (e.key === 'End') {
          e.preventDefault();
          activate(tabs[tabs.length - 1], true);
        }
      });
    });
  }

  document.querySelectorAll('[data-tab-group]').forEach(wireTabGroup);

  document.querySelectorAll('[data-copy-target]').forEach((btn) => {
    const defaultLabel = btn.textContent || 'Copy';
    const doneLabel = btn.getAttribute('data-copied-label') || 'Copied';
    btn.addEventListener('click', async () => {
      const targetId = btn.getAttribute('data-copy-target');
      const sourceEl = targetId ? document.getElementById(targetId) : null;
      if (!sourceEl) return;
      const text = (sourceEl.textContent || '').trim();
      try {
        await navigator.clipboard.writeText(text);
        btn.textContent = doneLabel;
        window.setTimeout(() => {
          btn.textContent = defaultLabel;
        }, 1600);
      } catch {
        // Fallback selection for non-HTTPS local file previews.
        const range = document.createRange();
        range.selectNodeContents(sourceEl);
        const sel = window.getSelection();
        if (sel) {
          sel.removeAllRanges();
          sel.addRange(range);
        }
      }
    });
  });
})();
