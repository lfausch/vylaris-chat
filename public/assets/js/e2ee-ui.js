// Oberfläche der Ende-zu-Ende-Verschlüsselung: Einrichten, Entsperren, Sicherheitsnummern, Hinweise in Unterhaltungen.

import { store } from './store.js';
import { e2ee, MIN_PASSPHRASE, fingerprint } from './e2ee.js';
import { h, icon, clear } from './util.js';
import { modal, toast } from './ui.js';

const inputCls = 'input';

function passField(label, autocomplete = 'new-password') {
  const id = `pf-${Math.random().toString(36).slice(2, 8)}`;
  const input = h('input', { class: inputCls, type: 'password', id, autocomplete, spellcheck: 'false' });
  return { input, node: h('div', { class: 'mb-3' }, h('label', { class: 'label', for: id }, label), input) };
}

function errBox() {
  const box = h('div', { class: 'mb-3 hidden rounded-xl bg-red-50 px-3 py-2 text-sm text-red-700 dark:bg-red-950/40 dark:text-red-300', role: 'alert' });
  return { node: box, show: (m) => { box.textContent = m; box.classList.remove('hidden'); }, hide: () => box.classList.add('hidden') };
}

function rememberBox() {
  const cb = h('input', { type: 'checkbox', checked: true, class: 'mt-0.5 h-4 w-4 rounded border-slate-300 text-accent focus:ring-accent' });
  return { input: cb, node: h('label', { class: 'mb-3 flex items-start gap-2 text-sm' }, cb, h('span', {}, 'Auf diesem Gerät entsperrt lassen. Der Schlüssel wird in diesem Browser gespeichert, damit du die Passphrase nicht jedes Mal eingeben musst.')) };
}

// ------------------------------------------------------------------ Einrichten

export function setupDialog({ onDone, skippable = true } = {}) {
  const p1 = passField('Passphrase');
  const p2 = passField('Passphrase wiederholen');
  const rem = rememberBox();
  const err = errBox();
  const ack = h('input', { type: 'checkbox', class: 'mt-0.5 h-4 w-4 rounded border-slate-300 text-accent focus:ring-accent' });
  const go = h('button', { class: 'btn btn-primary', type: 'button' }, icon('lock-alt', 'text-lg'), 'Verschlüsselung einrichten');
  const dlg = modal({
    title: 'Ende-zu-Ende-Verschlüsselung einrichten',
    size: 'md',
    body: h('div', {},
      h('p', { class: 'mb-3 text-sm text-slate-600 dark:text-neutral-300' }, 'Deine Nachrichten und Dateien werden auf deinem Gerät verschlüsselt. Nur du und die Mitglieder der Unterhaltung können sie lesen. Auch der Server und die Administration nicht.'),
      h('div', { class: 'mb-4 rounded-xl border border-amber-300 bg-amber-50 px-3 py-2.5 text-sm text-amber-900 dark:border-amber-700/60 dark:bg-amber-950/30 dark:text-amber-200' },
        h('strong', {}, 'Wichtig: '), 'Die Passphrase kann nicht zurückgesetzt werden. Wer sie vergisst, kann bisherige verschlüsselte Nachrichten nicht mehr lesen. Auch die Administration kann dir nicht helfen. Wähle eine Passphrase, die du dir merken kannst, und bewahre sie sicher auf.'),
      p1.node, p2.node, rem.node, err.node,
      h('label', { class: 'flex items-start gap-2 text-sm' }, ack, h('span', {}, 'Ich habe verstanden, dass ich meine Passphrase nicht wiederherstellen kann.'))),
    footer: [skippable ? h('button', { class: 'btn btn-ghost', type: 'button', onclick: () => dlg.close() }, 'Später') : null, go],
  });
  go.addEventListener('click', async () => {
    err.hide();
    if (p1.input.value.length < MIN_PASSPHRASE) return err.show(`Die Passphrase muss mindestens ${MIN_PASSPHRASE} Zeichen lang sein.`);
    if (p1.input.value !== p2.input.value) return err.show('Die beiden Passphrasen stimmen nicht überein.');
    if (!ack.checked) return err.show('Bitte bestätige den Hinweis zur Passphrase.');
    go.disabled = true;
    try {
      await e2ee.setup(p1.input.value, rem.input.checked);
      dlg.close('ok');
      toast('Verschlüsselung eingerichtet.', 'success', 3000);
      store.emit('e2ee-changed');
      e2ee.servePending();
      onDone?.();
    } catch (e) { err.show(e.message || 'Die Einrichtung ist fehlgeschlagen.'); go.disabled = false; }
  });
  setTimeout(() => p1.input.focus(), 50);
  return dlg;
}

// ------------------------------------------------------------------- Entsperren

export function unlockDialog({ onDone } = {}) {
  const p = passField('Passphrase', 'current-password');
  const rem = rememberBox();
  const err = errBox();
  const go = h('button', { class: 'btn btn-primary', type: 'button' }, icon('lock-open-alt', 'text-lg'), 'Entsperren');
  const dlg = modal({
    title: 'Verschlüsselung entsperren',
    body: h('div', {},
      h('p', { class: 'mb-3 text-sm text-slate-600 dark:text-neutral-300' }, 'Auf diesem Gerät ist deine Verschlüsselung noch gesperrt. Gib deine Passphrase ein, um verschlüsselte Nachrichten zu lesen und zu schreiben.'),
      p.node, rem.node, err.node,
      h('button', { class: 'text-sm text-accent underline', type: 'button', onclick: () => { dlg.close(); resetDialog(); } }, 'Passphrase vergessen?')),
    footer: [h('button', { class: 'btn btn-ghost', type: 'button', onclick: () => dlg.close() }, 'Später'), go],
  });
  const submit = async () => {
    err.hide();
    go.disabled = true;
    try {
      await e2ee.unlock(p.input.value, rem.input.checked);
      dlg.close('ok');
      toast('Entsperrt.', 'success', 2000);
      onDone ? onDone() : location.reload();
    } catch (e) { err.show(e.message); go.disabled = false; }
  };
  go.addEventListener('click', submit);
  p.input.addEventListener('keydown', (e) => { if (e.key === 'Enter') submit(); });
  setTimeout(() => p.input.focus(), 50);
  return dlg;
}

// -------------------------------------------------------------------- Zurücksetzen

export function resetDialog() {
  const p = passField('Dein Konto-Passwort', 'current-password');
  const err = errBox();
  const go = h('button', { class: 'btn btn-danger', type: 'button' }, 'Schlüssel zurücksetzen');
  const dlg = modal({
    title: 'Verschlüsselung zurücksetzen',
    body: h('div', {},
      h('p', { class: 'mb-3 text-sm text-slate-600 dark:text-neutral-300' }, 'Dein Schlüsselpaar wird gelöscht und du richtest die Verschlüsselung danach neu ein. Nachrichten, die vor dem Zurücksetzen verschlüsselt gesendet wurden, bleiben für dich unlesbar, bis andere Mitglieder dir ihre Schlüssel erneut freigeben. Das geschieht automatisch, sobald diese online sind.'),
      p.node, err.node),
    footer: [h('button', { class: 'btn btn-ghost', type: 'button', onclick: () => dlg.close() }, 'Abbrechen'), go],
  });
  go.addEventListener('click', async () => {
    err.hide();
    go.disabled = true;
    try {
      await e2ee.reset(p.input.value);
      dlg.close('ok');
      toast('Schlüssel zurückgesetzt. Bitte richte die Verschlüsselung neu ein.', 'success', 4000);
      setupDialog({ onDone: () => location.reload() });
    } catch (e) { err.show(e.message); go.disabled = false; }
  });
  setTimeout(() => p.input.focus(), 50);
}

// --------------------------------------------------------------- Passphrase ändern

export function changePassphraseDialog() {
  const o = passField('Bisherige Passphrase', 'current-password');
  const n1 = passField('Neue Passphrase');
  const n2 = passField('Neue Passphrase wiederholen');
  const err = errBox();
  const go = h('button', { class: 'btn btn-primary', type: 'button' }, 'Passphrase ändern');
  const dlg = modal({
    title: 'Passphrase ändern',
    body: h('div', {}, o.node, n1.node, n2.node, err.node),
    footer: [h('button', { class: 'btn btn-ghost', type: 'button', onclick: () => dlg.close() }, 'Abbrechen'), go],
  });
  go.addEventListener('click', async () => {
    err.hide();
    if (n1.input.value !== n2.input.value) return err.show('Die beiden neuen Passphrasen stimmen nicht überein.');
    go.disabled = true;
    try {
      await e2ee.changePassphrase(o.input.value, n1.input.value);
      dlg.close('ok');
      toast('Passphrase geändert.', 'success', 3000);
    } catch (e) { err.show(e.message); go.disabled = false; }
  });
  setTimeout(() => o.input.focus(), 50);
}

// ---------------------------------------------------------------- Sicherheitsnummern

export async function verifyDialog(cid) {
  const st = await e2ee.refresh(cid, true);
  const detail = store.members.get(cid);
  const names = new Map((detail?.members || []).map((m) => [m.id, m.display_name]));
  const list = h('ul', { class: 'divide-y divide-slate-200 dark:divide-neutral-800' });
  for (const m of st?.members || []) {
    const you = m.user_id === store.me.id;
    const fp = m.public_key ? await fingerprint(m.public_key) : null;
    list.append(h('li', { class: 'py-2.5' },
      h('p', { class: 'text-sm font-medium' }, you ? 'Du' : (names.get(m.user_id) || `Person ${m.user_id}`)),
      fp ? h('p', { class: 'mt-0.5 break-words font-mono text-xs leading-5 text-slate-600 dark:text-neutral-300' }, fp)
        : h('p', { class: 'mt-0.5 text-xs text-slate-500' }, 'Hat die Verschlüsselung noch nicht eingerichtet.')));
  }
  modal({
    title: 'Sicherheitsnummern prüfen',
    body: h('div', {},
      h('p', { class: 'mb-3 text-sm text-slate-600 dark:text-neutral-300' }, 'Vergleiche diese Nummern mit den Personen persönlich oder über einen anderen Weg, zum Beispiel am Telefon. Stimmen sie überein, kann niemand die Verschlüsselung zwischen euch unbemerkt umgehen.'),
      list),
  });
}

/** Warnung, wenn sich der Schlüssel einer Person geändert hat. */
export function keyChangeDialog(changes) {
  const detailNames = new Map();
  for (const d of store.members.values()) for (const m of d.members || []) detailNames.set(m.id, m.display_name);
  const body = h('div', {}, h('p', { class: 'mb-3 text-sm text-slate-600 dark:text-neutral-300' }, 'Die Sicherheitsnummer folgender Personen hat sich geändert. Das passiert, wenn jemand die Verschlüsselung zurücksetzt oder ein neues Gerät mit neuem Schlüssel nutzt. In seltenen Fällen kann es auch ein Angriff sein. Frage die Person über einen anderen Weg, ob sie ihre Verschlüsselung zurückgesetzt hat.'));
  const list = h('ul', { class: 'mb-2 space-y-3' });
  body.append(list);
  (async () => {
    for (const c of changes) {
      list.append(h('li', { class: 'rounded-xl border border-slate-200 p-3 text-xs dark:border-neutral-700' },
        h('p', { class: 'mb-1 text-sm font-medium' }, detailNames.get(c.user_id) || `Person ${c.user_id}`),
        h('p', { class: 'text-slate-500' }, 'Bisher'), h('p', { class: 'mb-1 break-words font-mono' }, await fingerprint(c.old)),
        h('p', { class: 'text-slate-500' }, 'Neu'), h('p', { class: 'break-words font-mono' }, await fingerprint(c.now))));
    }
  })();
  const trust = h('button', { class: 'btn btn-primary', type: 'button' }, 'Neuen Schlüssel vertrauen');
  const dlg = modal({ title: 'Sicherheitsnummer hat sich geändert', body, footer: [h('button', { class: 'btn btn-ghost', type: 'button', onclick: () => dlg.close() }, 'Nicht vertrauen'), trust] });
  trust.addEventListener('click', async () => {
    for (const c of changes) await e2ee.pin(c.user_id, c.now);
    dlg.close('ok');
    e2ee.servePending();
    store.emit('e2ee-changed');
  });
}

// -------------------------------------------------------------- Einstellungen

export async function securityPanel(pane) {
  const st = e2ee.status;
  const wrap = h('section', { class: 'mb-6 rounded-2xl border border-slate-200 p-4 dark:border-neutral-800' });
  pane.append(wrap);
  wrap.append(h('h3', { class: 'mb-1 flex items-center gap-2 text-sm font-semibold' }, icon('lock-alt', 'text-lg text-accent'), 'Ende-zu-Ende-Verschlüsselung'));
  if (e2ee.mode === 'off' && st === 'off') {
    wrap.append(h('p', { class: 'text-sm text-slate-600 dark:text-neutral-300' }, 'Die Ende-zu-Ende-Verschlüsselung ist von der Administration ausgeschaltet.'));
    return;
  }
  if (st === 'none') {
    wrap.append(h('p', { class: 'mb-3 text-sm text-slate-600 dark:text-neutral-300' }, 'Noch nicht eingerichtet. Neue Nachrichten werden erst verschlüsselt, wenn du eine Passphrase festgelegt hast.'),
      h('button', { class: 'btn btn-primary btn-sm', type: 'button', onclick: () => setupDialog({ onDone: () => { clear(pane); securityPanel(pane); } }) }, icon('lock-alt', 'text-base'), 'Jetzt einrichten'));
  } else if (st === 'locked') {
    wrap.append(h('p', { class: 'mb-3 text-sm text-slate-600 dark:text-neutral-300' }, 'Auf diesem Gerät gesperrt. Entsperre mit deiner Passphrase.'),
      h('button', { class: 'btn btn-primary btn-sm', type: 'button', onclick: () => unlockDialog() }, icon('lock-open-alt', 'text-base'), 'Entsperren'));
  } else {
    const fp = e2ee.publicKey ? await fingerprint(e2ee.publicKey) : '';
    wrap.append(
      h('p', { class: 'mb-3 text-sm text-slate-600 dark:text-neutral-300' }, 'Aktiv. Nachrichten und Dateien werden auf deinem Gerät verschlüsselt, bevor sie den Server erreichen.'),
      h('p', { class: 'label' }, 'Deine Sicherheitsnummer'),
      h('p', { class: 'mb-3 break-words font-mono text-xs leading-5 text-slate-700 dark:text-neutral-200' }, fp),
      h('div', { class: 'flex flex-wrap gap-2' },
        h('button', { class: 'btn btn-secondary btn-sm', type: 'button', onclick: () => changePassphraseDialog() }, 'Passphrase ändern'),
        h('button', { class: 'btn btn-secondary btn-sm', type: 'button', onclick: async () => { await e2ee.forgetDevice(); toast('Dieses Gerät ist beim nächsten Laden gesperrt.', 'info', 3500); } }, 'Auf diesem Gerät sperren'),
        h('button', { class: 'btn btn-ghost btn-sm text-red-600', type: 'button', onclick: () => resetDialog() }, 'Schlüssel zurücksetzen')));
  }
  wrap.append(h('div', { class: 'mt-4 border-t border-slate-200 pt-3 text-xs text-slate-500 dark:border-neutral-800 dark:text-neutral-400' },
    h('p', { class: 'mb-1 font-medium text-slate-600 dark:text-neutral-300' }, 'Nicht Ende-zu-Ende-verschlüsselt'),
    'Linkvorschauen (die Adresse wird vom Server abgerufen), Unterhaltungen mit dem KI-Assistenten und der Chat in Videokonferenzen. Umfragen, Termine und Systemmeldungen sowie Angaben wie Mitglieder, Zeitpunkte und Dateigrössen sind für den Server sichtbar. Diese Fälle sind in der Oberfläche gekennzeichnet.'));
}

// ------------------------------------------------------------- Hinweis im Chat

/** Zeigt über dem Eingabefeld, ob und warum eine Unterhaltung verschlüsselt ist. */
export async function conversationNotice(cid) {
  const conv = store.conv(cid);
  if (!conv || conv.type === 'channel') return null;
  const r = e2ee.status === 'ready' || e2ee.status === 'locked' || e2ee.status === 'none' ? await noticeFor(cid) : null;
  return r;
}

async function noticeFor(cid) {
  const conv = store.conv(cid);
  const mk = (tone, ic, text, action) => ({ tone, icon: ic, text, action });
  if (e2ee.mode === 'off') return mk('warn', 'lock-open-alt', 'Nicht Ende-zu-Ende-verschlüsselt: Die Verschlüsselung ist vom Administrator ausgeschaltet.');
  if (conv?.has_ai) return mk('warn', 'lock-open-alt', 'Nicht Ende-zu-Ende-verschlüsselt: Der KI-Assistent in dieser Unterhaltung liest Nachrichten mit.');
  if (e2ee.status === 'none') return mk('warn', 'lock-open-alt', 'Nicht Ende-zu-Ende-verschlüsselt: Du hast die Verschlüsselung noch nicht eingerichtet.', ['Einrichten', () => setupDialog({ onDone: () => store.emit('e2ee-changed') })]);
  if (e2ee.status === 'locked') return mk('warn', 'lock-alt', 'Verschlüsselung gesperrt. Entsperre sie, um Nachrichten zu lesen und zu schreiben.', ['Entsperren', () => unlockDialog()]);
  const st = await e2ee.refresh(cid);
  if (!st) return null;
  if (!st.eligible) return mk('warn', 'lock-open-alt', 'Nicht Ende-zu-Ende-verschlüsselt: Der KI-Assistent in dieser Unterhaltung liest Nachrichten mit.');
  const prep = st.epoch > 0 && !st.rotate && (await e2ee.convKey(cid, st.epoch, false));
  if (st.epoch > 0 && !st.rotate && !prep) return mk('warn', 'time', 'Dir fehlt noch der Schlüssel dieser Unterhaltung. Er wird freigegeben, sobald ein anderes Mitglied online ist.');
  const detail = store.members.get(cid);
  const missing = (st.members || []).filter((m) => !m.public_key && m.user_id !== store.me.id);
  const names = missing.map((m) => (detail?.members || []).find((x) => x.id === m.user_id)?.display_name || 'Mitglied');
  return mk('ok', 'lock-alt', `Ende-zu-Ende-verschlüsselt${names.length ? `. Noch nicht eingerichtet: ${names.join(', ')}. Diese Personen können neue Nachrichten erst nach der Einrichtung lesen` : ''}.`, ['Sicherheitsnummern', () => verifyDialog(cid)]);
}

export function noticeNode(n) {
  if (!n) return null;
  const tone = n.tone === 'ok' ? 'text-emerald-700 dark:text-emerald-300' : 'text-amber-700 dark:text-amber-300';
  return h('div', { class: `flex items-start gap-2 px-4 pb-1 pt-1.5 text-xs ${tone}`, role: 'note', 'data-e2ee-notice': n.tone },
    icon(n.icon, 'mt-px shrink-0 text-base'),
    h('span', { class: 'min-w-0 flex-1' }, n.text),
    n.action ? h('button', { class: 'shrink-0 font-medium underline', type: 'button', onclick: n.action[1] }, n.action[0]) : null);
}

// ------------------------------------------------------------------- Start

let timer = null;
let bannerEl = null;

function showBanner() {
  bannerEl?.remove();
  bannerEl = null;
  const host = document.getElementById('sidebar');
  if (!host || (e2ee.status !== 'none' && e2ee.status !== 'locked')) return;
  let dismissed = false;
  try { dismissed = sessionStorage.getItem('vl.e2ee.banner') === '0'; } catch { /* egal */ }
  const required = e2ee.mode === 'required';
  if (dismissed && !required) return;
  const none = e2ee.status === 'none';
  bannerEl = h('div', { class: 'flex shrink-0 items-start gap-2 border-b border-amber-200 bg-amber-50 px-3 py-2 text-xs text-amber-900 dark:border-amber-900/50 dark:bg-amber-950/30 dark:text-amber-200', role: 'status', 'data-e2ee-banner': e2ee.status },
    icon(none ? 'lock-open-alt' : 'lock-alt', 'mt-px shrink-0 text-base'),
    h('span', { class: 'min-w-0 flex-1' }, none ? 'Ende-zu-Ende-Verschlüsselung ist noch nicht eingerichtet.' : 'Die Verschlüsselung ist auf diesem Gerät gesperrt.'),
    h('button', { class: 'shrink-0 font-semibold underline', type: 'button', onclick: () => (none ? setupDialog({ skippable: !required }) : unlockDialog()) }, none ? 'Einrichten' : 'Entsperren'),
    required ? null : h('button', { class: 'shrink-0 opacity-70 hover:opacity-100', type: 'button', 'aria-label': 'Hinweis ausblenden', onclick: () => { try { sessionStorage.setItem('vl.e2ee.banner', '0'); } catch { /* egal */ } bannerEl?.remove(); } }, icon('x', 'text-base')));
  host.prepend(bannerEl);
}

export async function startE2ee() {
  e2ee.onKeyChange = (changes) => keyChangeDialog(changes);
  showBanner();
  const arm = () => {
    clearInterval(timer);
    if (e2ee.status === 'ready') {
      e2ee.servePending();
      timer = setInterval(() => { if (!document.hidden && e2ee.status === 'ready') e2ee.servePending(); }, 45000);
    }
  };
  arm();
  store.on('e2ee-changed', () => { showBanner(); arm(); });
}
