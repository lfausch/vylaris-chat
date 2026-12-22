//! Alle Netzwerkzugriffe laufen in diesem Thread, die Oberfläche bleibt dadurch flüssig.
use std::collections::HashMap;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use slint::{ModelRc, Weak};
use vylaris_core::client::{Client, Conversation, Login, Message};
use vylaris_core::{update, vault};

use crate::view::{self, action, item};
use crate::{platform, AppWindow, Item};

pub enum Cmd {
    Start,
    Login(String, String, String),
    TwoFactor(String),
    Unlock(String),
    SkipUnlock,
    Open(i64),
    Send(String),
    Attach,
    Older,
    Select(i64),
    Action(String),
    Menu,
    ChatMenu,
    Item(String),
    Submit([String; 3]),
    CancelContext,
    Logout,
}

#[derive(Clone, Copy)]
struct Settings {
    beta: bool,
    auto_update: bool,
    notify: bool,
}

impl Settings {
    fn file() -> std::path::PathBuf {
        vylaris_common::config_dir().join("settings.json")
    }
    fn load() -> Self {
        let v: Value = std::fs::read_to_string(Self::file()).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
        Self { beta: v["beta"] == true, auto_update: v["auto_update"] != false, notify: v["notify"] != false }
    }
    fn save(self) {
        let _ = std::fs::create_dir_all(vylaris_common::config_dir());
        let _ = std::fs::write(Self::file(), json!({ "beta": self.beta, "auto_update": self.auto_update, "notify": self.notify }).to_string());
    }
}

/// Was das offene Dialogblatt beim Bestätigen tut.
#[derive(Clone, PartialEq)]
enum Form {
    None,
    NewChat,
    NewGroup,
    Search,
    Status,
    Password,
    SetupKeys,
    Passphrase,
    AddMember,
    Rename,
    Poll,
    Event,
    Delete(i64),
    Leave,
}

fn ui(win: &Weak<AppWindow>, f: impl FnOnce(AppWindow) + Send + 'static) {
    let _ = win.upgrade_in_event_loop(f);
}

/// Sucht im Hintergrund nach Updates: beim Start, alle sechs Stunden und auf Wunsch.
fn spawn_updater(win: Weak<AppWindow>, settings: Arc<Mutex<Settings>>, rx: Receiver<bool>) {
    std::thread::spawn(move || {
        let Some(exe) = platform::exe() else { return };
        let _ = std::fs::remove_file(exe.with_extension("old"));
        let mut manual = false;
        loop {
            let s = *settings.lock().unwrap();
            if s.auto_update || manual {
                match update::check_and_install(&exe, env!("CHAT_VERSION"), s.beta) {
                    Ok(Some(tag)) => ui(&win, move |w| w.set_update_note(format!("Version {tag} ist bereit.").into())),
                    Ok(None) if manual => ui(&win, |w| {
                        w.set_sheet_text("Du hast die neueste Version.".into());
                    }),
                    Err(e) if manual => ui(&win, move |w| {
                        w.set_sheet_text("Die Suche ist fehlgeschlagen.".into());
                        w.set_error(e.into());
                    }),
                    _ => {}
                }
            }
            manual = match rx.recv_timeout(Duration::from_secs(6 * 3600)) {
                Ok(m) => m,
                Err(RecvTimeoutError::Timeout) => false,
                Err(RecvTimeoutError::Disconnected) => return,
            };
        }
    });
}

struct Worker {
    win: Weak<AppWindow>,
    client: Option<Client>,
    settings: Arc<Mutex<Settings>>,
    updater: Sender<bool>,
    conversations: Vec<Conversation>,
    unread: HashMap<i64, i64>,
    open: i64,
    latest: Vec<Message>,
    older: Vec<Message>,
    has_older: bool,
    thread: Option<i64>,
    reply: Option<i64>,
    edit: Option<i64>,
    selected: i64,
    form: Form,
    signed_in: bool,
}

pub fn spawn(win: Weak<AppWindow>, _tx: Sender<Cmd>, rx: Receiver<Cmd>) {
    let settings = Arc::new(Mutex::new(Settings::load()));
    let (updater, updates) = std::sync::mpsc::channel();
    spawn_updater(win.clone(), settings.clone(), updates);
    let worker = Worker {
        win,
        client: None,
        settings,
        updater,
        conversations: Vec::new(),
        unread: HashMap::new(),
        open: 0,
        latest: Vec::new(),
        older: Vec::new(),
        has_older: false,
        thread: None,
        reply: None,
        edit: None,
        selected: 0,
        form: Form::None,
        signed_in: false,
    };
    std::thread::spawn(move || worker.run(rx));
}

type Done = Result<(), String>;

impl Worker {
    fn client(&mut self) -> Result<&mut Client, String> {
        self.client.as_mut().ok_or_else(|| "Nicht angemeldet.".to_string())
    }

    fn new_client(server: &str) -> Result<Client, String> {
        Client::new(server, Some(vylaris_common::config_dir().join("pins.json")))
    }

    fn run(mut self, rx: Receiver<Cmd>) {
        let mut last_pending = Instant::now();
        loop {
            match rx.recv_timeout(Duration::from_secs(3)) {
                Ok(cmd) => {
                    let error = self.handle(cmd).err().unwrap_or_default();
                    ui(&self.win, move |w| {
                        w.set_busy(false);
                        w.set_error(error.into());
                    });
                }
                Err(RecvTimeoutError::Timeout) if self.signed_in => {
                    if last_pending.elapsed() > Duration::from_secs(45) {
                        last_pending = Instant::now();
                        let _ = self.client().and_then(Client::serve_pending);
                    }
                    if let Err(e) = self.tick() {
                        ui(&self.win, move |w| w.set_error(e.into()));
                    }
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return,
            }
        }
    }

    fn tick(&mut self) -> Done {
        let open = self.open;
        if self.client()?.poll(open, true)? {
            self.refresh(false)?;
        }
        Ok(())
    }

    // ------------------------------------------------------------- Anzeige

    fn refresh_list(&mut self) -> Done {
        let list = self.client()?.conversations()?;
        let notify = self.settings.lock().unwrap().notify;
        for c in &list {
            let before = self.unread.insert(c.id, c.unread);
            if notify && !c.muted && before.is_some_and(|b| c.unread > b) {
                // Ohne Nachrichtentext: nichts Vertrauliches auf dem Sperrbildschirm.
                let _ = notify_rust::Notification::new().appname("VylarisChat").summary("VylarisChat").body(&format!("Neue Nachricht: {}", c.name)).show();
            }
        }
        let rows = view::conversations(&list);
        self.conversations = list;
        ui(&self.win, move |w| w.set_conversations(view::model(rows)));
        Ok(())
    }

    fn visible(&self) -> Vec<Message> {
        if self.thread.is_some() {
            return self.latest.clone();
        }
        let first = self.latest.first().map(|m| m.id).unwrap_or(i64::MAX);
        self.older.iter().filter(|m| m.id < first).chain(self.latest.iter()).cloned().collect()
    }

    fn show(&mut self) {
        let rows = view::messages(&self.visible());
        let (cid, has_older, selected) = (self.open, self.has_older && self.thread.is_none(), self.selected);
        let actions = self.actions();
        ui(&self.win, move |w| {
            if i64::from(w.get_current()) != cid {
                return;
            }
            w.set_messages(view::model(rows));
            w.set_has_older(has_older);
            w.set_selected(selected as i32);
            w.set_actions(view::model(actions));
        });
    }

    /// `mark_read` nur, wenn die Person den Chat selbst geöffnet oder darin geschrieben hat.
    fn refresh(&mut self, mark_read: bool) -> Done {
        if self.open != 0 {
            let (cid, thread) = (self.open, self.thread);
            let c = self.client()?;
            match thread {
                Some(root) => self.latest = c.thread(root)?,
                None => {
                    let (list, has_older) = c.messages(cid, None)?;
                    if mark_read {
                        if let Some(last) = list.last() {
                            let _ = c.mark_read(cid, last.id);
                        }
                    }
                    self.latest = list;
                    if self.older.is_empty() {
                        self.has_older = has_older;
                    }
                }
            }
            self.show();
        }
        self.refresh_list()
    }

    fn set_context(&self) {
        let text = if self.edit.is_some() {
            "Nachricht bearbeiten"
        } else if self.reply.is_some() {
            "Antwort auf die gewählte Nachricht"
        } else if self.thread.is_some() {
            "Thread: deine Nachricht geht in den Thread"
        } else {
            ""
        };
        ui(&self.win, move |w| w.set_context(text.into()));
    }

    fn reset_chat(&mut self) {
        self.older.clear();
        self.latest.clear();
        self.thread = None;
        self.reply = None;
        self.edit = None;
        self.selected = 0;
        self.set_context();
    }

    fn actions(&self) -> Vec<crate::Action> {
        let Some(m) = self.visible().into_iter().find(|m| m.id == self.selected && !m.deleted && !m.system) else { return Vec::new() };
        let mut out = vec![action("reply", "Antworten")];
        if self.thread.is_none() {
            out.push(action("thread", "Thread"));
        }
        for (i, a) in m.attachments.iter().enumerate() {
            out.push(action(format!("save:{i}"), format!("Speichern: {}", a.name)));
        }
        for o in m.data["poll"]["options"].as_array().into_iter().flatten() {
            if m.data["poll"]["closed"] != true {
                out.push(action(format!("vote:{}", o["id"]), format!("Stimmen: {}", o["label"].as_str().unwrap_or(""))));
            }
        }
        if m.data["event"].is_object() && m.data["event"]["cancelled"] != true {
            out.extend([action("rsvp:yes", "Zusagen"), action("rsvp:maybe", "Vielleicht"), action("rsvp:no", "Absagen")]);
        }
        if m.data["meeting"].is_object() {
            out.push(action("web", "Meeting im Browser öffnen"));
        }
        if m.own {
            if m.data["kind"] == "text" {
                out.push(action("edit", "Bearbeiten"));
            }
            out.push(action("delete", "Löschen"));
        }
        for (i, (_, word)) in view::REACTIONS.iter().enumerate() {
            out.push(action(format!("react:{i}"), *word));
        }
        let pinned = m.data["pinned"] == true;
        out.push(action("pin", if pinned { "Lösen" } else { "Anheften" }));
        out.push(action("bookmark", if m.data["bookmarked"] == true { "Lesezeichen entfernen" } else { "Lesezeichen" }));
        out
    }

    // ---------------------------------------------------------- Dialogblatt

    fn sheet(&mut self, form: Form, title: &str, text: &str, items: Vec<Item>, labels: &[&str], ok: &str, secret: bool) {
        self.form = form;
        let (title, text, ok) = (title.to_string(), text.to_string(), ok.to_string());
        let labels: Vec<String> = labels.iter().map(|s| s.to_string()).collect();
        ui(&self.win, move |w| {
            view::clear_fields(&w);
            let label = |i: usize| labels.get(i).cloned().unwrap_or_default().into();
            w.set_label1(label(0));
            w.set_label2(label(1));
            w.set_label3(label(2));
            w.set_sheet_fields(labels.len() as i32);
            w.set_sheet_title(title.into());
            w.set_sheet_text(text.into());
            w.set_sheet_items(view::model(items));
            w.set_sheet_ok(ok.into());
            w.set_secret(secret);
            w.set_sheet_open(true);
        });
    }

    fn close(&mut self) {
        self.form = Form::None;
        ui(&self.win, |w| {
            w.set_sheet_open(false);
            view::clear_fields(&w);
        });
    }

    fn menu(&mut self) -> Done {
        let (enabled, has_keys, unlocked) = self.client()?.e2ee_state()?;
        let s = *self.settings.lock().unwrap();
        let onoff = |b: bool| if b { "Ein" } else { "Aus" };
        let mut items = vec![item("newchat", "Neuer Chat", ""), item("newgroup", "Neue Gruppe", ""), item("search", "Suchen", ""), item("bookmarks", "Lesezeichen", ""), item("archived", "Archivierte Chats", "")];
        if enabled && !has_keys {
            items.push(item("setupkeys", "Verschlüsselung einrichten", "Ende-zu-Ende-Verschlüsselung ist eingeschaltet"));
        }
        if has_keys && !unlocked {
            items.push(item("unlock", "Verschlüsselung entsperren", ""));
        }
        if has_keys {
            items.push(item("passphrase", "Passphrase ändern", ""));
        }
        items.extend([
            item("status", "Statusmeldung", ""),
            item("password", "Passwort ändern", ""),
            item("notify", "Benachrichtigungen", onoff(s.notify)),
            item("channel", "Update-Kanal", if s.beta { "Beta (auch Vorabversionen)" } else { "Stable" }),
            item("autoupdate", "Automatische Updates", onoff(s.auto_update)),
            item("checkupdate", "Jetzt nach Updates suchen", ""),
            item("web", "Im Browser öffnen", "Weitere Einstellungen und Administration"),
            item("about", "Über VylarisChat", ""),
            item("logout", "Abmelden", ""),
        ]);
        self.sheet(Form::None, "Menü", "", items, &[], "", false);
        Ok(())
    }

    fn chat_menu(&mut self) -> Done {
        let Some(c) = self.conversations.iter().find(|c| c.id == self.open).cloned() else { return Ok(()) };
        let mut items = vec![item("info", "Mitglieder", ""), item("mute", if c.muted { "Stummschaltung aufheben" } else { "Stummschalten" }, ""), item("pinchat", if c.pinned { "Nicht mehr anheften" } else { "Chat anheften" }, ""), item("archive", if c.archived { "Aus dem Archiv holen" } else { "Archivieren" }, "")];
        items.push(item("poll", "Umfrage erstellen", ""));
        items.push(item("event", "Termin erstellen", ""));
        items.push(item("meeting", "Videomeeting starten", "Öffnet im Browser, nicht Ende-zu-Ende-verschlüsselt"));
        if c.kind == "group" {
            items.extend([item("addmember", "Mitglied hinzufügen", ""), item("rename", "Gruppe umbenennen", ""), item("leave", "Gruppe verlassen", "")]);
        }
        self.sheet(Form::None, &c.name, "", items, &[], "", false);
        Ok(())
    }

    fn find_user(&mut self, name: &str) -> Result<i64, String> {
        let wanted = name.trim().trim_start_matches('@').to_lowercase();
        let query: String = wanted.bytes().map(|b| if b.is_ascii_alphanumeric() { (b as char).to_string() } else { format!("%{b:02X}") }).collect();
        let v = self.client()?.api("GET", &format!("api/users?q={query}"), None)?;
        let users = v["users"].as_array().cloned().unwrap_or_default();
        let exact = users.iter().find(|u| ["username", "email", "display_name"].iter().any(|k| u[*k].as_str().is_some_and(|x| x.to_lowercase() == wanted)));
        exact.or(if users.len() == 1 { users.first() } else { None }).and_then(|u| u["id"].as_i64()).ok_or(format!("Person «{}» ist nicht eindeutig oder unbekannt.", name.trim()))
    }

    fn open_chat(&mut self, id: i64) -> Done {
        self.close();
        self.refresh_list()?;
        let name = self.conversations.iter().find(|c| c.id == id).map(|c| c.name.clone()).unwrap_or_default();
        self.reset_chat();
        self.open = id;
        ui(&self.win, move |w| {
            w.set_current(id as i32);
            w.set_current_name(name.into());
            w.set_messages(ModelRc::default());
        });
        self.refresh(true)
    }

    fn prefs(&mut self, key: &str, value: bool) -> Done {
        let cid = self.open;
        self.client()?.api("PATCH", &format!("api/conversations/{cid}/prefs"), Some(json!({ key: value })))?;
        self.close();
        self.refresh_list()
    }

    fn item(&mut self, id: &str) -> Done {
        let cid = self.open;
        let current = self.conversations.iter().find(|c| c.id == cid).cloned();
        match id {
            "newchat" => self.sheet(Form::NewChat, "Neuer Chat", "Benutzername, Name oder E-Mail der Person.", vec![], &["Person"], "Chat öffnen", false),
            "newgroup" => self.sheet(Form::NewGroup, "Neue Gruppe", "Mitglieder mit Komma trennen.", vec![], &["Gruppenname", "Mitglieder"], "Erstellen", false),
            "search" => self.sheet(Form::Search, "Suchen", "Verschlüsselte Nachrichten kann der Server nicht durchsuchen.", vec![], &["Suchbegriff"], "Suchen", false),
            "status" => self.sheet(Form::Status, "Statusmeldung", "Leer lassen, um sie zu entfernen.", vec![], &["Status"], "Speichern", false),
            "password" => self.sheet(Form::Password, "Passwort ändern", "", vec![], &["Bisheriges Passwort", "Neues Passwort", "Neues Passwort wiederholen"], "Ändern", true),
            "setupkeys" => self.sheet(Form::SetupKeys, "Verschlüsselung einrichten", "Wähle eine Passphrase mit mindestens 10 Zeichen. Sie kann nicht wiederhergestellt werden: ohne sie sind verschlüsselte Nachrichten auf neuen Geräten nicht lesbar.", vec![], &["Passphrase", "Passphrase wiederholen"], "Einrichten", true),
            "passphrase" => self.sheet(Form::Passphrase, "Passphrase ändern", "", vec![], &["Bisherige Passphrase", "Neue Passphrase", "Neue wiederholen"], "Ändern", true),
            "unlock" => {
                self.close();
                ui(&self.win, |w| w.set_screen("unlock".into()));
            }
            "notify" | "channel" | "autoupdate" => {
                {
                    let mut s = self.settings.lock().unwrap();
                    match id {
                        "notify" => s.notify = !s.notify,
                        "channel" => s.beta = !s.beta,
                        _ => s.auto_update = !s.auto_update,
                    }
                    s.save();
                }
                if id == "channel" {
                    let _ = self.updater.send(false);
                }
                self.menu()?;
            }
            "checkupdate" => {
                self.sheet(Form::None, "Updates", "Suche läuft …", vec![], &[], "", false);
                let _ = self.updater.send(true);
            }
            "web" => {
                let base = self.client()?.base.clone();
                let _ = open::that_detached(base);
                self.close();
            }
            "about" => self.sheet(Form::None, "Über VylarisChat", concat!("Version ", env!("CHAT_VERSION"), ". powered by VylarisChat"), vec![], &[], "", false),
            "logout" => return self.logout(),
            "bookmarks" => {
                let v = self.client()?.api("GET", "api/bookmarks", None)?;
                let items = v["bookmarks"].as_array().into_iter().flatten().filter_map(|b| {
                    let conv = b["conversation_id"].as_i64()?;
                    let chat = self.conversations.iter().find(|c| c.id == conv).map(|c| c.name.as_str()).unwrap_or("Unterhaltung");
                    let label = format!("{} in {chat}", b["sender_name"].as_str().unwrap_or(""));
                    Some(item(format!("open:{conv}"), label, b["preview"].as_str().unwrap_or("")))
                }).collect();
                self.sheet(Form::None, "Lesezeichen", "", items, &[], "", false);
            }
            "archived" => {
                let items: Vec<Item> = self.conversations.iter().filter(|c| c.archived).map(|c| item(format!("open:{}", c.id), c.name.clone(), c.preview.clone())).collect();
                let text = if items.is_empty() { "Keine archivierten Chats." } else { "" };
                self.sheet(Form::None, "Archivierte Chats", text, items, &[], "", false);
            }
            "info" => {
                let v = self.client()?.api("GET", &format!("api/conversations/{cid}"), None)?;
                let items = v["conversation"]["members"].as_array().into_iter().flatten().map(|m| item("none", m["display_name"].as_str().unwrap_or(""), m["username"].as_str().unwrap_or(""))).collect();
                self.sheet(Form::None, "Mitglieder", "", items, &[], "", false);
            }
            "mute" => return self.prefs("muted", !current.is_some_and(|c| c.muted)),
            "pinchat" => return self.prefs("pinned", !current.is_some_and(|c| c.pinned)),
            "archive" => return self.prefs("archived", !current.is_some_and(|c| c.archived)),
            "poll" => self.sheet(Form::Poll, "Umfrage erstellen", "Antworten mit Semikolon trennen. Umfragen sind nicht Ende-zu-Ende-verschlüsselt.", vec![], &["Frage", "Antworten"], "Erstellen", false),
            "event" => self.sheet(Form::Event, "Termin erstellen", "Zeit als TT.MM.JJJJ HH:MM. Termine sind nicht Ende-zu-Ende-verschlüsselt.", vec![], &["Titel", "Beginn", "Ort"], "Erstellen", false),
            "meeting" => {
                let c = self.client()?;
                c.api("POST", &format!("api/conversations/{cid}/meeting"), Some(json!({})))?;
                let _ = open::that_detached(c.base.clone());
                self.close();
                return self.refresh(false);
            }
            "addmember" => self.sheet(Form::AddMember, "Mitglied hinzufügen", "", vec![], &["Person"], "Hinzufügen", false),
            "rename" => self.sheet(Form::Rename, "Gruppe umbenennen", "", vec![], &["Neuer Name"], "Speichern", false),
            "leave" => self.sheet(Form::Leave, "Gruppe verlassen", "Du verlierst den Zugriff auf diese Gruppe.", vec![], &[], "Verlassen", false),
            _ => {
                if let Some(n) = id.strip_prefix("open:").and_then(|n| n.parse().ok()) {
                    return self.open_chat(n);
                }
            }
        }
        Ok(())
    }

    fn submit(&mut self, [a, b, c]: [String; 3]) -> Done {
        let cid = self.open;
        match self.form.clone() {
            Form::None => return Ok(()),
            Form::NewChat => {
                let uid = self.find_user(&a)?;
                let v = self.client()?.api("POST", "api/conversations/direct", Some(json!({ "user_id": uid })))?;
                let id = v["id"].as_i64().or(v["conversation"]["id"].as_i64()).or(v["conversation_id"].as_i64()).ok_or("Unerwartete Antwort.")?;
                return self.open_chat(id);
            }
            Form::NewGroup => {
                let mut ids = Vec::new();
                for name in b.split(',').filter(|n| !n.trim().is_empty()) {
                    ids.push(self.find_user(name)?);
                }
                let v = self.client()?.api("POST", "api/conversations/group", Some(json!({ "name": a, "description": "", "member_ids": ids })))?;
                let id = v["id"].as_i64().or(v["conversation"]["id"].as_i64()).or(v["conversation_id"].as_i64()).ok_or("Unerwartete Antwort.")?;
                return self.open_chat(id);
            }
            Form::Search => {
                let query: String = a.bytes().map(|b| if b.is_ascii_alphanumeric() { (b as char).to_string() } else { format!("%{b:02X}") }).collect();
                let v = self.client()?.api("GET", &format!("api/search?q={query}"), None)?;
                let items: Vec<Item> = v["messages"].as_array().into_iter().flatten().filter_map(|m| {
                    let conv = m["conversation_id"].as_i64()?;
                    let label = format!("{} in {}", m["sender_name"].as_str().unwrap_or(""), m["conversation_name"].as_str().unwrap_or(""));
                    Some(item(format!("open:{conv}"), label, m["snippet"].as_str().unwrap_or("")))
                }).collect();
                let text = if items.is_empty() { "Keine Treffer." } else { "" };
                self.sheet(Form::None, "Treffer", text, items, &[], "", false);
                return Ok(());
            }
            Form::Status => {
                self.client()?.api("PATCH", "api/me", Some(json!({ "status_message": a })))?;
            }
            Form::Password => {
                if b != c {
                    return Err("Die neuen Passwörter stimmen nicht überein.".into());
                }
                self.client()?.api("POST", "api/me/password", Some(json!({ "current": a, "new": b })))?;
            }
            Form::SetupKeys => {
                if a != b {
                    return Err("Die Passphrasen stimmen nicht überein.".into());
                }
                let der = self.client()?.setup_e2ee(&a)?;
                let _ = vault::save("device.key", &der);
                ui(&self.win, |w| w.set_locked(false));
            }
            Form::Passphrase => {
                if b != c {
                    return Err("Die neuen Passphrasen stimmen nicht überein.".into());
                }
                self.client()?.change_passphrase(&a, &b)?;
            }
            Form::AddMember => {
                let uid = self.find_user(&a)?;
                self.client()?.api("POST", &format!("api/conversations/{cid}/members"), Some(json!({ "user_ids": [uid] })))?;
            }
            Form::Rename => {
                self.client()?.api("PATCH", &format!("api/conversations/{cid}"), Some(json!({ "name": a })))?;
                let name = a.clone();
                ui(&self.win, move |w| w.set_current_name(name.into()));
            }
            Form::Poll => {
                let options: Vec<&str> = b.split(';').map(str::trim).filter(|o| !o.is_empty()).collect();
                self.client()?.api("POST", &format!("api/conversations/{cid}/polls"), Some(json!({ "question": a, "options": options })))?;
            }
            Form::Event => {
                let start = chrono::NaiveDateTime::parse_from_str(b.trim(), "%d.%m.%Y %H:%M")
                    .ok()
                    .and_then(|d| d.and_local_timezone(chrono::Local).earliest())
                    .ok_or("Bitte den Beginn als TT.MM.JJJJ HH:MM angeben.")?;
                self.client()?.api("POST", &format!("api/conversations/{cid}/events"), Some(json!({ "title": a, "starts_at": start.to_rfc3339(), "location": c, "all_day": false })))?;
            }
            Form::Delete(mid) => {
                self.client()?.api("DELETE", &format!("api/messages/{mid}"), None)?;
                self.selected = 0;
            }
            Form::Leave => {
                self.client()?.api("POST", &format!("api/conversations/{cid}/leave"), Some(json!({})))?;
                self.close();
                self.reset_chat();
                self.open = 0;
                ui(&self.win, |w| {
                    w.set_current(0);
                    w.set_messages(ModelRc::default());
                });
                return self.refresh_list();
            }
        }
        self.close();
        self.refresh(false)
    }

    fn message_action(&mut self, id: &str) -> Done {
        let Some(m) = self.visible().into_iter().find(|m| m.id == self.selected) else { return Ok(()) };
        let (verb, arg) = id.split_once(':').unwrap_or((id, ""));
        let mid = m.id;
        match verb {
            "reply" => {
                self.reply = Some(mid);
                self.edit = None;
                self.set_context();
            }
            "edit" => {
                self.edit = Some(mid);
                self.reply = None;
                self.set_context();
                let text = m.text.clone();
                ui(&self.win, move |w| w.set_draft(text.into()));
            }
            "thread" => {
                self.thread = Some(mid);
                self.selected = 0;
                self.set_context();
            }
            "delete" => self.sheet(Form::Delete(mid), "Nachricht löschen", "Die Nachricht wird für alle gelöscht.", vec![], &[], "Löschen", false),
            "save" => {
                let a = arg.parse::<usize>().ok().and_then(|i| m.attachments.get(i)).cloned().ok_or("Anhang nicht gefunden.")?;
                // Nur speichern, nie automatisch öffnen.
                let file = a.name.rsplit(['/', '\\']).next().unwrap_or("Datei").to_string();
                if let Some(target) = rfd::FileDialog::new().set_file_name(file).save_file() {
                    let data = self.client()?.download(m.conversation_id, &a)?;
                    std::fs::write(target, data).map_err(|e| format!("Speichern fehlgeschlagen ({e})."))?;
                }
            }
            "vote" => {
                let chosen: i64 = arg.parse().map_err(|_| "Ungültig.")?;
                let poll = &m.data["poll"];
                let mut ids: Vec<i64> = poll["options"].as_array().into_iter().flatten().filter(|o| o["mine"] == true).filter_map(|o| o["id"].as_i64()).collect();
                if ids.contains(&chosen) {
                    ids.retain(|i| *i != chosen);
                } else if poll["multiple"] == true {
                    ids.push(chosen);
                } else {
                    ids = vec![chosen];
                }
                let pid = poll["id"].as_i64().unwrap_or(0);
                self.client()?.api("POST", &format!("api/polls/{pid}/vote"), Some(json!({ "option_ids": ids })))?;
            }
            "rsvp" => {
                let eid = m.data["event"]["id"].as_i64().unwrap_or(0);
                self.client()?.api("POST", &format!("api/events/{eid}/rsvp"), Some(json!({ "status": arg })))?;
            }
            "react" => {
                let emoji = arg.parse::<usize>().ok().and_then(|i| view::REACTIONS.get(i)).ok_or("Ungültig.")?.0;
                self.client()?.api("POST", &format!("api/messages/{mid}/reactions"), Some(json!({ "emoji": emoji })))?;
            }
            "pin" | "bookmark" => {
                let set = m.data[if verb == "pin" { "pinned" } else { "bookmarked" }] == true;
                self.client()?.api(if set { "DELETE" } else { "PUT" }, &format!("api/messages/{mid}/{verb}"), Some(json!({})))?;
            }
            "web" => {
                let _ = open::that_detached(self.client()?.base.clone());
            }
            _ => {}
        }
        if matches!(verb, "reply" | "edit" | "save" | "delete" | "web") {
            self.show();
            Ok(())
        } else {
            self.refresh(false)
        }
    }

    // ------------------------------------------------------------ Anmeldung

    fn after_login(&mut self) -> Done {
        let c = self.client()?;
        let session = c.session();
        let _ = vault::save("session", session.as_bytes());
        let (_, has_keys, _) = c.e2ee_state()?;
        if has_keys {
            let ok = vault::load("device.key").and_then(|k| c.use_device_key(&k).ok()).unwrap_or(false);
            if !ok {
                ui(&self.win, |w| w.set_screen("unlock".into()));
                return Ok(());
            }
        }
        self.enter_main(false)
    }

    fn enter_main(&mut self, locked: bool) -> Done {
        self.signed_in = true;
        ui(&self.win, move |w| {
            w.set_locked(locked);
            w.set_screen("main".into());
        });
        let _ = self.client()?.serve_pending();
        self.refresh(false)
    }

    fn logout(&mut self) -> Done {
        if let Some(mut c) = self.client.take() {
            c.logout();
        }
        // Beim Abmelden werden Sitzung und Geräteschlüssel entfernt.
        vault::remove("session");
        vault::remove("device.key");
        self.signed_in = false;
        self.open = 0;
        self.unread.clear();
        self.reset_chat();
        self.close();
        ui(&self.win, |w| {
            w.set_current(0);
            w.set_messages(ModelRc::default());
            w.set_conversations(ModelRc::default());
            w.set_draft("".into());
            w.set_screen("login".into());
        });
        Ok(())
    }

    fn send(&mut self, text: String) -> Done {
        if text.trim().is_empty() || self.open == 0 {
            return Ok(());
        }
        let (cid, reply, thread) = (self.open, self.reply, self.thread);
        match self.edit {
            Some(mid) => {
                let m = self.visible().into_iter().find(|m| m.id == mid).ok_or("Nachricht nicht gefunden.")?;
                self.client()?.edit(&m, &text)?;
            }
            None => self.client()?.send(cid, &text, reply, thread)?,
        }
        // Erst nach Erfolg leeren, damit bei einem Fehler nichts verloren geht.
        ui(&self.win, move |w| {
            if w.get_draft() == text.as_str() {
                w.set_draft("".into());
            }
        });
        self.edit = None;
        self.reply = None;
        self.set_context();
        self.refresh(true)
    }

    fn handle(&mut self, cmd: Cmd) -> Done {
        match cmd {
            Cmd::Start => {
                let (Some(server), Some(session)) = (vylaris_common::load_server(), vault::load("session")) else { return Ok(()) };
                let mut c = Self::new_client(&server)?;
                // Abgelaufene Sitzung: einfach beim Anmeldefenster bleiben.
                if c.resume(&String::from_utf8_lossy(&session)).is_ok() {
                    self.client = Some(c);
                    self.after_login()?;
                }
                Ok(())
            }
            Cmd::Login(server, email, password) => {
                let mut c = Self::new_client(&server)?;
                let step = c.login(email.trim(), &password)?;
                let _ = vylaris_common::save_server(&c.base);
                self.client = Some(c);
                match step {
                    Login::Ok => self.after_login(),
                    Login::NeedsCode => {
                        ui(&self.win, |w| w.set_screen("code".into()));
                        Ok(())
                    }
                }
            }
            Cmd::TwoFactor(code) => {
                self.client()?.two_factor(&code)?;
                self.after_login()
            }
            Cmd::Unlock(phrase) => {
                let der = self.client()?.unlock(&phrase)?;
                let _ = vault::save("device.key", &der);
                self.enter_main(false)
            }
            Cmd::SkipUnlock => self.enter_main(true),
            Cmd::Open(id) => {
                self.reset_chat();
                self.open = id;
                self.refresh(true)
            }
            Cmd::Send(text) => self.send(text),
            Cmd::Attach => {
                let (cid, thread) = (self.open, self.thread);
                let Some(path) = rfd::FileDialog::new().pick_file() else { return Ok(()) };
                let size = std::fs::metadata(&path).map_err(|e| e.to_string())?.len();
                if size > 200 * 1024 * 1024 {
                    return Err("Die Datei ist zu gross.".into());
                }
                let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "Datei".into());
                let data = std::fs::read(&path).map_err(|e| format!("Die Datei ist nicht lesbar ({e})."))?;
                self.client()?.send_file(cid, &name, &data, "", thread)?;
                self.refresh(true)
            }
            Cmd::Older => {
                let first = self.visible().first().map(|m| m.id);
                let cid = self.open;
                let (mut list, has_older) = self.client()?.messages(cid, first)?;
                list.append(&mut self.older);
                // Bisher neueste Seite mitbehalten, damit beim Nachladen keine Lücke entsteht.
                for m in &self.latest {
                    if !list.iter().any(|x| x.id == m.id) {
                        list.push(m.clone());
                    }
                }
                list.sort_by_key(|m| m.id);
                self.older = list;
                self.has_older = has_older;
                self.show();
                Ok(())
            }
            Cmd::Select(id) => {
                self.selected = if self.selected == id { 0 } else { id };
                self.show();
                Ok(())
            }
            Cmd::Action(id) => self.message_action(&id),
            Cmd::Menu => self.menu(),
            Cmd::ChatMenu => self.chat_menu(),
            Cmd::Item(id) => self.item(&id),
            Cmd::Submit(fields) => self.submit(fields),
            Cmd::CancelContext => {
                if self.edit.is_some() {
                    ui(&self.win, |w| w.set_draft("".into()));
                }
                if self.edit.is_some() || self.reply.is_some() {
                    self.edit = None;
                    self.reply = None;
                    self.set_context();
                    Ok(())
                } else {
                    self.thread = None;
                    self.selected = 0;
                    self.set_context();
                    self.refresh(false)
                }
            }
            Cmd::Logout => self.logout(),
        }
    }
}
