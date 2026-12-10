// Seitenleiste: Breite per Ziehen oder Pfeiltasten verstellen, ein-/ausklappen (nur Geräte ab Desktop-Breite, nur dieses Gerät).

const MIN = 240;
const MAX = 520;
const DEFAULT = 336;

const save = (k, v) => { try { localStorage.setItem(k, v); } catch { /* ohne Speicher weiter */ } };

function setWidth(px, persist = true) {
  const w = Math.max(MIN, Math.min(MAX, Math.round(px)));
  document.documentElement.style.setProperty('--sidebar-w', `${w}px`);
  if (persist) save('vl.sidebar-w', String(w));
  return w;
}

const currentWidth = () => parseInt(getComputedStyle(document.documentElement).getPropertyValue('--sidebar-w'), 10) || DEFAULT;

export function isCollapsed() { return document.documentElement.dataset.sidebar === 'collapsed'; }

export function toggleSidebar(force) {
  const on = force === undefined ? !isCollapsed() : force;
  if (on) document.documentElement.dataset.sidebar = 'collapsed'; else delete document.documentElement.dataset.sidebar;
  save('vl.sidebar-collapsed', on ? '1' : '0');
  document.dispatchEvent(new CustomEvent('sidebar-collapse', { detail: on }));
}

/** Zieh-Griff am rechten Rand der Seitenleiste. */
export function initResizer(sidebar) {
  const handle = document.createElement('div');
  handle.className = 'sb-handle';
  handle.setAttribute('role', 'separator');
  handle.setAttribute('aria-orientation', 'vertical');
  handle.setAttribute('aria-label', 'Breite der Seitenleiste ändern');
  handle.setAttribute('aria-valuemin', String(MIN));
  handle.setAttribute('aria-valuemax', String(MAX));
  handle.tabIndex = 0;
  handle.title = 'Ziehen zum Verändern, Doppelklick zum Zurücksetzen';
  const sync = () => handle.setAttribute('aria-valuenow', String(Math.round(sidebar.getBoundingClientRect().width)));
  let startX = 0;
  let startW = 0;
  const move = (e) => { setWidth(startW + e.clientX - startX, false); sync(); };
  const up = () => {
    document.removeEventListener('pointermove', move);
    document.removeEventListener('pointerup', up);
    document.body.classList.remove('select-none');
    save('vl.sidebar-w', String(Math.round(sidebar.getBoundingClientRect().width)));
  };
  handle.addEventListener('pointerdown', (e) => {
    if (isCollapsed()) return;
    e.preventDefault();
    startX = e.clientX;
    startW = sidebar.getBoundingClientRect().width;
    document.body.classList.add('select-none');
    document.addEventListener('pointermove', move);
    document.addEventListener('pointerup', up);
  });
  handle.addEventListener('dblclick', () => { setWidth(DEFAULT); sync(); });
  handle.addEventListener('keydown', (e) => {
    if (e.key === 'ArrowLeft' || e.key === 'ArrowRight') { e.preventDefault(); setWidth(currentWidth() + (e.key === 'ArrowRight' ? 16 : -16)); sync(); }
    if (e.key === 'Home') { e.preventDefault(); setWidth(DEFAULT); sync(); }
  });
  sidebar.append(handle);
  sync();
}
