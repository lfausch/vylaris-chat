//! Seitenansicht der App: Serverseiten (Administration, Zwei-Faktor, Passwort) und eigene Seiten
//! (Einstellungen, Mitglieder, Dateien, Suche …) aus denselben Bausteinen.
use serde_json::{json, Value};
use slint::{Image, Model, Rgba8Pixel, SharedPixelBuffer, SharedString};
use vylaris_core::client::{Client, Fetched};
use vylaris_core::web::{Block, Kind, Page};
use vylaris_core::vault;

use crate::view::{self, local_time};
use crate::worker::{ui, Done, Worker};

/// Woher die offene Seite stammt, damit sie neu geladen werden kann.
#[derive(Clone, PartialEq)]
pub enum Source {
    Server(String),
    Native(String),
}

pub struct Open {
    pub source: Source,
    pub page: Page,
    /// Schaltfläche, die noch bestätigt werden muss.
    confirm: Option<usize>,
    /// Ungespeicherte Eingaben in einem Formular der Seite.
    pub dirty: bool,
    /// Verwerfen wurde angekündigt; der nächste Klick verlässt die Seite.
    discard: bool,
}

fn s(v: &Value) -> String {
    v.as_str().unwrap_or("").to_string()
}

fn list(v: &Value) -> impl Iterator<Item = &Value> {
    v.as_array().into_iter().flatten()
}

pub fn query(text: &str) -> String {
    text.bytes().map(|b| if b.is_ascii_alphanumeric() { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

fn check(p: &mut Page, name: &str, label: &str, on: bool) {
    p.input(Kind::Check, name, label, "1").checked = on;
}

fn select(p: &mut Page, name: &str, label: &str, value: &str, options: &[(&str, &str)]) {
    let value = if options.iter().any(|o| o.0 == value) { value } else { options.first().map(|o| o.0).unwrap_or("") };
    p.input(Kind::Select, name, label, value).options = options.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect();
}

fn entry(p: &mut Page, icon: &str, label: &str, sub: &str, action: &str) {
    p.link(label, action);
    if let Some(b) = p.blocks.last_mut() {
        b.icon = icon.into();
        b.sub = sub.into();
    }
}

fn secret(p: &mut Page, name: &str, label: &str) {
    p.input(Kind::Field, name, label, "").secret = true;
}

/// Zeitpunkt «TT.MM.JJJJ HH:MM» in das Serverformat übersetzen.
pub fn parse_time(text: &str) -> Result<String, String> {
    chrono::NaiveDateTime::parse_from_str(text.trim(), "%d.%m.%Y %H:%M")
        .ok()
        .and_then(|d| d.and_local_timezone(chrono::Local).earliest())
        .map(|d| d.to_rfc3339())
        .ok_or_else(|| "Bitte Zeitpunkte als TT.MM.JJJJ HH:MM angeben.".into())
}

pub fn parse_date(text: &str) -> Result<String, String> {
    chrono::NaiveDate::parse_from_str(text.trim(), "%d.%m.%Y").map(|d| d.format("%Y-%m-%d").to_string()).map_err(|_| "Bitte das Datum als TT.MM.JJJJ angeben.".into())
}

pub fn in_minutes(minutes: i64) -> String {
    (chrono::Utc::now() + chrono::Duration::minutes(minutes)).to_rfc3339()
}

fn qr_image(data: &str) -> Image {
    let Ok(code) = qrcode::QrCode::new(data.as_bytes()) else { return Image::default() };
    let width = code.width();
    let colors = code.to_colors();
    let (scale, quiet) = (6usize, 4usize);
    let side = (width + 2 * quiet) * scale;
    let mut buffer = SharedPixelBuffer::<Rgba8Pixel>::new(side as u32, side as u32);
    for (i, pixel) in buffer.make_mut_slice().iter_mut().enumerate() {
        let (x, y) = ((i % side) / scale, (i / side) / scale);
        let dark = x >= quiet && y >= quiet && x < quiet + width && y < quiet + width && colors[(y - quiet) * width + (x - quiet)] == qrcode::Color::Dark;
        let v = if dark { 0 } else { 255 };
        *pixel = Rgba8Pixel { r: v, g: v, b: v, a: 255 };
    }
    Image::from_rgba8(buffer)
}

/// Daten einer Zeile; Bilder und Listen entstehen erst im Oberflächen-Thread.
struct Row {
    kind: &'static str,
    label: String,
    sub: String,
    glyph: String,
    value: String,
    checked: bool,
    secret: bool,
    danger: bool,
    options: Vec<String>,
    selected: i32,
}

/// Symbole für Bausteine, die keines mitbringen (eigene Seiten der App); der erste Treffer gewinnt.
const FALLBACK_ICONS: &[(&str, &str)] = &[
    ("abmelden", "log-out"), ("lösch", "trash"), ("entfern", "trash"), ("speicher", "save"), ("such", "search"), ("update", "cloud-download"),
    ("profilbild", "image"), ("gruppenbild", "image"), ("passphrase", "key"), ("passwort", "lock-alt"), ("zwei-faktor", "shield-quarter"),
    ("verschlüssel", "lock"), ("sicherheit", "shield-quarter"), ("gerät", "devices"), ("kalender", "calendar"), ("export", "download"),
    ("datenschutz", "lock-alt"), ("e-mail", "envelope"), ("ton", "volume-full"), ("benachricht", "bell"), ("mitteilung", "bell"),
    ("zuletzt", "time-five"), ("lesebestätig", "check-double"), ("eingabetaste", "send"), ("farbschema", "moon"), ("akzent", "palette"),
    ("statusmeldung", "message-rounded-dots"), ("anwesenheit", "radio-circle-marked"), ("entfernen", "time-five"), ("name", "user"),
    ("mitglied", "group"), ("gruppe", "group"), ("person", "user-plus"), ("nachricht", "message-rounded"), ("chat", "chat"),
    ("frage", "help-circle"), ("antwort", "list-check"), ("anonym", "hide"), ("datum", "calendar"), ("zeit", "time-five"), ("endet", "time-five"),
    ("ort", "map"), ("titel", "text"), ("beschreibung", "note"), ("code", "hash"), ("datei", "file"), ("link", "link"), ("status", "info-circle"),
    ("erstell", "plus"), ("hinzu", "plus"), ("senden", "send"), ("öffnen", "link-external"), ("verlassen", "log-out"),
];

fn glyph(b: &Block) -> String {
    static MAP: std::sync::OnceLock<std::collections::HashMap<&'static str, char>> = std::sync::OnceLock::new();
    let map = MAP.get_or_init(|| {
        include_str!("../../assets/boxicons.map")
            .lines()
            .filter_map(|l| l.split_once(' '))
            .filter_map(|(n, c)| Some((n, char::from_u32(u32::from_str_radix(c, 16).ok()?)?)))
            .collect()
    });
    let mut name = b.icon.as_str();
    if name.is_empty() && !matches!(b.kind, Kind::Text | Kind::Code | Kind::Qr | Kind::Stat) {
        let label = b.label.to_lowercase();
        let fallback = match b.kind {
            Kind::Link => "chevron-right-circle",
            Kind::Button => "check",
            Kind::File => "upload",
            _ => "slider-alt",
        };
        name = FALLBACK_ICONS.iter().find(|(word, _)| label.contains(word)).map(|f| f.1).unwrap_or(fallback);
    }
    map.get(name).map(|c| c.to_string()).unwrap_or_default()
}

/// Kartenränder: Eine Überschrift beginnt eine neue Karte.
fn cards(mut blocks: Vec<crate::Block>) -> Vec<crate::Block> {
    for i in 0..blocks.len() {
        blocks[i].top = i == 0 || blocks[i].kind == "heading";
        blocks[i].bottom = blocks.get(i + 1).is_none_or(|next| next.kind == "heading");
    }
    blocks
}

fn row(b: &Block) -> Row {
    let kind = match b.kind {
        Kind::Heading => "heading",
        Kind::Text => "text",
        Kind::Code => "code",
        Kind::Link => "link",
        Kind::Button => "button",
        Kind::Field => "field",
        Kind::Check if b.name.ends_with("[]") || (b.name.starts_with('u') && b.name[1..].parse::<i64>().is_ok()) => "tick",
        Kind::Check => "check",
        Kind::Select => "select",
        Kind::Area => "area",
        Kind::File => "file",
        Kind::Qr => "qr",
        Kind::Stat => "stat",
    };
    let value = match b.kind {
        Kind::File => std::path::Path::new(&b.value).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
        _ => b.value.clone(),
    };
    Row {
        kind,
        label: b.label.clone(),
        sub: b.sub.clone(),
        glyph: glyph(b),
        value,
        checked: b.checked,
        secret: b.secret,
        danger: b.danger,
        options: b.options.iter().map(|o| o.1.clone()).collect(),
        selected: b.options.iter().position(|o| o.0 == b.value).map(|i| i as i32).unwrap_or(-1),
    }
}

fn block(r: Row) -> crate::Block {
    let picture = if r.kind == "qr" { qr_image(&r.value) } else { Image::default() };
    crate::Block {
        kind: r.kind.into(),
        label: r.label.into(),
        sub: r.sub.into(),
        glyph: r.glyph.into(),
        top: false,
        bottom: false,
        value: r.value.into(),
        checked: r.checked,
        secret: r.secret,
        danger: r.danger,
        options: view::model(r.options.into_iter().map(SharedString::from).collect()),
        selected: r.selected,
        picture,
    }
}

const PRIVACY_TYPES: [(&str, &str); 6] = [("access", "Auskunft"), ("portability", "Datenübertragbarkeit"), ("rectification", "Berichtigung"), ("erasure", "Löschung"), ("restriction", "Einschränkung"), ("objection", "Widerspruch")];

impl Worker {
    // ------------------------------------------------------------- Anzeige

    pub fn show_page(&mut self, source: Source, page: Page) {
        let navigated = self.page.as_ref().is_none_or(|old| old.source != source);
        // Von der gleichen Seite aus (Neuladen) keinen neuen Verlaufseintrag anlegen.
        if let Some(old) = self.page.take() {
            if old.source != source {
                self.history.push(old.source);
            }
        }
        let title = page.title.split(" · ").next().unwrap_or("").to_string();
        let rows: Vec<Row> = page.blocks.iter().map(row).collect();
        let back = !self.history.is_empty();
        self.page = Some(Open { source, page, confirm: None, dirty: false, discard: false });
        ui(&self.win, move |w| {
            w.set_blocks(view::model(cards(rows.into_iter().map(block).collect())));
            w.set_page_title(title.into());
            w.set_page_note("".into());
            if navigated {
                w.set_page_serial(w.get_page_serial() + 1);
            }
            w.set_page_back(back);
            w.set_page_open(true);
            w.set_sheet_open(false);
        });
    }

    fn update_row(&self, index: usize) {
        let Some(open) = &self.page else { return };
        let Some(b) = open.page.blocks.get(index) else { return };
        let r = row(b);
        ui(&self.win, move |w| {
            let model = w.get_blocks();
            if let Some(old) = model.row_data(index) {
                let mut new = block(r);
                (new.top, new.bottom) = (old.top, old.bottom);
                model.set_row_data(index, new);
            }
        });
    }

    pub fn close_page(&mut self) {
        self.page = None;
        self.history.clear();
        ui(&self.win, |w| {
            w.set_page_open(false);
            w.set_blocks(Default::default());
        });
    }

    /// Vor dem Verlassen einer Seite mit ungespeicherten Eingaben einmal nachfragen.
    fn keep_for_unsaved(&mut self) -> bool {
        let Some(open) = self.page.as_mut() else { return false };
        if !open.dirty || open.discard {
            return false;
        }
        open.discard = true;
        let _ = self.note("Nicht gespeicherte Änderungen. Nochmals klicken, um sie zu verwerfen.");
        true
    }

    /// «Schliessen»: den ganzen Verlauf verlassen.
    pub fn page_quit(&mut self) -> Done {
        if self.keep_for_unsaved() {
            return Ok(());
        }
        self.history.clear();
        self.page_back()
    }

    /// «Zurück».
    pub fn page_back(&mut self) -> Done {
        if self.keep_for_unsaved() {
            return Ok(());
        }
        match self.history.pop() {
            Some(source) => {
                self.page = None;
                self.load(source)
            }
            None => {
                self.close_page();
                // Eine verlangte Einrichtung kann inzwischen erledigt sein.
                if !self.signed_in && self.client.is_some() {
                    let session = self.client()?.session();
                    if self.client()?.resume(&session).is_ok() {
                        return self.after_login();
                    }
                }
                Ok(())
            }
        }
    }

    fn load(&mut self, source: Source) -> Done {
        match source {
            Source::Server(path) => self.open_server(&path),
            Source::Native(id) => self.native(&id),
        }
    }

    pub fn open_server(&mut self, path: &str) -> Done {
        match self.client()?.open_page(path)? {
            Fetched::Page(page) => {
                self.show_page(Source::Server(path.to_string()), page);
                Ok(())
            }
            Fetched::File(name, data) => save_file(&name, &data),
        }
    }

    pub fn block_changed(&mut self, index: usize, value: String) -> Done {
        let Some(open) = self.page.as_mut() else { return Ok(()) };
        open.confirm = None;
        open.discard = false;
        // Nur abzuschickende Formulare zählen; Auswahlen für Sammelaktionen nicht.
        let edits = open.page.blocks.get(index).is_some_and(|b| b.form.is_some_and(|f| open.page.forms[f].post && !open.page.forms[f].nodirty) && !b.name.ends_with("[]") && b.name != "confirm");
        open.dirty |= edits;
        let blocks = &mut open.page.blocks;
        let Some(kind) = blocks.get(index).map(|b| b.kind) else { return Ok(()) };
        match kind {
            Kind::Check => {
                let on = value == "1";
                blocks[index].checked = on;
                if on && blocks[index].action == "radio" {
                    let (name, form) = (blocks[index].name.clone(), blocks[index].form);
                    for i in 0..blocks.len() {
                        if i != index && blocks[i].name == name && blocks[i].form == form && blocks[i].checked {
                            blocks[i].checked = false;
                            self.update_row(i);
                            return self.block_changed(index, value);
                        }
                    }
                }
            }
            Kind::Select => {
                if let Some(v) = value.parse::<usize>().ok().and_then(|i| blocks[index].options.get(i)).map(|o| o.0.clone()) {
                    blocks[index].value = v;
                }
            }
            _ => blocks[index].value = value,
        }
        Ok(())
    }

    pub fn block_pressed(&mut self, index: usize) -> Done {
        let Some(open) = self.page.as_mut() else { return Ok(()) };
        let Some(b) = open.page.blocks.get(index).cloned() else { return Ok(()) };
        if b.kind == Kind::File {
            if let Some(path) = rfd::FileDialog::new().pick_file() {
                if let Some(open) = self.page.as_mut() {
                    open.page.blocks[index].value = path.to_string_lossy().into_owned();
                }
                self.update_row(index);
            }
            return Ok(());
        }
        // Gefährliche Aktionen erst beim zweiten Klick ausführen.
        if b.danger && open.confirm != Some(index) {
            open.confirm = Some(index);
            if !b.label.starts_with("Wirklich") {
                open.page.blocks[index].label = format!("Wirklich: {}", b.label);
            }
            self.update_row(index);
            return Ok(());
        }
        if b.action == "submit" {
            if let Some(problem) = open.page.validate(index) {
                open.confirm = None;
                return Err(problem);
            }
            let submission = open.page.submission(index).ok_or("Dieses Formular kann nicht gesendet werden.")?;
            let source = open.source.clone();
            return match self.client()?.submit_page(&submission)? {
                Fetched::Page(page) => {
                    self.show_page(source, page);
                    Ok(())
                }
                Fetched::File(name, data) => save_file(&name, &data),
            };
        }
        if let Some(href) = b.action.strip_prefix("go:") {
            return self.follow(href);
        }
        if let Some(action) = b.action.strip_prefix("n:") {
            return self.native(action);
        }
        Ok(())
    }

    fn follow(&mut self, href: &str) -> Done {
        match self.client()?.local_path(href) {
            Some(path) if path.is_empty() => {
                self.history.clear();
                self.page_back()
            }
            Some(path) => self.open_server(&path),
            None => {
                open_external(href);
                Ok(())
            }
        }
    }

    pub fn reload(&mut self) -> Done {
        match self.page.as_ref().map(|p| p.source.clone()) {
            Some(source) => self.load(source),
            None => Ok(()),
        }
    }

    fn form(&self) -> Page {
        self.page.as_ref().map(|p| p.page.clone()).unwrap_or_default()
    }

    fn call(&mut self, method: &str, path: &str, body: Value) -> Result<Value, String> {
        self.client()?.api(method, path, Some(body))
    }

    fn get(&mut self, path: &str) -> Result<Value, String> {
        self.client()?.api("GET", path, None)
    }

    /// Meldung oberhalb der Seite zeigen.
    fn note(&mut self, text: &str) -> Done {
        let text = text.to_string();
        ui(&self.win, move |w| w.set_page_note(text.into()));
        Ok(())
    }

    /// Eigene Seiten und ihre Aktionen; `id` ist «name» oder «name:argument».
    pub fn native(&mut self, id: &str) -> Done {
        let (name, arg) = id.split_once(':').unwrap_or((id, ""));
        let number: i64 = arg.parse().unwrap_or(0);
        let cid = self.open;
        let here = Source::Native(id.to_string());
        if id == "admin" {
            return self.admin_page();
        }
        match name {
            "settings" => {
                let me = self.get("api/bootstrap")?["me"].clone();
                let st = &me["settings"];
                let title = match arg { "profile" => "Profil", "look" => "Darstellung und Chat", "notify" => "Benachrichtigungen", "privacy" => "Privatsphäre", "account" => "Konto und Sicherheit", _ => "Einstellungen" };
                let mut p = Page::new(title);
                match arg {
                    "profile" => {
                    p.heading("Profil");
                    p.input(Kind::Field, "display_name", "Anzeigename", &s(&me["display_name"]));
                    p.input(Kind::File, "avatar", "Neues Profilbild", "");
                    p.button("Profil speichern", "n:save-profile", false);
                    if me["has_avatar"] == true {
                        p.button("Profilbild entfernen", "n:remove-avatar", true);
                    }
                    p.heading("Status");
                    p.input(Kind::Field, "status_message", "Statusmeldung (leer lassen zum Entfernen)", &s(&me["status_message"]));
                    if !s(&me["status_until"]).is_empty() {
                        p.text(format!("Gültig bis {}", local_time(&s(&me["status_until"]))));
                    }
                    select(&mut p, "until", "Automatisch entfernen", "", &[("", "Nie"), ("30", "In 30 Minuten"), ("60", "In 1 Stunde"), ("240", "In 4 Stunden"), ("1440", "In 1 Tag"), ("10080", "In 1 Woche")]);
                    select(&mut p, "presence_pref", "Anwesenheit", &s(&me["presence_pref"]), &[("auto", "Automatisch"), ("away", "Abwesend"), ("invisible", "Unsichtbar")]);
                    p.button("Status speichern", "n:save-status", false);
                    }
                    "look" => {
                    p.heading("Darstellung und Chat");
                    select(&mut p, "theme", "Farbschema", &s(&st["theme"]), &[("system", "Wie das System"), ("light", "Hell"), ("dark", "Dunkel")]);
                    p.input(Kind::Field, "accent_color", "Akzentfarbe (#rrggbb, leer = Standard)", &s(&st["accent_color"]));
                    check(&mut p, "enter_sends", "Eingabetaste sendet (sonst neue Zeile)", st["enter_sends"] != false);
                    p.button("Speichern", "n:save-settings", false);
                    }
                    "notify" => {
                    p.heading("Benachrichtigungen");
                    check(&mut p, "notify_inapp", "Benachrichtigungen in der App", st["notify_inapp"] != false);
                    check(&mut p, "notify_browser", "Benachrichtigungen im Browser", st["notify_browser"] == true);
                    check(&mut p, "notify_email_mentions", "E-Mail bei Erwähnungen", st["notify_email_mentions"] == true);
                    check(&mut p, "notify_email_direct", "E-Mail bei Direktnachrichten", st["notify_email_direct"] == true);
                    check(&mut p, "notify_sound", "Ton bei neuen Nachrichten", st["notify_sound"] != false);
                    p.button("Speichern", "n:save-settings", false);
                    }
                    "privacy" => {
                    p.heading("Privatsphäre");
                    check(&mut p, "show_last_seen", "Zuletzt online anzeigen", st["show_last_seen"] != false);
                    check(&mut p, "show_read_receipts", "Lesebestätigungen senden", st["show_read_receipts"] != false);
                    p.button("Speichern", "n:save-settings", false);
                    }
                    "account" => {
                    p.heading("Konto und Sicherheit");
                    p.link("Passwort ändern", "n:password");
                    p.link("Zwei-Faktor-Authentifizierung", "n:2fa");
                    p.link("Verschlüsselung", "n:e2ee");
                    p.link("Angemeldete Geräte", "n:sessions");
                    p.link("Kalender-Abo", "n:feed");
                    p.link("Datenexport", "n:export");
                    p.link("Datenschutzanfragen", "n:requests");
                    p.link("Datenschutzerklärung", "go:privacy");
                    p.link("Konto löschen", "n:delete-account");
                    }
                    _ => {
                        // Liste wie in Messengern: eigenes Profil, darunter die Bereiche.
                        p.heading(s(&me["display_name"]));
                        if let Some(b) = p.blocks.last_mut() {
                            b.icon = "user-circle".into();
                        }
                        entry(&mut p, "user", "Profil", "Name, Bild, Status", "n:settings:profile");
                        entry(&mut p, "shield-quarter", "Konto und Sicherheit", "Passwort, 2FA, Verschlüsselung, Geräte, Daten", "n:settings:account");
                        entry(&mut p, "lock-alt", "Privatsphäre", "Zuletzt online, Lesebestätigungen", "n:settings:privacy");
                        entry(&mut p, "bell", "Benachrichtigungen", "In der App, E-Mail, Ton", "n:settings:notify");
                        entry(&mut p, "palette", "Darstellung und Chat", "Farbschema, Akzentfarbe, Eingabetaste", "n:settings:look");
                        entry(&mut p, "desktop", "Diese App", "Desktop-Hinweise, Updates, Beta-Kanal", "n:app");
                    }
                }
                self.show_page(here, p);
            }
            "app" => {
                let st = *self.settings.lock().unwrap();
                let mut p = Page::new("Diese App");
                p.text(concat!("VylarisChat für den Desktop, Version ", env!("CHAT_VERSION"), ". powered by VylarisChat"));
                check(&mut p, "notify", "Desktop-Benachrichtigungen", st.notify);
                check(&mut p, "beta", "Beta-Kanal (auch Vorabversionen)", st.beta);
                check(&mut p, "auto_update", "Updates automatisch installieren", st.auto_update);
                p.button("Speichern", "n:save-app", false);
                p.button("Jetzt nach Updates suchen", "n:update", false);
                self.show_page(here, p);
            }
            "save-app" => {
                let f = self.form();
                {
                    let mut st = self.settings.lock().unwrap();
                    st.notify = f.checked("notify");
                    st.beta = f.checked("beta");
                    st.auto_update = f.checked("auto_update");
                    st.save();
                }
                let _ = self.updater.send(false);
                return self.note("Gespeichert.");
            }
            "update" => {
                let _ = self.updater.send(true);
                return self.note("Die Suche läuft; ein neues Update wird in der Chatliste gemeldet.");
            }
            "save-profile" => {
                let f = self.form();
                self.call("PATCH", "api/me", json!({ "display_name": f.value("display_name") }))?;
                let file = f.value("avatar");
                if !file.is_empty() {
                    let (name, data) = read_file(&file, 20)?;
                    self.client()?.upload_form("api/me/avatar", &[], &name, &data)?;
                }
                self.pictures.clear();
                self.reload()?;
                return self.note("Gespeichert.");
            }
            "remove-avatar" => {
                self.call("DELETE", "api/me/avatar", json!({}))?;
                self.pictures.clear();
                return self.reload();
            }
            "save-status" => {
                let f = self.form();
                let mut body = json!({ "status_message": f.value("status_message"), "presence_pref": f.value("presence_pref") });
                if let Ok(minutes) = f.value("until").parse::<i64>() {
                    body["status_until"] = json!(in_minutes(minutes));
                }
                self.call("PATCH", "api/me", body)?;
                self.reload()?;
                return self.note("Gespeichert.");
            }
            "save-settings" => {
                let f = self.form();
                // Jede Unterseite speichert nur ihre eigenen Felder.
                let mut body = json!({});
                if f.blocks.iter().any(|b| b.name == "theme") {
                    body = json!({ "theme": f.value("theme"), "accent_color": f.value("accent_color").trim() });
                }
                for key in ["enter_sends", "notify_inapp", "notify_browser", "notify_email_mentions", "notify_email_direct", "notify_sound", "show_last_seen", "show_read_receipts"] {
                    if f.blocks.iter().any(|b| b.name == key) {
                        body[key] = json!(f.checked(key));
                    }
                }
                let v = self.call("PATCH", "api/me/settings", body)?;
                self.apply_settings(&v["settings"]);
                return self.note("Gespeichert.");
            }
            "password" => {
                let mut p = Page::new("Passwort ändern");
                secret(&mut p, "current", "Bisheriges Passwort");
                secret(&mut p, "new", "Neues Passwort");
                secret(&mut p, "repeat", "Neues Passwort wiederholen");
                p.button("Ändern", "n:save-password", false);
                self.show_page(here, p);
            }
            "save-password" => {
                let f = self.form();
                if f.value("new") != f.value("repeat") {
                    return Err("Die neuen Passwörter stimmen nicht überein.".into());
                }
                self.call("POST", "api/me/password", json!({ "current": f.value("current"), "new": f.value("new") }))?;
                self.page_back()?;
                return self.note("Das Passwort wurde geändert.");
            }
            "2fa" => {
                let v = self.get("api/me/2fa")?;
                let mut p = Page::new("Zwei-Faktor-Authentifizierung");
                if v["enabled"] == true {
                    p.text(format!("Aktiv. Verbleibende Wiederherstellungscodes: {}", v["recovery_left"]));
                    secret(&mut p, "password", "Passwort zur Bestätigung");
                    p.button("Neue Wiederherstellungscodes erzeugen", "n:2fa-codes", false);
                    if v["required"] == true {
                        p.text("Für Administratoren ist die Zwei-Faktor-Authentifizierung vorgeschrieben.");
                    } else {
                        p.button("Zwei-Faktor ausschalten", "n:2fa-off", true);
                    }
                } else {
                    p.text("Noch nicht aktiv.");
                    p.link("Jetzt einrichten", "go:security/2fa");
                }
                self.show_page(here, p);
            }
            "2fa-codes" => {
                let password = self.form().value("password");
                let v = self.call("POST", "api/me/2fa/recovery", json!({ "password": password }))?;
                let mut p = Page::new("Wiederherstellungscodes");
                p.text("Bewahre diese Codes sicher auf. Sie werden nur jetzt angezeigt.");
                p.blocks.push(Block { kind: Kind::Code, label: list(&v["codes"]).map(s).collect::<Vec<_>>().join("\n"), ..Block::default() });
                self.show_page(here, p);
            }
            "2fa-off" => {
                let password = self.form().value("password");
                self.call("POST", "api/me/2fa/disable", json!({ "password": password }))?;
                return self.reload_parent("2fa");
            }
            "e2ee" => {
                let (enabled, has_keys, unlocked) = self.client()?.e2ee_state()?;
                let mut p = Page::new("Verschlüsselung");
                if !enabled && !has_keys {
                    p.text("Die Ende-zu-Ende-Verschlüsselung ist auf diesem Server nicht eingeschaltet.");
                } else if !has_keys {
                    p.text("Wähle eine Passphrase mit mindestens 10 Zeichen. Sie kann nicht wiederhergestellt werden: ohne sie sind verschlüsselte Nachrichten auf neuen Geräten nicht lesbar.");
                    secret(&mut p, "new", "Passphrase");
                    secret(&mut p, "repeat", "Passphrase wiederholen");
                    p.button("Verschlüsselung einrichten", "n:keys-setup", false);
                } else {
                    if !unlocked {
                        secret(&mut p, "phrase", "Passphrase");
                        p.button("Entsperren", "n:keys-unlock", false);
                    }
                    p.heading("Passphrase ändern");
                    secret(&mut p, "old", "Bisherige Passphrase");
                    secret(&mut p, "new", "Neue Passphrase");
                    secret(&mut p, "repeat", "Neue Passphrase wiederholen");
                    p.button("Passphrase ändern", "n:keys-passphrase", false);
                    p.heading("Schlüssel zurücksetzen");
                    p.text("Nur wenn die Passphrase verloren ist. Alte verschlüsselte Nachrichten bleiben unlesbar.");
                    secret(&mut p, "password", "Passwort deines Kontos");
                    p.button("Schlüssel zurücksetzen", "n:keys-reset", true);
                }
                self.show_page(here, p);
            }
            "keys-setup" | "keys-passphrase" => {
                let f = self.form();
                if f.value("new") != f.value("repeat") {
                    return Err("Die Passphrasen stimmen nicht überein.".into());
                }
                if name == "keys-setup" {
                    let der = self.client()?.setup_e2ee(&f.value("new"))?;
                    let _ = vault::save("device.key", &der);
                    ui(&self.win, |w| w.set_locked(false));
                } else {
                    self.client()?.change_passphrase(&f.value("old"), &f.value("new"))?;
                }
                self.reload_parent("e2ee")?;
                return self.note("Gespeichert.");
            }
            "keys-unlock" => {
                let phrase = self.form().value("phrase");
                let der = self.client()?.unlock(&phrase)?;
                let _ = vault::save("device.key", &der);
                ui(&self.win, |w| w.set_locked(false));
                self.refresh(false)?;
                return self.reload_parent("e2ee");
            }
            "keys-reset" => {
                let password = self.form().value("password");
                self.client()?.reset_e2ee(&password)?;
                vault::remove("device.key");
                return self.reload_parent("e2ee");
            }
            "sessions" => {
                let v = self.get("api/me/sessions")?;
                let mut p = Page::new("Angemeldete Geräte");
                for x in list(&v["sessions"]) {
                    p.heading(if x["current"] == true { "Dieses Gerät".to_string() } else { s(&x["user_agent"]).chars().take(60).collect() });
                    p.text(format!("{} · zuletzt aktiv {}", s(&x["ip"]), local_time(&s(&x["last_activity_at"]))));
                    if x["current"] != true {
                        p.button("Abmelden", format!("n:revoke:{}", x["id"]), true);
                    }
                }
                p.button("Alle anderen Geräte abmelden", "n:revoke-others", true);
                self.show_page(here, p);
            }
            "revoke" => {
                self.call("DELETE", &format!("api/me/sessions/{number}"), json!({}))?;
                return self.reload_parent("sessions");
            }
            "revoke-others" => {
                self.call("POST", "api/me/sessions/revoke-others", json!({}))?;
                return self.reload_parent("sessions");
            }
            "feed" => {
                let v = self.get("api/me/calendar-feed")?;
                let mut p = Page::new("Kalender-Abo");
                p.text(if v["enabled"] == true { "Das Abo ist eingeschaltet. Die Adresse wird nur beim Erzeugen angezeigt." } else { "Termine aus deinen Chats in einem Kalenderprogramm abonnieren." });
                p.button("Neue Abo-Adresse erzeugen", "n:feed-on", false);
                if v["enabled"] == true {
                    p.button("Abo ausschalten", "n:feed-off", true);
                }
                self.show_page(here, p);
            }
            "feed-on" => {
                let v = self.call("POST", "api/me/calendar-feed", json!({}))?;
                let mut p = Page::new("Kalender-Abo");
                p.text("Diese Adresse im Kalenderprogramm abonnieren. Wer sie kennt, sieht deine Termine.");
                p.blocks.push(Block { kind: Kind::Code, label: s(&v["url"]), ..Block::default() });
                self.show_page(here, p);
            }
            "feed-off" => {
                self.call("DELETE", "api/me/calendar-feed", json!({}))?;
                return self.reload_parent("feed");
            }
            "export" => {
                let v = self.get("api/me/exports")?;
                let mut p = Page::new("Datenexport");
                p.text("Ein Export enthält deine gespeicherten Daten.");
                secret(&mut p, "password", "Passwort zur Bestätigung");
                p.button("Export anfordern", "n:export-new", false);
                for x in list(&v["exports"]) {
                    p.heading(format!("Export vom {}", local_time(&s(&x["created_at"]))));
                    let status = s(&x["status"]);
                    p.text(format!("Status: {status} {}", s(&x["error"])));
                    if status == "done" {
                        p.button("Herunterladen", format!("n:export-get:{}", x["id"]), false);
                    }
                }
                p.button("Aktualisieren", "n:export", false);
                self.show_page(here, p);
            }
            "export-new" => {
                let password = self.form().value("password");
                self.call("POST", "api/me/export", json!({ "password": password }))?;
                self.reload_parent("export")?;
                return self.note("Der Export wird vorbereitet.");
            }
            "export-get" => return self.open_server(&format!("api/me/exports/{number}/download")),
            "requests" => {
                let v = self.get("api/me/privacy-requests")?;
                let mut p = Page::new("Datenschutzanfragen");
                select(&mut p, "type", "Art der Anfrage", "access", &PRIVACY_TYPES);
                p.input(Kind::Area, "message", "Anliegen", "");
                p.button("Anfrage senden", "n:request-new", false);
                for x in list(&v["requests"]) {
                    p.heading(format!("{} · {}", s(&x["type_label"]), s(&x["status_label"])));
                    p.text(format!("Vom {}. {}", local_time(&s(&x["created_at"])), s(&x["message"])));
                    p.text(s(&x["response"]));
                }
                self.show_page(here, p);
            }
            "request-new" => {
                let f = self.form();
                self.call("POST", "api/me/privacy-requests", json!({ "type": f.value("type"), "message": f.value("message") }))?;
                self.reload_parent("requests")?;
                return self.note("Die Anfrage wurde gesendet.");
            }
            "delete-account" => {
                let mut p = Page::new("Konto löschen");
                p.text("Dein Konto wird anonymisiert. Das lässt sich nicht rückgängig machen.");
                check(&mut p, "erase_content", "Auch meine Nachrichten löschen", false);
                secret(&mut p, "password", "Passwort zur Bestätigung");
                p.button("Konto endgültig löschen", "n:delete-confirm", true);
                self.show_page(here, p);
            }
            "delete-confirm" => {
                let f = self.form();
                self.call("POST", "api/me/delete", json!({ "password": f.value("password"), "erase_content": f.checked("erase_content") }))?;
                return self.logout();
            }
            "notifications" => {
                let v = self.get("api/notifications")?;
                let mut p = Page::new("Mitteilungen");
                p.button("Alle als gelesen markieren", "n:notifications-read", false);
                for x in list(&v["notifications"]) {
                    let text = format!("{}{}", if x["read"] == true { "" } else { "Neu: " }, s(&x["text"]));
                    p.heading(text);
                    p.text(local_time(&s(&x["created_at"])));
                    if let Some(c) = x["conversation_id"].as_i64() {
                        p.link("Zum Chat", format!("n:chat:{c}"));
                    }
                }
                self.show_page(here, p);
            }
            "notifications-read" => {
                self.call("POST", "api/notifications/read", json!({ "all": true }))?;
                return self.reload_parent("notifications");
            }
            "chat" => {
                self.close_page();
                return self.open_chat(number);
            }
            "goto" => {
                // «goto:<chat>-<nachricht>»
                let (chat, message) = arg.split_once('-').unwrap_or((arg, "0"));
                self.close_page();
                return self.open_at(chat.parse().unwrap_or(0), message.parse().unwrap_or(0));
            }
            "bookmarks" | "reminders" | "pins" => {
                let (title, path, key) = match name {
                    "bookmarks" => ("Lesezeichen", "api/bookmarks".to_string(), "bookmarks"),
                    "reminders" => ("Erinnerungen", "api/reminders".to_string(), "reminders"),
                    _ => ("Angeheftete Nachrichten", format!("api/conversations/{cid}/pins"), "pins"),
                };
                let v = self.get(&path)?;
                let mut p = Page::new(title);
                for x in list(&v[key]) {
                    let conv = x["conversation_id"].as_i64().unwrap_or(cid);
                    let mid = x["message_id"].as_i64().unwrap_or(0);
                    let chat = self.conversations.iter().find(|c| c.id == conv).map(|c| c.name.clone()).unwrap_or_default();
                    p.heading(format!("{} in {chat}", s(&x["sender_name"])));
                    // Verschlüsselte Vorschauen kann nur das Gerät lesen.
                    let preview = if x["enc"].is_object() { self.client()?.message_by_id(mid).map(|m| m.text).unwrap_or_default() } else { s(&x["preview"]) };
                    p.text(preview);
                    if name == "reminders" {
                        p.text(format!("Erinnerung: {}", local_time(&s(&x["remind_at"]))));
                        p.button("Erinnerung löschen", format!("n:unremind:{mid}"), true);
                    }
                    p.link("Zur Nachricht", format!("n:goto:{conv}-{mid}"));
                }
                if list(&v[key]).next().is_none() {
                    p.text("Keine Einträge.");
                }
                self.show_page(here, p);
            }
            "unremind" => {
                self.call("DELETE", &format!("api/messages/{number}/reminder"), json!({}))?;
                return self.reload_parent("reminders");
            }
            "archived" => {
                let mut p = Page::new("Archivierte Chats");
                for c in self.conversations.iter().filter(|c| c.archived) {
                    p.link(c.name.clone(), format!("n:chat:{}", c.id));
                }
                if p.blocks.is_empty() {
                    p.text("Keine archivierten Chats.");
                }
                self.show_page(here, p);
            }
            "newchat" => {
                let mut p = Page::new("Neuer Chat oder neue Gruppe");
                p.input(Kind::Field, "q", "Personen suchen", arg);
                p.button("Suchen", "n:find-people", false);
                let v = self.get(&format!("api/users?q={}", query(arg)))?;
                for u in list(&v["users"]) {
                    check(&mut p, &format!("u{}", u["id"]), &format!("{} (@{})", s(&u["display_name"]), s(&u["username"])), false);
                }
                p.button("Chat mit ausgewählter Person öffnen", "n:create-direct", false);
                p.heading("Neue Gruppe");
                p.input(Kind::Field, "group", "Gruppenname", "");
                p.input(Kind::Field, "description", "Beschreibung", "");
                p.button("Gruppe mit ausgewählten Personen erstellen", "n:create-group", false);
                self.show_page(here, p);
            }
            "find-people" => {
                let q = self.form().value("q");
                self.page = None;
                return self.native(&format!("newchat:{q}"));
            }
            "create-direct" => {
                let ids = self.picked();
                let [uid] = ids[..] else { return Err("Bitte wähle genau eine Person.".into()) };
                let v = self.call("POST", "api/conversations/direct", json!({ "user_id": uid }))?;
                let id = v["conversation"]["id"].as_i64().ok_or("Unerwartete Antwort.")?;
                self.close_page();
                return self.open_chat(id);
            }
            "create-group" => {
                let f = self.form();
                let v = self.call("POST", "api/conversations/group", json!({ "name": f.value("group"), "description": f.value("description"), "member_ids": self.picked() }))?;
                let id = v["conversation"]["id"].as_i64().ok_or("Unerwartete Antwort.")?;
                self.close_page();
                return self.open_chat(id);
            }
            "info" => self.info_page(here)?,
            "save-group" => {
                let f = self.form();
                self.call("PATCH", &format!("api/conversations/{cid}"), json!({ "name": f.value("name"), "description": f.value("description") }))?;
                let file = f.value("avatar");
                if !file.is_empty() {
                    let (name, data) = read_file(&file, 20)?;
                    self.client()?.upload_form(&format!("api/conversations/{cid}/avatar"), &[], &name, &data)?;
                }
                let name = f.value("name");
                ui(&self.win, move |w| w.set_current_name(name.into()));
                self.pictures.clear();
                self.refresh(false)?;
                self.reload_parent("info")?;
                return self.note("Gespeichert.");
            }
            "remove-group-avatar" => {
                self.call("DELETE", &format!("api/conversations/{cid}/avatar"), json!({}))?;
                self.pictures.clear();
                return self.reload_parent("info");
            }
            "add-member" => {
                let who = self.form().value("person");
                let uid = self.find_user(&who)?;
                self.call("POST", &format!("api/conversations/{cid}/members"), json!({ "user_ids": [uid] }))?;
                return self.reload_parent("info");
            }
            "remove-member" => {
                self.call("DELETE", &format!("api/conversations/{cid}/members/{number}"), json!({}))?;
                return self.reload_parent("info");
            }
            "role" => {
                // «role:<person>-<rolle>»
                let (uid, role) = arg.split_once('-').ok_or("Ungültig.")?;
                self.call("PATCH", &format!("api/conversations/{cid}/members/{uid}"), json!({ "role": role }))?;
                return self.reload_parent("info");
            }
            "direct" => {
                let v = self.call("POST", "api/conversations/direct", json!({ "user_id": number }))?;
                let id = v["conversation"]["id"].as_i64().ok_or("Unerwartete Antwort.")?;
                self.close_page();
                return self.open_chat(id);
            }
            "save-ai" => {
                let level = self.form().value("ai_context");
                self.call("PUT", &format!("api/conversations/{cid}/ai-context"), json!({ "level": level }))?;
                self.reload_parent("info")?;
                return self.note("Gespeichert.");
            }
            "leave" => {
                self.call("POST", &format!("api/conversations/{cid}/leave"), json!({}))?;
                self.close_page();
                self.leave_chat();
                return self.refresh(false);
            }
            "safety" => {
                let numbers = self.client()?.safety_numbers(cid);
                let mut p = Page::new("Sicherheitsnummern");
                p.text("Vergleiche die Nummern persönlich oder telefonisch. Stimmen sie überein, liest niemand mit.");
                match numbers {
                    Ok(numbers) => {
                        for (who, number) in numbers {
                            p.heading(who);
                            p.blocks.push(Block { kind: Kind::Code, label: number, ..Block::default() });
                        }
                    }
                    Err(e) => p.text(e),
                }
                p.text("Wurde eine geänderte Nummer gemeldet und du hast sie geprüft, kannst du sie hier annehmen.");
                p.button("Neue Schlüssel akzeptieren", "n:trust", true);
                self.show_page(here, p);
            }
            "trust" => {
                self.client()?.trust_again();
                self.reload_parent("safety")?;
                return self.note("Die aktuellen Nummern werden ab jetzt erwartet.");
            }
            "files" => {
                let v = self.get(&format!("api/conversations/{cid}"))?;
                let mut p = Page::new("Dateien und Links");
                p.heading("Dateien");
                for f in list(&v["conversation"]["files"]) {
                    if f["e2ee"] == true {
                        continue;
                    }
                    p.link(format!("{} ({})", s(&f["name"]), local_time(&s(&f["created_at"]))), format!("n:file:{}", f["id"]));
                }
                p.text("Verschlüsselte Dateien findest du bei der jeweiligen Nachricht.");
                p.heading("Links");
                for l in list(&v["conversation"]["links"]) {
                    p.link(s(&l["url"]), format!("go:{}", s(&l["url"])));
                }
                self.show_page(here, p);
            }
            "file" => return self.open_server(&format!("files/{number}?download=1")),
            "search" => {
                let mut p = Page::new("Suche");
                p.input(Kind::Field, "q", "Suchbegriff", "");
                select(&mut p, "type", "Suchen in", "all", &[("all", "Allem"), ("messages", "Nachrichten"), ("files", "Dateien"), ("users", "Personen"), ("conversations", "Chats")]);
                if cid != 0 {
                    check(&mut p, "here", "Nur in diesem Chat", arg == "chat");
                }
                p.input(Kind::Field, "from_user", "Von Person (optional)", "");
                p.input(Kind::Field, "from", "Ab Datum TT.MM.JJJJ (optional)", "");
                p.input(Kind::Field, "to", "Bis Datum TT.MM.JJJJ (optional)", "");
                p.button("Suchen", "n:run-search", false);
                p.text("Verschlüsselte Nachrichten kann der Server nicht durchsuchen.");
                self.show_page(here, p);
            }
            "run-search" => {
                let f = self.form();
                let mut path = format!("api/search?q={}&type={}", query(&f.value("q")), f.value("type"));
                if f.checked("here") {
                    path.push_str(&format!("&conversation_id={cid}"));
                }
                if !f.value("from_user").trim().is_empty() {
                    path.push_str(&format!("&from_user={}", self.find_user(&f.value("from_user"))?));
                }
                for key in ["from", "to"] {
                    if !f.value(key).trim().is_empty() {
                        path.push_str(&format!("&{key}={}", parse_date(&f.value(key))?));
                    }
                }
                let v = self.get(&path)?;
                let mut p = Page::new("Treffer");
                for u in list(&v["users"]) {
                    p.link(format!("Person: {}", s(&u["display_name"])), format!("n:direct:{}", u["id"]));
                }
                for c in list(&v["conversations"]) {
                    p.link(format!("Chat: {}", s(&c["name"])), format!("n:chat:{}", c["id"]));
                }
                for m in list(&v["messages"]) {
                    let conv = m["conversation_id"].as_i64().unwrap_or(0);
                    let mid = m["id"].as_i64().or(m["message_id"].as_i64()).unwrap_or(0);
                    p.heading(format!("{} in {} · {}", s(&m["sender_name"]), s(&m["conversation_name"]), local_time(&s(&m["created_at"]))));
                    p.text(s(&m["snippet"]).replace(['\u{2}', '\u{3}'], ""));
                    p.link("Zur Nachricht", format!("n:goto:{conv}-{mid}"));
                }
                for x in list(&v["files"]) {
                    p.link(format!("Datei: {} von {}", s(&x["name"]), s(&x["sender_name"])), format!("n:file:{}", x["id"]));
                }
                if p.blocks.is_empty() {
                    p.text("Keine Treffer.");
                }
                self.show_page(here, p);
            }
            _ => return self.message_page(name, number, here),
        }
        Ok(())
    }

    /// Nach einer Aktion die Ursprungsseite neu aufbauen, ohne den Verlauf zu verlängern.
    fn reload_parent(&mut self, id: &str) -> Done {
        let parent = Source::Native(id.to_string());
        while self.history.last() == Some(&parent) {
            self.history.pop();
        }
        self.page = None;
        self.native(id)
    }

    fn picked(&self) -> Vec<i64> {
        self.form().blocks.iter().filter(|b| b.checked).filter_map(|b| b.name.strip_prefix('u').and_then(|n| n.parse().ok())).collect()
    }

    fn info_page(&mut self, here: Source) -> Done {
        let cid = self.open;
        let v = self.get(&format!("api/conversations/{cid}"))?;
        let c = &v["conversation"];
        let me = self.client()?.my_id();
        let group = c["type"] == "group";
        let mine = s(&c["my_role"]);
        let manage = group && (mine == "admin" || mine == "moderator");
        let mut p = Page::new(if group { "Gruppeninfo" } else { "Kontakt" });
        if manage {
            p.input(Kind::Field, "name", "Gruppenname", &s(&c["name"]));
            p.input(Kind::Area, "description", "Beschreibung", &s(&c["description"]));
            p.input(Kind::File, "avatar", "Neues Gruppenbild", "");
            p.button("Gruppe speichern", "n:save-group", false);
            p.button("Gruppenbild entfernen", "n:remove-group-avatar", true);
        } else {
            p.text(s(&c["description"]));
        }
        p.heading("Mitglieder");
        for m in list(&c["members"]) {
            let role = s(&m["member_role"]);
            let label = match role.as_str() {
                "admin" => " · Verwaltung",
                "moderator" => " · Moderation",
                _ => "",
            };
            let presence = match s(&m["presence"]).as_str() {
                "online" => "online".to_string(),
                "away" => "abwesend".to_string(),
                _ => match s(&m["last_seen_at"]) {
                    t if t.is_empty() => "offline".to_string(),
                    t => format!("zuletzt online {}", local_time(&t)),
                },
            };
            let uid = m["id"].as_i64().unwrap_or(0);
            p.text(format!("{} (@{}){label} · {presence} {}", s(&m["display_name"]), s(&m["username"]), s(&m["status_message"])));
            if uid != me && m["bot"] != true {
                if group {
                    p.link(format!("Nachricht an {}", s(&m["display_name"])), format!("n:direct:{uid}"));
                }
                if group && mine == "admin" {
                    for (value, label) in [("admin", "Zur Verwaltung machen"), ("moderator", "Zur Moderation machen"), ("member", "Zum Mitglied machen")] {
                        if value != role {
                            p.link(format!("{label}: {}", s(&m["display_name"])), format!("n:role:{uid}-{value}"));
                        }
                    }
                }
                if manage {
                    p.button(format!("{} entfernen", s(&m["display_name"])), format!("n:remove-member:{uid}"), true);
                }
            }
        }
        if manage {
            p.input(Kind::Field, "person", "Person hinzufügen (Benutzername oder E-Mail)", "");
            p.button("Hinzufügen", "n:add-member", false);
        }
        if c["has_ai"] == true {
            p.heading("KI-Assistent");
            p.text("Inhalte für den Assistenten sind nicht Ende-zu-Ende-verschlüsselt.");
            select(&mut p, "ai_context", "Was der Assistent sehen darf", &s(&c["ai_context"]), &[("none", "Nur die Frage"), ("recent", "Letzte Nachrichten"), ("full", "Grösserer Verlauf")]);
            p.button("Speichern", "n:save-ai", false);
        }
        p.heading("Mehr");
        p.link("Angeheftete Nachrichten", "n:pins");
        p.link("Dateien und Links", "n:files");
        p.link("Sicherheitsnummern", "n:safety");
        if group {
            p.button("Gruppe verlassen", "n:leave", true);
        }
        self.show_page(here, p);
        Ok(())
    }

    /// Anwendungsweite Einstellungen des Kontos übernehmen (Farben, Eingabetaste).
    pub fn apply_settings(&mut self, settings: &Value) {
        let theme = s(&settings["theme"]);
        let accent = s(&settings["accent_color"]);
        self.enter_sends = settings["enter_sends"] != false;
        self.sound = settings["notify_sound"] != false;
        let enter = self.enter_sends;
        ui(&self.win, move |w| {
            let dark = match theme.as_str() {
                "dark" => true,
                "light" => false,
                _ => crate::platform::system_dark(),
            };
            w.set_dark(dark);
            w.set_enter_sends(enter);
            let hex = accent.strip_prefix('#').filter(|h| h.len() == 6).and_then(|h| u32::from_str_radix(h, 16).ok()).unwrap_or(0x2f6fed);
            use slint::ComponentHandle;
            w.global::<crate::C>().set_accent(slint::Color::from_rgb_u8((hex >> 16) as u8, (hex >> 8) as u8, hex as u8));
        });
    }

    /// Seite vor der Anmeldung (Passwort vergessen, Registrieren, Datenschutz).
    pub fn public_page(&mut self, server: &str, path: &str) -> Done {
        let mut c: Client = Self::new_client(server)?;
        match c.open_page(path)? {
            Fetched::Page(page) => {
                let _ = vylaris_common::save_server(&c.base);
                self.client = Some(c);
                self.history.clear();
                self.page = None;
                self.show_page(Source::Server(path.to_string()), page);
                Ok(())
            }
            Fetched::File(name, data) => save_file(&name, &data),
        }
    }
}

pub fn save_file(name: &str, data: &[u8]) -> Done {
    // Nur speichern, nie automatisch öffnen.
    let file = name.rsplit(['/', '\\']).next().unwrap_or("Datei").to_string();
    if let Some(target) = rfd::FileDialog::new().set_file_name(file).save_file() {
        std::fs::write(target, data).map_err(|e| format!("Speichern fehlgeschlagen ({e})."))?;
    }
    Ok(())
}

pub fn read_file(path: &str, max_mb: u64) -> Result<(String, Vec<u8>), String> {
    let path = std::path::Path::new(path);
    let size = std::fs::metadata(path).map_err(|e| e.to_string())?.len();
    if size > max_mb * 1024 * 1024 {
        return Err("Die Datei ist zu gross.".into());
    }
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "Datei".into());
    Ok((name, std::fs::read(path).map_err(|e| format!("Die Datei ist nicht lesbar ({e})."))?))
}

/// Nur Web- und Mailadressen an das System übergeben.
pub fn open_external(url: &str) {
    if ["https://", "http://", "mailto:"].iter().any(|p| url.starts_with(p)) {
        let _ = open::that_detached(url);
    }
}
