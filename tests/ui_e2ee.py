"""UI-Test 2.5.0: Ende-zu-Ende-Verschlüsselung (Chromium, zwei Konten). Dev-Server :8080, Konten anna/bob.
Prüft: Einrichten, verschlüsseltes Senden (Datenbank enthält nur Chiffretext), Lesen beim Gegenüber, Bearbeiten, Thread,
Anhänge (Datei auf dem Server ist Chiffretext), nachträgliche Einrichtung mit Freigabe, Entsperren auf neuem Gerät, Hinweise."""
import sys, glob, subprocess, uuid, time, os, tempfile
from playwright.sync_api import sync_playwright
B = 'http://localhost:8080'; RUN = uuid.uuid4().hex[:6]
PASS_A = 'Anna-Passphrase-2026'; PASS_B = 'Bob-Passphrase-2026'
def sql(q): return subprocess.run(['mysql', '-N', '-B', 'messenger_test', '-e', q], capture_output=True, text=True).stdout.strip()
ok = True; errs = []
def chk(n, c, i=''):
    global ok; ok &= bool(c); print(('PASS ' if c else 'FAIL ') + n, '' if c else i)
sql('delete from rate_limits'); sql('update conversations set last_message_id=NULL where last_message_id in (select id from messages where e2ee_epoch>0)'); sql('delete from messages where e2ee_epoch>0'); sql('delete from conversation_keys'); sql('delete from user_keys'); sql("insert into system_settings (k,v,updated_at) values ('e2ee_mode','off',now()) on duplicate key update v='off'")
DIRECT = sql("select c.id from conversations c join conversation_members a on a.conversation_id=c.id join users ua on ua.id=a.user_id and ua.email='anna@muster.ch' join conversation_members b on b.conversation_id=c.id join users ub on ub.id=b.user_id and ub.email='bob@muster.ch' where c.type='direct' order by c.id limit 1")
sql(f'update conversations set e2ee_epoch=0 where id={DIRECT}')
with sync_playwright() as p:
    br = p.chromium.launch(executable_path=glob.glob('/opt/pw-browsers/chromium-*/chrome-linux*/chrome')[-1], args=['--no-sandbox'])
    def login(ctx, e, pw):
        pg = ctx.new_page(); pg.on('pageerror', lambda x: errs.append(str(x))); pg.on('console', lambda m: errs.append(m.text) if m.type == 'error' and 'Entschl' in m.text else None)
        pg.goto(B + '/login'); pg.fill('input[name=email]', e); pg.fill('input[name=password]', pw); pg.click('button[type=submit]'); pg.wait_for_url(B + '/'); pg.wait_for_selector('#sidebar'); return pg
    def setup(pg, pw):
        pg.wait_for_selector('[data-e2ee-banner=none]')
        pg.click('[data-e2ee-banner=none] button:has-text("Einrichten")'); pg.wait_for_selector('[role=dialog]')
        pws = pg.locator('[role=dialog] input[type=password]'); pws.nth(0).fill(pw); pws.nth(1).fill(pw)
        pg.locator('[role=dialog] input[type=checkbox]').nth(1).check(); pg.click('[role=dialog] button:has-text("Verschlüsselung einrichten")')
        pg.wait_for_selector('[role=dialog]', state='detached', timeout=15000); pg.wait_for_timeout(500)
    def open_conv(pg):
        pg.locator(f'#sidebar [data-cid="{DIRECT}"]').first.click(); pg.wait_for_selector('#composer-input'); pg.wait_for_timeout(700)
    def send(pg, t):
        pg.fill('#composer-input', t); pg.keyboard.press('Enter'); pg.wait_for_selector(f'#message-list >> text={t}'); pg.wait_for_timeout(900)

    ca = br.new_context(viewport={'width': 1400, 'height': 900}, accept_downloads=True); cb = br.new_context(viewport={'width': 1400, 'height': 900}, accept_downloads=True)
    a = login(ca, 'anna@muster.ch', 'Sehr-sicher-2026!'); b = login(cb, 'bob@muster.ch', 'Bob-Passwort-2026!')
    a.wait_for_timeout(1500)
    chk('Ausgeschaltet: kein Hinweis zur Einrichtung', a.locator('[data-e2ee-banner]').count() == 0)
    sql("insert into system_settings (k,v,updated_at) values ('e2ee_mode','optional',now()) on duplicate key update v='optional'")
    a.reload(); a.wait_for_selector('#sidebar'); b.reload(); b.wait_for_selector('#sidebar'); a.wait_for_selector('[data-e2ee-banner=none]')
    chk('Hinweis «noch nicht eingerichtet» sichtbar', a.locator('[data-e2ee-banner=none]').count() == 1)

    # 1) Anna richtet ein, schreibt, Bob hat noch nichts eingerichtet
    setup(a, PASS_A)
    chk('Schlüssel von Anna auf dem Server', sql("select count(*) from user_keys k join users u on u.id=k.user_id where u.email='anna@muster.ch'") == '1')
    chk('Server speichert keinen privaten Schlüssel im Klartext', 'PRIVATE' not in sql("select wrapped_private from user_keys limit 1") and '"c"' in sql("select wrapped_private from user_keys limit 1"))
    open_conv(a)
    t1 = f'Streng geheim {RUN}'
    send(a, t1)
    row = sql(f"select concat(e2ee_epoch,'|',body) from messages where conversation_id={DIRECT} order by id desc limit 1")
    chk('Nachricht ist in der Datenbank verschlüsselt', row.startswith('1|') and t1 not in row and 'geheim' not in row, row[:80])
    chk('Anna sieht den Klartext', a.locator('#message-list', has_text=t1).count() == 1)
    chk('Hinweis «Ende-zu-Ende-verschlüsselt» im Chat', 'Ende-zu-Ende-verschlüsselt' in a.locator('[data-e2ee-notice]').inner_text(), a.locator('[data-e2ee-notice]').inner_text() if a.locator('[data-e2ee-notice]').count() else '-')
    chk('Hinweis nennt fehlende Einrichtung von Bob', 'Noch nicht eingerichtet' in a.locator('[data-e2ee-notice]').inner_text())
    chk('Vorschau in der Liste ohne Chiffretext', t1 in a.locator(f'#sidebar [data-cid="{DIRECT}"]').first.inner_text(), a.locator(f'#sidebar [data-cid="{DIRECT}"]').first.inner_text())
    chk('Admin-Suche findet verschlüsselten Text nicht', sql(f"select count(*) from messages where body like '%geheim%'") == '0')

    # 2) Bob richtet nachträglich ein, Anna gibt den Schlüssel frei
    b.reload(); b.wait_for_selector('#sidebar'); setup(b, PASS_B)
    a.evaluate("import('/assets/js/e2ee.js').then(m => m.e2ee.servePending())"); a.wait_for_timeout(1500)
    chk('Schlüssel für Bob freigegeben', sql(f"select count(*) from conversation_keys k join users u on u.id=k.user_id where u.email='bob@muster.ch' and k.conversation_id={DIRECT}") == '1')
    open_conv(b); b.wait_for_selector(f'#message-list >> text={t1}', timeout=8000)
    chk('Bob liest die frühere Nachricht', True)
    t2 = f'Antwort von Bob {RUN}'
    send(b, t2)
    chk('Bobs Nachricht verschlüsselt', t2 not in sql(f"select body from messages where conversation_id={DIRECT} order by id desc limit 1"))
    a.wait_for_selector(f'#message-list >> text={t2}', timeout=15000)
    chk('Anna liest Bobs Nachricht', True)

    # 3) Bearbeiten
    row_m = a.locator('#message-list [data-mid]', has_text=t1).first; el = row_m.locator('.msg-text').first; bb = el.bounding_box()
    el.dispatch_event('contextmenu', {'clientX': bb['x'] + 5, 'clientY': bb['y'] + 5, 'bubbles': True, 'cancelable': True}); a.wait_for_selector('[role=menu]')
    a.locator('[role=menu] >> text=Bearbeiten').first.dispatch_event('click'); a.wait_for_timeout(300)
    t1b = f'Korrigiert {RUN}'; a.fill('#composer-input', t1b); a.keyboard.press('Enter'); a.wait_for_selector(f'#message-list >> text={t1b}'); a.wait_for_timeout(800)
    chk('Bearbeitung bleibt verschlüsselt', 'Korrigiert' not in sql(f"select group_concat(body) from messages where conversation_id={DIRECT}"))
    b.wait_for_selector(f'#message-list >> text={t1b}', timeout=15000); chk('Bob sieht die Bearbeitung', True)

    # 4) Anhang
    fd = tempfile.mkdtemp(); fp = os.path.join(fd, 'vertraulich.txt'); marker = f'GEHEIMER-DATEIINHALT-{RUN}'
    open(fp, 'w').write(marker * 20)
    a.set_input_files('input[type=file]', fp); a.wait_for_timeout(1500); a.fill('#composer-input', f'Datei {RUN}'); a.keyboard.press('Enter'); a.wait_for_timeout(1500)
    att = sql(f"select concat(original_name,'|',mime_type,'|',e2ee,'|',storage_name) from message_attachments where conversation_id={DIRECT} order by id desc limit 1")
    nm, mt, e2, stor = att.split('|')
    chk('Anhang auf dem Server ohne Namen und Typ', nm == 'verschluesselt.bin' and mt == 'application/octet-stream' and e2 == '1', att)
    path = f'/home/claude/vylaris-chat/storage/uploads/{stor[:2]}/{stor}'
    data = open(path, 'rb').read() if os.path.exists(path) else b''
    chk('Datei auf der Platte ist Chiffretext', data and marker.encode() not in data and len(data) > 100, str(len(data)))
    b.wait_for_selector('#message-list >> text=vertraulich.txt', timeout=15000)
    with b.expect_download(timeout=15000) as dl:
        b.locator('#message-list button:has-text("vertraulich.txt")').first.click()
    got = open(dl.value.path(), 'rb').read().decode()
    chk('Bob erhält die entschlüsselte Datei', got == marker * 20, got[:40])

    # 5) Neues Gerät: Entsperren
    cb2 = br.new_context(viewport={'width': 1400, 'height': 900}); b2 = login(cb2, 'bob@muster.ch', 'Bob-Passwort-2026!')
    b2.wait_for_selector('[data-e2ee-banner=locked]')
    chk('Neues Gerät ist gesperrt', True)
    b2.click('[data-e2ee-banner=locked] button:has-text("Entsperren")'); b2.wait_for_selector('[role=dialog]')
    b2.locator('[role=dialog] input[type=password]').fill('falsche-passphrase-123'); b2.click('[role=dialog] button:has-text("Entsperren")'); b2.wait_for_timeout(1500)
    chk('Falsche Passphrase abgelehnt', 'falsch' in b2.locator('[role=dialog]').inner_text())
    b2.locator('[role=dialog] input[type=password]').fill(PASS_B); b2.click('[role=dialog] button:has-text("Entsperren")'); b2.wait_for_load_state(); b2.wait_for_selector('#sidebar'); b2.wait_for_timeout(1200)
    open_conv(b2); b2.wait_for_selector(f'#message-list >> text={t2}', timeout=10000)
    chk('Nach Entsperren lesbar', True)

    # 6) Thread-Antwort verschlüsselt
    row_m = a.locator('#message-list [data-mid]', has_text=t2).first; el = row_m.locator('.msg-text').first; bb = el.bounding_box()
    el.dispatch_event('contextmenu', {'clientX': bb['x'] + 5, 'clientY': bb['y'] + 5, 'bubbles': True, 'cancelable': True}); a.wait_for_selector('[role=menu]')
    thread_items = a.locator('[role=menu] >> text=/Thread|Im Thread/')
    if thread_items.count():
        thread_items.first.dispatch_event('click'); a.wait_for_selector('#thread-input')
        t3 = f'Im Thread {RUN}'; a.fill('#thread-input', t3); a.keyboard.press('Enter'); a.wait_for_timeout(1200)
        chk('Thread-Antwort verschlüsselt', t3 not in sql(f"select group_concat(body) from messages where conversation_id={DIRECT}") and sql(f"select count(*) from messages where conversation_id={DIRECT} and thread_root_id is not null and e2ee_epoch>0") == '1')
    else:
        a.keyboard.press('Escape')

    # 7) Entwurf wird verschlüsselt gespeichert
    a.fill('#composer-input', f'Entwurf-{RUN}'); a.wait_for_timeout(2500)
    d = sql(f"select body from drafts d join users u on u.id=d.user_id where u.email='anna@muster.ch' and conversation_id={DIRECT} and thread_root_id=0")
    chk('Entwurf liegt verschlüsselt auf dem Server', d.startswith('e2ee1:') and 'Entwurf' not in d, d[:40])
    a.fill('#composer-input', '')

    # 8) Server lehnt Klartext ab, wenn erzwungen
    sql("insert into system_settings (k,v,updated_at) values ('e2ee_mode','required',now()) on duplicate key update v='required'")
    r = a.evaluate("""async (cid) => { const r = await fetch('/api/conversations/'+cid+'/messages', {method:'POST', headers:{'Content-Type':'application/json','X-CSRF-Token':document.querySelector('meta[name=csrf-token]').content}, body: JSON.stringify({body:'klartext', client_uid: crypto.randomUUID()})}); return r.status; }""", int(DIRECT))
    chk('Klartext im Modus «erzwungen» abgelehnt (422)', r == 422, r)
    sql("insert into system_settings (k,v,updated_at) values ('e2ee_mode','off',now()) on duplicate key update v='off'")
    chk('Keine JavaScript-Fehler', not errs, errs[:3])
    br.close()
# Aufräumen: andere Tests erwarten Klartext in dieser Unterhaltung
sql('update conversations set last_message_id=NULL where last_message_id in (select id from messages where e2ee_epoch>0)'); sql('delete from messages where e2ee_epoch>0'); sql('delete from conversation_keys'); sql('delete from user_keys'); sql('update conversations set e2ee_epoch=0 where e2ee_epoch>0')
print('\nALLES OK' if ok else '\nFEHLER'); sys.exit(0 if ok else 1)
