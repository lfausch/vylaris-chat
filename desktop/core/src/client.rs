use std::collections::{BTreeMap, HashMap};
use std::io::Read;
use std::path::PathBuf;
use std::time::Duration;

use p256::SecretKey;
use serde_json::{json, Value};

use crate::crypto::{self, Key, Res};

/// Ergebnis eines Seitenaufrufs: eine Seite oder eine Datei zum Speichern.
pub const GATE: &str = "einrichtung:";

pub enum Fetched {
    Page(crate::web::Page),
    File(String, Vec<u8>),
}

pub enum Login {
    Ok,
    NeedsCode,
}

#[derive(Clone, Debug)]
pub struct Conversation {
    pub id: i64,
    pub kind: String,
    pub name: String,
    pub preview: String,
    pub unread: i64,
    pub muted: bool,
    pub pinned: bool,
    pub archived: bool,
    pub muted_until: String,
    pub role: String,
    pub has_ai: bool,
    pub ai_context: String,
    pub description: String,
    /// Gegenüber im Einzelchat (0 bei Gruppen).
    pub other_id: i64,
    pub presence: String,
    /// Pfad des Bildes, falls eines hinterlegt ist.
    pub avatar: Option<String>,
}

#[derive(Clone, Debug)]
pub struct Attachment {
    pub id: i64,
    pub name: String,
    /// Dateischlüssel bei verschlüsselten Anhängen.
    pub key: Option<String>,
    pub mime: String,
    pub voice: bool,
    pub duration_ms: u64,
    /// Ursprünglicher Eintrag im verschlüsselten Inhalt (für das Bearbeiten).
    pub raw: Value,
}

#[derive(Clone, Debug, Default)]
pub struct Message {
    pub id: i64,
    pub conversation_id: i64,
    pub sender: String,
    pub own: bool,
    pub system: bool,
    pub deleted: bool,
    pub text: String,
    pub time: String,
    pub encrypted: bool,
    pub edited: bool,
    pub attachments: Vec<Attachment>,
    pub sender_id: i64,
    /// Die vollständige Serverantwort (Reaktionen, Umfrage, Termin, Thread, Antwortbezug).
    pub data: Value,
}

pub struct Client {
    agent: ureq::Agent,
    pub base: String,
    cookies: BTreeMap<String, String>,
    csrf: String,
    pub me: i64,
    pub my_name: String,
    pub cursor: i64,
    /// Wer gerade in der offenen Unterhaltung tippt (Stand des letzten Abrufs).
    pub typing: Vec<String>,
    secret: Option<SecretKey>,
    keys: HashMap<(i64, i64), Key>,
    wraps: HashMap<(i64, i64), String>,
    /// Gemerkte öffentliche Schlüssel anderer Personen (Vertrauen bei erster Verwendung).
    pins_file: Option<PathBuf>,
}

fn net(e: impl std::fmt::Display) -> String {
    format!("Keine Verbindung zum Server ({e}).")
}

fn attr(html: &str, marker: &str) -> Option<String> {
    let rest = &html[html.find(marker)? + marker.len()..];
    Some(rest[..rest.find('"')?].to_string())
}

fn str_of(v: &Value) -> String {
    v.as_str().unwrap_or("").to_string()
}

impl Client {
    pub fn new(server: &str, pins_file: Option<PathBuf>) -> Res<Self> {
        let base = vylaris_common::normalize_server(server)?;
        let agent = ureq::AgentBuilder::new()
            .redirects(0)
            .timeout(Duration::from_secs(120))
            .user_agent(if cfg!(windows) { "VylarisChat-Native/1.0 (Windows)" } else { "VylarisChat-Native/1.0 (Linux)" })
            .build();
        Ok(Self { agent, base, cookies: BTreeMap::new(), csrf: String::new(), me: 0, my_name: String::new(), cursor: 0, typing: Vec::new(), secret: None, keys: HashMap::new(), wraps: HashMap::new(), pins_file })
    }

    // ------------------------------------------------------------------ HTTP

    fn request(&mut self, method: &str, path: &str) -> ureq::Request {
        let cookie = self.cookies.iter().map(|(k, v)| format!("{k}={v}")).collect::<Vec<_>>().join("; ");
        let req = self.agent.request(method, &format!("{}{path}", self.base));
        if cookie.is_empty() {
            req
        } else {
            req.set("Cookie", &cookie)
        }
    }

    fn keep_cookies(&mut self, res: &ureq::Response) {
        for c in res.all("set-cookie") {
            if let Some((name, value)) = c.split(';').next().and_then(|p| p.split_once('=')) {
                if value.is_empty() || value == "deleted" {
                    self.cookies.remove(name.trim());
                } else {
                    self.cookies.insert(name.trim().to_string(), value.to_string());
                }
            }
        }
    }

    fn finish(&mut self, result: Result<ureq::Response, ureq::Error>) -> Res<ureq::Response> {
        let res = match result {
            Ok(r) | Err(ureq::Error::Status(_, r)) => r,
            Err(e) => return Err(net(e)),
        };
        self.keep_cookies(&res);
        Ok(res)
    }

    fn page(&mut self, path: &str, form: Option<&[(&str, &str)]>) -> Res<(u16, String, String)> {
        let result = match form {
            Some(f) => self.request("POST", path).send_form(f),
            None => self.request("GET", path).call(),
        };
        let res = self.finish(result)?;
        let status = res.status();
        let location = res.header("location").unwrap_or("").to_string();
        Ok((status, location, res.into_string().map_err(net)?))
    }

    fn json_response(res: ureq::Response) -> Res<Value> {
        let status = res.status();
        if status < 300 {
            return res.into_json().map_err(net);
        }
        if status == 401 {
            return Err("Die Sitzung ist abgelaufen. Bitte melde dich neu an.".into());
        }
        let v: Value = res.into_json().unwrap_or(Value::Null);
        Err(v["error"].as_str().or(v["message"].as_str()).map(str::to_string).unwrap_or(format!("Serverfehler {status}.")))
    }

    /// Beliebiger Aufruf der JSON-Schnittstelle.
    pub fn api(&mut self, method: &str, path: &str, body: Option<Value>) -> Res<Value> {
        let csrf = self.csrf.clone();
        let req = self.request(method, path).set("Accept", "application/json").set("X-Requested-With", "XMLHttpRequest").set("X-CSRF-Token", &csrf);
        let result = match body {
            Some(b) => req.send_json(b),
            None => req.call(),
        };
        Self::json_response(self.finish(result)?)
    }

    // ------------------------------------------------------------- Anmeldung

    fn form_token(&mut self, path: &str) -> Res<String> {
        let (_, _, html) = self.page(path, None)?;
        attr(&html, "name=\"_csrf\" value=\"").ok_or("Unter dieser Adresse läuft kein VylarisChat-Server.".into())
    }

    pub fn login(&mut self, email: &str, password: &str) -> Res<Login> {
        self.cookies.clear();
        let token = self.form_token("login")?;
        let (status, location, _) = self.page("login", Some(&[("_csrf", &token), ("email", email), ("password", password)]))?;
        match status {
            302 | 303 if location.ends_with("login/2fa") => Ok(Login::NeedsCode),
            302 | 303 => self.finish_login().map(|_| Login::Ok),
            429 => Err("Zu viele Versuche. Bitte warte einen Moment.".into()),
            _ => Err("Anmeldung fehlgeschlagen. Prüfe E-Mail und Passwort.".into()),
        }
    }

    pub fn two_factor(&mut self, code: &str) -> Res<()> {
        let token = self.form_token("login/2fa")?;
        let (status, _, _) = self.page("login/2fa", Some(&[("_csrf", &token), ("code", code.trim())]))?;
        match status {
            302 | 303 => self.finish_login(),
            _ => Err("Der Code ist ungültig.".into()),
        }
    }

    /// Gespeicherte Sitzung fortsetzen.
    pub fn resume(&mut self, cookies: &str) -> Res<()> {
        self.cookies = serde_json::from_str(cookies).map_err(|_| "Keine gespeicherte Anmeldung.")?;
        self.finish_login()
    }

    pub fn session(&self) -> String {
        serde_json::to_string(&self.cookies).unwrap_or_default()
    }

    fn finish_login(&mut self) -> Res<()> {
        let (status, location, html) = self.page("", None)?;
        if status != 200 {
            // Pflichtschritt: die App zeigt die verlangte Seite an.
            return Err(if location.contains("password-change") {
                format!("{GATE}password-change")
            } else if location.contains("security/2fa") {
                format!("{GATE}security/2fa")
            } else {
                "Bitte melde dich an.".into()
            });
        }
        self.csrf = attr(&html, "name=\"csrf-token\" content=\"").ok_or("Anmeldung fehlgeschlagen.")?;
        let boot = self.api("GET", "api/bootstrap", None)?;
        self.me = boot["me"]["id"].as_i64().ok_or("Unerwartete Antwort des Servers.")?;
        self.my_name = str_of(&boot["me"]["display_name"]);
        self.cursor = boot["cursor"].as_i64().unwrap_or(0);
        Ok(())
    }

    pub fn logout(&mut self) {
        let csrf = self.csrf.clone();
        let _ = self.page("logout", Some(&[("_csrf", &csrf)]));
        self.cookies.clear();
        self.secret = None;
        self.keys.clear();
        self.wraps.clear();
    }

    // ---------------------------------------------------------------- Seiten

    /// Pfad auf diesem Server (ohne führenden Schrägstrich) oder None für fremde Ziele.
    pub fn local_path(&self, href: &str) -> Option<String> {
        if let Some(rest) = href.strip_prefix(&self.base) {
            return Some(rest.to_string());
        }
        if href.contains("://") || href.starts_with("//") || href.starts_with("mailto:") {
            return None;
        }
        // Die Basisadresse kann ein Unterverzeichnis enthalten.
        let base_path = self.base.splitn(4, '/').nth(3).unwrap_or("").trim_end_matches('/');
        let href = href.trim_start_matches('/');
        Some(href.strip_prefix(base_path).unwrap_or(href).trim_start_matches('/').to_string())
    }

    fn receive(&mut self, result: Result<ureq::Response, ureq::Error>) -> Res<Fetched> {
        let mut res = self.finish(result)?;
        for _ in 0..5 {
            if !(300..400).contains(&res.status()) {
                break;
            }
            let target = res.header("location").unwrap_or("").to_string();
            let path = self.local_path(&target).ok_or("Der Server leitet auf eine fremde Adresse um.")?;
            let next = self.request("GET", &path).call();
            res = self.finish(next)?;
        }
        let status = res.status();
        let kind = res.header("content-type").unwrap_or("").to_ascii_lowercase();
        let disposition = res.header("content-disposition").unwrap_or("").to_string();
        if status == 200 && (disposition.starts_with("attachment") || !kind.starts_with("text/html")) && !kind.contains("json") {
            let name = disposition.split("filename=").nth(1).map(|n| n.trim_matches(['"', ' ', ';'])).unwrap_or("download").to_string();
            let mut data = Vec::new();
            res.into_reader().take(2 << 30).read_to_end(&mut data).map_err(net)?;
            return Ok(Fetched::File(name, data));
        }
        if kind.contains("json") {
            return Self::json_response(res).map(|v| {
                let mut p = crate::web::Page::new("Ergebnis");
                p.text(v["message"].as_str().unwrap_or("Erledigt."));
                Fetched::Page(p)
            });
        }
        let page = crate::web::parse(&res.into_string().map_err(net)?);
        if page.blocks.is_empty() {
            return Err(format!("Die Seite konnte nicht angezeigt werden (Status {status})."));
        }
        Ok(Fetched::Page(page))
    }

    pub fn open_page(&mut self, path: &str) -> Res<Fetched> {
        let result = self.request("GET", path).call();
        self.receive(result)
    }

    pub fn submit_page(&mut self, s: &crate::web::Submission) -> Res<Fetched> {
        let path = self.local_path(&s.action).ok_or("Das Formular zeigt auf eine fremde Adresse.")?;
        if !s.post {
            let mut req = self.request("GET", &path);
            for (k, v) in &s.fields {
                req = req.query(k, v);
            }
            let result = req.call();
            return self.receive(result);
        }
        let result = if s.multipart {
            let mut files = Vec::new();
            for (field, file) in &s.files {
                let data = std::fs::read(file).map_err(|e| format!("Die Datei ist nicht lesbar ({e})."))?;
                let name = std::path::Path::new(file).file_name().map(|n| n.to_string_lossy().replace(['"', '\r', '\n'], "")).unwrap_or_default();
                files.push((field.clone(), name, data));
            }
            let parts: Vec<(&str, &str, &str, &[u8])> = files.iter().map(|(f, n, d)| (f.as_str(), n.as_str(), mime_of(n), d.as_slice())).collect();
            let (content_type, body) = multipart(&s.fields, &parts);
            self.request("POST", &path).set("Content-Type", &content_type).send_bytes(&body)
        } else {
            let pairs: Vec<(&str, &str)> = s.fields.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
            self.request("POST", &path).send_form(&pairs)
        };
        self.receive(result)
    }

    /// Geschützte Datei (Avatar, Vorschaubild, Export) laden.
    pub fn bytes(&mut self, path: &str) -> Res<Vec<u8>> {
        let result = self.request("GET", path).call();
        let res = self.finish(result)?;
        if res.status() != 200 {
            return Err("Die Datei konnte nicht geladen werden.".into());
        }
        let mut data = Vec::new();
        res.into_reader().take(1 << 30).read_to_end(&mut data).map_err(net)?;
        Ok(data)
    }

    /// Bild oder andere Datei als Formularfeld `file` hochladen (Profil- und Gruppenbild).
    pub fn upload_form(&mut self, path: &str, fields: &[(String, String)], name: &str, data: &[u8]) -> Res<Value> {
        let safe: String = name.chars().filter(|c| !matches!(c, '"' | '\r' | '\n' | '\\')).collect();
        let (content_type, body) = multipart(fields, &[("file", &safe, mime_of(&safe), data)]);
        let csrf = self.csrf.clone();
        let result = self.request("POST", path).set("Accept", "application/json").set("X-CSRF-Token", &csrf).set("Content-Type", &content_type).send_bytes(&body);
        Self::json_response(self.finish(result)?)
    }

    /// Anmeldung über den Browser abschliessen (PKCE).
    pub fn app_login(&mut self, code: &str, verifier: &str) -> Res<()> {
        self.cookies.clear();
        self.api("POST", "app-login/token", Some(json!({ "code": code, "verifier": verifier })))?;
        self.finish_login()
    }

    // ------------------------------------------------------- Verschlüsselung

    fn load_wraps(&mut self, list: &Value, cid: Option<i64>) {
        for k in list.as_array().into_iter().flatten() {
            let id = k["conversation_id"].as_i64().or(cid);
            if let (Some(c), Some(e), Some(w)) = (id, k["epoch"].as_i64(), k["wrapped_key"].as_str()) {
                self.wraps.insert((c, e), w.to_string());
            }
        }
    }

    /// (Verschlüsselung eingeschaltet, eigene Schlüssel vorhanden, entsperrt)
    pub fn e2ee_state(&mut self) -> Res<(bool, bool, bool)> {
        let st = self.api("GET", "api/e2ee/status", None)?;
        self.load_wraps(&st["keys"], None);
        Ok((st["mode"] != "off", st["has_keys"] == true, self.secret.is_some()))
    }

    /// Liefert den privaten Schlüssel für die Ablage auf diesem Gerät.
    pub fn unlock(&mut self, passphrase: &str) -> Res<Vec<u8>> {
        let st = self.api("GET", "api/e2ee/status", None)?;
        let der = crypto::unlock_private(passphrase, st["wrapped_private"].as_str().ok_or("Die Verschlüsselung ist nicht eingerichtet.")?)?;
        self.secret = Some(crypto::secret_from_pkcs8(&der)?);
        self.load_wraps(&st["keys"], None);
        Ok(der)
    }

    /// Gespeicherten Geräteschlüssel verwenden, wenn er zum öffentlichen Schlüssel auf dem Server passt.
    pub fn use_device_key(&mut self, der: &[u8]) -> Res<bool> {
        use p256::elliptic_curve::sec1::ToEncodedPoint;
        let st = self.api("GET", "api/e2ee/status", None)?;
        let secret = crypto::secret_from_pkcs8(der)?;
        let public = crypto::b64(secret.public_key().to_encoded_point(false).as_bytes());
        if st["public_key"].as_str() != Some(public.as_str()) {
            return Ok(false);
        }
        self.secret = Some(secret);
        self.load_wraps(&st["keys"], None);
        Ok(true)
    }

    pub fn setup_e2ee(&mut self, passphrase: &str) -> Res<Vec<u8>> {
        if passphrase.chars().count() < 10 {
            return Err("Die Passphrase muss mindestens 10 Zeichen lang sein.".into());
        }
        let (public, der) = crypto::generate_keypair()?;
        let wrapped = crypto::wrap_private(passphrase, &der)?;
        self.api("POST", "api/e2ee/setup", Some(json!({ "public_key": public, "wrapped_private": wrapped })))?;
        self.secret = Some(crypto::secret_from_pkcs8(&der)?);
        Ok(der)
    }

    pub fn change_passphrase(&mut self, old: &str, new: &str) -> Res<()> {
        if new.chars().count() < 10 {
            return Err("Die neue Passphrase muss mindestens 10 Zeichen lang sein.".into());
        }
        let st = self.api("GET", "api/e2ee/status", None)?;
        let der = crypto::unlock_private(old, st["wrapped_private"].as_str().ok_or("Nicht eingerichtet.")?)?;
        self.api("PUT", "api/e2ee/keys", Some(json!({ "wrapped_private": crypto::wrap_private(new, &der)? })))?;
        Ok(())
    }

    fn conv_key(&mut self, cid: i64, epoch: i64) -> Option<Key> {
        if let Some(k) = self.keys.get(&(cid, epoch)) {
            return Some(*k);
        }
        self.secret.as_ref()?;
        if !self.wraps.contains_key(&(cid, epoch)) {
            let st = self.api("GET", &format!("api/conversations/{cid}/e2ee"), None).ok()?;
            self.load_wraps(&st["keys"], Some(cid));
        }
        let key = crypto::unwrap_conv_key(self.secret.as_ref()?, self.wraps.get(&(cid, epoch))?, cid, epoch, self.me).ok()?;
        self.keys.insert((cid, epoch), key);
        Some(key)
    }

    fn decrypt(&mut self, enc: &Value) -> Option<Value> {
        let (cid, epoch, sender) = (enc["c"].as_i64()?, enc["e"].as_i64()?, enc["s"].as_i64()?);
        let key = self.conv_key(cid, epoch)?;
        crypto::decrypt_message(&key, cid, epoch, sender, enc["b"].as_str()?).ok()
    }

    fn check_pins(&self, members: &[(i64, String)]) -> Res<()> {
        let mut pins: HashMap<String, String> = self
            .pins_file
            .as_ref()
            .and_then(|f| std::fs::read_to_string(f).ok())
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
        for (uid, public) in members.iter().filter(|(uid, _)| *uid != self.me) {
            let known = pins.entry(format!("{}{}:{uid}", self.base, self.me)).or_insert_with(|| public.clone());
            if known != public {
                return Err("Die Sicherheitsnummer einer Person hat sich geändert. Bitte prüfe und bestätige sie in der Webversion.".into());
            }
        }
        if let Some(f) = &self.pins_file {
            if let Some(dir) = f.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            std::fs::write(f, serde_json::to_string(&pins).unwrap_or_default()).map_err(|_| "Sicherheitsnummern konnten nicht gespeichert werden.")?;
        }
        Ok(())
    }

    fn members_with_keys(list: &Value) -> Vec<(i64, String, Value)> {
        list.as_array()
            .into_iter()
            .flatten()
            .filter_map(|m| Some((m["user_id"].as_i64()?, m["public_key"].as_str()?.to_string(), m["key_version"].clone())))
            .collect()
    }

    fn wraps_for(&self, raw: &Key, members: &[(i64, String, Value)], cid: i64, epoch: i64) -> Res<Vec<Value>> {
        self.check_pins(&members.iter().map(|m| (m.0, m.1.clone())).collect::<Vec<_>>())?;
        members
            .iter()
            .map(|(uid, public, version)| Ok(json!({ "user_id": uid, "key_version": version, "wrapped_key": crypto::wrap_conv_key(raw, public, cid, epoch, *uid, self.me)? })))
            .collect()
    }

    fn rotate(&mut self, cid: i64, state: &Value) -> Res<(i64, Key)> {
        let epoch = state["epoch"].as_i64().unwrap_or(0) + 1;
        let members = Self::members_with_keys(&state["members"]);
        if !members.iter().any(|m| m.0 == self.me) {
            return Err("Dein Schlüssel ist nicht hinterlegt.".into());
        }
        let raw = crypto::random::<32>();
        let wraps = self.wraps_for(&raw, &members, cid, epoch)?;
        self.api("POST", &format!("api/conversations/{cid}/e2ee/keys"), Some(json!({ "epoch": epoch, "new_epoch": true, "wraps": wraps })))?;
        self.keys.insert((cid, epoch), raw);
        Ok((epoch, raw))
    }

    /// Schlüssel für Mitglieder freigeben, die ihre Verschlüsselung später eingerichtet haben.
    pub fn serve_pending(&mut self) -> Res<()> {
        if self.secret.is_none() {
            return Ok(());
        }
        let res = self.api("GET", "api/e2ee/pending", None)?;
        for p in res["pending"].as_array().into_iter().flatten() {
            let Some(cid) = p["conversation_id"].as_i64() else { continue };
            if p["rotate"] == true {
                let state = self.api("GET", &format!("api/conversations/{cid}/e2ee"), None)?;
                if state["eligible"] == true {
                    let _ = self.rotate(cid, &state);
                }
                continue;
            }
            let targets = Self::members_with_keys(&p["targets"]);
            for epoch in 1..=p["epoch"].as_i64().unwrap_or(0) {
                let Some(raw) = self.conv_key(cid, epoch) else { continue };
                let Ok(wraps) = self.wraps_for(&raw, &targets, cid, epoch) else { continue };
                if !wraps.is_empty() {
                    let _ = self.api("POST", &format!("api/conversations/{cid}/e2ee/keys"), Some(json!({ "epoch": epoch, "new_epoch": false, "wraps": wraps })));
                }
            }
        }
        Ok(())
    }

    /// Schlüssel zum Senden: None = diese Unterhaltung läuft unverschlüsselt.
    /// Fällt nie stillschweigend auf Klartext zurück.
    fn send_key(&mut self, cid: i64) -> Res<Option<(i64, Key)>> {
        let state = self.api("GET", &format!("api/conversations/{cid}/e2ee"), None)?;
        let epoch = state["epoch"].as_i64().unwrap_or(0);
        let mode = state["mode"].as_str().unwrap_or("off");
        let has_own = Self::members_with_keys(&state["members"]).iter().any(|m| m.0 == self.me);
        if mode == "off" || state["eligible"] != true || (!has_own && epoch == 0 && mode != "required") {
            return Ok(None);
        }
        if self.secret.is_none() {
            return Err("Diese Unterhaltung ist verschlüsselt. Richte zuerst im Menü deine Verschlüsselung ein oder entsperre sie.".into());
        }
        self.load_wraps(&state["keys"], Some(cid));
        if epoch > 0 && state["rotate"] != true {
            let key = self.conv_key(cid, epoch).ok_or("Der Schlüssel dieser Unterhaltung wurde dir noch nicht freigegeben.")?;
            Ok(Some((epoch, key)))
        } else {
            self.rotate(cid, &state).map(Some)
        }
    }

    // ----------------------------------------------------------- Nachrichten

    pub fn conversations(&mut self) -> Res<Vec<Conversation>> {
        let v = self.api("GET", "api/conversations", None)?;
        let mut out = Vec::new();
        for c in v["conversations"].as_array().into_iter().flatten() {
            let last = &c["last_message"];
            let preview = if last["enc"].is_object() {
                self.decrypt(&last["enc"]).map(|p| str_of(&p["t"])).unwrap_or_else(|| "Verschlüsselte Nachricht".into())
            } else {
                str_of(&last["text"])
            };
            out.push(Conversation {
                id: c["id"].as_i64().unwrap_or(0),
                kind: str_of(&c["type"]),
                name: str_of(&c["name"]),
                preview: preview.split_whitespace().collect::<Vec<_>>().join(" "),
                unread: c["unread"].as_i64().unwrap_or(0),
                muted: c["muted"] == true,
                pinned: c["pinned"] == true,
                archived: c["archived"] == true,
                muted_until: str_of(&c["muted_until"]),
                role: str_of(&c["role"]),
                has_ai: c["has_ai"] == true,
                ai_context: str_of(&c["ai_context"]),
                description: str_of(&c["description"]),
                other_id: c["other"]["id"].as_i64().unwrap_or(0),
                presence: str_of(&c["other"]["presence"]),
                avatar: match c["other"]["id"].as_i64() {
                    Some(uid) => (c["other"]["has_avatar"] == true).then(|| format!("avatar/u/{uid}?v={}", str_of(&c["other"]["avatar_v"]))),
                    None => (c["has_avatar"] == true).then(|| format!("avatar/c/{}?v={}", c["id"], str_of(&c["avatar_v"]))),
                },
            });
        }
        Ok(out)
    }

    fn message(&mut self, m: &Value) -> Message {
        let encrypted = m["enc"].is_object();
        let deleted = m["deleted"] == true;
        let payload = if encrypted { self.decrypt(&m["enc"]) } else { None };
        let text = if deleted {
            "Nachricht gelöscht".to_string()
        } else if encrypted {
            payload.as_ref().map(|p| str_of(&p["t"])).unwrap_or_else(|| "Diese Nachricht kann noch nicht entschlüsselt werden.".into())
        } else {
            str_of(&m["body"])
        };
        let secrets = payload.as_ref().and_then(|p| p["a"].as_array()).cloned().unwrap_or_default();
        let attachments = m["attachments"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|a| {
                let id = a["id"].as_i64()?;
                Some(match secrets.iter().find(|s| s["id"].as_i64() == Some(id)) {
                    Some(s) => Attachment {
                        id,
                        name: str_of(&s["n"]),
                        key: s["k"].as_str().map(str::to_string),
                        mime: str_of(&s["m"]),
                        voice: s["vo"].as_i64() == Some(1) || s["vo"] == true,
                        duration_ms: s["d"].as_u64().unwrap_or(0),
                        raw: s.clone(),
                    },
                    None => Attachment {
                        id,
                        name: a["name"].as_str().or(a["original_name"].as_str()).unwrap_or("Datei").to_string(),
                        key: None,
                        mime: str_of(&a["mime"]),
                        voice: a["voice"] == true || a["is_voice"] == true,
                        duration_ms: a["duration_ms"].as_u64().unwrap_or(0),
                        raw: Value::Null,
                    },
                })
            })
            .collect();
        Message {
            id: m["id"].as_i64().unwrap_or(0),
            conversation_id: m["conversation_id"].as_i64().unwrap_or(0),
            sender: str_of(&m["sender"]["display_name"]),
            sender_id: m["sender"]["id"].as_i64().unwrap_or(0),
            own: m["sender"]["id"].as_i64() == Some(self.me),
            system: m["kind"] == "system",
            deleted,
            text,
            time: str_of(&m["created_at"]),
            encrypted,
            edited: !m["edited_at"].is_null(),
            attachments,
            data: m.clone(),
        }
    }

    /// Neueste Nachrichten, mit `before` die älteren davor. Liefert auch, ob es noch ältere gibt.
    pub fn messages(&mut self, cid: i64, before: Option<i64>) -> Res<(Vec<Message>, bool)> {
        let extra = before.map(|b| format!("&before={b}")).unwrap_or_default();
        let v = self.api("GET", &format!("api/conversations/{cid}/messages?limit=60{extra}"), None)?;
        let list: Vec<Value> = v["messages"].as_array().cloned().unwrap_or_default();
        Ok((list.iter().map(|m| self.message(m)).collect(), v["has_more_before"] == true))
    }

    pub fn message_by_id(&mut self, id: i64) -> Res<Message> {
        let v = self.api("GET", &format!("api/messages/{id}"), None)?;
        Ok(self.message(&v["message"]))
    }

    pub fn my_id(&self) -> i64 {
        self.me
    }

    pub fn thread(&mut self, root: i64) -> Res<Vec<Message>> {
        let v = self.api("GET", &format!("api/messages/{root}/thread"), None)?;
        let mut list = vec![v["root"].clone()];
        list.extend(v["replies"].as_array().or(v["messages"].as_array()).cloned().unwrap_or_default());
        Ok(list.iter().filter(|m| m.is_object()).map(|m| self.message(m)).collect())
    }

    pub fn mark_read(&mut self, cid: i64, message_id: i64) -> Res<()> {
        self.api("POST", &format!("api/conversations/{cid}/read"), Some(json!({ "message_id": message_id })))?;
        Ok(())
    }

    pub fn send(&mut self, cid: i64, text: &str, reply_to: Option<i64>, thread: Option<i64>) -> Res<()> {
        self.post_message(cid, text, reply_to, thread, &[], &[], false)
    }

    /// Mitglieder-IDs zu den @Namen im Text; bei Verschlüsselung kann der Server den Text nicht lesen.
    fn mention_ids(&mut self, cid: i64, text: &str) -> Vec<i64> {
        let names: Vec<String> = text
            .split(|c: char| c.is_whitespace() || ",;:!?()".contains(c))
            .filter_map(|w| w.strip_prefix('@'))
            .map(|n| n.trim_end_matches('.').to_lowercase())
            .filter(|n| !n.is_empty())
            .collect();
        if names.is_empty() {
            return Vec::new();
        }
        let Ok(v) = self.api("GET", &format!("api/conversations/{cid}"), None) else { return Vec::new() };
        v["conversation"]["members"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|m| m["username"].as_str().is_some_and(|u| names.contains(&u.to_lowercase())))
            .filter_map(|m| m["id"].as_i64())
            .filter(|id| *id != self.me)
            .collect()
    }

    #[allow(clippy::too_many_arguments)]
    fn post_message(&mut self, cid: i64, text: &str, reply_to: Option<i64>, thread: Option<i64>, ids: &[i64], secrets: &[Value], forwarded: bool) -> Res<()> {
        let mut body = json!({ "body": text, "client_uid": uuid::Uuid::new_v4().to_string(), "reply_to_id": reply_to, "thread_root_id": thread, "attachment_ids": ids, "forwarded": forwarded });
        if let Some((epoch, key)) = self.send_key(cid)? {
            body["body"] = json!(crypto::encrypt_message(&key, cid, epoch, self.me, text, secrets)?);
            body["e2ee_epoch"] = json!(epoch);
            body["mention_ids"] = json!(self.mention_ids(cid, text));
        }
        self.api("POST", &format!("api/conversations/{cid}/messages"), Some(body))?;
        Ok(())
    }

    pub fn edit(&mut self, message: &Message, text: &str) -> Res<()> {
        let cid = message.conversation_id;
        let mut body = json!({ "body": text });
        if let Some((epoch, key)) = self.send_key(cid)? {
            let secrets: Vec<Value> = message.attachments.iter().filter(|a| !a.raw.is_null()).map(|a| a.raw.clone()).collect();
            let mentions = self.mention_ids(cid, text);
            body = json!({ "body": crypto::encrypt_message(&key, cid, epoch, self.me, text, &secrets)?, "e2ee_epoch": epoch, "mention_ids": mentions });
        } else if message.encrypted {
            return Err("Eine verschlüsselte Nachricht kann nur bei eingeschalteter Verschlüsselung bearbeitet werden.".into());
        }
        self.api("PATCH", &format!("api/messages/{}", message.id), Some(body))?;
        Ok(())
    }

    // --------------------------------------------------------------- Dateien

    pub fn send_file(&mut self, cid: i64, name: &str, data: &[u8], text: &str, thread: Option<i64>) -> Res<()> {
        let (id, secret) = self.upload(cid, name, data, None)?;
        let secrets: Vec<Value> = secret.into_iter().collect();
        self.post_message(cid, text, None, thread, &[id], &secrets, false)
    }

    /// Sprachnachricht (MP3) senden.
    pub fn send_voice(&mut self, cid: i64, data: &[u8], duration_ms: u64, thread: Option<i64>) -> Res<()> {
        let (id, secret) = self.upload(cid, "sprachnachricht.mp3", data, Some(duration_ms))?;
        let secrets: Vec<Value> = secret.into_iter().collect();
        self.post_message(cid, "", None, thread, &[id], &secrets, false)
    }

    /// Nachricht samt Anhängen weiterleiten; der Inhalt wird für jedes Ziel neu verschlüsselt.
    pub fn forward(&mut self, message: &Message, target: i64) -> Res<()> {
        let mut ids = Vec::new();
        let mut secrets = Vec::new();
        for a in &message.attachments {
            let data = self.download(message.conversation_id, a)?;
            let voice = a.voice.then_some(a.duration_ms);
            let (id, secret) = self.upload(target, &a.name, &data, voice)?;
            ids.push(id);
            secrets.extend(secret);
        }
        if message.encrypted && message.text.starts_with("Diese Nachricht kann noch nicht") {
            return Err("Die Nachricht kann ohne Schlüssel nicht weitergeleitet werden.".into());
        }
        self.post_message(target, &message.text, None, None, &ids, &secrets, true)
    }

    /// Datei hochladen (verschlüsselt, wenn die Unterhaltung es ist): (Anhang-ID, Geheimeintrag für die Nachricht).
    fn upload(&mut self, cid: i64, name: &str, data: &[u8], voice: Option<u64>) -> Res<(i64, Option<Value>)> {
        let safe: String = name.chars().filter(|c| !matches!(c, '"' | '\r' | '\n' | '\\')).collect();
        let mime = mime_of(&safe);
        let secret = match self.send_key(cid)? {
            Some(_) => Some(crypto::encrypt_file(cid, data)?),
            None => None,
        };
        let (upload_name, upload_mime, bytes): (&str, &str, &[u8]) = match &secret {
            Some((blob, _)) => ("verschluesselt.bin", "application/octet-stream", blob),
            None => (&safe, mime, data),
        };
        let fields: &[(String, String)] = &match (&secret, voice) {
            (Some(_), _) => vec![("e2ee".to_string(), "1".to_string())],
            (None, Some(ms)) => vec![("voice".to_string(), "1".to_string()), ("duration_ms".to_string(), ms.to_string())],
            (None, None) => Vec::new(),
        };
        let (content_type, body) = multipart(fields, &[("file", upload_name, upload_mime, bytes)]);
        let csrf = self.csrf.clone();
        let result = self
            .request("POST", &format!("api/conversations/{cid}/uploads"))
            .set("Accept", "application/json")
            .set("X-CSRF-Token", &csrf)
            .set("Content-Type", &content_type)
            .send_bytes(&body);
        let res = Self::json_response(self.finish(result)?)?;
        let id = res["attachment"]["id"].as_i64().ok_or("Die Datei wurde nicht angenommen.")?;
        let entry = secret.map(|(_, key)| json!({ "id": id, "k": key, "n": safe, "m": mime, "z": data.len(), "w": null, "h": null, "vo": u8::from(voice.is_some()), "d": voice }));
        Ok((id, entry))
    }

    pub fn download(&mut self, cid: i64, a: &Attachment) -> Res<Vec<u8>> {
        let result = self.request("GET", &format!("files/{}?download=1", a.id)).call();
        let res = self.finish(result)?;
        if res.status() != 200 {
            return Err("Die Datei konnte nicht geladen werden.".into());
        }
        let mut data = Vec::new();
        res.into_reader().take(1 << 30).read_to_end(&mut data).map_err(net)?;
        match &a.key {
            Some(k) => crypto::decrypt_file(cid, k, &data),
            None => Ok(data),
        }
    }

    // -------------------------------------------------------------- Entwürfe

    /// Entwurf speichern (leer = löschen); in verschlüsselten Unterhaltungen nur verschlüsselt.
    pub fn save_draft(&mut self, cid: i64, thread: Option<i64>, reply: Option<i64>, text: &str) -> Res<()> {
        let body = match (text.trim().is_empty(), self.send_key(cid)) {
            (true, _) => String::new(),
            (false, Ok(Some((epoch, key)))) => crypto::encrypt_draft(&key, cid, epoch, self.me, text)?,
            (false, Ok(None)) => text.to_string(),
            // Ohne Schlüssel lieber gar nicht speichern als im Klartext.
            (false, Err(e)) => return Err(e),
        };
        self.api("PUT", &format!("api/conversations/{cid}/draft"), Some(json!({ "body": body, "thread_root_id": thread.unwrap_or(0), "reply_to_id": reply, "device": "desktop1" })))?;
        Ok(())
    }

    pub fn draft(&mut self, cid: i64, thread: Option<i64>) -> Res<String> {
        let v = self.api("GET", "api/drafts", None)?;
        let found = v["drafts"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|d| d["conversation_id"].as_i64() == Some(cid) && d["thread_root_id"].as_i64() == Some(thread.unwrap_or(0)))
            .max_by_key(|d| str_of(&d["updated_at"]))
            .map(|d| str_of(&d["body"]))
            .unwrap_or_default();
        let Some(rest) = found.strip_prefix("e2ee1:") else { return Ok(found) };
        let Some((epoch, data)) = rest.split_once(':') else { return Ok(String::new()) };
        let epoch: i64 = epoch.parse().unwrap_or(0);
        Ok(self.conv_key(cid, epoch).and_then(|k| crypto::decrypt_draft(&k, cid, epoch, self.me, data).ok()).unwrap_or_default())
    }

    /// Sicherheitsnummern der Mitglieder einer Unterhaltung: (Person, Nummer).
    pub fn safety_numbers(&mut self, cid: i64) -> Res<Vec<(String, String)>> {
        let state = self.api("GET", &format!("api/conversations/{cid}/e2ee"), None)?;
        let details = self.api("GET", &format!("api/conversations/{cid}"), None)?;
        let name = |uid: i64| details["conversation"]["members"].as_array().into_iter().flatten().find(|m| m["id"].as_i64() == Some(uid)).map(|m| str_of(&m["display_name"])).unwrap_or_else(|| format!("Person {uid}"));
        Self::members_with_keys(&state["members"]).into_iter().map(|(uid, public, _)| Ok((name(uid), crypto::fingerprint(&public)?))).collect()
    }

    /// Eine geänderte Sicherheitsnummer bewusst annehmen.
    pub fn trust_again(&mut self) {
        if let Some(f) = &self.pins_file {
            let _ = std::fs::remove_file(f);
        }
    }

    /// Schlüssel zurücksetzen (Passwort nötig); alte verschlüsselte Nachrichten werden unlesbar.
    pub fn reset_e2ee(&mut self, password: &str) -> Res<()> {
        self.api("POST", "api/e2ee/reset", Some(json!({ "password": password })))?;
        self.secret = None;
        self.keys.clear();
        self.wraps.clear();
        Ok(())
    }

    /// true, wenn es seit dem letzten Aufruf Neues gibt.
    pub fn poll(&mut self, view: i64, visible: bool) -> Res<bool> {
        let v = self.api("GET", &format!("api/poll?cursor={}&view={view}&active={}&visible={}", self.cursor, u8::from(visible), u8::from(visible)), None)?;
        self.cursor = v["cursor"].as_i64().unwrap_or(self.cursor);
        self.typing = v["typing"]["names"].as_array().into_iter().flatten().map(str_of).collect();
        Ok(v["reset"] == true || v["events"].as_array().is_some_and(|e| !e.is_empty()))
    }
}

/// Formularinhalt mit Dateien: (Content-Type, Daten).
fn multipart(fields: &[(String, String)], files: &[(&str, &str, &str, &[u8])]) -> (String, Vec<u8>) {
    let boundary = format!("vl{}", uuid::Uuid::new_v4().simple());
    let mut body = Vec::new();
    for (name, value) in fields {
        body.extend(format!("--{boundary}\r\nContent-Disposition: form-data; name=\"{name}\"\r\n\r\n{value}\r\n").bytes());
    }
    for (field, name, mime, data) in files {
        body.extend(format!("--{boundary}\r\nContent-Disposition: form-data; name=\"{field}\"; filename=\"{name}\"\r\nContent-Type: {mime}\r\n\r\n").bytes());
        body.extend_from_slice(data);
        body.extend(b"\r\n");
    }
    body.extend(format!("--{boundary}--\r\n").bytes());
    (format!("multipart/form-data; boundary={boundary}"), body)
}

fn mime_of(name: &str) -> &'static str {
    match name.rsplit('.').next().unwrap_or("").to_ascii_lowercase().as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "pdf" => "application/pdf",
        "txt" | "log" | "md" => "text/plain",
        "csv" => "text/csv",
        "zip" => "application/zip",
        "docx" => "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
        "xlsx" => "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
        "pptx" => "application/vnd.openxmlformats-officedocument.presentationml.presentation",
        "mp3" => "audio/mpeg",
        "mp4" => "video/mp4",
        _ => "application/octet-stream",
    }
}
