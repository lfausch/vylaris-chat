//! Alle Netzwerkzugriffe laufen in diesem Thread, die Oberfläche bleibt dadurch flüssig.
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use slint::{ModelRc, Weak};
use vylaris_core::client::{Client, Conversation, Login, Message, GATE};
use vylaris_core::{update, vault};

use crate::media::{self, Pixels, Player, Recorder};
use vylaris_core::web::{Kind, Page};

use crate::pages::{self, in_minutes, open_external, parse_date, parse_time, save_file, Source};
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
    /// Antwort einer Umfrage direkt in der Karte angeklickt.
    Vote(i64, i64),
    Menu,
    ChatMenu,
    Item(String),
    CancelContext,
    Logout,
    BlockChanged(usize, String),
    BlockPressed(usize),
    PageBack,
    PageQuit,
    Draft(String),
    Suggestion(String),
    Record,
    Play(i64),
    OpenPicture(i64),
    BrowserLogin(String),
    Public(String, &'static str),
    Notifications,
    Selection(&'static str),
    /// Zuletzt archivierten Chat zurückholen.
    Undo,
    Retry,
    StartAction(String),
}

/// Befehle, bei denen die Oberfläche nicht auf «Bitte warten» schalten soll.
impl Cmd {
    pub fn quiet(&self) -> bool {
        matches!(self, Cmd::BlockChanged(..) | Cmd::Draft(_) | Cmd::Select(_))
    }
}

#[derive(Clone, Copy)]
pub struct Settings {
    pub beta: bool,
    pub auto_update: bool,
    pub notify: bool,
    pub start_hidden: bool,
    pub tour_done: bool,
}

impl Settings {
    fn file() -> std::path::PathBuf {
        vylaris_common::config_dir().join("settings.json")
    }
    fn load() -> Self {
        let v: Value = std::fs::read_to_string(Self::file()).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
        Self { beta: v["beta"] == true, auto_update: v["auto_update"] != false, notify: v["notify_on"] == true, start_hidden: v["start_hidden"] == true, tour_done: v["tour_done"] == true }
    }
    pub fn save(self) {
        let _ = std::fs::create_dir_all(vylaris_common::config_dir());
        let _ = std::fs::write(Self::file(), json!({ "beta": self.beta, "auto_update": self.auto_update, "notify_on": self.notify, "start_hidden": self.start_hidden, "tour_done": self.tour_done }).to_string());
    }
}

pub fn ui(win: &Weak<AppWindow>, f: impl FnOnce(AppWindow) + Send + 'static) {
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

pub struct Worker {
    pub win: Weak<AppWindow>,
    pub client: Option<Client>,
    pub settings: Arc<Mutex<Settings>>,
    pub updater: Sender<bool>,
    pub conversations: Vec<Conversation>,
    unread: HashMap<i64, i64>,
    pub open: i64,
    has_avatar: bool,
    /// Zuletzt archivierter Chat (für «Rückgängig»).
    archived: i64,
    latest: Vec<Message>,
    older: Vec<Message>,
    has_older: bool,
    thread: Option<i64>,
    reply: Option<i64>,
    edit: Option<i64>,
    selected: i64,
    /// Mehrfachauswahl (leer = aus).
    marked: Vec<i64>,
    selecting: bool,
    /// Nachrichten, die gerade weitergeleitet werden.
    forwarding: Vec<Message>,
    pub signed_in: bool,
    pub page: Option<pages::Open>,
    pub history: Vec<Source>,
    /// Bilder nach Schlüssel («a<Anhang>» oder Avatarpfad); None = nicht darstellbar.
    pub pictures: HashMap<String, Option<Pixels>>,
    previews: HashMap<String, Option<String>>,
    pub enter_sends: bool,
    pub sound: bool,
    draft: String,
    draft_saved: String,
    draft_changed: Option<Instant>,
    typing_sent: Option<Instant>,
    members: (i64, Vec<(String, String)>),
    recorder: Option<Recorder>,
    player: Option<Player>,
    cancel_browser: Arc<AtomicBool>,
}

pub fn spawn(win: Weak<AppWindow>, cancel_browser: Arc<AtomicBool>, rx: Receiver<Cmd>) {
    let settings = Arc::new(Mutex::new(Settings::load()));
    let (updater, updates) = std::sync::mpsc::channel();
    spawn_updater(win.clone(), settings.clone(), updates);
    // Audiogeräte und Zwischenablage bleiben im Arbeits-Thread.
    std::thread::spawn(move || {
        let worker = Worker {
            win,
            client: None,
            settings,
            updater,
            conversations: Vec::new(),
            unread: HashMap::new(),
            open: 0,
            archived: 0,
            has_avatar: false,
            latest: Vec::new(),
            older: Vec::new(),
            has_older: false,
            thread: None,
            reply: None,
            edit: None,
            selected: 0,
            marked: Vec::new(),
            selecting: false,
            forwarding: Vec::new(),
            signed_in: false,
            page: None,
            history: Vec::new(),
            pictures: HashMap::new(),
            previews: HashMap::new(),
            enter_sends: true,
            sound: false,
            draft: String::new(),
            draft_saved: String::new(),
            draft_changed: None,
            typing_sent: None,
            members: (0, Vec::new()),
            recorder: None,
            player: None,
            cancel_browser,
        };
        worker.run(rx);
    });
}

pub type Done = Result<(), String>;

impl Worker {
    pub fn client(&mut self) -> Result<&mut Client, String> {
        self.client.as_mut().ok_or_else(|| "Nicht angemeldet.".to_string())
    }

    pub fn new_client(server: &str) -> Result<Client, String> {
        Client::new(server, Some(vylaris_common::config_dir().join("pins.json")))
    }

    fn run(mut self, rx: Receiver<Cmd>) {
        let mut last_pending = Instant::now();
        let mut last_tick = Instant::now();
        loop {
            match rx.recv_timeout(Duration::from_millis(500)) {
                Ok(cmd) => {
                    let quiet = cmd.quiet();
                    // Nur reines Laden darf wiederholt werden; Senden und Speichern nie automatisch.
                    let reload = matches!(cmd, Cmd::Open(_) | Cmd::Older | Cmd::Retry | Cmd::Menu | Cmd::Notifications);
                    let result = self.handle(cmd);
                    if !quiet {
                        let retry = reload && result.is_err();
                        ui(&self.win, move |w| w.set_can_retry(retry));
                    }
                    if !quiet || result.is_err() {
                        let error = result.err().unwrap_or_default();
                        ui(&self.win, move |w| {
                            w.set_busy(false);
                            w.set_error(error.into());
                        });
                    }
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return,
            }
            if !self.signed_in {
                continue;
            }
            if self.draft_changed.is_some_and(|t| t.elapsed() > Duration::from_secs(2)) {
                self.save_draft();
            }
            if self.player.as_ref().is_some_and(|p| p.done.load(Ordering::Relaxed)) {
                self.player = None;
            }
            if self.recorder.as_ref().is_some_and(|r| r.started.elapsed() > Duration::from_secs(600)) {
                let _ = self.record();
            }
            if last_tick.elapsed() < Duration::from_secs(3) {
                continue;
            }
            last_tick = Instant::now();
            if last_pending.elapsed() > Duration::from_secs(45) {
                last_pending = Instant::now();
                let _ = self.client().and_then(Client::serve_pending);
            }
            if let Err(e) = self.tick() {
                ui(&self.win, move |w| w.set_error(e.into()));
            }
        }
    }

    fn tick(&mut self) -> Done {
        let open = self.open;
        let changed = self.client()?.poll(open, true)?;
        let typing = self.client()?.typing.join(", ");
        let typing = if typing.is_empty() { typing } else { format!("{typing} schreibt") };
        ui(&self.win, move |w| w.set_typing(typing.into()));
        if changed {
            self.refresh(false)?;
        }
        Ok(())
    }

    // ------------------------------------------------------------- Anzeige

    fn remember(&self, change: impl FnOnce(&mut Settings)) {
        let mut s = self.settings.lock().unwrap();
        change(&mut s);
        s.save();
    }

    /// «Erste Schritte» aus dem echten Zustand: ausgeblendet oder erledigt heisst weg.
    fn show_start(&self) {
        let s = *self.settings.lock().unwrap();
        let talked = self.conversations.iter().any(|c| !c.preview.is_empty());
        let avatar = self.has_avatar;
        let open = !s.start_hidden && !(s.tour_done && avatar && talked);
        ui(&self.win, move |w| {
            w.set_has_avatar(avatar);
            w.set_has_talked(talked);
            w.set_tour_done(s.tour_done);
            w.set_start_open(open);
        });
    }

    fn refresh_list(&mut self) -> Done {
        let list = self.client()?.conversations()?;
        let notify = self.settings.lock().unwrap().notify;
        let now = chrono::Utc::now();
        for c in &list {
            let before = self.unread.insert(c.id, c.unread);
            let muted = c.muted && chrono::DateTime::parse_from_rfc3339(&c.muted_until).map_or(true, |t| t > now);
            if notify && !muted && before.is_some_and(|b| c.unread > b) {
                // Ohne Nachrichtentext: nichts Vertrauliches auf dem Sperrbildschirm.
                let mut n = notify_rust::Notification::new();
                n.appname("VylarisChat").summary("VylarisChat").body(&format!("Neue Nachricht: {}", c.name));
                // Ohne eigene Kennung zeigt Windows die Meldung unter «Windows PowerShell» an.
                #[cfg(windows)]
                n.app_id(platform::APP_ID);
                #[cfg(not(windows))]
                if self.sound {
                    n.hint(notify_rust::Hint::SoundName("message-new-instant".into()));
                }
                let _ = n.show();
            }
        }
        for c in &list {
            if let Some(path) = &c.avatar {
                self.picture(path.clone(), 96, |client| client.bytes(path).ok());
            }
        }
        let rows = view::conversations(&list);
        let pictures: Vec<Option<Pixels>> = list.iter().filter(|c| !c.archived).map(|c| c.avatar.as_ref().and_then(|p| self.pictures.get(p).cloned().flatten())).collect();
        self.conversations = list;
        let unread = self.client()?.api("GET", "api/notifications", None).map(|v| v["unread"].as_i64().unwrap_or(0)).unwrap_or(0);
        ui(&self.win, move |w| {
            let rows: Vec<crate::Conv> = rows
                .into_iter()
                .zip(pictures)
                .map(|(data, p)| {
                    let mut c = data.row();
                    if let Some(p) = p {
                        c.avatar = slint::Image::from_rgba8(p);
                        c.has_avatar = true;
                    }
                    c
                })
                .collect();
            w.set_conversations(view::model(rows));
            w.set_unread_notifications(unread as i32);
        });
        self.show_start();
        Ok(())
    }

    /// Bild einmal laden und merken.
    fn picture(&mut self, key: String, max: u32, load: impl FnOnce(&mut Client) -> Option<Vec<u8>>) {
        if self.pictures.contains_key(&key) {
            return;
        }
        if self.pictures.len() > 300 {
            self.pictures.clear();
        }
        let picture = self.client.as_mut().and_then(load).and_then(|d| media::picture(&d, max));
        self.pictures.insert(key, picture);
    }

    /// Titel und Beschreibung zum ersten Link einer Nachricht (vom Server abgerufen).
    fn preview(&mut self, url: &str) -> Option<String> {
        if let Some(known) = self.previews.get(url) {
            return known.clone();
        }
        let path = format!("api/link-preview?url={}", pages::query(url));
        let text = self.client.as_mut().and_then(|c| c.api("GET", &path, None).ok()).and_then(|v| {
            let p = &v["preview"];
            let lines: Vec<&str> = [p["title"].as_str(), p["description"].as_str()].into_iter().flatten().filter(|t| !t.is_empty()).collect();
            (!lines.is_empty()).then(|| lines.join("\n"))
        });
        self.previews.insert(url.to_string(), text.clone());
        text
    }

    fn visible(&self) -> Vec<Message> {
        if self.thread.is_some() {
            return self.latest.clone();
        }
        let first = self.latest.first().map(|m| m.id).unwrap_or(i64::MAX);
        self.older.iter().filter(|m| m.id < first).chain(self.latest.iter()).cloned().collect()
    }

    fn show(&mut self) {
        let visible = self.visible();
        let mut extras = Vec::new();
        for m in &visible {
            let picture = m.attachments.iter().find(|a| a.mime.starts_with("image/") && !a.mime.contains("svg")).map(|a| {
                let (key, cid, a) = (format!("a{}", a.id), m.conversation_id, a.clone());
                self.picture(key.clone(), 640, |c| c.download(cid, &a).ok());
                key
            });
            let url = (!m.deleted && !m.system).then(|| view::first_link(&m.text)).flatten();
            let preview = url.clone().and_then(|u| self.preview(&u));
            extras.push((picture.and_then(|k| self.pictures.get(&k).cloned().flatten()), preview, url));
        }
        let rows = view::messages(&visible);
        let (cid, has_older, selected) = (self.open, self.has_older && self.thread.is_none(), if self.selecting { 0 } else { self.selected });
        let (actions, marked, selecting) = (self.actions(), self.marked.clone(), self.selecting);
        ui(&self.win, move |w| {
            if i64::from(w.get_current()) != cid {
                return;
            }
            let rows: Vec<crate::Msg> = rows
                .into_iter()
                .zip(extras)
                .map(|(data, (picture, preview, url))| {
                    let mut row = data.row();
                    if let Some(p) = picture {
                        row.picture = slint::Image::from_rgba8(p);
                        row.has_picture = true;
                    }
                    if let (Some(text), Some(url)) = (preview, url) {
                        row.link = text.into();
                        row.link_url = url.into();
                    }
                    if marked.contains(&i64::from(row.id)) {
                        row.extra = format!("Ausgewählt\n{}", row.extra).trim().into();
                    }
                    row
                })
                .collect();
            w.set_messages(view::model(rows));
            w.set_has_older(has_older);
            w.set_selected(selected as i32);
            w.set_selecting(selecting);
            w.set_actions(view::model(actions));
        });
    }

    /// `mark_read` nur, wenn die Person den Chat selbst geöffnet oder darin geschrieben hat.
    pub fn refresh(&mut self, mark_read: bool) -> Done {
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
        self.marked.clear();
        self.selecting = false;
        self.set_context();
    }

    fn actions(&self) -> Vec<crate::Action> {
        let Some(m) = self.visible().into_iter().find(|m| m.id == self.selected && !m.deleted && !m.system) else { return Vec::new() };
        let mut out = vec![action("reply", "Antworten")];
        if self.thread.is_none() {
            out.push(action("thread", "Thread"));
        }
        out.extend([action("copy", "Kopieren"), action("forward", "Weiterleiten"), action("note", "In Notizen"), action("remind", "Erinnern")]);
        for (i, a) in m.attachments.iter().enumerate() {
            out.push(action(format!("save:{i}"), format!("Speichern: {}", a.name)));
        }
        let poll = &m.data["poll"];
        if poll.is_object() && poll["closed"] != true {
            for o in poll["options"].as_array().into_iter().flatten() {
                out.push(action(format!("vote:{}", o["id"]), format!("Stimmen: {}", o["label"].as_str().unwrap_or(""))));
            }
            if m.own {
                out.push(action("close-poll", "Umfrage beenden"));
            }
        }
        if poll.is_object() && poll["anonymous"] != true {
            out.push(action("voters", "Wer hat gestimmt"));
        }
        let event = &m.data["event"];
        if event.is_object() {
            if event["cancelled"] != true {
                out.extend([action("rsvp:yes", "Zusagen"), action("rsvp:maybe", "Vielleicht"), action("rsvp:no", "Absagen"), action("rsvp:", "Antwort zurückziehen")]);
                if m.own {
                    out.extend([action("event-edit", "Termin bearbeiten"), action("event-cancel", "Termin absagen")]);
                }
            }
            out.extend([action("event-info", "Termindetails"), action("ics", "In Kalender (.ics)")]);
        }
        if m.data["meeting"].is_object() {
            out.push(action("join", "Meeting beitreten"));
            if m.own {
                out.push(action("end-meeting", "Meeting beenden"));
            }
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
        out.push(action("pin", if m.data["pinned"] == true { "Lösen" } else { "Anheften" }));
        out.push(action("bookmark", if m.data["bookmarked"] == true { "Lesezeichen entfernen" } else { "Lesezeichen" }));
        out.push(action("unread", "Ab hier ungelesen"));
        out.push(action("select", "Mehrere wählen"));
        if !m.own {
            out.push(action("report", "Melden"));
        }
        out
    }

    // ---------------------------------------------------------- Menüs

    fn sheet(&mut self, title: &str, items: Vec<Item>) {
        let title = title.to_string();
        ui(&self.win, move |w| {
            w.set_sheet_title(title.into());
            w.set_sheet_text("".into());
            w.set_sheet_items(view::model(items));
            w.set_sheet_fields(0);
            w.set_sheet_ok("".into());
            w.set_sheet_open(true);
        });
    }

    fn close(&mut self) {
        ui(&self.win, |w| w.set_sheet_open(false));
    }

    fn menu(&mut self) -> Done {
        let items = vec![
            item("n:newchat", "Neuer Chat oder Gruppe", ""),
            item("n:search", "Suchen", ""),
            item("n:notifications", "Mitteilungen", ""),
            item("n:bookmarks", "Lesezeichen", ""),
            item("n:reminders", "Erinnerungen", ""),
            item("n:archived", "Archivierte Chats", ""),
            item("n:settings", "Einstellungen", "Profil, Sicherheit, Datenschutz, Updates"),
        ];
        let mut items = items;
        if self.client()?.api("GET", "api/bootstrap", None)?["me"]["role"] == "admin" {
            items.push(item("admin", "Administration", ""));
        }
        items.push(item("web", "Im Browser öffnen", ""));
        items.push(item("logout", "Abmelden", ""));
        self.sheet("Menü", items);
        Ok(())
    }

    fn chat_menu(&mut self) -> Done {
        let Some(c) = self.conversations.iter().find(|c| c.id == self.open).cloned() else { return Ok(()) };
        let mut items = vec![item("n:info", if c.kind == "group" { "Gruppeninfo und Mitglieder" } else { "Details" }, ""), item("n:search:chat", "In diesem Chat suchen", ""), item("n:pins", "Angeheftete Nachrichten", ""), item("n:files", "Dateien und Links", "")];
        items.push(item("poll", "Umfrage erstellen", ""));
        items.push(item("event", "Termin erstellen", ""));
        items.push(item("meeting", "Videomeeting starten", "Läuft im Browser, nicht Ende-zu-Ende-verschlüsselt"));
        if c.muted {
            items.push(item("unmute", "Stummschaltung aufheben", ""));
        } else {
            items.extend([item("mute:60", "1 Stunde stummschalten", ""), item("mute:480", "8 Stunden stummschalten", ""), item("mute:10080", "1 Woche stummschalten", ""), item("mute:0", "Dauerhaft stummschalten", "")]);
        }
        items.push(item("markunread", "Als ungelesen markieren", ""));
        items.push(item("pinchat", if c.pinned { "Nicht mehr anheften" } else { "Chat anheften" }, ""));
        items.push(item("archive", if c.archived { "Aus dem Archiv holen" } else { "Archivieren" }, ""));
        self.sheet(&c.name, items);
        Ok(())
    }

    pub fn find_user(&mut self, name: &str) -> Result<i64, String> {
        let wanted = name.trim().trim_start_matches('@').to_lowercase();
        let path = format!("api/users?q={}", pages::query(&wanted));
        let v = self.client()?.api("GET", &path, None)?;
        let users = v["users"].as_array().cloned().unwrap_or_default();
        let exact = users.iter().find(|u| ["username", "email", "display_name"].iter().any(|k| u[*k].as_str().is_some_and(|x| x.to_lowercase() == wanted)));
        exact.or(if users.len() == 1 { users.first() } else { None }).and_then(|u| u["id"].as_i64()).ok_or(format!("Person «{}» ist nicht eindeutig oder unbekannt.", name.trim()))
    }

    pub fn open_chat(&mut self, id: i64) -> Done {
        self.close();
        self.save_draft();
        self.refresh_list()?;
        let name = self.conversations.iter().find(|c| c.id == id).map(|c| c.name.clone()).unwrap_or_default();
        ui(&self.win, move |w| {
            w.set_current(id as i32);
            w.set_current_name(name.into());
            w.set_messages(ModelRc::default());
        });
        self.enter_chat(id)
    }

    fn enter_chat(&mut self, id: i64) -> Done {
        self.save_draft();
        self.reset_chat();
        self.open = id;
        self.refresh(true)?;
        self.load_draft()
    }

    /// Chat öffnen und so weit zurückblättern, bis die Nachricht sichtbar ist.
    pub fn open_at(&mut self, cid: i64, message: i64) -> Done {
        self.open_chat(cid)?;
        for _ in 0..20 {
            if self.visible().iter().any(|m| m.id == message) || !self.has_older {
                break;
            }
            self.load_older()?;
        }
        if !self.visible().iter().any(|m| m.id == message) {
            // Antwort in einem Thread: den Thread öffnen.
            let v = self.client()?.api("GET", &format!("api/messages/{message}"), None)?;
            let root = v["message"]["thread_root_id"].as_i64().ok_or("Die Nachricht ist nicht mehr verfügbar.")?;
            self.thread = Some(root);
            self.set_context();
            self.refresh(false)?;
        }
        self.selected = message;
        self.show();
        Ok(())
    }

    pub fn leave_chat(&mut self) {
        self.reset_chat();
        self.open = 0;
        ui(&self.win, |w| {
            w.set_current(0);
            w.set_messages(ModelRc::default());
        });
    }

    fn load_older(&mut self) -> Done {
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

    // ------------------------------------------------------------ Entwürfe

    fn set_draft(&mut self, text: String) {
        self.draft = text.clone();
        ui(&self.win, move |w| {
            w.set_draft(text.into());
            w.set_suggestions(ModelRc::default());
        });
    }

    fn save_draft(&mut self) {
        self.draft_changed = None;
        if self.open == 0 || self.edit.is_some() || self.draft == self.draft_saved {
            return;
        }
        let (cid, thread, reply, text) = (self.open, self.thread, self.reply, self.draft.clone());
        if self.client().and_then(|c| c.save_draft(cid, thread, reply, &text)).is_ok() {
            self.draft_saved = text;
        }
    }

    fn load_draft(&mut self) -> Done {
        let (cid, thread) = (self.open, self.thread);
        let text = self.client()?.draft(cid, thread).unwrap_or_default();
        self.draft_saved = text.clone();
        self.set_draft(text);
        Ok(())
    }

    fn typed(&mut self, text: String) -> Done {
        self.draft = text.clone();
        self.draft_changed = Some(Instant::now());
        let cid = self.open;
        if cid != 0 && !text.trim().is_empty() && self.typing_sent.is_none_or(|t| t.elapsed() > Duration::from_secs(3)) {
            self.typing_sent = Some(Instant::now());
            let _ = self.client()?.api("POST", &format!("api/conversations/{cid}/typing"), Some(json!({})));
        }
        // Vorschläge für @Erwähnungen.
        let word = text.rsplit(char::is_whitespace).next().unwrap_or("");
        let mut found = Vec::new();
        if let Some(start) = word.strip_prefix('@') {
            if self.members.0 != cid {
                let v = self.client()?.api("GET", &format!("api/conversations/{cid}"), None)?;
                let me = self.client()?.my_id();
                let list = v["conversation"]["members"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter(|m| m["id"].as_i64() != Some(me))
                    .map(|m| (m["username"].as_str().unwrap_or("").to_string(), m["display_name"].as_str().unwrap_or("").to_string()))
                    .collect();
                self.members = (cid, list);
            }
            let start = start.to_lowercase();
            found = self.members.1.iter().filter(|(u, n)| u.to_lowercase().starts_with(&start) || n.to_lowercase().starts_with(&start)).take(4).map(|(u, n)| item(u.clone(), format!("@{u} ({n})"), "")).collect();
        }
        ui(&self.win, move |w| w.set_suggestions(view::model(found)));
        Ok(())
    }

    fn prefs(&mut self, body: Value) -> Done {
        let cid = self.open;
        self.client()?.api("PATCH", &format!("api/conversations/{cid}/prefs"), Some(body))?;
        self.close();
        self.refresh_list()
    }

    fn item(&mut self, id: &str) -> Done {
        let cid = self.open;
        let current = self.conversations.iter().find(|c| c.id == cid).cloned();
        if let Some(page) = id.strip_prefix("n:") {
            self.close();
            self.history.clear();
            self.page = None;
            return self.native(page);
        }
        let (verb, arg) = id.split_once(':').unwrap_or((id, ""));
        match verb {
            "admin" => {
                self.close();
                self.history.clear();
                self.page = None;
                return self.admin_page();
            }
            "web" => {
                open_external(&self.client()?.base.clone());
                self.close();
            }
            "logout" => return self.logout(),
            "unmute" => return self.prefs(json!({ "muted": false })),
            "mute" => {
                let minutes: i64 = arg.parse().unwrap_or(0);
                let mut body = json!({ "muted": true });
                if minutes > 0 {
                    body["mute_until"] = json!(in_minutes(minutes));
                }
                return self.prefs(body);
            }
            "pinchat" => return self.prefs(json!({ "pinned": !current.is_some_and(|c| c.pinned) })),
            "archive" => {
                let archive = !current.is_some_and(|c| c.archived);
                self.prefs(json!({ "archived": archive }))?;
                if archive {
                    self.archived = cid;
                    ui(&self.win, |w| w.set_snack("Chat archiviert.".into()));
                }
                return Ok(());
            }
            "markunread" => {
                self.client()?.api("POST", &format!("api/conversations/{cid}/unread"), Some(json!({})))?;
                self.close();
                self.leave_chat();
                return self.refresh_list();
            }
            "poll" => self.poll_page(),
            "event" => self.event_page(None),
            "meeting" => {
                let v = self.client()?.api("POST", &format!("api/conversations/{cid}/meeting"), Some(json!({})))?;
                open_external(v["link"]["url"].as_str().or(v["link"].as_str()).unwrap_or(""));
                self.close();
                return self.refresh(false);
            }
            "forward" => {
                let target: i64 = arg.parse().map_err(|_| "Ungültig.")?;
                for m in std::mem::take(&mut self.forwarding) {
                    self.client()?.forward(&m, target)?;
                }
                self.close();
                self.selecting = false;
                self.marked.clear();
                self.show();
                return self.refresh_list();
            }
            "remind" => {
                let (message, minutes) = arg.split_once(':').ok_or("Ungültig.")?;
                if minutes == "custom" {
                    self.close();
                    self.remind_page(message);
                    return Ok(());
                }
                let at = in_minutes(minutes.parse().map_err(|_| "Ungültig.")?);
                self.client()?.api("PUT", &format!("api/messages/{message}/reminder"), Some(json!({ "remind_at": at })))?;
                self.close();
            }
            _ => {}
        }
        Ok(())
    }

    // ---------------------------------------------------------- Formulare

    pub(crate) fn admin_page(&mut self) -> Done {
        // (Überschrift, [(Beschriftung, Pfad, Symbol)]) wie in der Seitenleiste der Webversion.
        const SECTIONS: &[(&str, &[(&str, &str, &str)])] = &[
            ("Verwaltung", &[("Übersicht", "admin", "grid-alt"), ("Benutzer", "admin/users", "user"), ("Gruppen", "admin/groups", "group"), ("Meldungen", "admin/reports", "flag")]),
            ("Sicherheit und Datenschutz", &[("Datenschutz", "admin/privacy", "lock-alt"), ("Sicherheit", "admin/security", "shield-quarter"), ("Protokoll", "admin/logs", "list-ul")]),
            ("System", &[("Einstellungen", "admin/settings", "cog"), ("Backup", "admin/backup", "archive"), ("Betrieb", "admin/operations", "pulse"), ("Systemtest", "admin/tests", "check-shield")]),
            ("Funktionen", &[("Videokonferenzen", "admin/meets", "video"), ("KI-Assistent", "admin/ai", "bot")]),
            ("Software und Assistenten", &[("Aktualisierung", "admin/update", "cloud-download"), ("Änderungen", "admin/changelog", "news"), ("Einrichtungsassistent", "admin/wizard", "rocket")]),
        ];
        let mut p = Page::new("Administration");
        for (title, entries) in SECTIONS {
            p.heading(*title);
            if let Some(b) = p.blocks.last_mut() {
                b.icon = entries[0].2.into();
            }
            for (label, path, icon) in *entries {
                p.link(*label, format!("go:{path}"));
                if let Some(b) = p.blocks.last_mut() {
                    b.icon = (*icon).into();
                }
            }
        }
        self.show_page(Source::Native("admin".into()), p);
        Ok(())
    }

    fn poll_page(&mut self) {
        self.close();
        let mut p = Page::new("Umfrage erstellen");
        p.text("Umfragen sind nicht Ende-zu-Ende-verschlüsselt.");
        p.input(Kind::Field, "question", "Frage", "");
        p.input(Kind::Area, "options", "Antworten (eine pro Zeile)", "");
        p.input(Kind::Check, "multiple", "Mehrere Antworten möglich", "1");
        p.input(Kind::Check, "anonymous", "Anonym abstimmen", "1");
        p.input(Kind::Field, "closes", "Endet am TT.MM.JJJJ HH:MM (optional)", "");
        p.button("Erstellen", "n:save-poll", false);
        self.page = None;
        self.history.clear();
        self.show_page(Source::Native("poll".into()), p);
    }

    fn event_page(&mut self, message: Option<&Message>) {
        self.close();
        let e = message.map(|m| m.data["event"].clone()).unwrap_or_default();
        let at = |v: &Value| {
            v.as_str()
                .and_then(|t| chrono::DateTime::parse_from_rfc3339(t).ok())
                .map(|d| d.with_timezone(&chrono::Local).format("%d.%m.%Y %H:%M").to_string())
                .unwrap_or_default()
        };
        let day = |v: &Value| v.as_str().and_then(|t| chrono::NaiveDate::parse_from_str(t, "%Y-%m-%d").ok()).map(|d| d.format("%d.%m.%Y").to_string()).unwrap_or_default();
        let all_day = e["all_day"] == true;
        let mut p = Page::new(if message.is_some() { "Termin bearbeiten" } else { "Termin erstellen" });
        p.text("Termine sind nicht Ende-zu-Ende-verschlüsselt.");
        p.input(Kind::Field, "title", "Titel", e["title"].as_str().unwrap_or(""));
        p.input(Kind::Check, "all_day", "Ganztägig", "1").checked = all_day;
        let (start, end) = if all_day { (day(&e["start_date"]), day(&e["end_date"])) } else { (at(&e["starts_at"]), at(&e["ends_at"])) };
        p.input(Kind::Field, "start", "Beginn TT.MM.JJJJ HH:MM (ganztägig nur Datum)", &start);
        p.input(Kind::Field, "end", "Ende (optional)", &end);
        p.input(Kind::Field, "location", "Ort", e["location"].as_str().unwrap_or(""));
        p.input(Kind::Area, "description", "Beschreibung", e["description"].as_str().unwrap_or(""));
        let target = e["id"].as_i64().unwrap_or(0);
        p.button("Speichern", format!("n:save-event:{target}"), false);
        self.page = None;
        self.history.clear();
        self.show_page(Source::Native("event".into()), p);
    }

    fn remind_page(&mut self, message: &str) {
        let mut p = Page::new("Erinnerung");
        p.input(Kind::Field, "at", "Zeitpunkt TT.MM.JJJJ HH:MM", "");
        p.button("Erinnern", format!("n:save-remind:{message}"), false);
        self.page = None;
        self.history.clear();
        self.show_page(Source::Native("remind".into()), p);
    }

    /// Aktionen der Formulare zu Nachrichten und Chats.
    pub fn message_page(&mut self, name: &str, number: i64, _here: Source) -> Done {
        let cid = self.open;
        let f = self.page.as_ref().map(|p| p.page.clone()).unwrap_or_default();
        match name {
            "save-poll" => {
                let options = f.value("options");
                let options: Vec<&str> = options.lines().map(str::trim).filter(|o| !o.is_empty()).collect();
                let mut body = json!({ "question": f.value("question"), "options": options, "multiple": f.checked("multiple"), "anonymous": f.checked("anonymous") });
                if !f.value("closes").trim().is_empty() {
                    body["closes_at"] = json!(parse_time(&f.value("closes"))?);
                }
                self.client()?.api("POST", &format!("api/conversations/{cid}/polls"), Some(body))?;
            }
            "save-event" => {
                let all_day = f.checked("all_day");
                let mut body = json!({ "title": f.value("title"), "location": f.value("location"), "description": f.value("description"), "all_day": all_day });
                if all_day {
                    let start = parse_date(&f.value("start"))?;
                    body["end_date"] = json!(if f.value("end").trim().is_empty() { start.clone() } else { parse_date(&f.value("end"))? });
                    body["start_date"] = json!(start);
                } else {
                    body["starts_at"] = json!(parse_time(&f.value("start"))?);
                    body["ends_at"] = json!(if f.value("end").trim().is_empty() { String::new() } else { parse_time(&f.value("end"))? });
                }
                let (method, path) = if number > 0 { ("PATCH", format!("api/events/{number}")) } else { ("POST", format!("api/conversations/{cid}/events")) };
                self.client()?.api(method, &path, Some(body))?;
            }
            "save-remind" => {
                let at = parse_time(&f.value("at"))?;
                self.client()?.api("PUT", &format!("api/messages/{number}/reminder"), Some(json!({ "remind_at": at })))?;
            }
            "save-report" => {
                self.client()?.api("POST", &format!("api/messages/{number}/report"), Some(json!({ "reason": f.value("reason") })))?;
            }
            "confirm-delete" => {
                self.client()?.api("DELETE", &format!("api/messages/{number}"), None)?;
                self.selected = 0;
            }
            _ => return Ok(()),
        }
        self.close_page();
        self.refresh(false)
    }

    fn message_action(&mut self, id: &str) -> Done {
        let Some(m) = self.visible().into_iter().find(|m| m.id == self.selected) else { return Ok(()) };
        let (verb, arg) = id.split_once(':').unwrap_or((id, ""));
        let mid = m.id;
        let event = m.data["event"]["id"].as_i64().unwrap_or(0);
        let meeting = m.data["meeting"]["id"].as_i64().unwrap_or(0);
        match verb {
            "reply" => {
                self.reply = Some(mid);
                self.edit = None;
                self.set_context();
            }
            "edit" => {
                self.save_draft();
                self.edit = Some(mid);
                self.reply = None;
                self.set_context();
                self.set_draft(m.text.clone());
            }
            "thread" => {
                self.save_draft();
                self.thread = Some(mid);
                self.selected = 0;
                self.set_context();
                self.refresh(false)?;
                return self.load_draft();
            }
            "copy" => return copy(&m.text),
            "forward" => self.choose_target(vec![m.clone()]),
            "note" => match self.conversations.iter().find(|c| c.kind == "notes").map(|c| c.id) {
                // Verschlüsselte Inhalte kann nur das Gerät neu verschlüsseln.
                Some(notes) => self.client()?.forward(&m, notes)?,
                None => {
                    self.client()?.api("POST", &format!("api/messages/{mid}/notes"), Some(json!({})))?;
                }
            },
            "remind" => {
                let items = [("30", "In 30 Minuten"), ("60", "In 1 Stunde"), ("180", "In 3 Stunden"), ("1440", "Morgen um diese Zeit"), ("custom", "Zeitpunkt wählen")].iter().map(|(v, l)| item(format!("remind:{mid}:{v}"), *l, "")).collect();
                self.sheet("Erinnern", items);
            }
            "delete" => {
                let mut p = Page::new("Nachricht löschen");
                p.text("Die Nachricht wird für alle gelöscht.");
                p.text(m.text.clone());
                p.button("Löschen", format!("n:confirm-delete:{mid}"), false);
                self.page = None;
                self.history.clear();
                self.show_page(Source::Native("delete".into()), p);
            }
            "report" => {
                let mut p = Page::new("Nachricht melden");
                p.input(Kind::Area, "reason", "Grund", "");
                p.button("Melden", format!("n:save-report:{mid}"), false);
                self.page = None;
                self.history.clear();
                self.show_page(Source::Native("report".into()), p);
            }
            "save" => {
                let a = arg.parse::<usize>().ok().and_then(|i| m.attachments.get(i)).cloned().ok_or("Anhang nicht gefunden.")?;
                let data = self.client()?.download(m.conversation_id, &a)?;
                return save_file(&a.name, &data);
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
            "close-poll" => {
                let pid = m.data["poll"]["id"].as_i64().unwrap_or(0);
                self.client()?.api("POST", &format!("api/polls/{pid}/close"), Some(json!({})))?;
            }
            "voters" => {
                let items = m.data["poll"]["options"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(|o| item("none", format!("{}: {}", o["label"].as_str().unwrap_or(""), o["votes"]), o["voters"].as_array().into_iter().flatten().filter_map(Value::as_str).collect::<Vec<_>>().join(", ")))
                    .collect();
                self.sheet("Stimmen", items);
                return Ok(());
            }
            "rsvp" => {
                self.client()?.api("POST", &format!("api/events/{event}/rsvp"), Some(json!({ "status": arg })))?;
            }
            "event-edit" => self.event_page(Some(&m)),
            "event-cancel" => {
                self.client()?.api("POST", &format!("api/events/{event}/cancel"), Some(json!({})))?;
            }
            "event-info" => {
                let e = &m.data["event"];
                let mut p = Page::new("Termin");
                p.heading(e["title"].as_str().unwrap_or(""));
                p.text(e["location"].as_str().unwrap_or(""));
                p.text(e["description"].as_str().unwrap_or(""));
                for (key, label) in [("yes", "Zugesagt"), ("maybe", "Vielleicht"), ("no", "Abgesagt")] {
                    let names = e["names"][key].as_array().into_iter().flatten().filter_map(Value::as_str).collect::<Vec<_>>().join(", ");
                    if !names.is_empty() {
                        p.text(format!("{label}: {names}"));
                    }
                }
                self.page = None;
                self.history.clear();
                self.show_page(Source::Native("event-info".into()), p);
            }
            "ics" => return self.open_server(&format!("calendar/event/{event}")),
            "join" => {
                let v = self.client()?.api("POST", &format!("api/meetings/{meeting}/join"), Some(json!({})))?;
                open_external(v["link"]["url"].as_str().unwrap_or(""));
            }
            "end-meeting" => {
                self.client()?.api("POST", &format!("api/meetings/{meeting}/end"), Some(json!({})))?;
            }
            "react" => {
                let emoji = arg.parse::<usize>().ok().and_then(|i| view::REACTIONS.get(i)).ok_or("Ungültig.")?.0;
                self.client()?.api("POST", &format!("api/messages/{mid}/reactions"), Some(json!({ "emoji": emoji })))?;
            }
            "pin" | "bookmark" => {
                let set = m.data[if verb == "pin" { "pinned" } else { "bookmarked" }] == true;
                self.client()?.api(if set { "DELETE" } else { "PUT" }, &format!("api/messages/{mid}/{verb}"), Some(json!({})))?;
            }
            "unread" => {
                let cid = self.open;
                self.client()?.api("POST", &format!("api/conversations/{cid}/unread"), Some(json!({ "message_id": mid })))?;
                self.leave_chat();
                return self.refresh_list();
            }
            "select" => {
                self.selecting = true;
                self.marked = vec![mid];
            }
            _ => {}
        }
        if matches!(verb, "reply" | "edit" | "forward" | "remind" | "delete" | "report" | "event-edit" | "event-info" | "join" | "select") {
            self.show();
            Ok(())
        } else {
            self.refresh(false)
        }
    }

    fn choose_target(&mut self, messages: Vec<Message>) {
        self.forwarding = messages;
        let items = self.conversations.iter().filter(|c| !c.archived).map(|c| item(format!("forward:{}", c.id), c.name.clone(), "")).collect();
        self.sheet("Weiterleiten an", items);
    }

    fn selection(&mut self, what: &str) -> Done {
        let chosen: Vec<Message> = self.visible().into_iter().filter(|m| self.marked.contains(&m.id) && !m.deleted).collect();
        match what {
            "copy" => copy(&chosen.iter().map(|m| format!("{}: {}", m.sender, m.text)).collect::<Vec<_>>().join("\n"))?,
            "forward" => {
                self.choose_target(chosen);
                return Ok(());
            }
            "bookmark" => {
                for m in &chosen {
                    self.client()?.api("PUT", &format!("api/messages/{}/bookmark", m.id), Some(json!({})))?;
                }
            }
            "delete" => {
                if chosen.iter().any(|m| !m.own) {
                    return Err("Es können nur eigene Nachrichten gelöscht werden.".into());
                }
                for m in &chosen {
                    self.client()?.api("DELETE", &format!("api/messages/{}", m.id), None)?;
                }
            }
            _ => {}
        }
        self.selecting = false;
        self.marked.clear();
        self.selected = 0;
        self.refresh(false)
    }

    // ------------------------------------------------------ Sprache und Bilder

    fn record(&mut self) -> Done {
        match self.recorder.take() {
            None => {
                if self.open == 0 {
                    return Ok(());
                }
                self.recorder = Some(Recorder::start()?);
                ui(&self.win, |w| w.set_recording(true));
                Ok(())
            }
            Some(recorder) => {
                ui(&self.win, |w| w.set_recording(false));
                let (data, duration) = recorder.finish()?;
                let (cid, thread) = (self.open, self.thread);
                self.client()?.send_voice(cid, &data, duration, thread)?;
                self.refresh(true)
            }
        }
    }

    fn play(&mut self, id: i64) -> Done {
        if self.player.take().is_some() {
            return Ok(());
        }
        let m = self.visible().into_iter().find(|m| m.id == id).ok_or("Nachricht nicht gefunden.")?;
        let a = m.attachments.iter().find(|a| a.voice).ok_or("Keine Sprachnachricht.")?.clone();
        let data = self.client()?.download(m.conversation_id, &a)?;
        self.player = Some(Player::start(data)?);
        Ok(())
    }

    fn open_picture(&mut self, id: i64) -> Done {
        let m = self.visible().into_iter().find(|m| m.id == id).ok_or("Nachricht nicht gefunden.")?;
        let a = m.attachments.iter().find(|a| a.mime.starts_with("image/")).ok_or("Kein Bild.")?.clone();
        let data = self.client()?.download(m.conversation_id, &a)?;
        save_file(&a.name, &data)
    }

    // ------------------------------------------------------------ Anmeldung

    /// Verlangt der Server zuerst eine Einrichtung (neues Passwort, 2FA), die Seite dazu zeigen.
    fn gate(&mut self, result: Result<(), String>) -> Done {
        match result {
            Ok(()) => self.after_login(),
            Err(e) => match e.strip_prefix(GATE) {
                Some(path) => {
                    self.history.clear();
                    self.page = None;
                    self.open_server(path)
                }
                None => Err(e),
            },
        }
    }

    pub fn after_login(&mut self) -> Done {
        self.history.clear();
        self.page = None;
        ui(&self.win, |w| w.set_page_open(false));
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
        if let Ok(v) = self.client()?.api("GET", "api/bootstrap", None) {
            self.has_avatar = v["me"]["has_avatar"] == true;
            self.apply_settings(&v["me"]["settings"]);
        }
        ui(&self.win, move |w| {
            w.set_locked(locked);
            w.set_screen("main".into());
        });
        let _ = self.client()?.serve_pending();
        self.refresh(false)
    }

    pub fn logout(&mut self) -> Done {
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
        self.close_page();
        self.pictures.clear();
        self.previews.clear();
        self.draft.clear();
        self.draft_saved.clear();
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
        let was_edit = self.edit.take().is_some();
        self.reply = None;
        self.set_context();
        self.set_draft(String::new());
        if !was_edit {
            self.draft_saved = text;
            self.save_draft();
        }
        self.refresh(true)
    }

    fn handle(&mut self, cmd: Cmd) -> Done {
        match cmd {
            Cmd::Undo => {
                let cid = std::mem::take(&mut self.archived);
                ui(&self.win, |w| w.set_snack("".into()));
                if cid != 0 {
                    self.client()?.api("PATCH", &format!("api/conversations/{cid}/prefs"), Some(json!({ "archived": false })))?;
                    self.refresh_list()?;
                }
                Ok(())
            }
            Cmd::Retry => {
                if self.page.is_some() {
                    self.reload()
                } else {
                    self.refresh(false)
                }
            }
            Cmd::StartAction(action) => {
                match action.as_str() {
                    "hide" => self.remember(|s| s.start_hidden = true),
                    "tour-end" => {
                        self.remember(|s| s.tour_done = true);
                        ui(&self.win, |w| w.set_tour(0));
                    }
                    "profile" => return self.native("settings"),
                    "newchat" => return self.native("newchat"),
                    _ => {}
                }
                self.show_start();
                Ok(())
            }
            Cmd::Start => {
                let (Some(server), Some(session)) = (vylaris_common::load_server(), vault::load("session")) else { return Ok(()) };
                let mut c = Self::new_client(&server)?;
                // Abgelaufene Sitzung: einfach beim Anmeldefenster bleiben.
                let resumed = c.resume(&String::from_utf8_lossy(&session));
                if resumed.is_ok() || resumed.as_ref().is_err_and(|e| e.starts_with(GATE)) {
                    self.client = Some(c);
                    self.gate(resumed)?;
                }
                Ok(())
            }
            Cmd::Login(server, email, password) => {
                let mut c = Self::new_client(&server)?;
                let step = c.login(email.trim(), &password);
                let _ = vylaris_common::save_server(&c.base);
                self.client = Some(c);
                match step {
                    Ok(Login::Ok) => self.after_login(),
                    Ok(Login::NeedsCode) => {
                        ui(&self.win, |w| w.set_screen("code".into()));
                        Ok(())
                    }
                    Err(e) => self.gate(Err(e)),
                }
            }
            Cmd::TwoFactor(code) => {
                let result = self.client()?.two_factor(&code);
                self.gate(result)
            }
            Cmd::BrowserLogin(server) => {
                let mut c = Self::new_client(&server)?;
                self.cancel_browser.store(false, Ordering::Relaxed);
                ui(&self.win, |w| w.set_waiting_browser(true));
                let answer = media::browser_login(&c.base, &self.cancel_browser);
                ui(&self.win, |w| w.set_waiting_browser(false));
                let (code, verifier) = answer?;
                let result = c.app_login(&code, &verifier);
                let _ = vylaris_common::save_server(&c.base);
                self.client = Some(c);
                self.gate(result)
            }
            Cmd::Public(server, path) => self.public_page(&server, path),
            Cmd::Unlock(phrase) => {
                let der = self.client()?.unlock(&phrase)?;
                let _ = vault::save("device.key", &der);
                self.enter_main(false)
            }
            Cmd::SkipUnlock => self.enter_main(true),
            Cmd::Open(id) => self.enter_chat(id),
            Cmd::Send(text) => self.send(text),
            Cmd::Attach => {
                let (cid, thread) = (self.open, self.thread);
                let Some(path) = rfd::FileDialog::new().pick_file() else { return Ok(()) };
                let (name, data) = pages::read_file(&path.to_string_lossy(), 200)?;
                self.client()?.send_file(cid, &name, &data, "", thread)?;
                self.refresh(true)
            }
            Cmd::Older => self.load_older(),
            Cmd::Select(id) => {
                if self.selecting {
                    match self.marked.iter().position(|m| *m == id) {
                        Some(i) => {
                            self.marked.remove(i);
                        }
                        None => self.marked.push(id),
                    }
                } else {
                    self.selected = if self.selected == id { 0 } else { id };
                }
                self.show();
                Ok(())
            }
            Cmd::Selection(what) => self.selection(what),
            Cmd::Action(id) => self.message_action(&id),
            Cmd::Vote(mid, option) => {
                self.selected = mid;
                let done = self.message_action(&format!("vote:{option}"));
                self.selected = 0;
                done.and_then(|()| self.refresh(false))
            }
            Cmd::Menu => self.menu(),
            Cmd::ChatMenu => self.chat_menu(),
            Cmd::Item(id) => self.item(&id),
            Cmd::Notifications => {
                self.history.clear();
                self.page = None;
                self.native("notifications")
            }
            Cmd::BlockChanged(i, value) => self.block_changed(i, value),
            Cmd::BlockPressed(i) => self.block_pressed(i),
            Cmd::PageBack => self.page_back(),
            Cmd::PageQuit => self.page_quit(),
            Cmd::Draft(text) => self.typed(text),
            Cmd::Suggestion(name) => {
                let start = self.draft.rfind('@').unwrap_or(self.draft.len());
                let text = format!("{}@{name} ", &self.draft[..start]);
                self.draft_changed = Some(Instant::now());
                self.set_draft(text);
                Ok(())
            }
            Cmd::Record => self.record(),
            Cmd::Play(id) => self.play(id),
            Cmd::OpenPicture(id) => self.open_picture(id),
            Cmd::CancelContext => {
                if self.edit.is_some() {
                    self.edit = None;
                    self.set_context();
                    return self.load_draft();
                }
                if self.reply.is_some() {
                    self.reply = None;
                    self.set_context();
                    Ok(())
                } else {
                    self.save_draft();
                    self.thread = None;
                    self.selected = 0;
                    self.set_context();
                    self.refresh(false)?;
                    self.load_draft()
                }
            }
            Cmd::Logout => self.logout(),
        }
    }
}

fn copy(text: &str) -> Done {
    arboard::Clipboard::new().and_then(|mut c| c.set_text(text.to_string())).map_err(|e| format!("Kopieren fehlgeschlagen ({e})."))
}
