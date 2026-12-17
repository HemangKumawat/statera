import { StrictMode } from 'react';
import { createRoot } from 'react-dom/client';
import 'react-grid-layout/css/styles.css';
import './styles/tokens.css';
import './styles/components.css';
import './styles/views.css';
import './styles/adaptive.css';
import './styles/quickdock.css';
import './styles/organic.css';
import { App } from './App';

if (typeof navigator !== 'undefined' && 'serviceWorker' in navigator) {
  window.addEventListener('load', () => {
    void navigator.serviceWorker.register('/sw.js').catch(() => {
      // Service worker registration requires HTTPS or localhost; LAN HTTP continues online seamlessly.
    });
  });
}

window.addEventListener('vite:preloadError', () => {
  window.location.reload();
});

const rootEl = document.getElementById('root');
if (rootEl) {
  createRoot(rootEl).render(
    <StrictMode>
      <App />
    </StrictMode>
  );
}
