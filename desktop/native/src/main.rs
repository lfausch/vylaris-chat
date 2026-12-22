#![cfg_attr(windows, windows_subsystem = "windows")]

use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::time::Duration;

use slint::{ComponentHandle, ModelRc, VecModel, Weak};
use vylaris_core::client::{Client, Conversation, Login, Message};

slint::include_modules!();

enum Cmd {
    Login(String, String, String),
    TwoFactor(String),
    Unlock(String),
    SkipUnlock,
    Open(i64),
    Send(String),
    Logout,
}

fn ui(win: &Weak<AppWindow>, f: impl FnOnce(AppWindow) + Send + 'static) {
    let _ = win.upgrade_in_event_loop(f);
}

fn local_time(iso: &str) -> String {
    let parsed = chrono::DateTime::parse_from_rfc3339(iso)
        .map(|d| d.with_timezone(&chrono::Local))
        .or_else(|_| chrono::NaiveDateTime::parse_from_str(iso, "%Y-%m-%d %H:%M:%S").map(|d| d.and_utc().with_timezone(&chrono::Local)));
    match parsed {
        Ok(d) if d.date_naive() == chrono::Local::now().date_naive() => d.format("%H:%M").to_string(),
        Ok(d) => d.format("%d.%m. %H:%M").to_string(),
        Err(_) => String::new(),
    }
}

fn show_conversations(win: &Weak<AppWindow>, list: Vec<Conversation>) {
    ui(win, move |w| {
        let rows: Vec<Conv> = list
            .into_iter()
            .map(|c| Conv {
                id: c.id as i32,
                initial: c.name.chars().next().map(|x| x.to_uppercase().to_string()).unwrap_or_default().into(),
                name: c.name.into(),
                preview: c.preview.into(),
                unread: c.unread as i32,
            })
            .collect();
        w.set_conversations(ModelRc::new(VecModel::from(rows)));
    });
}

fn show_messages(win: &Weak<AppWindow>, cid: i64, list: Vec<Message>) {
    ui(win, move |w| {
        // Inzwischen kann ein anderer Chat gewählt sein.
        if i64::from(w.get_current()) != cid {
            return;
        }
        let rows: Vec<Msg> = list
            .into_iter()
            .map(|m| Msg { sender: m.sender.into(), text: m.text.into(), time: local_time(&m.time).into(), own: m.own, system: m.system, encrypted: m.encrypted })
            .collect();
        w.set_messages(ModelRc::new(VecModel::from(rows)));
    });
}

struct Worker {
    win: Weak<AppWindow>,
    client: Option<Client>,
    open: i64,
}

impl Worker {
    fn refresh(&mut self, mark_read: bool) -> Result<(), String> {
        let Some(c) = self.client.as_mut() else { return Ok(()) };
        if self.open != 0 {
            show_messages(&self.win, self.open, c.messages(self.open, mark_read)?);
        }
        show_conversations(&self.win, c.conversations()?);
        Ok(())
    }

    fn enter_main(&mut self, locked: bool) -> Result<(), String> {
        ui(&self.win, move |w| {
            w.set_locked(locked);
            w.set_screen("main".into());
        });
        self.refresh(false)
    }

    fn after_login(&mut self) -> Result<(), String> {
        let c = self.client.as_mut().ok_or("Nicht angemeldet.")?;
        if c.needs_unlock()? {
            ui(&self.win, |w| w.set_screen("unlock".into()));
            Ok(())
        } else {
            self.enter_main(false)
        }
    }

    fn handle(&mut self, cmd: Cmd) -> Result<(), String> {
        match cmd {
            Cmd::Login(server, email, password) => {
                let pins = vylaris_common::config_dir().join("pins.json");
                let mut c = Client::new(&server, Some(pins))?;
                let step = c.login(email.trim(), &password)?;
                if let Ok(url) = vylaris_common::normalize_server(&server) {
                    let _ = vylaris_common::save_server(&url);
                }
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
                self.client.as_mut().ok_or("Nicht angemeldet.")?.two_factor(&code)?;
                self.after_login()
            }
            Cmd::Unlock(phrase) => {
                self.client.as_mut().ok_or("Nicht angemeldet.")?.unlock(&phrase)?;
                self.enter_main(false)
            }
            Cmd::SkipUnlock => self.enter_main(true),
            Cmd::Open(id) => {
                self.open = id;
                self.refresh(true)
            }
            Cmd::Send(text) => {
                if text.trim().is_empty() || self.open == 0 {
                    return Ok(());
                }
                self.client.as_mut().ok_or("Nicht angemeldet.")?.send(self.open, &text)?;
                // Erst nach Erfolg leeren, damit bei einem Fehler nichts verloren geht.
                ui(&self.win, move |w| {
                    if w.get_draft() == text.as_str() {
                        w.set_draft("".into());
                    }
                });
                self.refresh(true)
            }
            Cmd::Logout => {
                if let Some(mut c) = self.client.take() {
                    c.logout();
                }
                self.open = 0;
                ui(&self.win, |w| {
                    w.set_current(0);
                    w.set_messages(ModelRc::default());
                    w.set_conversations(ModelRc::default());
                    w.set_draft("".into());
                    w.set_screen("login".into());
                });
                Ok(())
            }
        }
    }

    /// Alle Netzwerkzugriffe laufen hier, die Oberfläche bleibt dadurch flüssig.
    fn run(mut self, rx: Receiver<Cmd>) {
        loop {
            let result = match rx.recv_timeout(Duration::from_secs(3)) {
                Ok(cmd) => {
                    let r = self.handle(cmd);
                    let error = r.as_ref().err().cloned().unwrap_or_default();
                    ui(&self.win, move |w| {
                        w.set_busy(false);
                        w.set_error(error.into());
                    });
                    continue;
                }
                Err(RecvTimeoutError::Timeout) => match self.client.as_mut() {
                    Some(c) if c.cursor > 0 || c.me > 0 => c.poll(self.open).and_then(|changed| if changed { self.refresh(false) } else { Ok(()) }),
                    _ => Ok(()),
                },
                Err(RecvTimeoutError::Disconnected) => return,
            };
            if let Err(e) = result {
                ui(&self.win, move |w| w.set_error(e.into()));
            }
        }
    }
}

fn main() -> Result<(), slint::PlatformError> {
    let app = AppWindow::new()?;
    app.set_version(env!("CARGO_PKG_VERSION").into());
    // Ohne passende Systemschrift bricht der Software-Renderer beim Start ab.
    if std::path::Path::new(r"C:\Windows\Fonts\segoeui.ttf").exists() {
        app.set_ui_font("Segoe UI".into());
    }
    app.set_server(vylaris_common::load_server().unwrap_or_default().into());

    let (tx, rx) = channel::<Cmd>();
    let worker = Worker { win: app.as_weak(), client: None, open: 0 };
    std::thread::spawn(move || worker.run(rx));

    fn post(tx: &Sender<Cmd>, win: &Weak<AppWindow>, cmd: Cmd) {
        if let Some(w) = win.upgrade() {
            w.set_busy(true);
            w.set_error("".into());
        }
        let _ = tx.send(cmd);
    }

    let (t, w) = (tx.clone(), app.as_weak());
    app.on_login(move |s, e, p| post(&t, &w, Cmd::Login(s.into(), e.into(), p.into())));
    let (t, w) = (tx.clone(), app.as_weak());
    app.on_two_factor(move |c| post(&t, &w, Cmd::TwoFactor(c.into())));
    let (t, w) = (tx.clone(), app.as_weak());
    app.on_unlock(move |p| post(&t, &w, Cmd::Unlock(p.into())));
    let (t, w) = (tx.clone(), app.as_weak());
    app.on_skip_unlock(move || post(&t, &w, Cmd::SkipUnlock));
    let w = app.as_weak();
    app.on_open_unlock(move || {
        if let Some(w) = w.upgrade() {
            w.set_screen("unlock".into());
        }
    });
    let (t, w) = (tx.clone(), app.as_weak());
    app.on_open_conversation(move |id, name| {
        if let Some(w) = w.upgrade() {
            w.set_current(id);
            w.set_current_name(name);
            w.set_messages(ModelRc::default());
            w.set_draft("".into());
        }
        post(&t, &w, Cmd::Open(i64::from(id)));
    });
    let (t, w) = (tx.clone(), app.as_weak());
    app.on_send(move |text| post(&t, &w, Cmd::Send(text.into())));
    let (t, w) = (tx, app.as_weak());
    app.on_logout(move || post(&t, &w, Cmd::Logout));

    app.run()
}
