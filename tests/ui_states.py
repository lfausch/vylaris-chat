"""UI-Test: Fehlerzustände mit «Erneut versuchen». Voraussetzung: Dev-Server :8080, Konto anna."""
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
    chk('Keine JS-Fehler', not errs, errs)
    br.close()
print('ALL OK' if ok else 'FAILURES'); raise SystemExit(0 if ok else 1)
