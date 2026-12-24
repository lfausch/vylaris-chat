// Ergänzungen für alle serverseitig gerenderten Seiten (Verwaltung, Anmeldung, Datenschutz).
// Alles ist Zusatz: Ohne dieses Skript funktionieren Formulare und Tabellen unverändert.
(() => {
  'use strict';

  const el = (tag, attrs = {}, ...children) => {
    const node = document.createElement(tag);
    for (const [k, v] of Object.entries(attrs)) if (v !== null && v !== undefined && v !== false) node.setAttribute(k, v === true ? '' : v);
    node.append(...children.filter((c) => c !== null && c !== undefined));
    return node;
  };
  const icon = (name) => el('i', { class: `bx bx-${name}`, 'aria-hidden': 'true' });
  const tell = (type, extra = {}) => { if (window.top !== window.self) window.parent.postMessage({ type, ...extra }, window.location.origin); };

  // ---------------------------------------------------------------- Fortschrittsbalken (ohne erfundene Prozente)
  const bar = el('div', { class: 'vl-bar', role: 'progressbar', 'aria-label': 'Wird geladen', hidden: true });
  let barTimer = null;
  const barStart = () => { clearTimeout(barTimer); barTimer = setTimeout(() => { bar.hidden = false; }, 150); };
  const barStop = () => { clearTimeout(barTimer); bar.hidden = true; };

  // ---------------------------------------------------------------- Rückfrage vor heiklen Aktionen
  function ask(text, label, danger) {
    return new Promise((resolve) => {
      const no = el('button', { type: 'button', class: 'btn btn-secondary' }, 'Abbrechen');
      const yes = el('button', { type: 'button', class: `btn ${danger ? 'btn-danger' : 'btn-primary'}` }, label);
      const dlg = el('dialog', { class: 'vl-confirm', 'aria-labelledby': 'vl-confirm-title' },
        el('div', { class: 'vl-confirm-body' },
          el('span', { class: `vl-confirm-ico${danger ? ' is-danger' : ''}` }, icon(danger ? 'error' : 'help-circle')),
          el('div', {}, el('h2', { id: 'vl-confirm-title' }, 'Bist du sicher?'), el('p', {}, text))),
        el('div', { class: 'vl-confirm-actions' }, no, yes));
      const done = (v) => { dlg.close(); dlg.remove(); resolve(v); };
      no.addEventListener('click', () => done(false));
      yes.addEventListener('click', () => done(true));
      dlg.addEventListener('cancel', (e) => { e.preventDefault(); done(false); });
      dlg.addEventListener('click', (e) => { if (e.target === dlg) done(false); });
      document.body.append(dlg);
      dlg.showModal();
      no.focus();
    });
  }

  const confirmed = new WeakSet();
  document.addEventListener('submit', (e) => {
    const form = e.target;
    const source = e.submitter?.dataset.confirm ? e.submitter : form.dataset.confirm ? form : null;
    if (!source || confirmed.has(form)) { confirmed.delete(form); return; }
    e.preventDefault();
    e.stopImmediatePropagation();
    const submitter = e.submitter;
    const danger = !!submitter && /btn-danger|text-red/.test(submitter.className);
    ask(source.dataset.confirm, (submitter?.textContent || 'Bestätigen').trim(), danger).then((ok) => {
      if (!ok) return;
      confirmed.add(form);
      form.requestSubmit(submitter || undefined);
    });
  }, true);

  // ---------------------------------------------------------------- Ladezustand und Schutz vor Doppelklick
  const release = (form, button) => {
    delete form.dataset.busy;
    button?.classList.remove('is-busy');
    button?.removeAttribute('aria-busy');
  };
  window.addEventListener('submit', (e) => {
    const form = e.target;
    if (e.defaultPrevented || form.method === 'dialog' || form.target === '_blank') return;
    if (form.dataset.busy) { e.preventDefault(); return; }
    const button = e.submitter;
    form.dataset.busy = '1';
    button?.classList.add('is-busy');
    button?.setAttribute('aria-busy', 'true');
    delete form.dataset.dirty;
    // Downloads verlassen die Seite nicht: Schaltfläche nach kurzer Zeit wieder freigeben.
    if (form.hasAttribute('data-download')) setTimeout(() => release(form, button), 4000);
    else barStart();
  });
  window.addEventListener('pageshow', () => {
    barStop();
    document.querySelectorAll('form[data-busy]').forEach((f) => release(f, f.querySelector('.is-busy')));
  });
  document.addEventListener('click', (e) => {
    const a = e.target.closest?.('a[href]');
    if (!a || e.defaultPrevented || e.button !== 0 || e.ctrlKey || e.metaKey || e.shiftKey || a.target || a.hasAttribute('download')) return;
    const to = new URL(a.href, location.href);
    if (to.origin === location.origin && !(to.pathname === location.pathname && to.hash)) barStart();
  });

  // ---------------------------------------------------------------- Eingabeprüfung direkt am Feld
  function message(field) {
    const v = field.validity;
    if (v.valueMissing) return field.type === 'checkbox' ? 'Bitte bestätige dieses Feld.' : 'Dieses Feld ist erforderlich.';
    if (v.typeMismatch) return field.type === 'email' ? 'Bitte gib eine gültige E-Mail-Adresse ein.' : 'Bitte gib eine gültige Adresse ein.';
    if (v.tooShort) return `Mindestens ${field.minLength} Zeichen (aktuell ${field.value.length}).`;
    if (v.rangeUnderflow) return `Der kleinste erlaubte Wert ist ${field.min}.`;
    if (v.rangeOverflow) return `Der grösste erlaubte Wert ist ${field.max}.`;
    if (v.customError) return field.validationMessage;
    return 'Bitte prüfe die Eingabe.';
  }
  function showError(field) {
    let note = field._vlNote;
    if (field.validity.valid) {
      field.removeAttribute('aria-invalid');
      note?.remove();
      field._vlNote = null;
      return;
    }
    if (!note) {
      note = el('p', { class: 'field-error', id: `err-${Math.random().toString(36).slice(2, 8)}`, role: 'alert' });
      field._vlNote = note;
      (field.closest('.pw-wrap') || field.closest('label') || field).after(note);
      field.setAttribute('aria-describedby', [field.getAttribute('aria-describedby'), note.id].filter(Boolean).join(' '));
    }
    field.setAttribute('aria-invalid', 'true');
    note.textContent = message(field);
  }
  document.addEventListener('invalid', (e) => {
    e.preventDefault();
    showError(e.target);
    const first = e.target.form?.querySelector(':invalid:not(fieldset)');
    if (first === e.target) { first.focus(); first.scrollIntoView({ block: 'center' }); }
  }, true);
  document.addEventListener('focusout', (e) => {
    const f = e.target;
    if (f.matches?.('input,select,textarea') && f.willValidate && f.value !== '') showError(f);
  });
  document.addEventListener('input', (e) => { if (e.target._vlNote) showError(e.target); });

  // ---------------------------------------------------------------- Passwortfelder
  function passwords() {
    document.querySelectorAll('input[type="password"]').forEach((input) => {
      const toggle = el('button', { type: 'button', class: 'pw-eye', 'aria-label': 'Passwort anzeigen', 'aria-pressed': 'false' }, icon('show'));
      const wrap = el('span', { class: 'pw-wrap' });
      input.before(wrap);
      const refocus = input.autofocus;
      wrap.append(input, toggle);
      if (refocus) input.focus();
      toggle.addEventListener('click', () => {
        const show = input.type === 'password';
        input.type = show ? 'text' : 'password';
        toggle.setAttribute('aria-pressed', String(show));
        toggle.setAttribute('aria-label', show ? 'Passwort verbergen' : 'Passwort anzeigen');
        toggle.firstChild.className = `bx bx-${show ? 'hide' : 'show'}`;
      });
    });
    // Anforderungen an neue Passwörter live abhaken (dieselben Regeln wie auf dem Server).
    document.querySelectorAll('input[autocomplete="new-password"][minlength]').forEach((input) => {
      const rules = [
        [`Mindestens ${input.minLength} Zeichen`, (v) => v.length >= input.minLength],
        ['Buchstaben', (v) => /\p{L}/u.test(v)],
        ['Ziffer oder Sonderzeichen', (v) => /[^\p{L}]/u.test(v)],
      ];
      const items = rules.map(([text]) => el('li', {}, icon('circle'), el('span', {}, text)));
      const list = el('ul', { class: 'pw-rules', 'aria-label': 'Anforderungen an das Passwort' }, ...items);
      (input.closest('.pw-wrap') || input).after(list);
      input.addEventListener('input', () => rules.forEach(([, ok], i) => {
        const met = ok(input.value);
        items[i].classList.toggle('is-met', met);
        items[i].firstChild.className = `bx bx-${met ? 'check-circle' : 'circle'}`;
      }));
      const repeat = input.form?.querySelector('input[name="password2"]');
      if (repeat) {
        const match = () => repeat.setCustomValidity(repeat.value && repeat.value !== input.value ? 'Die Passwörter stimmen nicht überein.' : '');
        input.addEventListener('input', match);
        repeat.addEventListener('input', match);
      }
    });
  }

  // ---------------------------------------------------------------- Zeichenzähler für lange Texte
  function counters() {
    document.querySelectorAll('textarea[maxlength]').forEach((area) => {
      const out = el('p', { class: 'char-count', 'aria-hidden': 'true' });
      const paint = () => { out.textContent = `${area.value.length} / ${area.maxLength}`; out.classList.toggle('is-near', area.value.length > area.maxLength * 0.9); };
      area.addEventListener('input', paint);
      area.after(out);
      paint();
    });
  }

  // ---------------------------------------------------------------- Tabellen: Mehrfachauswahl und Spaltenwahl
  function bulkSelect() {
    document.querySelectorAll('[data-check-all]').forEach((all) => {
      const form = all.dataset.checkAll;
      const boxes = () => [...document.querySelectorAll(`input[type="checkbox"][name][form="${form}"]`)];
      const count = document.querySelector(`[data-bulk-count="${form}"]`);
      const paint = () => {
        const n = boxes().filter((b) => b.checked).length;
        all.checked = n > 0 && n === boxes().length;
        all.indeterminate = n > 0 && n < boxes().length;
        if (count) count.textContent = n ? `${n} ausgewählt` : '';
      };
      all.addEventListener('change', () => { boxes().forEach((b) => { b.checked = all.checked; }); paint(); });
      boxes().forEach((b) => b.addEventListener('change', paint));
    });
  }

  function columnChooser() {
    document.querySelectorAll('table[data-columns]').forEach((table) => {
      const heads = [...table.querySelectorAll('thead th')];
      const optional = heads.map((th, i) => ({ th, i, key: th.dataset.col })).filter((c) => c.key);
      if (!optional.length) return;
      const store = `vl.cols.${table.dataset.columns}`;
      let hidden = [];
      try { hidden = JSON.parse(localStorage.getItem(store) || '[]'); } catch { /* ohne Speicher weiter */ }
      if (!Array.isArray(hidden)) hidden = [];
      const apply = () => optional.forEach(({ i, key }) => [...table.rows].forEach((tr) => {
        const cell = tr.cells[i];
        if (cell && cell.colSpan === 1) cell.hidden = hidden.includes(key);
      }));
      const list = el('div', { class: 'col-menu' });
      optional.forEach(({ th, key }) => {
        const box = el('input', { type: 'checkbox', class: 'h-4 w-4', value: key });
        box.checked = !hidden.includes(key);
        box.addEventListener('change', () => {
          hidden = box.checked ? hidden.filter((k) => k !== key) : [...hidden, key];
          try { localStorage.setItem(store, JSON.stringify(hidden)); } catch { /* ohne Speicher weiter */ }
          apply();
        });
        list.append(el('label', {}, box, el('span', {}, th.textContent.trim())));
      });
      const menu = el('details', { class: 'col-chooser' }, el('summary', { class: 'btn btn-secondary btn-sm' }, icon('columns'), el('span', {}, 'Spalten')), list);
      menu.addEventListener('keydown', (e) => { if (e.key === 'Escape' && menu.open) { e.stopPropagation(); menu.open = false; menu.querySelector('summary').focus(); } });
      document.addEventListener('click', (e) => { if (menu.open && !menu.contains(e.target)) menu.open = false; });
      table.parentElement.before(menu);
      apply();
    });
  }

  // ---------------------------------------------------------------- Ungespeicherte Änderungen
  function dirtyForms() {
    const main = document.querySelector('main#main');
    if (!main || !document.querySelector('[data-admin-nav]')) return;
    const report = () => tell('vc-admin-dirty', { dirty: !!main.querySelector('form[data-dirty]') });
    const watch = (e) => {
      const form = e.target.form;
      if (!form || form.method !== 'post' || e.target.name === 'confirm' || e.target.type === 'search' || !main.contains(form) || form.hasAttribute('data-nodirty')) return;
      form.dataset.dirty = '1';
      report();
    };
    main.addEventListener('input', watch);
    main.addEventListener('change', watch);
    window.addEventListener('submit', (e) => { if (!e.defaultPrevented) report(); });
    window.addEventListener('beforeunload', (e) => {
      // Im Pop-up fragt der Messenger selbst nach; beim Navigieren innerhalb der Verwaltung fragt der Browser.
      if (main.querySelector('form[data-dirty]')) { e.preventDefault(); e.returnValue = ''; barStop(); }
    });
    report();
  }

  // ---------------------------------------------------------------- Tabellen: Sortieren und Kartenansicht
  const sortKey = (text) => {
    const date = text.match(/^(\d{2})\.(\d{2})\.(\d{4})(?:\s+(\d{2}):(\d{2}))?/);
    if (date) return Number(`${date[3]}${date[2]}${date[1]}${date[4] || '00'}${date[5] || '00'}`);
    return /^-?\d+([.,]\d+)?$/.test(text) ? Number(text.replace(',', '.')) : text;
  };
  function tables() {
    // Bei seitenweiser Anzeige würde Sortieren nur die aktuelle Seite ordnen und damit täuschen.
    const paged = !!document.querySelector('nav[aria-label="Seiten"]');
    document.querySelectorAll('main table').forEach((table) => {
      const heads = [...table.querySelectorAll('thead th')];
      const body = table.tBodies[0];
      if (!heads.length || !body) return;
      const rows = [...body.rows];
      rows.forEach((tr) => {
        [...tr.cells].forEach((td, i) => { if (td.colSpan === 1 && heads[i]) td.dataset.label = heads[i].querySelector('.sr-only') ? '' : heads[i].textContent.trim(); });
        if (tr.cells.length === 1 && tr.cells[0].colSpan > 1) tr.classList.add('row-empty');
      });
      table.classList.add('stack');
      if (paged || rows.length < 2) return;
      heads.forEach((th, col) => {
        const title = th.textContent.trim();
        if (!title || th.querySelector('.sr-only, input, button, a')) return;
        const button = el('button', { type: 'button', class: 'th-sort' }, el('span', {}, title), icon('sort-alt-2'));
        th.textContent = '';
        th.append(button);
        button.addEventListener('click', () => {
          const dir = th.getAttribute('aria-sort') === 'ascending' ? -1 : 1;
          heads.forEach((h) => { h.removeAttribute('aria-sort'); const i = h.querySelector('.th-sort i'); if (i) i.className = 'bx bx-sort-alt-2'; });
          th.setAttribute('aria-sort', dir === 1 ? 'ascending' : 'descending');
          button.lastChild.className = `bx bx-${dir === 1 ? 'up' : 'down'}-arrow-alt`;
          const value = (tr) => sortKey((tr.cells[col]?.textContent || '').trim());
          [...body.rows].sort((a, b) => {
            const x = value(a); const y = value(b);
            return dir * (typeof x === 'number' && typeof y === 'number' ? x - y : String(x).localeCompare(String(y), 'de', { numeric: true }));
          }).forEach((tr) => body.append(tr));
        });
      });
    });
  }

  // ---------------------------------------------------------------- Kopieren und Nach-oben
  function copyable() {
    if (!navigator.clipboard) return;
    document.querySelectorAll('main code').forEach((code) => {
      const text = code.textContent.trim();
      if (!/^https?:\/\//.test(text) && text.length < 24) return;
      const button = el('button', { type: 'button', class: 'copy-btn', 'aria-label': 'Kopieren', title: 'Kopieren' }, icon('copy'));
      const live = el('span', { class: 'sr-only', role: 'status' });
      code.after(button, live);
      button.addEventListener('click', () => navigator.clipboard.writeText(text).then(() => {
        button.firstChild.className = 'bx bx-check';
        live.textContent = 'Kopiert';
        setTimeout(() => { button.firstChild.className = 'bx bx-copy'; live.textContent = ''; }, 1800);
      }).catch(() => { live.textContent = 'Kopieren nicht möglich'; }));
    });
  }
  function toTop() {
    const button = el('button', { type: 'button', class: 'to-top', 'aria-label': 'Nach oben', hidden: true }, icon('up-arrow-alt'));
    button.addEventListener('click', () => window.scrollTo({ top: 0, behavior: 'smooth' }));
    window.addEventListener('scroll', () => { button.hidden = window.scrollY < 600; }, { passive: true });
    document.body.append(button);
  }

  document.body.append(bar);
  passwords();
  counters();
  tables();
  bulkSelect();
  columnChooser();
  copyable();
  toTop();
  dirtyForms();
})();
