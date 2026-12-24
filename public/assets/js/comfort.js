// Komfortfunktionen: Merkliste, Erinnerungen, Stummschalten mit Dauer, Ungelesen-Marke.

import { api } from './api.js';
import { store } from './store.js';
import { h, icon, clear, listTime, timeOf, fullDate, isMuted } from './util.js';
import { menu, modal, toast, errorState } from './ui.js';

const MIN = 60000;
const HOUR = 3600000;
const DAY = 86400000;
const fmtDay = new Intl.DateTimeFormat('de-CH', { weekday: 'short', day: '2-digit', month: '2-digit' });

/** ISO-8601 ohne Millisekunden (UTC). */
export const isoOf = (d) => new Date(d).toISOString().replace(/\.\d{3}Z$/, 'Z');

const startOfDay = (d) => new Date(d.getFullYear(), d.getMonth(), d.getDate()).getTime();

/** «14:30», «morgen, 08:00» oder «Mo., 02.12., 08:00». */
export function whenLabel(iso) {
  const d = new Date(iso);
  const diff = Math.round((startOfDay(d) - startOfDay(new Date())) / DAY);
  if (diff === 0) return timeOf(iso);
  if (diff === 1) return `morgen, ${timeOf(iso)}`;
  return `${fmtDay.format(d)}, ${timeOf(iso)}`;
}

/** Nächster Zeitpunkt «hh:00»: heute, wenn er noch mindestens eine halbe Stunde entfernt ist, sonst morgen. */
function nextAt(hour) {
  const d = new Date();
  d.setHours(hour, 0, 0, 0);
  if (d.getTime() < Date.now() + 30 * MIN) d.setDate(d.getDate() + 1);
  return d;
}

/** Nächster Montag um 08:00 (mindestens einen Tag entfernt). */
function nextMonday() {
  const d = new Date();
  d.setHours(8, 0, 0, 0);
  do { d.setDate(d.getDate() + 1); } while (d.getDay() !== 1);
  return d;
}

// ------------------------------------------------------------ Stummschalten

/** Zusatz für Tooltips und Menü: «bis 18:30». */
export function mutedSuffix(c) {
  return isMuted(c) && c.muted_until ? `bis ${whenLabel(c.muted_until)}` : '';
}

/** Auswahl der Dauer beim Stummschalten. $setPref(c, prefs) speichert die Einstellung. */
export function muteMenu(c, anchor, setPref) {
  const morning = nextAt(8);
  const options = [
    ['Für 1 Stunde', new Date(Date.now() + HOUR)],
    ['Für 8 Stunden', new Date(Date.now() + 8 * HOUR)],
    [`Bis ${whenLabel(morning.toISOString())}`, morning],
    ['Für 1 Woche', new Date(Date.now() + 7 * DAY)],
    ['Unbefristet', null],
  ];
  menu(anchor, options.map(([label, until]) => ({
    label, icon: until ? 'time-five' : 'bell-off',
    onClick: () => setPref(c, until ? { muted: true, mute_until: isoOf(until) } : { muted: true }),
  })), { align: 'right' });
}

// ---------------------------------------------------------- Ungelesen-Marke

/** Unterhaltung (oder ab Nachricht $fromId) als ungelesen markieren. Liefert true bei Erfolg. */
export async function markUnread(c, fromId = null) {
  try {
    const res = await api.post(`/api/conversations/${c.id}/unread`, fromId ? { message_id: fromId } : {});
    if (res.conversation) store.upsertConversation(res.conversation);
    store.emit('conversations');
    toast('Als ungelesen markiert.', 'success', 2000);
    return true;
  } catch (e) {
    toast(e.message, 'error');
    return false;
  }
}

// --------------------------------------------------------------- Merkliste

/** Nachricht merken oder die Markierung entfernen. Aktualisiert $m und ruft danach $done() auf. */
export async function toggleBookmark(m, done) {
  const on = !m.bookmarked;
  try {
    if (on) await api.put(`/api/messages/${m.id}/bookmark`, {});
    else await api.del(`/api/messages/${m.id}/bookmark`);
    m.bookmarked = on;
    done?.();
    toast(on ? 'Gemerkt. Du findest die Nachricht unter «Gemerkt und Erinnerungen».' : 'Markierung entfernt.', 'success', on ? 3500 : 2000);
  } catch (e) { toast(e.message, 'error'); }
}

// ------------------------------------------------------------- Erinnerungen

async function setReminder(m, when, done) {
  try {
    const res = await api.put(`/api/messages/${m.id}/reminder`, { remind_at: isoOf(when) });
    m.reminder_at = res.reminder.remind_at;
    done?.();
    toast(`Erinnerung: ${whenLabel(m.reminder_at)}.`, 'success', 3000);
  } catch (e) { toast(e.message, 'error'); }
}

async function clearReminder(m, done) {
  try {
    await api.del(`/api/messages/${m.id}/reminder`);
    m.reminder_at = null;
    done?.();
    toast('Erinnerung entfernt.', 'success', 2000);
  } catch (e) { toast(e.message, 'error'); }
}

/** Auswahl des Zeitpunkts. $done() wird nach einer Änderung aufgerufen (Ansicht neu zeichnen). */
export function reminderMenu(m, anchor, done) {
  const monday = nextMonday();
  const morning = nextAt(8);
  const morningLabel = `${startOfDay(morning) === startOfDay(new Date()) ? 'Heute' : 'Morgen'}, ${timeOf(morning.toISOString())}`;
  const items = [
    { label: 'In 30 Minuten', icon: 'time-five', onClick: () => setReminder(m, new Date(Date.now() + 30 * MIN), done) },
    { label: 'In 1 Stunde', icon: 'time-five', onClick: () => setReminder(m, new Date(Date.now() + HOUR), done) },
    { label: 'In 3 Stunden', icon: 'time-five', onClick: () => setReminder(m, new Date(Date.now() + 3 * HOUR), done) },
    { label: morningLabel, icon: 'sun', onClick: () => setReminder(m, morning, done) },
    { label: `Montag, ${timeOf(monday.toISOString())}`, icon: 'calendar', onClick: () => setReminder(m, monday, done) },
    { label: 'Eigener Zeitpunkt …', icon: 'edit', onClick: () => customReminderDialog(m, done) },
    m.reminder_at ? { divider: true } : null,
    m.reminder_at ? { label: `Erinnerung entfernen (${whenLabel(m.reminder_at)})`, icon: 'alarm-off', danger: true, onClick: () => clearReminder(m, done) } : null,
  ];
  menu(anchor, items, { align: 'right' });
}

const localInput = (d) => {
  const p = (n) => String(n).padStart(2, '0');
  return `${d.getFullYear()}-${p(d.getMonth() + 1)}-${p(d.getDate())}T${p(d.getHours())}:${p(d.getMinutes())}`;
};

function customReminderDialog(m, done) {
  const start = new Date(Date.now() + HOUR);
  start.setMinutes(Math.ceil(start.getMinutes() / 5) * 5, 0, 0);
  const input = h('input', { type: 'datetime-local', class: 'input', required: true, value: localInput(start), min: localInput(new Date(Date.now() + 2 * MIN)), 'aria-label': 'Zeitpunkt der Erinnerung' });
  const err = h('p', { class: 'mt-2 hidden text-sm text-red-600', role: 'alert' });
  const save = async () => {
    const d = new Date(input.value);
    if (!input.value || Number.isNaN(d.getTime()) || d.getTime() < Date.now() + MIN) {
      err.textContent = 'Bitte wähle einen Zeitpunkt in der Zukunft.';
      err.classList.remove('hidden');
      return;
    }
    dlg.close();
    await setReminder(m, d, done);
  };
  const dlg = modal({
    title: 'Erinnerung festlegen',
    size: 'sm',
    body: h('form', { onsubmit: (e) => { e.preventDefault(); save(); } },
      h('p', { class: 'mb-3 text-sm text-slate-600 dark:text-neutral-300' }, 'Du bekommst zum gewählten Zeitpunkt eine Benachrichtigung zu dieser Nachricht.'),
      h('label', { class: 'label' }, 'Zeitpunkt', input), err),
    footer: [
      h('button', { class: 'btn btn-secondary', type: 'button', onclick: () => dlg.close() }, 'Abbrechen'),
      h('button', { class: 'btn btn-primary', type: 'button', onclick: save }, icon('alarm', 'text-lg'), 'Erinnern'),
    ],
  });
}

// ----------------------------------------------- «Gemerkt und Erinnerungen»

/** Übersicht mit zwei Reitern: Merkliste und offene Erinnerungen. */
export function savedDialog(startTab = 'bookmarks') {
  let tab = startTab;
  const data = { bookmarks: null, reminders: null };
  const tabs = h('div', { class: 'mb-3 flex gap-1', role: 'tablist', 'aria-label': 'Bereiche' });
  const list = h('div', { class: 'space-y-1' });
  const dlg = modal({ title: 'Gemerkt und Erinnerungen', size: 'lg', body: [tabs, list] });

  const open = (row) => {
    dlg.close();
    if (store.conv(row.conversation_id)) store.emit('open-conversation', { id: row.conversation_id, around: row.message_id });
    else toast('Diese Unterhaltung ist nicht mehr verfügbar.', 'warn');
  };
  const convName = (id) => store.conv(id)?.name || 'Unterhaltung';

  async function remove(row) {
    try {
      if (tab === 'bookmarks') await api.del(`/api/messages/${row.message_id}/bookmark`);
      else await api.del(`/api/messages/${row.message_id}/reminder`);
      data[tab] = data[tab].filter((r) => r.message_id !== row.message_id);
      const cached = store.msgs.get(row.conversation_id)?.items.find((x) => x.id === row.message_id);
      if (cached) { if (tab === 'bookmarks') cached.bookmarked = false; else cached.reminder_at = null; store.emit('messages-changed', row.conversation_id); }
      draw();
    } catch (e) { toast(e.message, 'error'); }
  }

  const failed = {};

  function draw() {
    clear(tabs);
    for (const [key, label] of [['bookmarks', 'Gemerkt'], ['reminders', 'Erinnerungen']]) {
      const n = data[key] ? data[key].length : null;
      tabs.append(h('button', {
        type: 'button', role: 'tab', 'aria-selected': String(tab === key),
        class: `rounded-lg px-3 py-1.5 text-sm font-medium transition ${tab === key ? 'bg-accent/10 text-accent' : 'text-slate-500 hover:bg-slate-100 dark:text-neutral-400 dark:hover:bg-neutral-800'}`,
        onclick: () => { tab = key; load(); },
      }, label, n !== null && n > 0 ? h('span', { class: 'ml-1.5 text-xs opacity-70' }, String(n)) : null));
    }
    clear(list);
    const rows = data[tab];
    if (failed[tab]) { list.append(errorState(failed[tab], () => { data[tab] = null; load(); })); return; }
    if (rows === null) { list.append(h('div', { class: 'skeleton h-14 w-full' })); return; }
    if (!rows.length) {
      list.append(h('div', { class: 'py-10 text-center text-sm text-slate-500 dark:text-neutral-400' },
        icon(tab === 'bookmarks' ? 'bookmark' : 'alarm', 'mb-2 block text-4xl opacity-50'),
        tab === 'bookmarks' ? 'Noch nichts gemerkt. Über das Menü «Mehr» einer Nachricht kannst du sie vormerken.' : 'Keine offenen Erinnerungen. Über das Menü «Mehr» einer Nachricht kannst du dich später daran erinnern lassen.'));
      return;
    }
    for (const row of rows) {
      const when = tab === 'reminders' ? `Erinnerung: ${whenLabel(row.remind_at)}` : `Gemerkt ${listTime(row.bookmarked_at)}`;
      list.append(h('div', { class: 'flex items-center gap-1 rounded-xl border border-slate-200 p-1 dark:border-neutral-700' },
        h('button', { type: 'button', class: 'flex min-w-0 flex-1 items-start gap-3 rounded-lg px-2.5 py-2 text-left transition hover:bg-slate-50 dark:hover:bg-neutral-800', onclick: () => open(row), title: fullDate(row.created_at) },
          h('span', { class: 'mt-0.5 flex h-8 w-8 shrink-0 items-center justify-center rounded-full bg-accent/10 text-accent' }, icon(tab === 'bookmarks' ? 'bookmark' : 'alarm', 'text-lg')),
          h('span', { class: 'min-w-0 flex-1' },
            h('span', { class: 'block truncate text-xs text-slate-500 dark:text-neutral-400' }, `${row.sender_name} · ${convName(row.conversation_id)} · ${listTime(row.created_at)}`),
            h('span', { class: 'block truncate text-sm' }, row.preview),
            h('span', { class: 'block text-xs text-accent' }, when))),
        h('button', { type: 'button', class: 'btn-icon shrink-0', 'aria-label': tab === 'bookmarks' ? 'Markierung entfernen' : 'Erinnerung entfernen', title: tab === 'bookmarks' ? 'Markierung entfernen' : 'Erinnerung entfernen', onclick: () => remove(row) }, icon('x'))));
    }
  }

  async function load() {
    delete failed[tab];
    draw();
    try {
      const res = await api.get(tab === 'bookmarks' ? '/api/bookmarks' : '/api/reminders');
      data[tab] = tab === 'bookmarks' ? res.bookmarks : res.reminders;
    } catch (e) {
      failed[tab] = e.message;
    }
    draw();
  }

  load();
  // Die Zähler des anderen Reiters im Hintergrund nachladen
  const other = tab === 'bookmarks' ? 'reminders' : 'bookmarks';
  api.get(other === 'bookmarks' ? '/api/bookmarks' : '/api/reminders').then((res) => { data[other] = other === 'bookmarks' ? res.bookmarks : res.reminders; draw(); }).catch(() => {});
  return dlg;
}
