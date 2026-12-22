use std::collections::HashMap;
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
    pub name: String,
    pub preview: String,
    pub unread: i64,
}

#[derive(Clone, Debug)]
pub struct Message {
    pub id: i64,
    pub sender: String,
    pub own: bool,
    pub system: bool,
    pub text: String,
    pub time: String,
    pub encrypted: bool,
}

pub struct Client {
    agent: ureq::Agent,
    base: String,
    csrf: String,
    pub me: i64,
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

/// Wert direkt hinter `marker` bis zum nächsten Anführungszeichen.
fn attr(html: &str, marker: &str) -> Option<String> {
    let rest = &html[html.find(marker)? + marker.len()..];
    Some(rest[..rest.find('"')?].to_string())
}

impl Client {
    pub fn new(server: &str, pins_file: Option<PathBuf>) -> Res<Self> {
        let base = vylaris_common::normalize_server(server)?;
        let agent = ureq::AgentBuilder::new()
            .redirects(0)
            .timeout(Duration::from_secs(30))
            .user_agent("VylarisChat-Native/0.1 (Windows)")
            .build();
        Ok(Self { agent, base, csrf: String::new(), me: 0, cursor: 0, secret: None, keys: HashMap::new(), wraps: HashMap::new(), pins_file })
    }

    /// Seite oder Formular (nicht JSON): liefert Status, Weiterleitungsziel und Inhalt.
    fn page(&self, path: &str, form: Option<&[(&str, &str)]>) -> Res<(u16, String, String)> {
        let url = format!("{}{path}", self.base);
        let res = match form {
            Some(f) => self.agent.post(&url).send_form(f),
            None => self.agent.get(&url).call(),
        };
        let res = match res {
            Ok(r) | Err(ureq::Error::Status(_, r)) => r,
            Err(e) => return Err(net(e)),
        };
        let status = res.status();
        let location = res.header("location").unwrap_or("").to_string();
        Ok((status, location, res.into_string().map_err(net)?))
    }

    fn api(&self, method: &str, path: &str, body: Option<Value>) -> Res<Value> {
        let req = self
            .agent
            .request(method, &format!("{}{path}", self.base))
            .set("Accept", "application/json")
            .set("X-Requested-With", "XMLHttpRequest")
            .set("X-CSRF-Token", &self.csrf);
        let res = match body {
            Some(b) => req.send_json(b),
            None => req.call(),
        };
        match res {
            Ok(r) if r.status() < 300 => r.into_json().map_err(net),
            Ok(r) => Err(format!("Unerwartete Antwort des Servers ({}).", r.status())),
            Err(ureq::Error::Status(code, r)) => {
                let v: Value = r.into_json().unwrap_or(Value::Null);
                Err(v["error"].as_str().or(v["message"].as_str()).map(str::to_string).unwrap_or(format!("Serverfehler {code}.")))
            }
            Err(e) => Err(net(e)),
        }
    }

    fn form_token(&self, path: &str) -> Res<String> {
        let (_, _, html) = self.page(path, None)?;
        attr(&html, "name=\"_csrf\" value=\"").ok_or("Unter dieser Adresse läuft kein VylarisChat-Server.".into())
    }

    pub fn login(&mut self, email: &str, password: &str) -> Res<Login> {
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

    fn finish_login(&mut self) -> Res<()> {
        let (status, location, html) = self.page("", None)?;
        if status != 200 {
            return Err(if location.contains("password-change") || location.contains("security/2fa") {
                "Bitte schliesse zuerst im Browser die verlangte Einrichtung ab (neues Passwort oder 2FA).".into()
            } else {
                "Anmeldung fehlgeschlagen.".into()
            });
        }
        self.csrf = attr(&html, "name=\"csrf-token\" content=\"").ok_or("Anmeldung fehlgeschlagen.")?;
        let boot = self.api("GET", "api/bootstrap", None)?;
        self.me = boot["me"]["id"].as_i64().or(boot["user"]["id"].as_i64()).ok_or("Unerwartete Antwort des Servers.")?;
        self.cursor = boot["cursor"].as_i64().unwrap_or(0);
        Ok(())
    }

    pub fn logout(&mut self) {
        let _ = self.page("logout", Some(&[("_csrf", &self.csrf)]));
        self.secret = None;
        self.keys.clear();
        self.wraps.clear();
    }

    // ---------------------------------------------------------- Verschlüsselung

    fn load_wraps(&mut self, list: &Value, cid: Option<i64>) {
        for k in list.as_array().into_iter().flatten() {
            let id = k["conversation_id"].as_i64().or(cid);
            if let (Some(c), Some(e), Some(w)) = (id, k["epoch"].as_i64(), k["wrapped_key"].as_str()) {
                self.wraps.insert((c, e), w.to_string());
            }
        }
    }

    /// true: die Person hat Schlüssel, die noch entsperrt werden müssen.
    pub fn needs_unlock(&mut self) -> Res<bool> {
        let st = self.api("GET", "api/e2ee/status", None)?;
        Ok(st["has_keys"].as_bool() == Some(true) && self.secret.is_none())
    }

    pub fn unlock(&mut self, passphrase: &str) -> Res<()> {
        let st = self.api("GET", "api/e2ee/status", None)?;
        let der = crypto::unlock_private(passphrase, st["wrapped_private"].as_str().ok_or("Die Verschlüsselung ist nicht eingerichtet.")?)?;
        self.secret = Some(crypto::secret_from_pkcs8(&der)?);
        self.load_wraps(&st["keys"], None);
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

    fn decrypt(&mut self, enc: &Value) -> Option<String> {
        let (cid, epoch, sender) = (enc["c"].as_i64()?, enc["e"].as_i64()?, enc["s"].as_i64()?);
        let key = self.conv_key(cid, epoch)?;
        let p = crypto::decrypt_message(&key, cid, epoch, sender, enc["b"].as_str()?).ok()?;
        let text = p["t"].as_str().unwrap_or("").to_string();
        Some(if text.is_empty() { "Anhang".into() } else { text })
    }

    /// Prüft die gemerkten Schlüssel, bevor für jemanden umhüllt wird.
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

    /// Neue Schlüsselgeneration (erste Nachricht oder nach dem Austritt eines Mitglieds).
    fn rotate(&mut self, cid: i64, state: &Value) -> Res<(i64, Key)> {
        let epoch = state["epoch"].as_i64().unwrap_or(0) + 1;
        let members: Vec<(i64, String)> = state["members"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|m| Some((m["user_id"].as_i64()?, m["public_key"].as_str()?.to_string())))
            .collect();
        if !members.iter().any(|m| m.0 == self.me) {
            return Err("Dein Schlüssel ist nicht hinterlegt.".into());
        }
        self.check_pins(&members)?;
        let raw = crypto::random::<32>();
        let mut wraps = Vec::new();
        for m in state["members"].as_array().into_iter().flatten() {
            let (Some(uid), Some(public)) = (m["user_id"].as_i64(), m["public_key"].as_str()) else { continue };
            wraps.push(json!({ "user_id": uid, "key_version": m["key_version"], "wrapped_key": crypto::wrap_conv_key(&raw, public, cid, epoch, uid, self.me)? }));
        }
        self.api("POST", &format!("api/conversations/{cid}/e2ee/keys"), Some(json!({ "epoch": epoch, "new_epoch": true, "wraps": wraps })))?;
        self.keys.insert((cid, epoch), raw);
        Ok((epoch, raw))
    }

    // ------------------------------------------------------------- Nachrichten

    pub fn conversations(&mut self) -> Res<Vec<Conversation>> {
        let v = self.api("GET", "api/conversations", None)?;
        let mut out = Vec::new();
        for c in v["conversations"].as_array().into_iter().flatten() {
            let last = &c["last_message"];
            let last = if last.is_null() { &c["preview"] } else { last };
            let preview = match last["enc"].is_object() {
                true => self.decrypt(&last["enc"]).unwrap_or_else(|| "Verschlüsselte Nachricht".into()),
                false => last["text"].as_str().unwrap_or("").to_string(),
            };
            out.push(Conversation {
                id: c["id"].as_i64().unwrap_or(0),
                name: c["name"].as_str().unwrap_or("Unbekannt").to_string(),
                preview: preview.split_whitespace().collect::<Vec<_>>().join(" "),
                unread: c["unread"].as_i64().unwrap_or(0),
            });
        }
        Ok(out)
    }

    /// `mark_read` nur, wenn die Person den Chat selbst geöffnet oder darin geschrieben hat.
    pub fn messages(&mut self, cid: i64, mark_read: bool) -> Res<Vec<Message>> {
        let v = self.api("GET", &format!("api/conversations/{cid}/messages?limit=60"), None)?;
        let mut out = Vec::new();
        for m in v["messages"].as_array().into_iter().flatten() {
            let encrypted = m["enc"].is_object();
            let mut text = if m["deleted"].as_bool() == Some(true) {
                "Nachricht gelöscht".to_string()
            } else if encrypted {
                self.decrypt(&m["enc"]).unwrap_or_else(|| "Diese Nachricht kann noch nicht entschlüsselt werden.".into())
            } else {
                m["body"].as_str().unwrap_or("").to_string()
            };
            if text.is_empty() {
                text = "Anhang".into();
            }
            // Zeitstempel des Servers sind UTC.
            let at = m["created_at"].as_str().unwrap_or("");
            out.push(Message {
                id: m["id"].as_i64().unwrap_or(0),
                sender: m["sender"]["display_name"].as_str().unwrap_or("").to_string(),
                own: m["sender"]["id"].as_i64() == Some(self.me),
                system: m["kind"] == "system",
                text,
                time: at.to_string(),
                encrypted,
            });
        }
        if let Some(last) = out.last().filter(|_| mark_read) {
            let _ = self.api("POST", &format!("api/conversations/{cid}/read"), Some(json!({ "message_id": last.id })));
        }
        Ok(out)
    }

    /// Sendet verschlüsselt, wo die Unterhaltung es zulässt. Fällt nie stillschweigend auf Klartext zurück.
    pub fn send(&mut self, cid: i64, text: &str) -> Res<()> {
        let path = format!("api/conversations/{cid}/messages");
        let uid = uuid::Uuid::new_v4().to_string();
        let state = self.api("GET", &format!("api/conversations/{cid}/e2ee"), None)?;
        let epoch = state["epoch"].as_i64().unwrap_or(0);
        let mode = state["mode"].as_str().unwrap_or("off");
        let has_own_key = state["members"].as_array().into_iter().flatten().any(|m| m["user_id"].as_i64() == Some(self.me) && m["public_key"].is_string());
        let plain = mode == "off" || state["eligible"].as_bool() != Some(true) || (!has_own_key && epoch == 0 && mode != "required");
        if plain {
            self.api("POST", &path, Some(json!({ "body": text, "client_uid": uid })))?;
            return Ok(());
        }
        if self.secret.is_none() {
            return Err("Diese Unterhaltung ist verschlüsselt. Entsperre zuerst deine Verschlüsselung.".into());
        }
        self.load_wraps(&state["keys"], Some(cid));
        let (epoch, key) = if epoch > 0 && state["rotate"].as_bool() != Some(true) {
            (epoch, self.conv_key(cid, epoch).ok_or("Der Schlüssel dieser Unterhaltung wurde dir noch nicht freigegeben.")?)
        } else {
            self.rotate(cid, &state)?
        };
        let body = crypto::encrypt_message(&key, cid, epoch, self.me, text)?;
        self.api("POST", &path, Some(json!({ "body": body, "client_uid": uid, "e2ee_epoch": epoch, "mention_ids": [] })))?;
        Ok(())
    }

    /// true, wenn es seit dem letzten Aufruf Neues gibt.
    pub fn poll(&mut self, view: i64) -> Res<bool> {
        let v = self.api("GET", &format!("api/poll?cursor={}&view={view}&active=1&visible=1", self.cursor), None)?;
        self.cursor = v["cursor"].as_i64().unwrap_or(self.cursor);
        Ok(v["reset"].as_bool() == Some(true) || v["events"].as_array().is_some_and(|e| !e.is_empty()))
    }
}
