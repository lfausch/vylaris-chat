// Verwaltung als Pop-up über dem Messenger.
import { h, state } from './util.js';
import { modal } from './ui.js';

export function adminDialog() {
  let changed = false;
  const frame = h('iframe', { class: 'h-full w-full border-0', src: `${state.base}/admin`, title: 'Administration' });
  const onMessage = (e) => {
    if (e.origin !== location.origin || e.source !== frame.contentWindow) return;
    if (e.data?.type === 'vc-admin-changed') changed = true;
    if (e.data?.type === 'vc-admin-close') dlg.close();
  };
  window.addEventListener('message', onMessage);
  const dlg = modal({
    title: 'Administration', body: frame, size: 'full', flush: true,
    // Geänderte Einstellungen (Name, Farbe, Funktionen) gelten erst nach dem Neuladen.
    onClose: () => { window.removeEventListener('message', onMessage); if (changed) location.reload(); },
  });
  // Abgelaufene Anmeldung: Die Anmeldeseite lässt sich nicht einbetten, also den Messenger neu laden.
  frame.addEventListener('load', () => {
    try { if (frame.contentWindow.location.href !== 'about:blank') return; } catch { /* gesperrte Seite */ }
    location.reload();
  });
}
