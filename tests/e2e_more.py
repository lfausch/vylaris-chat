"""End-to-End-Test 2.3.0 (angeheftete Nachrichten, Link-Vorschau-Schutz, persönliche Akzentfarbe, CSV-Import). Dev-Server :8080."""
import sys, json, subprocess, uuid
sys.path.insert(0, '/tmp/dev')
from drive import *
RUN = uuid.uuid4().hex[:6]
def sql(q): return subprocess.run(['mysql','-N','-B','messenger_test','-e',q],capture_output=True,text=True).stdout.strip()
def login(email, pw):
    op, cj = make(); s, h, _ = req(op, 'GET', '/login'); t = csrf(h)
    s, h, _ = req(op, 'POST', '/login', {'email': email, 'password': pw, '_csrf': t}); assert s == 302, (email, s)
    s, h, _ = req(op, 'GET', '/api/bootstrap', headers={'Accept': 'application/json'}); return op, json.loads(h)
def api(op, b, method, path, data=None):
    hd = {'X-CSRF-Token': b['csrf'], 'Accept': 'application/json', 'Content-Type': 'application/json'}
    s, h, _ = req(op, method, path, raw=json.dumps(data).encode() if data is not None else None, headers=hd)
    try: j = json.loads(h)
    except Exception: j = h
    return s, j
ok = True
def chk(n, c, i=''):
    global ok; ok &= bool(c); print(('PASS ' if c else 'FAIL ') + n, '' if c else i)

sql('delete from rate_limits')
A, ba = login('anna@muster.ch', 'Sehr-sicher-2026!'); B, bb = login('bob@muster.ch', 'Bob-Passwort-2026!')
s, j = api(A, ba, 'POST', '/api/conversations/direct', {'user_id': bb['me']['id']}); cid = j['conversation']['id']
def send(op, b, text):
    s, j = api(op, b, 'POST', f'/api/conversations/{cid}/messages', {'body': text, 'client_uid': uuid.uuid4().hex}); assert s == 201, (s, j); return j['message']

# ---- Anheften
sql(f'delete from message_pins where conversation_id={cid}')
m1 = send(A, ba, f'Wichtig {RUN}')
s, j = api(B, bb, 'PUT', f"/api/messages/{m1['id']}/pin"); chk('Anheften durch Mitglied', s == 201 and j.get('pinned') is True, (s, j))
s, j = api(A, ba, 'GET', f'/api/conversations/{cid}/pins'); chk('Liste enthält die Nachricht', s == 200 and [p['message_id'] for p in j['pins']] == [m1['id']] and j['pins'][0]['pinned_by'] == 'Bob Beispiel', j)
s, j = api(A, ba, 'GET', f'/api/conversations/{cid}/messages?limit=40'); mm = [m for m in j['messages'] if m['id'] == m1['id']][0]; chk('Nachricht trägt Flag pinned', mm['pinned'] is True)
s, j = api(A, ba, 'DELETE', f"/api/messages/{m1['id']}/pin"); chk('Lösen', s == 200 and j['pinned'] is False)
s, j = api(A, ba, 'GET', f'/api/conversations/{cid}/pins'); chk('Liste leer', j['pins'] == [])
ids = []
for i in range(11):
    m = send(A, ba, f'Pin {i} {RUN}'); ids.append(m['id']); s, j = api(A, ba, 'PUT', f"/api/messages/{m['id']}/pin")
chk('Höchstens 10 angeheftet', s == 422 and 'höchstens' in json.dumps(j, ensure_ascii=False), (s, j))
sql(f'delete from message_pins where conversation_id={cid}')
s, j = api(A, ba, 'PUT', '/api/messages/99999999/pin'); chk('Unbekannte Nachricht: 404', s == 404)
op, bo = login('anna@muster.ch', 'Sehr-sicher-2026!')

# ---- Link-Vorschau: interne Ziele werden nie abgerufen
for u in ['http://127.0.0.1:8080/login', 'http://localhost/', 'http://169.254.169.254/latest/meta-data/', 'http://10.0.0.1/', 'http://[::1]/', 'file:///etc/passwd', 'http://user:pw@example.org/', 'http://example.org:22/', 'ftp://example.org/']:
    s, j = api(A, ba, 'GET', '/api/link-preview?url=' + u.replace('#', '%23'))
    chk('Vorschau blockiert: ' + u, s == 200 and j['preview'] is None, (s, j))
s, j = api(A, ba, 'GET', '/api/link-preview/image/' + 'a' * 64); chk('Unbekanntes Vorschaubild: 404', s == 404)
s, j = api(A, ba, 'GET', '/api/link-preview/image/../../config'); chk('Pfadangriff abgewehrt', s in (404, 400))
out = subprocess.run(['php', '-r', 'require "/home/claude/vylaris-chat/app/bootstrap.php"; use App\\Services\\LinkPreview as L; $p = L::parse(\'<html><head><title>Fallback</title><meta property="og:title" content="Titel &amp; Mehr"><meta property="og:description" content="Beschreibung"><meta property="og:image" content="/bild.png"><meta property="og:site_name" content="Seite"></head></html>\', "https://example.org/a/b"); echo json_encode([$p, L::publicIp("8.8.8.8"), L::publicIp("192.168.1.5"), L::publicIp("127.0.0.1"), L::publicIp("fd00::1"), L::publicIp("100.64.1.1")]);'], capture_output=True, text=True).stdout
try: res = json.loads(out)
except Exception: res = None
chk('Parser liest Titel, Beschreibung, Seite, Bild', res and res[0] == {'title': 'Titel & Mehr', 'description': 'Beschreibung', 'site': 'Seite', 'image': 'https://example.org/bild.png'}, out)
chk('IP-Prüfung: öffentlich ja, privat nein', res and res[1:] == [True, False, False, False, False], out)
sql("insert into system_settings (k, v, updated_at) values ('link_previews_enabled','0',utc_timestamp()) on duplicate key update v='0'")
s, j = api(A, ba, 'GET', '/api/link-preview?url=https://example.org/'); chk('Abschaltbar', s == 200 and j['preview'] is None)
sql("delete from system_settings where k='link_previews_enabled'")

# ---- Akzentfarbe
s, j = api(B, bb, 'PUT', '/api/me/settings', {'accent_color': '#10b981'}) if False else api(B, bb, 'PATCH', '/api/me/settings', {'accent_color': '#10B981'})
chk('Eigene Akzentfarbe speichern', s == 200 and j['settings']['accent_color'] == '#10b981', (s, j))
s, j = api(B, bb, 'PATCH', '/api/me/settings', {'accent_color': 'rot'}); chk('Ungültige Farbe abgelehnt', s == 422)
s, h, _ = req(B, 'GET', '/'); chk('Seite verwendet die eigene Farbe', '--accent: 16 185 129' in h, h[:0])
s, j = api(B, bb, 'PATCH', '/api/me/settings', {'accent_color': ''}); chk('Zurücksetzen', s == 200 and j['settings']['accent_color'] is None, (s, j))
s, h, _ = req(B, 'GET', '/'); chk('Firmenfarbe wieder aktiv', '--accent: 16 185 129' not in h)

# ---- Admin: Verlauf, Schnellzugriff, CSV-Import
s, h, _ = req(A, 'GET', '/admin')
chk('Dashboard zeigt Verlauf und Schnellzugriff', s == 200 and 'Verlauf der letzten 14 Tage' in h and 'Benutzer einladen' in h and 'Mehrere per CSV' in h, s)
s, h, _ = req(A, 'GET', '/admin/settings'); chk('Einstellungssuche vorhanden', s == 200 and 'settings-search' in h)
s, h, _ = req(B, 'GET', '/admin/users/import'); chk('Import: Mitglied ohne Zugriff', s in (403, 404, 405), s)
def multipart(fields, fname, content):
    bd = '----t' + uuid.uuid4().hex
    parts = b''
    for k, v in fields.items(): parts += f'--{bd}\r\nContent-Disposition: form-data; name="{k}"\r\n\r\n{v}\r\n'.encode()
    parts += f'--{bd}\r\nContent-Disposition: form-data; name="csv"; filename="{fname}"\r\nContent-Type: text/csv\r\n\r\n'.encode() + content + f'\r\n--{bd}--\r\n'.encode()
    return parts, {'Content-Type': 'multipart/form-data; boundary=' + bd}
sql(f"delete from users where email like 'csv-{RUN}-%'")
s, h, _ = req(A, 'GET', '/admin/users'); tk = csrf(h)
csv_data = f'Name;E-Mail;Rolle\nCarla Csv;csv-{RUN}-1@muster.ch;Mitglied\nDora Csv;csv-{RUN}-2@muster.ch;Administrator\nKaputt;keine-adresse;\nEgon;csv-{RUN}-3@muster.ch;Chef\n'.encode()
raw, hd = multipart({'_csrf': tk}, 'u.csv', csv_data)
s, h, _ = req(A, 'POST', '/admin/users/import', raw=raw, headers=hd)
cnt = sql(f"select count(*) from users where email like 'csv-{RUN}-%'")
roles = sql(f"select group_concat(role order by email) from users where email like 'csv-{RUN}-%'")
chk('CSV: zwei gültige Konten angelegt, fehlerhafte übersprungen', cnt == '2', cnt)
chk('CSV: Rollen übernommen', roles == 'member,admin', roles)
raw, hd = multipart({'_csrf': tk}, 'u.csv', csv_data)
req(A, 'POST', '/admin/users/import', raw=raw, headers=hd)
chk('CSV: erneuter Import erzeugt keine Dubletten', sql(f"select count(*) from users where email like 'csv-{RUN}-%'") == '2')
raw, hd = multipart({'_csrf': 'falsch'}, 'u.csv', csv_data)
s, h, _ = req(A, 'POST', '/admin/users/import', raw=raw, headers=hd); chk('CSV: ohne gültiges CSRF-Token abgelehnt', s in (403, 419), s)
sql(f"delete from users where email like 'csv-{RUN}-%'")

# ---- Update-Kanal
s, h, _ = req(A, 'GET', '/admin/update'); chk('Update-Seite zeigt Kanalwahl', s == 200 and 'name="channel"' in h and 'Update-Kanal' in h, s)
tk = csrf(h)
s, h, _ = req(A, 'POST', '/admin/update/channel', {'_csrf': tk, 'channel': 'beta'}); chk('Kanal Beta speichern', s in (302, 303) and sql("select v from system_settings where k='update_channel'") == 'beta', (s, sql("select v from system_settings where k='update_channel'")))
s, h, _ = req(A, 'GET', '/admin/update'); chk('Beta ist vorgewählt', 's="beta" checked' in h.replace('value="beta" checked', 's="beta" checked'))
req(A, 'POST', '/admin/update/channel', {'_csrf': tk, 'channel': 'unsinn'}); chk('Ungültiger Kanal fällt auf Stable zurück', sql("select v from system_settings where k='update_channel'") == 'stable')
s, h, _ = req(B, 'POST', '/admin/update/channel', {'_csrf': tk, 'channel': 'beta'}); chk('Mitglied darf Kanal nicht ändern', s in (403, 404) and sql("select v from system_settings where k='update_channel'") == 'stable', s)

# ---- Release-Notizen: sichere Darstellung
out = subprocess.run(['php', '-r', 'require "/home/claude/vylaris-chat/app/bootstrap.php"; echo App\\Services\\ReleaseNotes::render("## v1.0.0\n\n| | |\n|---|---|\n| Version | 1.0.0 |\n\n### Neu\n\n- **fett** <script>x</script> `code`\n\n> Hinweis", "v1.0.0");'], capture_output=True, text=True).stdout
chk('Notizen: Titel entfernt, Tabelle und Liste gerendert', 'v1.0.0' not in out.replace('1.0.0</td>', '') and '<table' in out and '<li>' in out and '<strong>fett</strong>' in out, out)
chk('Notizen: HTML wird maskiert', '<script>' not in out and '&lt;script&gt;' in out, out)
print('ALLES OK' if ok else 'FEHLER')
sys.exit(0 if ok else 1)
