// Kurzer Rundgang durch die Oberfläche. Startet nur auf Wunsch, jederzeit überspringbar und erneut aufrufbar.
import { h, icon, clear } from './util.js';

const STEPS = [
  { target: '#sidebar input[type="search"]', title: 'Suchen', text: 'Hier findest du Nachrichten, Personen und Dateien. Über das Filtersymbol grenzt du die Suche ein.' },
  { target: '#sidebar [role="tablist"]', title: 'Bereiche', text: 'Wechsle zwischen Unterhaltungen, Gruppen und Kontakten.' },
  { target: '#sidebar button[aria-label="Neue Unterhaltung"]', title: 'Neue Unterhaltung', text: 'Starte einen Einzelchat oder lege eine Gruppe an.' },
  { target: '#sidebar button[aria-label^="Benachrichtigungen"]', title: 'Benachrichtigungen', text: 'Erwähnungen, Einladungen und Erinnerungen sammeln sich hier.' },
  { target: '#saved-btn', title: 'Gemerkt und Erinnerungen', text: 'Vorgemerkte Nachrichten und offene Erinnerungen auf einen Blick.' },
  { target: '#sidebar > div:last-of-type', title: 'Dein Konto', text: 'Status, Einstellungen und Abmelden findest du hier. Mit Strg + K erreichst du alles auch über die Tastatur.' },
];

const visible = (node) => !!node && node.getClientRects().length > 0 && getComputedStyle(node).visibility !== 'hidden';
let open = null;

export function startTour({ onDone } = {}) {
  if (open) return;
  const steps = STEPS.filter((s) => visible(document.querySelector(s.target)));
  if (!steps.length) return;
  const back = document.activeElement;
  const ring = h('div', { class: 'tour-ring', 'aria-hidden': 'true' });
  const card = h('div', { class: 'tour-card' });
  const dlg = h('dialog', { class: 'vl-tour', 'aria-label': 'Rundgang' }, ring, card);
  let at = 0;
  const place = () => {
    const node = document.querySelector(steps[at].target);
    if (!visible(node)) return;
    const r = node.getBoundingClientRect();
    Object.assign(ring.style, { left: `${r.left - 4}px`, top: `${r.top - 4}px`, width: `${r.width + 8}px`, height: `${r.height + 8}px` });
    const w = card.offsetWidth; const hgt = card.offsetHeight;
    const below = r.bottom + 14 + hgt <= window.innerHeight;
    card.style.left = `${Math.max(12, Math.min(r.left, window.innerWidth - w - 12))}px`;
    card.style.top = `${below ? r.bottom + 14 : Math.max(12, r.top - hgt - 14)}px`;
  };
  const finish = () => { if (dlg.open) dlg.close(); };
  const go = (next) => {
    at = next;
    const s = steps[at];
    const last = at === steps.length - 1;
    const primary = h('button', { type: 'button', class: 'btn btn-primary btn-sm', onclick: () => (last ? finish() : go(at + 1)) }, last ? 'Fertig' : 'Weiter');
    clear(card);
    card.append(
      h('p', { class: 'text-xs font-medium text-slate-500 dark:text-neutral-400' }, `Schritt ${at + 1} von ${steps.length}`),
      h('h2', { class: 'mt-0.5 text-base font-semibold' }, s.title),
      h('p', { class: 'mt-1 text-sm text-slate-600 dark:text-neutral-300', 'aria-live': 'polite' }, s.text),
      h('div', { class: 'mt-3 flex items-center justify-between gap-2' },
        h('button', { type: 'button', class: 'btn btn-ghost btn-sm', onclick: finish }, 'Überspringen'),
        h('div', { class: 'flex gap-2' },
          at > 0 ? h('button', { type: 'button', class: 'btn btn-secondary btn-sm', 'aria-label': 'Zurück', onclick: () => go(at - 1) }, icon('chevron-left', 'text-base')) : null,
          primary)));
    place();
    primary.focus();
  };
  dlg.addEventListener('close', () => {
    window.removeEventListener('resize', place);
    dlg.remove();
    open = null;
    back?.focus?.();
    onDone?.();
  });
  document.body.append(dlg);
  open = dlg;
  dlg.showModal();
  window.addEventListener('resize', place);
  go(0);
}
