// Befehlsleiste (Strg+K): Unterhaltungen, Personen und Aktionen in einem Feld.

import { api } from './api.js';
import { store } from './store.js';
import { h, icon, clear, convAvatar, userAvatar, debounce } from './util.js';
import { closeMenu } from './ui.js';

let open = null;

const norm = (s) => String(s || '').toLowerCase().normalize('NFD').replace(/[̀-ͯ]/g, '');

export function closePalette() { open?.close(); }

/** @param {{actions: Array<{label:string,icon:string,hint?:string,run:()=>void,keywords?:string}>, openConversation:(id:number)=>void, openDirect:(u:object)=>void, searchMessages:(q:string)=>void}} api2 */
export function openPalette({ actions, openConversation, openDirect, searchMessages }) {
  if (open) { open.close(); return; }
  closeMenu();
  const prevFocus = document.activeElement;
  const input = h('input', {
    type: 'text', class: 'w-full bg-transparent px-1 py-3 text-base outline-none placeholder:text-slate-400', placeholder: 'Unterhaltung, Person oder Aktion …',
    'aria-label': 'Befehlsleiste', role: 'combobox', 'aria-expanded': 'true', 'aria-controls': 'palette-list', autocomplete: 'off', spellcheck: 'false',
  });
  const list = h('ul', { id: 'palette-list', role: 'listbox', class: 'scroll-thin max-h-[50vh] overflow-y-auto p-2' });
  const box = h('div', { class: 'w-full max-w-xl overflow-hidden rounded-2xl bg-white shadow-pop ring-1 ring-slate-200 dark:bg-neutral-900 dark:ring-neutral-700', role: 'dialog', 'aria-modal': 'true', 'aria-label': 'Befehlsleiste' },
    h('div', { class: 'flex items-center gap-2 border-b border-slate-200 px-4 dark:border-neutral-800' }, icon('search', 'text-xl text-slate-500 dark:text-neutral-400'), input, h('kbd', { class: 'kbd' }, 'Esc')),
    list,
    h('div', { class: 'flex items-center gap-4 border-t border-slate-200 px-4 py-2 text-[11px] text-slate-500 dark:border-neutral-800 dark:text-neutral-400' },
      h('span', {}, h('kbd', { class: 'kbd' }, '↑↓'), ' wählen'), h('span', {}, h('kbd', { class: 'kbd' }, 'Enter'), ' öffnen'), h('span', { class: 'ml-auto' }, 'Tipp: „>“ zeigt nur Aktionen')));
  const wrap = h('div', { class: 'fixed inset-0 z-[96] flex items-start justify-center bg-slate-950/50 p-4 pt-[12vh]', onmousedown: (e) => { if (e.target === wrap) close(); } }, box);
  document.body.append(wrap);

  let items = [];
  let idx = 0;
  let people = [];
  let seq = 0;

  const paint = () => {
    clear(list);
    if (!items.length) { list.append(h('li', { class: 'px-3 py-6 text-center text-sm text-slate-500' }, 'Keine Treffer')); return; }
    let group = '';
    items.forEach((it, i) => {
      if (it.group !== group) { group = it.group; list.append(h('li', { role: 'presentation', class: 'px-3 pb-1 pt-2 text-[11px] font-semibold uppercase tracking-wider text-slate-500 dark:text-neutral-400' }, group)); }
      list.append(h('li', {
        role: 'option', id: `pal-${i}`, 'aria-selected': String(i === idx), dataset: { palette: it.group },
        class: `flex cursor-pointer items-center gap-3 rounded-xl px-3 py-2 text-sm ${i === idx ? 'bg-accent/10 text-slate-900 dark:text-white' : 'hover:bg-slate-100 dark:hover:bg-neutral-800'}`,
        onmousemove: () => { if (idx !== i) { idx = i; mark(); } }, onclick: () => run(it),
      }, it.lead, h('span', { class: 'min-w-0 flex-1 truncate' }, it.label), it.hint ? h('span', { class: 'shrink-0 text-xs text-slate-500 dark:text-neutral-400' }, it.hint) : null));
    });
    input.setAttribute('aria-activedescendant', `pal-${idx}`);
  };
  const mark = () => {
    list.querySelectorAll('[role=option]').forEach((li, i) => {
      const on = i === idx;
      li.setAttribute('aria-selected', String(on));
      li.classList.toggle('bg-accent/10', on);
    });
    list.querySelector(`#pal-${idx}`)?.scrollIntoView({ block: 'nearest' });
    input.setAttribute('aria-activedescendant', `pal-${idx}`);
  };

  const build = () => {
    const raw = input.value.trim();
    const onlyActions = raw.startsWith('>');
    const q = norm(onlyActions ? raw.slice(1) : raw);
    const out = [];
    if (!onlyActions) {
      const convs = store.sorted().filter((c) => !q || norm(c.name).includes(q)).slice(0, q ? 8 : 6);
      for (const c of convs) out.push({ group: 'Unterhaltungen', label: c.name, hint: c.unread > 0 ? `${c.unread} ungelesen` : '', lead: convAvatar(c, 'xs', false), run: () => openConversation(c.id) });
      if (q) {
        const have = new Set(store.sorted().filter((c) => c.type === 'direct' && c.other).map((c) => c.other.id));
        for (const u of people.filter((p) => !have.has(p.id) && p.id !== store.me.id).slice(0, 5)) out.push({ group: 'Personen', label: u.display_name, hint: `@${u.username}`, lead: userAvatar(u, 'xs', false), run: () => openDirect(u) });
      }
    }
    for (const a of actions.filter((x) => !q || norm(`${x.label} ${x.keywords || ''}`).includes(q))) out.push({ group: 'Aktionen', label: a.label, hint: a.hint || '', lead: icon(a.icon, 'text-xl text-slate-500'), run: a.run });
    if (!onlyActions && raw.length >= 2) out.push({ group: 'Suche', label: `Nachrichten und Dateien durchsuchen: „${raw}“`, lead: icon('search-alt', 'text-xl text-slate-500'), run: () => searchMessages(raw) });
    items = out;
    idx = Math.min(idx, Math.max(0, items.length - 1));
    paint();
  };

  const fetchPeople = debounce(async () => {
    const q = input.value.trim();
    if (q.length < 2 || q.startsWith('>')) { people = []; build(); return; }
    const mine = ++seq;
    try { const r = await api.get(`/api/users?q=${encodeURIComponent(q)}`); if (mine === seq) { people = r.users || []; build(); } } catch { /* nur lokale Treffer */ }
  }, 200);

  function run(it) { close(); setTimeout(() => it.run(), 0); }
  function close() {
    wrap.remove();
    document.removeEventListener('keydown', onKey, true);
    open = null;
    if (prevFocus && document.contains(prevFocus)) prevFocus.focus?.();
  }
  function onKey(e) {
    if (e.key === 'Escape') { e.preventDefault(); e.stopPropagation(); close(); return; }
    if (e.key === 'ArrowDown' || e.key === 'ArrowUp') { e.preventDefault(); if (items.length) { idx = (idx + (e.key === 'ArrowDown' ? 1 : -1) + items.length) % items.length; mark(); } return; }
    if (e.key === 'Enter') { e.preventDefault(); if (items[idx]) run(items[idx]); return; }
    if (e.key === 'Tab') { e.preventDefault(); }
  }
  input.addEventListener('input', () => { idx = 0; build(); fetchPeople(); });
  document.addEventListener('keydown', onKey, true);
  open = { close };
  build();
  input.focus();
}
