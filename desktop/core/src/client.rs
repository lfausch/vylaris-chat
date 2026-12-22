use std::collections::{BTreeMap, HashMap};
use std::io::Read;
use std::path::PathBuf;
use std::time::Duration;

use p256::SecretKey;
use serde_json::{json, Value};

use crate::crypto::{self, Key, Res};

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
}

#[derive(Clone, Debug)]
pub struct Attachment {
    pub id: i64,
    pub name: String,
    /// Dateischlüssel bei verschlüsselten Anhängen.
    pub key: Option<String>,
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
        Ok(Self { agent, base, cookies: BTreeMap::new(), csrf: String::new(), me: 0, my_name: String::new(), cursor: 0, secret: None, keys: HashMap::new(), wraps: HashMap::new(), pins_file })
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
            return Err(if location.contains("password-change") || location.contains("security/2fa") {
                "Bitte schliesse zuerst im Browser die verlangte Einrichtung ab (neues Passwort oder 2FA).".into()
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
                    Some(s) => Attachment { id, name: str_of(&s["n"]), key: s["k"].as_str().map(str::to_string), raw: s.clone() },
                    None => Attachment { id, name: a["name"].as_str().or(a["original_name"].as_str()).unwrap_or("Datei").to_string(), key: None, raw: Value::Null },
                })
            })
            .collect();
        Message {
            id: m["id"].as_i64().unwrap_or(0),
            conversation_id: m["conversation_id"].as_i64().unwrap_or(0),
            sender: str_of(&m["sender"]["display_name"]),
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
        self.post_message(cid, text, reply_to, thread, &[], &[])
    }

    fn post_message(&mut self, cid: i64, text: &str, reply_to: Option<i64>, thread: Option<i64>, ids: &[i64], secrets: &[Value]) -> Res<()> {
        let mut body = json!({ "body": text, "client_uid": uuid::Uuid::new_v4().to_string(), "reply_to_id": reply_to, "thread_root_id": thread, "attachment_ids": ids });
        if let Some((epoch, key)) = self.send_key(cid)? {
            body["body"] = json!(crypto::encrypt_message(&key, cid, epoch, self.me, text, secrets)?);
            body["e2ee_epoch"] = json!(epoch);
            body["mention_ids"] = json!([]);
        }
        self.api("POST", &format!("api/conversations/{cid}/messages"), Some(body))?;
        Ok(())
    }

    pub fn edit(&mut self, message: &Message, text: &str) -> Res<()> {
        let cid = message.conversation_id;
        let mut body = json!({ "body": text });
        if let Some((epoch, key)) = self.send_key(cid)? {
            let secrets: Vec<Value> = message.attachments.iter().filter(|a| !a.raw.is_null()).map(|a| a.raw.clone()).collect();
            body = json!({ "body": crypto::encrypt_message(&key, cid, epoch, self.me, text, &secrets)?, "e2ee_epoch": epoch, "mention_ids": [] });
        } else if message.encrypted {
            return Err("Eine verschlüsselte Nachricht kann nur bei eingeschalteter Verschlüsselung bearbeitet werden.".into());
        }
        self.api("PATCH", &format!("api/messages/{}", message.id), Some(body))?;
        Ok(())
    }

    // --------------------------------------------------------------- Dateien

    pub fn send_file(&mut self, cid: i64, name: &str, data: &[u8], text: &str, thread: Option<i64>) -> Res<()> {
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
        let boundary = format!("vl{}", uuid::Uuid::new_v4().simple());
        let mut body = Vec::with_capacity(bytes.len() + 512);
        if secret.is_some() {
            body.extend(format!("--{boundary}\r\nContent-Disposition: form-data; name=\"e2ee\"\r\n\r\n1\r\n").bytes());
        }
        body.extend(format!("--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"{upload_name}\"\r\nContent-Type: {upload_mime}\r\n\r\n").bytes());
        body.extend_from_slice(bytes);
        body.extend(format!("\r\n--{boundary}--\r\n").bytes());
        let csrf = self.csrf.clone();
        let result = self
            .request("POST", &format!("api/conversations/{cid}/uploads"))
            .set("Accept", "application/json")
            .set("X-CSRF-Token", &csrf)
            .set("Content-Type", &format!("multipart/form-data; boundary={boundary}"))
            .send_bytes(&body);
        let res = Self::json_response(self.finish(result)?)?;
        let id = res["attachment"]["id"].as_i64().ok_or("Die Datei wurde nicht angenommen.")?;
        let secrets: Vec<Value> = secret.iter().map(|(_, key)| json!({ "id": id, "k": key, "n": safe, "m": mime, "z": data.len(), "w": null, "h": null, "vo": 0, "d": null })).collect();
        self.post_message(cid, text, None, thread, &[id], &secrets)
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

    /// true, wenn es seit dem letzten Aufruf Neues gibt.
    pub fn poll(&mut self, view: i64, visible: bool) -> Res<bool> {
        let v = self.api("GET", &format!("api/poll?cursor={}&view={view}&active={}&visible={}", self.cursor, u8::from(visible), u8::from(visible)), None)?;
        self.cursor = v["cursor"].as_i64().unwrap_or(self.cursor);
        Ok(v["reset"] == true || v["events"].as_array().is_some_and(|e| !e.is_empty()))
    }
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
