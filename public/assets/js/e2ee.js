// Ende-zu-Ende-Verschlüsselung im Browser (WebCrypto). Der Server sieht nur Chiffretext, öffentliche Schlüssel und umhüllte Schlüssel.
//
// Aufbau:
//  - Jede Person hat ein ECDH-Schlüsselpaar (P-256). Der private Schlüssel liegt nur umhüllt auf dem Server (AES-GCM, Schlüssel aus der
//    Passphrase per PBKDF2) und auf entsperrten Geräten als nicht exportierbarer CryptoKey in IndexedDB.
//  - Jede Unterhaltung hat pro «Generation» (epoch) einen zufälligen AES-256-Schlüssel. Er wird für jedes Mitglied per
//    ephemeralem ECDH und HKDF umhüllt. Bei Austritt eines Mitglieds wird die Generation erhöht.
//  - Nachrichten: AES-GCM, zusätzliche authentisierte Daten = Version, Unterhaltung, Generation und Absender.
//  - Anhänge: eigener AES-GCM-Schlüssel je Datei, der Schlüssel steht im verschlüsselten Nachrichteninhalt.

import { api } from './api.js';
import { store } from './store.js';
import { url } from './util.js';

const te = new TextEncoder();
const td = new TextDecoder();
const PBKDF2_ITER = 600000;
export const MIN_PASSPHRASE = 10;

// ---------------------------------------------------------------- Hilfen

function b64(buf) {
  const bytes = buf instanceof Uint8Array ? buf : new Uint8Array(buf);
  let s = '';
  for (let i = 0; i < bytes.length; i += 0x8000) s += String.fromCharCode(...bytes.subarray(i, i + 0x8000));
  return btoa(s);
}
function unb64(s) {
  const bin = atob(s);
  const out = new Uint8Array(bin.length);
  for (let i = 0; i < bin.length; i++) out[i] = bin.charCodeAt(i);
  return out;
}
const rnd = (n) => crypto.getRandomValues(new Uint8Array(n));
const subtle = () => {
  if (!globalThis.crypto?.subtle) throw new E2eeError('Dieser Browser unterstützt die Verschlüsselung nicht (benötigt HTTPS).', 'unsupported');
  return crypto.subtle;
};

export class E2eeError extends Error {
  constructor(message, code = 'error', data = {}) {
    super(message);
    this.code = code;
    this.data = data;
  }
}

/** Sicherheitsnummer: SHA-256 des öffentlichen Schlüssels, in Zifferngruppen. */
export async function fingerprint(pubB64) {
  const d = new Uint8Array(await subtle().digest('SHA-256', unb64(pubB64)));
  const groups = [];
  for (let i = 0; i < 24; i += 2) groups.push(String(((d[i] << 8) | d[i + 1]) % 100000).padStart(5, '0'));
  return groups.join(' ');
}

// -------------------------------------------------------------- IndexedDB

let dbp = null;
function db() {
  if (!dbp) {
    dbp = new Promise((resolve, reject) => {
      const req = indexedDB.open('vl-e2ee', 1);
      req.onupgradeneeded = () => {
        req.result.createObjectStore('device');
        req.result.createObjectStore('pins');
      };
      req.onsuccess = () => resolve(req.result);
      req.onerror = () => reject(req.error);
    });
  }
  return dbp;
}
async function idb(storeName, mode, fn) {
  try {
    const d = await db();
    return await new Promise((resolve, reject) => {
      const tx = d.transaction(storeName, mode);
      const r = fn(tx.objectStore(storeName));
      tx.oncomplete = () => resolve(r?.result);
      tx.onerror = () => reject(tx.error);
    });
  } catch { return undefined; }
}

// ----------------------------------------------------------------- Zustand

const S = {
  /** off | none | locked | ready */
  status: 'off',
  mode: 'optional',
  meId: 0,
  pub: null,
  version: 1,
  wrappedPrivate: null,
  priv: null, // CryptoKey (ECDH, nicht exportierbar)
  keyRecords: new Map(), // "cid:epoch" -> umhüllter Schlüssel (Umschlag-JSON)
  keys: new Map(), // "cid:epoch" -> CryptoKey (AES-GCM)
  convState: new Map(), // cid -> { at, state }
  loading: new Map(), // cid -> Promise
};
const kid = (c, e) => `${c}:${e}`;
const meta = new Map(); // Anhangs-ID -> { name, mime, size, ... , k }

export const e2ee = {
  get status() { return S.status; },
  get mode() { return S.mode; },
  get ready() { return S.status === 'ready'; },
  get publicKey() { return S.pub; },
  attachmentMeta: (id) => meta.get(id) || null,

  // --------------------------------------------------------------- Start

  async init(me, mode, prefetched = null) {
    S.meId = me.id;
    S.mode = mode || 'optional';
    let st;
    try { st = prefetched || await api.get('/api/e2ee/status'); } catch { S.status = 'off'; return S.status; }
    if (!st) { S.status = 'off'; return S.status; }
    S.mode = st.mode;
    S.keyRecords.clear();
    S.keys.clear();
    S.convState.clear();
    for (const k of st.keys || []) S.keyRecords.set(kid(k.conversation_id, k.epoch), k.wrapped_key);
    if (!st.has_keys) {
      S.status = S.mode === 'off' ? 'off' : 'none';
      return S.status;
    }
    S.pub = st.public_key;
    S.version = st.key_version || 1;
    S.wrappedPrivate = st.wrapped_private;
    const dev = await idb('device', 'readonly', (os) => os.get(`u${S.meId}`));
    if (dev && dev.pub === S.pub && dev.priv) {
      S.priv = dev.priv;
      S.status = 'ready';
    } else {
      S.status = 'locked';
    }
    return S.status;
  },

  /** Wird von app.js nach dem Start gesetzt: entschlüsselt Antworten des Servers. */
  install() {
    api.afterResponse = (data) => (S.status === 'ready' || S.status === 'locked' ? e2ee.decryptTree(data) : data);
  },

  // ---------------------------------------------------------- Schlüsselpaar

  async setup(passphrase, remember = true) {
    checkPassphrase(passphrase);
    const sub = subtle();
    const pair = await sub.generateKey({ name: 'ECDH', namedCurve: 'P-256' }, true, ['deriveBits']);
    const pub = b64(await sub.exportKey('raw', pair.publicKey));
    const pkcs8 = new Uint8Array(await sub.exportKey('pkcs8', pair.privateKey));
    const wrapped = await wrapWithPassphrase(passphrase, pkcs8);
    pkcs8.fill(0);
    await api.post('/api/e2ee/setup', { public_key: pub, wrapped_private: JSON.stringify(wrapped) });
    const st = await api.get('/api/e2ee/status');
    S.pub = pub;
    S.version = st.key_version || 1;
    S.wrappedPrivate = st.wrapped_private;
    // Nicht exportierbare Kopie für den laufenden Betrieb
    S.priv = await importPrivate(await unwrapWithPassphrase(passphrase, JSON.parse(st.wrapped_private)));
    S.status = 'ready';
    if (remember) await idb('device', 'readwrite', (os) => os.put({ pub, priv: S.priv }, `u${S.meId}`));
    return pub;
  },

  async unlock(passphrase, remember = true) {
    if (!S.wrappedPrivate) throw new E2eeError('Die Verschlüsselung ist nicht eingerichtet.', 'none');
    let pkcs8;
    try { pkcs8 = await unwrapWithPassphrase(passphrase, JSON.parse(S.wrappedPrivate)); } catch { throw new E2eeError('Die Passphrase ist falsch.', 'passphrase'); }
    S.priv = await importPrivate(pkcs8);
    S.status = 'ready';
    if (remember) await idb('device', 'readwrite', (os) => os.put({ pub: S.pub, priv: S.priv }, `u${S.meId}`));
  },

  async changePassphrase(oldPass, newPass) {
    checkPassphrase(newPass);
    let pkcs8;
    try { pkcs8 = await unwrapWithPassphrase(oldPass, JSON.parse(S.wrappedPrivate)); } catch { throw new E2eeError('Die bisherige Passphrase ist falsch.', 'passphrase'); }
    const wrapped = await wrapWithPassphrase(newPass, pkcs8);
    await api.put('/api/e2ee/keys', { wrapped_private: JSON.stringify(wrapped) });
    S.wrappedPrivate = JSON.stringify(wrapped);
  },

  async reset(password) {
    await api.post('/api/e2ee/reset', { password });
    await this.forgetDevice();
    S.status = S.mode === 'off' ? 'off' : 'none';
    S.pub = null;
    S.priv = null;
    S.wrappedPrivate = null;
    S.keyRecords.clear();
    S.keys.clear();
    S.convState.clear();
  },

  async forgetDevice() {
    await idb('device', 'readwrite', (os) => os.delete(`u${S.meId}`));
  },

  async hasDeviceKey() {
    return !!(await idb('device', 'readonly', (os) => os.get(`u${S.meId}`)));
  },

  // ------------------------------------------------- Unterhaltungsschlüssel

  async convKey(cid, epoch, refresh = true) {
    const id = kid(cid, epoch);
    if (S.keys.has(id)) return S.keys.get(id);
    if (!S.priv) return null;
    if (!S.keyRecords.has(id) && refresh) await this.refresh(cid);
    const rec = S.keyRecords.get(id);
    if (!rec) return null;
    try {
      const key = await unwrapConvKey(JSON.parse(rec), cid, epoch);
      S.keys.set(id, key);
      return key;
    } catch { return null; }
  },

  /** Zustand und Schlüssel einer Unterhaltung vom Server holen (kurz zwischengespeichert). */
  async refresh(cid, force = false) {
    const c = S.convState.get(cid);
    if (!force && c && Date.now() - c.at < 4000) return c.state;
    if (S.loading.has(cid)) return S.loading.get(cid);
    const p = (async () => {
      try {
        const st = await api.get(`/api/conversations/${cid}/e2ee`);
        for (const k of st.keys || []) S.keyRecords.set(kid(cid, k.epoch), k.wrapped_key);
        S.convState.set(cid, { at: Date.now(), state: st });
        return st;
      } catch { return c?.state || null; } finally { S.loading.delete(cid); }
    })();
    S.loading.set(cid, p);
    return p;
  },

  /** Bekannter Zustand ohne Netzwerk (für Anzeigen). */
  cached(cid) { return S.convState.get(cid)?.state || null; },

  /**
   * Bereitet das Verschlüsseln in einer Unterhaltung vor.
   * @returns {Promise<{encrypted:true,epoch:number}|{encrypted:false,reason:string}>}
   * Gründe: off, ai, ineligible, none (noch nicht eingerichtet), locked, nokey (Schlüssel noch nicht freigegeben)
   */
  async prepare(cid, { forceFresh = false } = {}) {
    if (S.mode === 'off') return { encrypted: false, reason: 'off' };
    const conv = store.conv(cid);
    if (conv?.has_ai) return { encrypted: false, reason: 'ai' };
    if (conv && !['direct', 'group', 'notes'].includes(conv.type)) return { encrypted: false, reason: 'ineligible' };
    if (S.status === 'none') return { encrypted: false, reason: 'none' };
    if (S.status === 'locked') return { encrypted: false, reason: 'locked' };
    if (S.status !== 'ready') return { encrypted: false, reason: 'off' };
    let st = await this.refresh(cid, forceFresh);
    if (!st) return { encrypted: false, reason: 'error' };
    if (!st.eligible || st.mode === 'off') return { encrypted: false, reason: st.eligible ? 'off' : 'ai' };
    if (st.epoch > 0 && !st.rotate) {
      if (await this.convKey(cid, st.epoch, false)) return { encrypted: true, epoch: st.epoch };
      st = await this.refresh(cid, true);
      if (st.epoch > 0 && !st.rotate && (await this.convKey(cid, st.epoch, false))) return { encrypted: true, epoch: st.epoch };
      if (st.epoch > 0 && !st.rotate) return { encrypted: false, reason: 'nokey' };
    }
    // Neue Generation einführen (erste Nutzung oder nach Austritt eines Mitglieds)
    try {
      const epoch = await this.rotate(cid, st);
      return { encrypted: true, epoch };
    } catch (e) {
      if (e.status === 409) {
        st = await this.refresh(cid, true);
        if (st.epoch > 0 && !st.rotate && (await this.convKey(cid, st.epoch, false))) return { encrypted: true, epoch: st.epoch };
      }
      if (e instanceof E2eeError) throw e;
      return { encrypted: false, reason: 'error' };
    }
  },

  async rotate(cid, st) {
    const epoch = st.epoch + 1;
    const raw = rnd(32);
    const members = st.members.filter((m) => m.public_key);
    if (!members.some((m) => m.user_id === S.meId)) throw new E2eeError('Dein Schlüssel ist nicht hinterlegt.', 'error');
    await assertTrusted(members);
    const wraps = [];
    for (const m of members) wraps.push({ user_id: m.user_id, key_version: m.key_version, wrapped_key: JSON.stringify(await wrapConvKey(raw, m.public_key, cid, epoch, m.user_id)) });
    await api.post(`/api/conversations/${cid}/e2ee/keys`, { epoch, new_epoch: true, wraps });
    const key = await crypto.subtle.importKey('raw', raw, 'AES-GCM', true, ['encrypt', 'decrypt']);
    S.keys.set(kid(cid, epoch), key);
    const mine = wraps.find((w) => w.user_id === S.meId);
    S.keyRecords.set(kid(cid, epoch), mine.wrapped_key);
    S.convState.delete(cid);
    raw.fill(0);
    return epoch;
  },

  /** Freigaben für Mitglieder nachholen, die ihre Verschlüsselung später eingerichtet haben, sowie Erneuerung nach Austritten. */
  async servePending() {
    if (S.status !== 'ready') return 0;
    let done = 0;
    let res;
    try { res = await api.get('/api/e2ee/pending'); } catch { return 0; }
    for (const p of res.pending || []) {
      try {
        const st = await this.refresh(p.conversation_id, true);
        if (!st?.eligible) continue;
        if (p.rotate) {
          await this.rotate(p.conversation_id, st);
          done++;
          continue;
        }
        const targets = p.targets.filter((t) => t.public_key);
        if (!targets.length) continue;
        await assertTrusted(targets);
        // Alle Generationen, die ich kenne, für die Zielpersonen umhüllen (Verlauf bleibt lesbar)
        for (let epoch = 1; epoch <= p.epoch; epoch++) {
          const key = await this.convKey(p.conversation_id, epoch, false);
          if (!key) continue;
          const raw = new Uint8Array(await exportRaw(p.conversation_id, epoch));
          const wraps = [];
          for (const t of targets) wraps.push({ user_id: t.user_id, key_version: t.key_version, wrapped_key: JSON.stringify(await wrapConvKey(raw, t.public_key, p.conversation_id, epoch, t.user_id)) });
          raw.fill(0);
          await api.post(`/api/conversations/${p.conversation_id}/e2ee/keys`, { epoch, new_epoch: false, wraps });
        }
        done++;
      } catch (e) {
        if (e instanceof E2eeError && e.code === 'keychange') e2ee.onKeyChange?.(e.data.changes);
      }
    }
    return done;
  },

  // --------------------------------------------------------------- Nachrichten

  async encryptPayload(cid, epoch, payload) {
    const key = await this.convKey(cid, epoch, false);
    if (!key) throw new E2eeError('Der Unterhaltungsschlüssel fehlt.', 'nokey');
    const iv = rnd(12);
    const ct = new Uint8Array(await crypto.subtle.encrypt({ name: 'AES-GCM', iv, additionalData: te.encode(`vl1|${cid}|${epoch}|${S.meId}`) }, key, te.encode(JSON.stringify(payload))));
    const out = new Uint8Array(12 + ct.length);
    out.set(iv);
    out.set(ct, 12);
    return b64(out);
  },

  /**
   * Fertige Sendedaten einer Textnachricht.
   * @param {Array} attachments Einträge { id, key, name, mime, size, width, height, voice, duration_ms }
   */
  async buildSend(cid, epoch, text, attachments = [], mentionIds = []) {
    const payload = { v: 1, t: text, s: S.meId, a: attachments.map((a) => ({ id: a.id, k: a.key, n: a.name, m: a.mime, z: a.size, w: a.width || null, h: a.height || null, vo: a.voice ? 1 : 0, d: a.duration_ms || null })) };
    return { body: await this.encryptPayload(cid, epoch, payload), e2ee_epoch: epoch, mention_ids: mentionIds };
  },

  async decryptPayload(enc) {
    const key = await this.convKey(enc.c, enc.e);
    if (!key) throw new E2eeError('Schlüssel fehlt', 'nokey');
    const raw = unb64(enc.b);
    if (raw.length < 29) throw new E2eeError('Ungültig', 'bad');
    const pt = await crypto.subtle.decrypt({ name: 'AES-GCM', iv: raw.subarray(0, 12), additionalData: te.encode(`vl1|${enc.c}|${enc.e}|${enc.s}`) }, key, raw.subarray(12));
    const p = JSON.parse(td.decode(pt));
    if (p.s !== enc.s) throw new E2eeError('Absender stimmt nicht', 'bad');
    return p;
  },

  /** Antwortobjekte des Servers entschlüsseln (in place). */
  async decryptTree(root) {
    const jobs = [];
    const walk = (n) => {
      if (!n || typeof n !== 'object') return;
      if (Array.isArray(n)) { for (const x of n) walk(x); return; }
      if (n.enc && typeof n.enc === 'object' && n.enc.b) jobs.push(decryptNode(n));
      else if (typeof n.body === 'string' && n.body.startsWith('e2ee1:') && n.conversation_id) jobs.push(decryptDraftNode(n));
      for (const k of Object.keys(n)) if (k !== 'enc') walk(n[k]);
    };
    walk(root);
    if (jobs.length) await Promise.all(jobs);
    return root;
  },

  // ------------------------------------------------------------------- Dateien

  async encryptFile(cid, file) {
    const raw = rnd(32);
    const key = await crypto.subtle.importKey('raw', raw, 'AES-GCM', false, ['encrypt']);
    const iv = rnd(12);
    const ct = new Uint8Array(await crypto.subtle.encrypt({ name: 'AES-GCM', iv, additionalData: te.encode(`vl1f|${cid}`) }, key, await file.arrayBuffer()));
    const out = new Uint8Array(12 + ct.length);
    out.set(iv);
    out.set(ct, 12);
    return { blob: new Blob([out], { type: 'application/octet-stream' }), key: b64(raw) };
  },

  /** Verschlüsselten Anhang laden und entschlüsseln. */
  async fetchAttachment(a, url) {
    if (!a._k) throw new E2eeError('Der Dateischlüssel fehlt.', 'nokey');
    const res = await fetch(url, { credentials: 'same-origin' });
    if (!res.ok) throw new E2eeError('Die Datei konnte nicht geladen werden.', 'error');
    const raw = new Uint8Array(await res.arrayBuffer());
    const key = await crypto.subtle.importKey('raw', unb64(a._k), 'AES-GCM', false, ['decrypt']);
    const pt = await crypto.subtle.decrypt({ name: 'AES-GCM', iv: raw.subarray(0, 12), additionalData: te.encode(`vl1f|${a.conversation_id || a._cid}`) }, key, raw.subarray(12));
    return new Blob([pt], { type: (a.mime || 'application/octet-stream').split(';')[0] });
  },

  // ------------------------------------------------------------------ Entwürfe

  /** Entwurfstext für den Server. null = nicht speichern. */
  async draftBody(cid, text) {
    if (!text) return text;
    const st = this.cached(cid);
    if (!st || st.epoch < 1 || !st.eligible) return text;
    const key = await this.convKey(cid, st.epoch, false);
    if (!key) return null;
    const iv = rnd(12);
    const ct = new Uint8Array(await crypto.subtle.encrypt({ name: 'AES-GCM', iv, additionalData: te.encode(`vl1d|${cid}|${st.epoch}|${S.meId}`) }, key, te.encode(text)));
    const out = new Uint8Array(12 + ct.length);
    out.set(iv);
    out.set(ct, 12);
    return `e2ee1:${st.epoch}:${b64(out)}`;
  },

  // -------------------------------------------------------------- Vertrauen

  async pinned(uid) {
    return idb('pins', 'readonly', (os) => os.get(`${S.meId}:${uid}`));
  },
  async pin(uid, pub) {
    await idb('pins', 'readwrite', (os) => os.put(pub, `${S.meId}:${uid}`));
  },
  onKeyChange: null,
};

// --------------------------------------------------------------- Kryptografie

function checkPassphrase(p) {
  if (typeof p !== 'string' || p.length < MIN_PASSPHRASE) throw new E2eeError(`Die Passphrase muss mindestens ${MIN_PASSPHRASE} Zeichen lang sein.`, 'weak');
}

async function passKey(passphrase, salt, iter) {
  const base = await subtle().importKey('raw', te.encode(passphrase.normalize('NFKC')), 'PBKDF2', false, ['deriveKey']);
  return subtle().deriveKey({ name: 'PBKDF2', hash: 'SHA-256', salt, iterations: iter }, base, { name: 'AES-GCM', length: 256 }, false, ['encrypt', 'decrypt']);
}
async function wrapWithPassphrase(passphrase, pkcs8) {
  const salt = rnd(16);
  const iv = rnd(12);
  const key = await passKey(passphrase, salt, PBKDF2_ITER);
  const ct = await subtle().encrypt({ name: 'AES-GCM', iv, additionalData: te.encode('vl1|private') }, key, pkcs8);
  return { v: 1, n: PBKDF2_ITER, s: b64(salt), i: b64(iv), c: b64(ct) };
}
async function unwrapWithPassphrase(passphrase, env) {
  const key = await passKey(passphrase, unb64(env.s), Number(env.n) || PBKDF2_ITER);
  return new Uint8Array(await subtle().decrypt({ name: 'AES-GCM', iv: unb64(env.i), additionalData: te.encode('vl1|private') }, key, unb64(env.c)));
}
function importPrivate(pkcs8) {
  return subtle().importKey('pkcs8', pkcs8, { name: 'ECDH', namedCurve: 'P-256' }, false, ['deriveBits']);
}

async function hkdfKey(sharedBits, info) {
  const base = await subtle().importKey('raw', sharedBits, 'HKDF', false, ['deriveKey']);
  return subtle().deriveKey({ name: 'HKDF', hash: 'SHA-256', salt: new Uint8Array(32), info: te.encode(info) }, base, { name: 'AES-GCM', length: 256 }, false, ['encrypt', 'decrypt']);
}

async function wrapConvKey(raw, recipientPubB64, cid, epoch, recipientId) {
  const sub = subtle();
  const eph = await sub.generateKey({ name: 'ECDH', namedCurve: 'P-256' }, false, ['deriveBits']);
  const rpub = await sub.importKey('raw', unb64(recipientPubB64), { name: 'ECDH', namedCurve: 'P-256' }, false, []);
  const shared = await sub.deriveBits({ name: 'ECDH', public: rpub }, eph.privateKey, 256);
  const info = `vl1|wrap|${cid}|${epoch}|${recipientId}`;
  const key = await hkdfKey(shared, info);
  const iv = rnd(12);
  const ct = await sub.encrypt({ name: 'AES-GCM', iv, additionalData: te.encode(info) }, key, raw);
  return { v: 1, e: b64(await sub.exportKey('raw', eph.publicKey)), i: b64(iv), c: b64(ct), w: S.meId };
}

async function unwrapConvKey(env, cid, epoch) {
  const sub = subtle();
  const epub = await sub.importKey('raw', unb64(env.e), { name: 'ECDH', namedCurve: 'P-256' }, false, []);
  const shared = await sub.deriveBits({ name: 'ECDH', public: epub }, S.priv, 256);
  const info = `vl1|wrap|${cid}|${epoch}|${S.meId}`;
  const key = await hkdfKey(shared, info);
  const raw = await sub.decrypt({ name: 'AES-GCM', iv: unb64(env.i), additionalData: te.encode(info) }, key, unb64(env.c));
  return sub.importKey('raw', raw, 'AES-GCM', true, ['encrypt', 'decrypt']);
}

async function exportRaw(cid, epoch) {
  return crypto.subtle.exportKey('raw', S.keys.get(kid(cid, epoch)));
}

/**
 * Vertrauen auf erste Verwendung (TOFU): Der erste gesehene Schlüssel einer Person wird gemerkt.
 * Ändert er sich, wird nichts umhüllt, bis die Änderung bestätigt wurde.
 */
async function assertTrusted(members) {
  const changes = [];
  for (const m of members) {
    if (m.user_id === S.meId) continue;
    const known = await e2ee.pinned(m.user_id);
    if (known === undefined) await e2ee.pin(m.user_id, m.public_key);
    else if (known !== m.public_key) changes.push({ user_id: m.user_id, old: known, now: m.public_key });
  }
  if (changes.length) throw new E2eeError('Die Sicherheitsnummer einer Person hat sich geändert.', 'keychange', { changes });
}

// ------------------------------------------------------------- Entschlüsseln

const oneLine = (s, n) => String(s).replace(/\s+/g, ' ').trim().slice(0, n);

async function decryptNode(n) {
  const enc = n.enc;
  delete n.enc;
  if ((enc.f || 'body') === 'body') Object.defineProperty(n, '_enc', { value: enc, enumerable: false, writable: true, configurable: true });
  const field = enc.f || 'body';
  try {
    const p = await e2ee.decryptPayload(enc);
    const t = String(p.t ?? '');
    const atts = Array.isArray(p.a) ? p.a : [];
    for (const m of atts) meta.set(m.id, { name: m.n, mime: m.m, size: m.z, width: m.w, height: m.h, voice: !!m.vo, duration_ms: m.d, k: m.k, cid: enc.c });
    if (field === 'body') {
      n.body = t;
      n.e2ee = true;
      n._pa = atts;
      for (const a of n.attachments || []) applyMeta(a, enc.c);
    } else if (field === 'text') {
      n.text = oneLine(t, 140) || (atts.length ? (atts[0].vo ? 'Sprachnachricht' : 'Anhang') : '');
    } else if (field === 'preview') {
      n.preview = oneLine(t, 160) || (atts.length ? (atts[0].vo ? 'Sprachnachricht' : 'Anhang') : 'Nachricht');
    }
  } catch {
    if (field === 'body') { n.body = ''; n.e2ee = true; n.undecryptable = true; for (const a of n.attachments || []) applyMeta(a, enc.c); }
    else if (field === 'text') n.text = 'Verschlüsselte Nachricht';
    else n.preview = 'Verschlüsselte Nachricht';
  }
}

function applyMeta(a, cid) {
  a._cid = cid;
  const m = meta.get(a.id);
  if (!m) {
    if (a.e2ee) { a.name = 'Verschlüsselte Datei'; a.is_image = false; }
    return;
  }
  a.name = m.name || 'Datei';
  a.mime = m.mime || 'application/octet-stream';
  a.size = m.size || a.size;
  a.width = m.width;
  a.height = m.height;
  a.voice = m.voice;
  a.duration_ms = m.duration_ms;
  a.is_image = /^image\/(png|jpe?g|gif|webp)$/i.test(a.mime);
  a._k = m.k;
}

async function decryptDraftNode(n) {
  const m = /^e2ee1:(\d+):(.+)$/.exec(n.body);
  if (!m) return;
  try {
    const cid = n.conversation_id;
    const epoch = Number(m[1]);
    const key = await e2ee.convKey(cid, epoch);
    const raw = unb64(m[2]);
    const pt = await crypto.subtle.decrypt({ name: 'AES-GCM', iv: raw.subarray(0, 12), additionalData: te.encode(`vl1d|${cid}|${epoch}|${S.meId}`) }, key, raw.subarray(12));
    n.body = td.decode(pt);
  } catch { n.body = ''; }
}

/** Erwähnungen (@name) in Mitglieder-IDs übersetzen, da der Server den Text nicht lesen kann. */
export function mentionIds(text, members) {
  const names = new Set();
  const re = /(?<![\w@])@([A-Za-z0-9][A-Za-z0-9._-]{1,39})/gu;
  for (let m = re.exec(text); m; m = re.exec(text)) names.add(m[1].toLowerCase());
  if (!names.size) return [];
  return (members || []).filter((u) => u.id !== S.meId && names.has(String(u.username).toLowerCase())).map((u) => u.id);
}

/** Anhangseintrag aus verschlüsseltem Upload (für buildSend). */
export function attachmentEntry(attachment, key, file, extra = {}) {
  return { id: attachment.id, key, name: file.name || extra.name || 'Datei', mime: file.type || 'application/octet-stream', size: file.size, ...extra };
}

// ------------------------------------------------------------ Senden (gemeinsam)

const BLOCK = {
  none: 'Diese Unterhaltung ist verschlüsselt. Richte zuerst deine Verschlüsselung ein (Einstellungen, Sicherheit).',
  locked: 'Diese Unterhaltung ist verschlüsselt. Entsperre zuerst deine Verschlüsselung.',
  nokey: 'Der Schlüssel dieser Unterhaltung wurde dir noch nicht freigegeben. Versuche es gleich noch einmal.',
  error: 'Die Verschlüsselung ist gerade nicht erreichbar. Versuche es gleich noch einmal.',
};

/** Mitglieder (mit Benutzernamen) einer Unterhaltung für Erwähnungen. */
async function membersOf(cid) {
  let d = store.members.get(cid);
  if (!d) {
    try { d = (await api.get(`/api/conversations/${cid}`)).conversation; store.members.set(cid, d); } catch { d = null; }
  }
  return d?.members || [];
}

/**
 * Felder für das Senden einer Nachricht: verschlüsselt, wenn die Unterhaltung es zulässt, sonst Klartext (Ausnahmen).
 * Wirft einen Fehler mit verständlichem Text, wenn eine verschlüsselte Unterhaltung nicht bedient werden kann.
 * @param {Array} entries Anhangseinträge aus uploadAttachment (nur verschlüsselte, sonst null)
 */
export async function sendFields(cid, text, entries = []) {
  const prep = await e2ee.prepare(cid);
  if (prep.encrypted) {
    const ids = mentionIds(text, await membersOf(cid));
    const f = await e2ee.buildSend(cid, prep.epoch, text, entries.filter(Boolean), ids);
    return { fields: f, encrypted: true };
  }
  if (['none', 'locked', 'nokey', 'error'].includes(prep.reason)) {
    const st = e2ee.cached(cid) || (await e2ee.refresh(cid, true));
    if (st && st.eligible && (st.epoch > 0 || st.mode === 'required')) throw new E2eeError(BLOCK[prep.reason] || BLOCK.error, prep.reason);
  }
  return { fields: { body: text }, encrypted: false, reason: prep.reason };
}

/** Bearbeiten einer verschlüsselten Nachricht: gleiche Anhänge, neuer Text. */
export async function editFields(cid, text, rawAttachments) {
  const prep = await e2ee.prepare(cid);
  if (!prep.encrypted) throw new E2eeError(BLOCK[prep.reason] || BLOCK.error, prep.reason);
  const payload = { v: 1, t: text, s: S.meId, a: rawAttachments || [] };
  return { body: await e2ee.encryptPayload(cid, prep.epoch, payload), e2ee_epoch: prep.epoch, mention_ids: mentionIds(text, await membersOf(cid)) };
}

/**
 * Anhang hochladen, im Browser verschlüsselt, wenn die Unterhaltung es zulässt.
 * @returns {Promise<{attachment:object, entry:object|null}>}
 */
export async function uploadAttachment(cid, file, { voice = false, duration_ms = 0, onProgress } = {}) {
  const prep = await e2ee.prepare(cid);
  if (prep.encrypted) {
    const enc = await e2ee.encryptFile(cid, file);
    const res = await api.upload(`/api/conversations/${cid}/uploads`, new File([enc.blob], 'verschluesselt.bin', { type: 'application/octet-stream' }), onProgress, 'file', { e2ee: 1 });
    return { attachment: res.attachment, entry: { id: res.attachment.id, key: enc.key, name: file.name || (voice ? 'Sprachnachricht' : 'Datei'), mime: file.type || 'application/octet-stream', size: file.size, voice, duration_ms } };
  }
  if (['none', 'locked', 'nokey', 'error'].includes(prep.reason)) {
    const st = e2ee.cached(cid) || (await e2ee.refresh(cid, true));
    if (st && st.eligible && (st.epoch > 0 || st.mode === 'required')) throw new E2eeError(BLOCK[prep.reason] || BLOCK.error, prep.reason);
  }
  const extra = voice ? { voice: 1, duration_ms } : null;
  const res = await api.upload(`/api/conversations/${cid}/uploads`, file, onProgress, 'file', extra);
  return { attachment: res.attachment, entry: null };
}

/** Nachrichten im Browser weiterleiten (Inhalt wird entschlüsselt und für das Ziel neu verschlüsselt). */
export async function forwardMessages(msgs, targetIds) {
  for (const m of msgs) {
    if (m.undecryptable) throw new E2eeError('Eine verschlüsselte Nachricht kann nicht weitergeleitet werden, weil der Schlüssel fehlt.', 'nokey');
    for (const tid of targetIds) {
      const entries = [];
      const ids = [];
      for (const a of m.attachments || []) {
        let blob;
        if (a._k) blob = await e2ee.fetchAttachment(a, url(`files/${a.id}?download=1`));
        else {
          const r = await fetch(url(`files/${a.id}?download=1`), { credentials: 'same-origin' });
          if (!r.ok) throw new E2eeError('Ein Anhang konnte nicht geladen werden.', 'error');
          blob = await r.blob();
        }
        const f = new File([blob], a.name || 'Datei', { type: (a.mime || blob.type || 'application/octet-stream').split(';')[0] });
        const up = await uploadAttachment(tid, f, { voice: !!a.voice, duration_ms: a.duration_ms || 0 });
        ids.push(up.attachment.id);
        entries.push(up.entry);
      }
      const { fields } = await sendFields(tid, m.body || '', entries);
      await api.post(`/api/conversations/${tid}/messages`, { ...fields, attachment_ids: ids, forwarded: true, client_uid: crypto.randomUUID() });
    }
  }
}
