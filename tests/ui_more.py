import sys, glob, subprocess, uuid, time
from playwright.sync_api import sync_playwright
B='http://localhost:8080'; RUN=uuid.uuid4().hex[:5]
def sql(q): return subprocess.run(['mysql','-N','-B','messenger_test','-e',q],capture_output=True,text=True).stdout.strip()
ok=True; errs=[]
def chk(n,c,i=''):
    global ok; ok&=bool(c); print(('PASS ' if c else 'FAIL ')+n,'' if c else i)
sql('delete from rate_limits'); sql('delete from message_pins')
DIRECT=sql("select c.id from conversations c join conversation_members a on a.conversation_id=c.id join users ua on ua.id=a.user_id and ua.email='anna@muster.ch' join conversation_members b on b.conversation_id=c.id join users ub on ub.id=b.user_id and ub.email='bob@muster.ch' where c.type='direct' order by c.id limit 1")
with sync_playwright() as p:
    br=p.chromium.launch(executable_path=glob.glob('/opt/pw-browsers/chromium-*/chrome-linux*/chrome')[-1],args=['--no-sandbox'])
    def login(ctx,e,pw):
        pg=ctx.new_page(); pg.on('pageerror',lambda x:errs.append(str(x))); pg.goto(B+'/login'); pg.fill('input[name=email]',e); pg.fill('input[name=password]',pw); pg.click('button[type=submit]'); pg.wait_for_url(B+'/'); pg.wait_for_selector('#sidebar'); return pg
    ca=br.new_context(viewport={'width':1400,'height':900}); a=login(ca,'anna@muster.ch','Sehr-sicher-2026!')
    a.locator(f'#sidebar [data-cid="{DIRECT}"]').first.click(); a.wait_for_selector('#composer-input'); a.wait_for_timeout(500)
    def send(t):
        a.fill('#composer-input',t); a.keyboard.press('Enter'); a.wait_for_selector(f'#message-list >> text={t}'); a.wait_for_timeout(700)
    t1=f'Eins {RUN}'; t2=f'Zwei {RUN}'; send(t1); send(t2)
    def ctx_menu(t):
        row=a.locator('#message-list [data-mid]',has_text=t).first; el=row.locator('.msg-text').first; bb=el.bounding_box()
        el.dispatch_event('contextmenu',{'clientX':bb['x']+bb['width']/2,'clientY':bb['y']+bb['height']/2,'bubbles':True,'cancelable':True}); a.wait_for_selector('[role=menu]')
    def item(l): a.locator('[role=menu] >> text='+l).first.dispatch_event('click')
    # Anheften
    ctx_menu(t1); item('Im Chat anheften'); a.wait_for_selector('#pin-bar >> text=Angeheftet', timeout=5000)
    chk('Anheften zeigt Leiste', a.locator('#pin-bar').is_visible() and t1 in a.locator('#pin-bar').inner_text())
    chk('Pin-Symbol an Nachricht', a.locator('#message-list [data-mid]',has_text=t1).locator('[title="Angeheftet"]').count()==1)
    ctx_menu(t1); chk('Menü bietet Lösen', a.locator('[role=menu] >> text=Anheftung lösen').count()==1); item('Anheftung lösen'); a.wait_for_timeout(800)
    chk('Leiste verschwindet', not a.locator('#pin-bar').is_visible())
    # Mehrfachauswahl
    ctx_menu(t1); item('Mehrere auswählen'); a.wait_for_selector('#select-bar')
    chk('Auswahlleiste statt Composer', a.locator('#select-bar').is_visible() and not a.locator('#composer-input').is_visible())
    a.locator('#message-list [data-mid]',has_text=t2).first.dispatch_event('click')
    a.wait_for_timeout(300); chk('Zähler zeigt 2', '2 ausgewählt' in a.locator('#select-bar').inner_text(), a.locator('#select-bar').inner_text())
    a.click('#select-bar button[aria-label="Weiterleiten"]'); a.wait_for_selector('[role=dialog]')
    chk('Weiterleiten-Dialog für mehrere', 'Nachrichten weiterleiten' in a.locator('[role=dialog]').inner_text())
    a.keyboard.press('Escape'); a.wait_for_timeout(300)
    a.keyboard.press('Escape'); a.wait_for_timeout(400)
    chk('Esc beendet Auswahl', a.locator('#composer-input').is_visible())
    ctx_menu(t2); item('Mehrere auswählen'); a.wait_for_selector('#select-bar'); a.click('#select-bar button[aria-label="Merken"]'); a.wait_for_timeout(900)
    chk('Mehrfach merken', sql(f"select count(*) from message_bookmarks b join messages m on m.id=b.message_id where m.body='{t2}'")=='1')
    ctx_menu(t2); item('Mehrere auswählen'); a.wait_for_selector('#select-bar'); a.click('#select-bar button[aria-label="Löschen"]'); a.wait_for_selector('[role=dialog]'); a.locator('[role=dialog] button.btn-danger').click(); a.wait_for_timeout(900)
    chk('Mehrfach löschen', sql(f"select count(*) from messages where body='{t2}' and deleted_at is null")=='0')
    # Doppelklick-Reaktion
    t3=f'Drei {RUN}'; send(t3)
    a.locator('#message-list [data-mid]',has_text=t3).first.locator('.msg-text').first.dblclick(); a.wait_for_timeout(900)
    chk('Doppelklick reagiert', sql(f"select count(*) from message_reactions r join messages m on m.id=r.message_id where m.body='{t3}'")=='1')
    # Strg+Pfeil hoch
    a.fill('#composer-input','Halber Entwurf'); a.focus('#composer-input'); a.keyboard.press('Control+ArrowUp'); a.wait_for_timeout(300)
    chk('Strg+Pfeil hoch bearbeitet trotz Text', a.input_value('#composer-input')==t3, a.input_value('#composer-input')); a.keyboard.press('Escape'); a.wait_for_timeout(300)
    chk('Entwurf kommt zurück', a.input_value('#composer-input')=='Halber Entwurf'); a.fill('#composer-input','')
    # Emoji zuletzt
    a.locator('#message-list [data-mid]',has_text=t3).first.hover(); a.locator('#message-list [data-mid]',has_text=t3).first.locator('button[aria-label="Reagieren"]').first.dispatch_event('click'); a.wait_for_selector('button[aria-label^="Mit "]')
    first=a.locator('button[aria-label^="Mit "]').first.get_attribute('aria-label'); chk('Reaktionsliste startet mit Zuletzt-Verwendetem (👍)', '👍' in first, first); a.keyboard.press('Escape')
    # Befehlsleiste
    a.keyboard.press('Control+k'); a.wait_for_selector('[aria-label="Befehlsleiste"][role=combobox]')
    a.keyboard.type('bob'); a.wait_for_timeout(600)
    chk('Palette findet Unterhaltung', a.locator('[data-palette="Unterhaltungen"]').count()>=1)
    a.fill('[role=combobox]','>kompakt'); a.wait_for_timeout(300); a.keyboard.press('Enter'); a.wait_for_timeout(400)
    chk('Aktion Dichte kompakt', a.evaluate("document.documentElement.dataset.density")=='compact')
    a.keyboard.press('Control+k'); a.fill('[role=combobox]','>komfortabel'); a.wait_for_timeout(300); a.keyboard.press('Enter'); a.wait_for_timeout(300)
    chk('Dichte zurück', a.evaluate("document.documentElement.dataset.density")=='comfortable')
    # Seitenleiste einklappen / Breite
    w0=a.evaluate("document.getElementById('sidebar').getBoundingClientRect().width")
    a.keyboard.press('Control+\\'); a.wait_for_timeout(300); w1=a.evaluate("document.getElementById('sidebar').getBoundingClientRect().width")
    chk('Einklappen', w1<100 and w0>250, (w0,w1)); a.screenshot(path='/tmp/shots/collapsed.png'); a.keyboard.press('Control+\\'); a.wait_for_timeout(300)
    h=a.locator('.sb-handle').bounding_box(); a.mouse.move(h['x']+3,h['y']+200); a.mouse.down(); a.mouse.move(h['x']+103,h['y']+200,steps=5); a.mouse.up(); a.wait_for_timeout(200)
    w2=a.evaluate("document.getElementById('sidebar').getBoundingClientRect().width"); chk('Breite per Ziehen', w2>w0+60, (w0,w2))
    a.locator('.sb-handle').dblclick(); a.wait_for_timeout(200); chk('Doppelklick setzt zurück', abs(a.evaluate("document.getElementById('sidebar').getBoundingClientRect().width")-336)<3)
    # Akzentfarbe
    a.keyboard.press('Control+k'); a.fill('[role=combobox]','>akzent'); a.wait_for_timeout(300); a.keyboard.press('Enter'); a.wait_for_selector('[role=dialog]'); a.wait_for_timeout(400)
    a.click('[data-color="#10b981"]'); a.wait_for_timeout(700)
    chk('Akzentfarbe live', a.evaluate("getComputedStyle(document.documentElement).getPropertyValue('--accent').trim()")=='16 185 129')
    chk('Akzentfarbe gespeichert', sql("select accent_color from user_settings s join users u on u.id=s.user_id where u.email='anna@muster.ch'")=='#10b981')
    a.click('button[aria-label="Firmenfarbe"]'); a.wait_for_timeout(600); chk('Zurücksetzen', sql("select ifnull(accent_color,'NULL') from user_settings s join users u on u.id=s.user_id where u.email='anna@muster.ch'")=='NULL')
    a.keyboard.press('Escape')
    # Entwurfskarte
    a.fill('#composer-input',f'Offen {RUN}'); a.wait_for_timeout(600)
    a.locator('#sidebar [data-cid]').first.click(); a.wait_for_timeout(900)
    chk('Entwurfskarte zeigt Entwurf', a.locator('#draft-card').is_visible() and f'Offen {RUN}' in a.locator('#draft-card').inner_text())
    a.locator('#draft-card button').first.click(); a.wait_for_timeout(700); chk('Karte führt zurück', a.input_value('#composer-input')==f'Offen {RUN}'); a.fill('#composer-input','')
    # Suche mit Hervorhebung
    a.fill('#sidebar input[type=search]', RUN); a.wait_for_timeout(1200)
    a.locator('#conversation-list button', has_text=RUN).first.click(); a.wait_for_timeout(1200)
    print('DBG', a.locator('#message-list mark').count(), a.evaluate('window.__q||1'), a.locator('#conversation-list').inner_text()[:200]); a.screenshot(path='/tmp/shots/hit.png')
    chk('Treffer im Chat hervorgehoben', a.locator('#message-list mark[data-hit]').count()>=1)
    chk('Keine JS-Fehler', not errs, errs)
print('ALLES OK' if ok else 'FEHLER')
