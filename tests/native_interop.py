"""Gegenprobe nativer Client (Rust) und Webversion: Was die eine Seite verschlüsselt, liest die andere.
Dev-Server :8080, Konten anna/bob. Vorher: cargo build --release -p vylaris-core --example cli (in desktop/)."""
import sys, glob, subprocess, uuid
from playwright.sync_api import sync_playwright
B = 'http://localhost:8080'; RUN = uuid.uuid4().hex[:6]
CLI = 'desktop/target/release/examples/cli'
def sql(q): return subprocess.run(['mysql', '-N', '-B', 'messenger_test', '-e', q], capture_output=True, text=True).stdout.strip()
def mode(m): sql(f"insert into system_settings (k,v,updated_at) values ('e2ee_mode','{m}',now()) on duplicate key update v='{m}'")
def clean():
    sql('update conversations set last_message_id=NULL where last_message_id in (select id from messages where e2ee_epoch>0)')
    for q in ('delete from messages where e2ee_epoch>0', 'delete from conversation_keys', 'delete from user_keys', 'update conversations set e2ee_epoch=0 where e2ee_epoch>0'): sql(q)
ok = True
def chk(n, c, i=''):
    global ok; ok &= bool(c); print(('PASS ' if c else 'FAIL ') + n, '' if c else i)
USERS = {'anna': ('anna@muster.ch', 'Sehr-sicher-2026!', 'Anna-Passphrase-2026'), 'bob': ('bob@muster.ch', 'Bob-Passwort-2026!', 'Bob-Passphrase-2026')}
def cli(who, *args):
    r = subprocess.run([CLI, B, *USERS[who], *map(str, args)], capture_output=True, text=True, timeout=120)
    return r.stdout + r.stderr
sql('delete from rate_limits'); clean(); mode('optional')
DIRECT = sql("select c.id from conversations c join conversation_members a on a.conversation_id=c.id join users ua on ua.id=a.user_id and ua.email='anna@muster.ch' join conversation_members b on b.conversation_id=c.id join users ub on ub.id=b.user_id and ub.email='bob@muster.ch' where c.type='direct' order by c.id limit 1")
try:
    with sync_playwright() as p:
        br = p.chromium.launch(executable_path=glob.glob('/opt/pw-browsers/chromium-*/chrome-linux*/chrome')[-1], args=['--no-sandbox'])
        def login(who):
            e, pw, phrase = USERS[who]; pg = br.new_context(viewport={'width': 1400, 'height': 900}).new_page()
            pg.goto(B + '/login'); pg.fill('input[name=email]', e); pg.fill('input[name=password]', pw); pg.click('button[type=submit]'); pg.wait_for_url(B + '/')
            pg.wait_for_selector('[data-e2ee-banner=none]'); pg.click('[data-e2ee-banner=none] button:has-text("Einrichten")'); pg.wait_for_selector('[role=dialog]')
            f = pg.locator('[role=dialog] input[type=password]'); f.nth(0).fill(phrase); f.nth(1).fill(phrase)
            pg.locator('[role=dialog] input[type=checkbox]').nth(1).check(); pg.click('[role=dialog] button:has-text("Verschlüsselung einrichten")')
            pg.wait_for_selector('[role=dialog]', state='detached', timeout=15000); pg.wait_for_timeout(600)
            return pg
        def open_conv(pg):
            pg.locator(f'#sidebar [data-cid="{DIRECT}"]').first.click(); pg.wait_for_selector('#composer-input'); pg.wait_for_timeout(800)
        a = login('anna'); b = login('bob')

        # 1) Erste Nachricht kommt vom nativen Client: er führt die Schlüsselgeneration ein
        t1 = f'Von nativ zuerst {RUN} Grüezi'
        out = cli('anna', 'send', DIRECT, t1)
        chk('Nativ sendet', sql(f"select e2ee_epoch from messages where conversation_id={DIRECT} order by id desc limit 1") == '1', out)
        chk('In der Datenbank nur Chiffretext', 'nativ' not in sql(f"select body from messages where conversation_id={DIRECT} order by id desc limit 1"))
        open_conv(b)
        try: b.wait_for_selector(f'#message-list >> text={t1}', timeout=10000); chk('Web liest native Nachricht', True)
        except Exception as e: chk('Web liest native Nachricht', False, str(e)[:100])
        # 2) Web antwortet, nativ liest
        t2 = f'Von der Webversion {RUN}'
        b.fill('#composer-input', t2); b.keyboard.press('Enter'); b.wait_for_timeout(1500)
        out = cli('anna', 'read', DIRECT)
        chk('Nativ liest Web-Nachricht', f'true|' in out and t2 in out, out[-400:])
        chk('Nativ liest eigene Nachricht', t1 in out)
        chk('Vorschau entschlüsselt', f'preview|{t2}' in out, out[-200:])
        # 3) Datei, Bearbeiten, Thread, gespeicherte Sitzung
        content = f'Inhalt {RUN} streng geheim'
        open('/tmp/interop.txt', 'w').write(content)
        out = cli('anna', 'file', DIRECT, '/tmp/interop.txt')
        chk('Nativ lädt Datei hoch', sql(f"select e2ee_epoch from messages where conversation_id={DIRECT} order by id desc limit 1") == '1', out)
        out = cli('bob', 'get', DIRECT)
        chk('Nativ lädt und entschlüsselt Datei', f'geheim.txt|{content}' in out, out[-300:])
        try: b.wait_for_selector('#message-list >> text=geheim.txt', timeout=10000); chk('Web zeigt nativen Anhang', True)
        except Exception as e: chk('Web zeigt nativen Anhang', False, str(e)[:100])
        t3 = f'Bearbeitet {RUN}'
        out = cli('anna', 'edit', DIRECT, t3)
        try: b.wait_for_selector(f'#message-list >> text={t3}', timeout=10000); chk('Web liest nativ bearbeitete Nachricht', True)
        except Exception as e: chk('Web liest nativ bearbeitete Nachricht', False, out[-300:])
        chk('Anhang bleibt nach Bearbeiten lesbar', f'geheim.txt|{content}' in cli('bob', 'get', DIRECT))
        t4 = f'Im Thread {RUN}'
        out = cli('anna', 'thread', DIRECT, t4)
        chk('Thread senden und lesen', f'thread|{t4}' in out, out[-300:])
        out = cli('anna', 'resume', DIRECT)
        chk('Gespeicherte Sitzung wird fortgesetzt', 'resume|' in out, out[-300:])
        br.close()
finally:
    clean(); mode('off')
print('\nALLES OK' if ok else '\nFEHLER'); sys.exit(0 if ok else 1)
