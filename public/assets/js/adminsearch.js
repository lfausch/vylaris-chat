// Einstellungssuche: blendet Abschnitte und Zeilen aus, die nicht zum Suchbegriff passen.
(() => {
  const root = document.getElementById('settings-search');
  if (!root) return;
  const sections = [...document.querySelectorAll('main section.card')];
  const empty = document.getElementById('settings-empty');
  const norm = (t) => t.toLowerCase().normalize('NFD').replace(/[̀-ͯ]/g, '');
  const rows = new Map(sections.map((s) => [s, [...s.querySelectorAll('form > div, form > label, form > fieldset, form > section')]]));
  root.addEventListener('input', () => {
    const q = norm(root.value.trim());
    let any = false;
    for (const s of sections) {
      const heading = norm(s.querySelector('h2')?.textContent || '');
      const r = rows.get(s);
      let hits = 0;
      for (const row of r) {
        const ok = !q || heading.includes(q) || norm(row.textContent).includes(q) || norm([...row.querySelectorAll('input,select,textarea')].map((i) => i.name).join(' ')).includes(q);
        row.hidden = !ok;
        if (ok) hits++;
      }
      const show = !q || heading.includes(q) || hits > 0;
      s.hidden = !show;
      if (show) any = true;
    }
    if (empty) empty.hidden = any;
  });
})();
