// Verwaltung als Pop-up über dem Messenger.
import { h, state } from './util.js';
import { modal, confirmDialog } from './ui.js';

export function adminDialog() {
  let changed = false;
  let dirty = false;
  const frame = h('iframe', { class: 'h-full w-full border-0', src: `${state.base}/admin`, title: 'Administration' });
  // Platzhalter im Aufbau der Verwaltung, bis die erste Seite da ist.
  const bone = (cls) => h('div', { class: `skeleton ${cls}` });
  const placeholder = h('div', { class: 'absolute inset-0 flex gap-6 bg-white p-6 dark:bg-neutral-900', role: 'status', 'aria-label': 'Verwaltung wird geladen' },
    h('div', { class: 'hidden w-56 shrink-0 space-y-3 lg:block' }, ...Array.from({ length: 9 }, () => bone('h-8 w-full'))),
    h('div', { class: 'min-w-0 flex-1 space-y-4' }, bone('h-8 w-48'), bone('h-28 w-full rounded-2xl'), bone('h-28 w-full rounded-2xl'), bone('h-28 w-full rounded-2xl')));
  const stage = h('div', { class: 'relative h-full' }, frame, placeholder);
  const onMessage = (e) => {
    if (e.origin !== location.origin || e.source !== frame.contentWindow) return;
    if (e.data?.type === 'vc-admin-changed') changed = true;
    if (e.data?.type === 'vc-admin-dirty') dirty = !!e.data.dirty;
    if (e.data?.type === 'vc-admin-close') dlg.close();
  };
  window.addEventListener('message', onMessage);
  const dlg = modal({
    title: 'Administration', body: stage, size: 'full', flush: true,
    beforeClose: () => (dirty ? confirmDialog({ title: 'Änderungen verwerfen?', text: 'Du hast Eingaben gemacht, die noch nicht gespeichert sind.', confirmLabel: 'Verwerfen', cancelLabel: 'Weiter bearbeiten', danger: true }) : null),
    // Geänderte Einstellungen (Name, Farbe, Funktionen) gelten erst nach dem Neuladen.
    onClose: () => { window.removeEventListener('message', onMessage); if (changed) location.reload(); },
  });
  // Abgelaufene Anmeldung: Die Anmeldeseite lässt sich nicht einbetten, also den Messenger neu laden.
  frame.addEventListener('load', () => {
    placeholder.remove();
    try { if (frame.contentWindow.location.href !== 'about:blank') return; } catch { /* gesperrte Seite */ }
    location.reload();
  });
}
