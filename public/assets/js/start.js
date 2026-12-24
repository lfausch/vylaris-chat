// «Erste Schritte» auf der leeren Startfläche. Der Fortschritt stammt aus dem echten Zustand des Kontos.
import { h, icon, clear } from './util.js';
import { store } from './store.js';
import { settingsDialog, shortcutsDialog } from './dialogs.js';
import { startTour } from './tour.js';

const KEY = 'vl.start';
const read = () => { try { return JSON.parse(localStorage.getItem(`${KEY}.${store.me?.id}`) || '{}') || {}; } catch { return {}; } };
const write = (patch) => { try { localStorage.setItem(`${KEY}.${store.me?.id}`, JSON.stringify({ ...read(), ...patch })); } catch { /* ohne Speicher weiter */ } };

const steps = () => [
  { label: 'Rundgang durch die Oberfläche', icon: 'compass', done: !!read().tour, run: () => startTour({ onDone: () => { write({ tour: true }); paint(); } }) },
  { label: 'Profilbild hinzufügen', icon: 'user-circle', done: !!store.me?.has_avatar, run: () => settingsDialog('profile') },
  { label: 'Benachrichtigungen einschalten', icon: 'bell', skip: !('Notification' in window), done: !!store.me?.settings?.notify_browser && 'Notification' in window && Notification.permission === 'granted', run: () => settingsDialog('notifications') },
  store.me?.role === 'guest' ? null : { label: 'Erste Unterhaltung starten', icon: 'message-rounded-add', done: [...store.conversations.values()].some((c) => c.type !== 'notes' && c.last_message), run: () => store.emit('new-chat') },
  { label: 'Tastenkürzel ansehen', icon: 'command', skip: window.matchMedia('(pointer: coarse)').matches, done: !!read().shortcuts, run: () => { write({ shortcuts: true }); shortcutsDialog(); } },
].filter((s) => s && !s.skip);

let host = null;
function paint() {
  if (!host || !store.me) return;
  clear(host);
  const list = steps();
  const done = list.filter((s) => s.done).length;
  host.hidden = !!read().hidden || !store.ready || done === list.length;
  if (host.hidden) return;
  host.append(
    h('div', { class: 'flex items-center justify-between gap-3' },
      h('h3', { class: 'text-sm font-semibold' }, 'Erste Schritte'),
      h('button', { class: 'btn-icon h-7 w-7 text-base', 'aria-label': 'Erste Schritte ausblenden', title: 'Ausblenden', onclick: () => { write({ hidden: true }); paint(); } }, icon('x'))),
    h('div', { class: 'mt-1 h-1.5 overflow-hidden rounded-full bg-slate-200 dark:bg-neutral-700', role: 'progressbar', 'aria-label': 'Erledigte Schritte', 'aria-valuemin': '0', 'aria-valuemax': String(list.length), 'aria-valuenow': String(done) },
      h('div', { class: 'h-full rounded-full bg-accent transition-all', style: { width: `${(done / list.length) * 100}%` } })),
    h('p', { class: 'mt-1 text-xs text-slate-500 dark:text-neutral-400' }, `${done} von ${list.length} erledigt`),
    h('ul', { class: 'mt-2 space-y-0.5' }, ...list.map((s) => h('li', {}, h('button', { class: 'flex w-full items-center gap-2.5 rounded-lg px-2 py-1.5 text-left text-sm hover:bg-slate-100 dark:hover:bg-neutral-800', onclick: () => s.run() },
      icon(s.done ? 'check-circle' : s.icon, `text-lg ${s.done ? 'text-emerald-500' : 'text-accent'}`),
      h('span', { class: s.done ? 'text-slate-500 dark:text-neutral-400 line-through' : '' }, s.label))))));
}

export function startCard() {
  host = h('section', { class: 'w-full max-w-xs rounded-2xl border border-slate-200 bg-white p-4 text-left dark:border-neutral-800 dark:bg-neutral-900', 'aria-label': 'Erste Schritte', hidden: true });
  // Erst nach dem Aufbau der Oberfläche anmelden (Zustand und Dialoge sind dann bereit).
  queueMicrotask(() => {
    for (const ev of ['ready', 'conversations', 'me-changed', 'active']) store.on(ev, paint);
    paint();
  });
  return host;
}

/** Nach dem Ausblenden wieder anzeigen (Befehlspalette). */
export function showStartCard() {
  write({ hidden: false });
  paint();
}
