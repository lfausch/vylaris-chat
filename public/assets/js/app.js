// Einstiegspunkt: Start-Daten laden, Oberfläche zusammensetzen, Tastenkürzel, Deep-Links.

import { api } from './api.js';
import { store } from './store.js';
import { h, icon, state, clear } from './util.js';
import { skeletonList, toast, closeMenu } from './ui.js';
import { initChat, openConversation } from './chat.js';
import { initSidebar, focusSearch, openDirect, searchFor, logout } from './sidebar.js';
import { initResizer, toggleSidebar } from './layout.js';
import { openPalette } from './palette.js';
import { initDetails } from './details.js';
import { initThreads, loadDrafts } from './collab.js';
import { startPolling, refreshTitle } from './poll.js';
import { initViewport } from './viewport.js';
import { acceptCall } from './meets.js';
import { registerServiceWorker, syncPush, clearBadge } from './push.js';
import { newChatDialog, shortcutsDialog, settingsDialog, applyDensity, loadDensity, applyAccent } from './dialogs.js';
import { adminDialog } from './admin-popup.js';
import { savedDialog } from './comfort.js';
import { markRead, closeConversation } from './chat.js';
import { showStartCard } from './start.js';
import { startTour } from './tour.js';
import { e2ee } from './e2ee.js';
import { startE2ee } from './e2ee-ui.js';

state.base = document.querySelector('meta[name="app-base"]')?.content || '';
const app = document.getElementById('app');

function fatal(message) {
  clear(app);
  app.append(h('div', { class: 'flex h-full flex-col items-center justify-center gap-4 p-8 text-center' },
    icon('error-circle', 'text-5xl text-red-500'),
    h('h1', { class: 'text-lg font-semibold' }, 'Der Messenger konnte nicht geladen werden'),
    h('p', { class: 'max-w-sm text-sm text-slate-600 dark:text-neutral-400' }, message),
    h('button', { class: 'btn btn-primary', onclick: () => location.reload() }, icon('refresh', 'text-lg'), 'Erneut versuchen')));
}

function buildLayout() {
  clear(app);
  const sidebar = h('aside', { id: 'sidebar', class: 'relative flex w-full shrink-0 flex-col border-r border-slate-200/80 bg-white lg:flex lg:w-[var(--sidebar-w,21rem)] dark:border-neutral-800 dark:bg-neutral-900', 'aria-label': 'Unterhaltungen' });
  const main = h('main', { id: 'main', class: 'hidden min-w-0 flex-1 bg-white lg:flex dark:bg-neutral-900' });
  const details = h('aside', { id: 'details', class: 'hidden', 'aria-label': 'Details' });
  const thread = h('aside', { id: 'thread', class: 'hidden', 'aria-label': 'Thread' });
  app.append(h('div', { class: 'flex h-full w-full overflow-hidden' }, sidebar, main, details, thread));
  return { sidebar, main, details, thread };
}

function applyResponsive(parts) {
  const chat = store.mobileView === 'chat';
  parts.sidebar.classList.toggle('hidden', chat);
  parts.sidebar.classList.toggle('flex', !chat);
  parts.main.classList.toggle('hidden', !chat);
  parts.main.classList.toggle('flex', chat);
  // ab lg immer beides sichtbar
  parts.sidebar.classList.add('lg:flex');
  parts.main.classList.add('lg:flex');
  if (chat) parts.sidebar.classList.remove('lg:hidden');
}

function applyDetails(parts) {
  const open = store.detailsOpen && !!store.activeId && !store.thread;
  parts.details.className = open
    ? 'fixed inset-y-0 right-0 z-40 flex w-full max-w-sm shrink-0 flex-col border-l border-slate-200 bg-white shadow-pop xl:static xl:w-80 xl:max-w-none xl:shadow-none dark:border-neutral-800 dark:bg-neutral-900'
    : 'hidden';
  if (!open) clear(parts.details);
}

function applyThread(parts) {
  const open = !!store.thread && !!store.activeId;
  parts.thread.className = open
    ? 'fixed inset-y-0 right-0 z-40 flex w-full max-w-md shrink-0 flex-col border-l border-slate-200 bg-white shadow-pop xl:static xl:w-96 xl:max-w-none xl:shadow-none dark:border-neutral-800 dark:bg-neutral-900'
    : 'hidden';
  if (!open) clear(parts.thread);
}

function navigate(delta) {
  const list = [...store.sorted({ archived: false, type: store.tab === 'groups' ? 'group' : 'direct' })];
  if (!list.length) return;
  const i = list.findIndex((c) => c.id === store.activeId);
  const next = list[(i + delta + list.length) % list.length];
  if (next) openConversation(next.id);
}

function commandPalette() {
  const theme = (v) => { window.__setTheme?.(v); api.patch('/api/me/settings', { theme: v }).catch(() => {}); };
  const actions = [
    { label: 'Neue Unterhaltung', icon: 'edit-alt', hint: 'Strg+Alt+N', run: () => newChatDialog(), keywords: 'chat nachricht schreiben' },
    { label: 'Neue Gruppe erstellen', icon: 'group', run: () => newChatDialog('group') },
    { label: 'Gemerkt und Erinnerungen', icon: 'bookmarks', run: () => savedDialog(), keywords: 'merkliste lesezeichen' },
    { label: 'Alle Unterhaltungen als gelesen markieren', icon: 'check-double', run: async () => { for (const c of [...store.conversations.values()]) if (c.unread > 0) await markRead(c.id); toast('Alles als gelesen markiert.', 'success', 2000); } },
    { label: 'Seitenleiste ein-/ausklappen', icon: 'sidebar', hint: 'Strg+\\', run: () => toggleSidebar() },
    { label: 'Dichte: kompakt', icon: 'collapse-vertical', run: () => { try { localStorage.setItem('vl.density', 'compact'); } catch { /* egal */ } applyDensity('compact'); }, keywords: 'darstellung' },
    { label: 'Dichte: komfortabel', icon: 'expand-vertical', run: () => { try { localStorage.setItem('vl.density', 'comfortable'); } catch { /* egal */ } applyDensity('comfortable'); }, keywords: 'darstellung' },
    { label: 'Design: hell', icon: 'sun', run: () => theme('light'), keywords: 'darstellung farbschema' },
    { label: 'Design: dunkel', icon: 'moon', run: () => theme('dark'), keywords: 'darstellung farbschema' },
    { label: 'Design: System', icon: 'desktop', run: () => theme('system'), keywords: 'darstellung farbschema' },
    { label: 'Einstellungen', icon: 'cog', run: () => settingsDialog() },
    { label: 'Darstellung und Akzentfarbe', icon: 'palette', run: () => settingsDialog('appearance') },
    { label: 'Mein Profil und Status', icon: 'user', run: () => settingsDialog('profile'), keywords: 'statusmeldung' },
    { label: 'Tastenkürzel', icon: 'command', hint: '?', run: () => shortcutsDialog() },
    { label: 'Rundgang starten', icon: 'map', run: () => startTour(), keywords: 'tour hilfe anleitung einführung' },
    { label: 'Erste Schritte anzeigen', icon: 'compass', run: () => { closeConversation(); showStartCard(); }, keywords: 'hilfe anleitung onboarding' },
    ...(store.me.role === 'admin' ? [{ label: 'Administration', icon: 'shield', run: () => adminDialog() }] : []),
    { label: 'Abmelden', icon: 'log-out', run: logout },
  ];
  openPalette({ actions, openConversation: (id) => store.emit('open-conversation', { id }), openDirect, searchMessages: searchFor });
}

function shortcuts() {
  document.addEventListener('keydown', (e) => {
    const mod = e.ctrlKey || e.metaKey;
    if (mod && !e.altKey && e.key.toLowerCase() === 'k') { e.preventDefault(); closeMenu(); commandPalette(); return; }
    if (mod && !e.altKey && e.key === '\\') { e.preventDefault(); toggleSidebar(); return; }
    if (mod && e.altKey && e.key.toLowerCase() === 'n') { e.preventDefault(); newChatDialog(); return; }
    if (e.altKey && !mod && (e.key === 'ArrowUp' || e.key === 'ArrowDown')) { e.preventDefault(); navigate(e.key === 'ArrowDown' ? 1 : -1); return; }
    const t = e.target;
    const typing = t && (t.tagName === 'INPUT' || t.tagName === 'TEXTAREA' || t.tagName === 'SELECT' || t.isContentEditable);
    if (!typing && !mod && !e.altKey && e.key === '?') { e.preventDefault(); shortcutsDialog(); }
  });
}

async function main() {
  const parts = buildLayout();
  parts.sidebar.append(skeletonList(8));

  let boot;
  try {
    let e2eeStatus = null;
    [boot, e2eeStatus] = await Promise.all([api.get('/api/bootstrap'), api.get('/api/e2ee/status').catch(() => null)]);
    boot._e2eeStatus = e2eeStatus;
  } catch (e) {
    fatal(e.message);
    return;
  }
  api.csrf = boot.csrf || api.csrf;
  api.onAuthLost = () => { location.href = `${state.base}/login`; };
  state.me = boot.me;
  e2ee.install();
  await e2ee.init(boot.me, boot.e2ee?.mode, boot._e2eeStatus);
  await e2ee.decryptTree(boot);
  Object.assign(store, {
    me: boot.me, branding: boot.branding, limits: boot.limits, reactions: boot.reactions,
    cursor: boot.cursor, realtime: boot.realtime || 'poll', push: boot.push || null, notificationsUnread: boot.notifications_unread,
  });
  for (const c of boot.conversations) store.upsertConversation(c);
  store.ready = true;
  store.meets = boot.meets || null;

  clear(parts.sidebar);
  initSidebar(parts.sidebar);
  initResizer(parts.sidebar);
  applyDensity(loadDensity());
  if (store.me.settings?.accent_color) applyAccent(store.me.settings.accent_color);
  initChat(parts.main);
  const empty = document.getElementById('chat-empty');
  empty.classList.replace('hidden', 'flex');
  empty.classList.add('flex-1');
  initDetails(parts.details);
  initThreads(parts.thread);
  loadDrafts(boot.drafts);

  store.on('mobile-view', () => applyResponsive(parts));
  store.on('details-toggle', () => applyDetails(parts));
  store.on('active', () => { applyDetails(parts); applyThread(parts); });
  store.on('thread-toggle', () => applyThread(parts));
  store.on('new-chat', () => newChatDialog());
  store.on('conversations', refreshTitle);
  store.on('me-changed', () => { state.me = store.me; });
  store.on('settings', () => { /* Einstellungen sind in store.me.settings aktuell */ });
  applyResponsive(parts);
  refreshTitle();
  shortcuts();

  // Deep-Link ?c=ID&m=ID
  const params = new URLSearchParams(location.search);
  const c = Number(params.get('c'));
  const m = Number(params.get('m')) || null;
  if (c && store.conv(c)) openConversation(c, { around: m, focus: false });
  else if (c) toast('Diese Unterhaltung ist nicht verfügbar.', 'warn');

  // Anruf angenommen, während die App geschlossen war (Benachrichtigung → «Annehmen»)
  const callId = Number(params.get('meeting'));
  if (c && callId) {
    acceptCall(callId, c);
    params.delete('meeting');
    const q = params.toString();
    history.replaceState(null, '', location.pathname + (q ? '?' + q : '') + location.hash);
  }

  initViewport();
  startPolling();
  startE2ee();
  registerServiceWorker().then(() => syncPush());
  clearBadge();
  document.addEventListener('visibilitychange', () => { if (!document.hidden) clearBadge(); });
}

main().catch((e) => { console.error(e); fatal('Unerwarteter Fehler beim Start.'); });
