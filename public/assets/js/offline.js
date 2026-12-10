// Offline lesen: die zuletzt geöffneten Unterhaltungen (je letzte Nachrichten) liegen in IndexedDB dieses Geräts.
// Beim Abmelden wird alles gelöscht. Nur Lesen, Senden bleibt der normalen Warteschlange vorbehalten.

const DB = 'vylaris-offline';
const STORE = 'conv';
const MAX_CONVS = 15;
const MAX_MSGS = 60;

function open() {
  return new Promise((resolve, reject) => {
    if (!('indexedDB' in window)) return reject(new Error('kein IndexedDB'));
    const req = indexedDB.open(DB, 1);
    req.onupgradeneeded = () => req.result.createObjectStore(STORE, { keyPath: 'key' });
    req.onsuccess = () => resolve(req.result);
    req.onerror = () => reject(req.error);
  });
}

const done = (tx) => new Promise((res, rej) => { tx.oncomplete = () => res(); tx.onerror = () => rej(tx.error); tx.onabort = () => rej(tx.error); });
const key = (uid, cid) => `${uid}:${cid}`;

export async function saveConversation(uid, cid, messages) {
  try {
    const clean = messages.filter((m) => !m._pending && !m._failed && m.id).slice(-MAX_MSGS);
    if (!clean.length) return;
    const db = await open();
    const tx = db.transaction(STORE, 'readwrite');
    const st = tx.objectStore(STORE);
    st.put({ key: key(uid, cid), uid, cid, at: Date.now(), messages: clean });
    const all = await new Promise((r) => { const q = st.getAll(); q.onsuccess = () => r(q.result); q.onerror = () => r([]); });
    all.filter((x) => x.uid === uid).sort((a, b) => b.at - a.at).slice(MAX_CONVS).forEach((x) => st.delete(x.key));
    await done(tx);
    db.close();
  } catch { /* Offline-Kopie ist optional */ }
}

export async function loadConversation(uid, cid) {
  try {
    const db = await open();
    const rec = await new Promise((r) => { const q = db.transaction(STORE).objectStore(STORE).get(key(uid, cid)); q.onsuccess = () => r(q.result); q.onerror = () => r(null); });
    db.close();
    return rec || null;
  } catch { return null; }
}

export async function clearOffline() {
  try {
    const db = await open();
    const tx = db.transaction(STORE, 'readwrite');
    tx.objectStore(STORE).clear();
    await done(tx);
    db.close();
  } catch { /* ignorieren */ }
}
