"""UI-Test: Fehlerzustände, Spaltenwahl, Sammelaktionen. Voraussetzung: Dev-Server :8080, Konto anna."""
import subprocess, glob
from playwright.sync_api import sync_playwright
B = 'http://localhost:8080'; ok = True
def chk(n, c, i=''):
    global ok; ok &= bool(c); print(('PASS ' if c else 'FAIL ') + n, '' if c else i)
subprocess.run(['mysql', 'messenger_test', '-e', 'delete from rate_limits'])
with sync_playwright() as p:
    br = p.chromium.launch(executable_path=glob.glob('/opt/pw-browsers/chromium-*/chrome-linux*/chrome')[-1], args=['--headless=new', '--no-sandbox'])
    pg = br.new_context(viewport={'width': 1400, 'height': 900}, service_workers='block').new_page(); errs = []
    pg.on('pageerror', lambda e: errs.append(str(e)))
    pg.goto(B + '/login'); pg.fill('input[name=email]', 'anna@muster.ch'); pg.fill('input[name=password]', 'Sehr-sicher-2026!'); pg.click('button[type=submit]'); pg.wait_for_url(B + '/'); pg.wait_for_selector('#sidebar')
    def fail(route): route.fulfill(status=500, content_type='application/json', body='{"error":"Testfehler"}')
    def case(name, pattern, open_it, done):
        pg.route(pattern, fail); open_it()
        try:
            pg.wait_for_selector('.vl-error', timeout=8000); chk(name + ': Fehler sichtbar', True)
            pg.unroute(pattern); pg.locator('.vl-error button').first.click(); pg.wait_for_selector('.vl-error', state='detached', timeout=8000); done()
            chk(name + ': erneut laden klappt', True)
        except Exception as e:
            chk(name, False, str(e)[:200]); pg.unroute(pattern)
        pg.keyboard.press('Escape'); pg.wait_for_timeout(300)
    case('Benachrichtigungen', '**/api/notifications', lambda: pg.click('#sidebar button[aria-label^="Benachrichtigungen"]'), lambda: None)
    cid = pg.evaluate("async()=>{const b=await(await fetch('/api/bootstrap')).json();return b.conversations.find(c=>c.type==='group').id}")
    pg.goto(f'{B}/?c={cid}'); pg.wait_for_selector('#composer-input')
    case('Details', f'**/api/conversations/{cid}', lambda: (pg.reload(), pg.wait_for_selector('#composer-input'), pg.click('button[aria-label="Details"]')), lambda: None)
    # Rundgang
    pg.goto(B + '/'); pg.wait_for_selector('#sidebar'); pg.evaluate("()=>localStorage.clear()"); pg.reload(); pg.wait_for_selector('#sidebar')
    pg.keyboard.press('Control+k'); pg.keyboard.type('Rundgang'); pg.keyboard.press('Enter'); pg.wait_for_selector('dialog.vl-tour[open]')
    chk('Rundgang öffnet bei Schritt 1', 'Schritt 1 von' in pg.inner_text('.tour-card'))
    pg.keyboard.press('Enter'); chk('Weiter per Tastatur', 'Schritt 2 von' in pg.inner_text('.tour-card'))
    pg.screenshot(path='/tmp/tour.png')
    pg.keyboard.press('Escape'); pg.wait_for_selector('dialog.vl-tour', state='detached'); chk('Escape überspringt', True)
    pg.set_viewport_size({'width': 390, 'height': 780}); pg.keyboard.press('Control+k'); pg.keyboard.type('Rundgang'); pg.keyboard.press('Enter'); pg.wait_for_selector('.tour-card')
    n = 0
    while pg.locator('dialog.vl-tour[open]').count() and n < 10:
        box = pg.locator('.tour-card').bounding_box(); chk(f'Karte {n + 1} liegt im Bild (Handy)', box['x'] >= 0 and box['y'] >= 0 and box['x'] + box['width'] <= 390 and box['y'] + box['height'] <= 780, box)
        pg.locator('.tour-card .btn-primary').click(); n += 1; pg.wait_for_timeout(150)
    chk('Rundgang endet', pg.locator('dialog.vl-tour').count() == 0)
    pg.set_viewport_size({'width': 1400, 'height': 900})
    # Spaltenwahl und Sammelaktionen
    def sql(q): return subprocess.run(['mysql', '-N', '-B', 'messenger_test', '-e', q], capture_output=True, text=True).stdout.strip()
    pg.goto(B + '/admin/logs'); pg.click('.col-chooser > summary'); pg.locator('.col-menu label', has_text='IP').locator('input').uncheck()
    chk('Spalte ausgeblendet', pg.locator('main table thead th[data-col=ip]').is_hidden())
    pg.reload(); chk('Spaltenwahl bleibt gespeichert', pg.locator('main table thead th[data-col=ip]').is_hidden())
    pg.click('.col-chooser > summary'); pg.locator('.col-menu label', has_text='IP').locator('input').check(); chk('Spalte wieder da', pg.locator('main table thead th[data-col=ip]').is_visible())
    uid = sql("select id from users where email='bob@muster.ch'")
    pg.goto(B + '/admin/users?q=bob'); pg.check(f'input[name="user_ids[]"][value="{uid}"]')
    chk('Auswahl wird gezählt', '1 ausgewählt' in pg.inner_text('[data-bulk-count]'))
    pg.select_option('#bulk-action', 'deactivate'); pg.click('#bulk-form button[type=submit]'); pg.wait_for_selector('dialog.vl-confirm[open]')
    chk('Rückfrage vor Sammelaktion, noch nichts geändert', sql(f'select is_active from users where id={uid}') == '1')
    pg.locator('dialog.vl-confirm button').last.click(); pg.wait_for_selector('text=1 Konto deaktiviert.')
    chk('Sammel-Deaktivieren wirkt', sql(f'select is_active from users where id={uid}') == '0')
    pg.check(f'input[name="user_ids[]"][value="{uid}"]'); pg.select_option('#bulk-action', 'activate'); pg.click('#bulk-form button[type=submit]'); pg.locator('dialog.vl-confirm button').last.click(); pg.wait_for_selector('text=1 Konto aktiviert.')
    chk('Sammel-Aktivieren wirkt', sql(f'select is_active from users where id={uid}') == '1')
    me = sql("select id from users where email='anna@muster.ch'")
    pg.goto(B + '/admin/users?q=anna@'); chk('Eigenes Konto nicht auswählbar', pg.locator(f'input[name="user_ids[]"][value="{me}"]').count() == 0)
    st = pg.evaluate("async(id)=>{const t=document.querySelector('#bulk-form input[type=hidden]');const f=new FormData(document.querySelector('#bulk-form'));f.set('action','deactivate');f.append('user_ids[]',id);const r=await fetch('/admin/users/bulk',{method:'POST',body:f});return r.status}", me)
    chk('Eigenes Konto auch serverseitig geschützt', sql(f'select is_active from users where id={me}') == '1', st)
    chk('Keine JS-Fehler', not errs, errs)
    br.close()
print('ALL OK' if ok else 'FAILURES'); raise SystemExit(0 if ok else 1)
