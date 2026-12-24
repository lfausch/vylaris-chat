// Verwaltungsseiten im Pop-up des Messengers: Rückweg ausblenden und dem Messenger Bescheid geben.
(() => {
  'use strict';
  if (window.top === window.self) return;
  document.documentElement.classList.add('in-popup');
  const tell = (type) => window.parent.postMessage({ type }, window.location.origin);
  window.addEventListener('submit', (e) => { if (!e.defaultPrevented && e.target.method === 'post') tell('vc-admin-changed'); });
  document.addEventListener('keydown', (e) => { if (e.key === 'Escape' && !e.defaultPrevented) tell('vc-admin-close'); });
  // Alles ausserhalb der Verwaltung darf nicht eingebettet werden und öffnet in einem eigenen Tab.
  document.addEventListener('click', (e) => {
    const a = e.target.closest?.('a[href]');
    if (a && !a.target && !a.hasAttribute('download') && !/\/admin(\/|$)/.test(new URL(a.href).pathname)) { a.target = '_blank'; a.rel = 'noopener'; }
  }, true);
})();
