//! Umwandlung der Daten in Anzeigezeilen.
use serde_json::Value;
use slint::{ModelRc, VecModel};
use vylaris_core::client::{Conversation, Message};

use crate::{Action, Conv, Item, Msg, PollOption};

/// Reaktionen des Servers, als Wörter dargestellt.
pub const REACTIONS: [(&str, &str); 6] = [("👍", "Gefällt"), ("👎", "Gefällt nicht"), ("❤️", "Herz"), ("✅", "Erledigt"), ("👀", "Gesehen"), ("🎉", "Gefeiert")];

pub fn model<T: Clone + 'static>(v: Vec<T>) -> ModelRc<T> {
    ModelRc::new(VecModel::from(v))
}

pub fn action(id: impl Into<String>, label: impl Into<String>) -> Action {
    Action { id: id.into().into(), label: label.into().into() }
}

pub fn item(id: impl Into<String>, label: impl Into<String>, sub: impl Into<String>) -> Item {
    let id: String = id.into();
    let glyph = menu_glyph(&id);
    Item { id: id.into(), label: label.into().into(), sub: sub.into().into(), glyph: glyph.into() }
}

/// Symbol eines Menüeintrags anhand seiner Kennung; Listen ohne feste Aktion bleiben ohne.
pub fn menu_glyph(id: &str) -> &'static str {
    let key = match id.split_once(':') {
        Some(("n", rest)) => return menu_glyph_exact(&format!("n:{}", rest.split(':').next().unwrap_or(""))),
        Some((verb, _)) => verb,
        None => id,
    };
    menu_glyph_exact(key)
}

fn menu_glyph_exact(key: &str) -> &'static str {
    match key {
        "n:newchat" => "\u{eabf}",
        "n:search" => "\u{ebf7}",
        "n:notifications" => "\u{e9d2}",
        "n:bookmarks" => "\u{e9e7}",
        "n:reminders" => "\u{e9a1}",
        "n:archived" => "\u{e9b0}",
        "n:settings" => "\u{ea6e}",
        "admin" => "\u{ec08}",
        "web" => "\u{eb3e}",
        "logout" => "\u{eb4f}",
        "n:info" => "\u{eb21}",
        "n:pins" => "\u{ebbb}",
        "n:files" => "\u{ead5}",
        "poll" => "\u{ebc5}",
        "event" => "\u{ea15}",
        "meeting" => "\u{ec6e}",
        "unmute" => "\u{ec74}",
        "mute" => "\u{ec76}",
        "markunread" => "\u{eac1}",
        "pinchat" => "\u{ebbb}",
        "archive" => "\u{e9b1}",
        "remind" => "\u{ec46}",
        _ => "",
    }
}

/// Avatarfarben und Streuwert wie in der Webversion (util.js), damit dieselbe Person gleich aussieht.
pub fn avatar_tint(name: &str) -> (u8, u8, u8) {
    const COLORS: [(u8, u8, u8); 10] = [(190, 18, 60), (194, 65, 12), (180, 83, 9), (4, 120, 87), (15, 118, 110), (3, 105, 161), (67, 56, 202), (109, 40, 217), (162, 28, 175), (190, 24, 93)];
    let hash = name.encode_utf16().fold(0u32, |x, c| x.wrapping_mul(31).wrapping_add(u32::from(c)));
    COLORS[hash as usize % COLORS.len()]
}

pub fn initials(name: &str) -> String {
    let parts: Vec<&str> = name.split_whitespace().collect();
    let first = parts.first().and_then(|p| p.chars().next()).unwrap_or('?');
    let last = if parts.len() > 1 { parts.last().and_then(|p| p.chars().next()) } else { None };
    std::iter::once(first).chain(last).flat_map(char::to_uppercase).collect()
}

pub fn local_time(iso: &str) -> String {
    let parsed = chrono::DateTime::parse_from_rfc3339(iso)
        .map(|d| d.with_timezone(&chrono::Local))
        .or_else(|_| chrono::NaiveDateTime::parse_from_str(iso, "%Y-%m-%d %H:%M:%S").map(|d| d.and_utc().with_timezone(&chrono::Local)));
    match parsed {
        Ok(d) if d.date_naive() == chrono::Local::now().date_naive() => d.format("%H:%M").to_string(),
        Ok(d) => d.format("%d.%m. %H:%M").to_string(),
        Err(_) => String::new(),
    }
}

/// Zeilendaten ohne Bilder und Formatierung: beides ist an den Oberflächen-Thread gebunden.
pub struct ConvData {
    id: i32,
    initial: String,
    name: String,
    preview: String,
    unread: i32,
    presence: i32,
    kind: i32,
    tint: (u8, u8, u8),
}

impl ConvData {
    pub fn row(self) -> Conv {
        Conv { id: self.id, initial: self.initial.into(), name: self.name.into(), preview: self.preview.into(), unread: self.unread, presence: self.presence, kind: self.kind, tint: { let (r, g, b) = self.tint; slint::Color::from_rgb_u8(r, g, b) }, ..Conv::default() }
    }
}

pub struct MsgData {
    id: i32,
    sender: String,
    text: String,
    time: String,
    own: bool,
    system: bool,
    encrypted: bool,
    quote: String,
    extra: String,
    voice: String,
    poll: Vec<(i32, String, i32, i32, bool)>,
    poll_info: String,
    poll_closed: bool,
    poll_multiple: bool,
}

impl MsgData {
    pub fn row(self) -> Msg {
        Msg {
            id: self.id,
            sender: self.sender.into(),
            rich: crate::rich::styled(&self.text),
            text: self.text.into(),
            time: self.time.into(),
            own: self.own,
            system: self.system,
            encrypted: self.encrypted,
            quote: self.quote.into(),
            extra: self.extra.into(),
            voice: self.voice.into(),
            poll: model(self.poll.into_iter().map(|(id, label, votes, percent, mine)| PollOption { id, label: label.into(), votes, percent, mine }).collect()),
            poll_info: self.poll_info.into(),
            poll_closed: self.poll_closed,
            poll_multiple: self.poll_multiple,
            ..Msg::default()
        }
    }
}

pub fn conversations(list: &[Conversation]) -> Vec<ConvData> {
    list.iter()
        .filter(|c| !c.archived)
        .map(|c| ConvData {
            id: c.id as i32,
            initial: initials(&c.name),
            kind: match c.kind.as_str() {
                "group" => 1,
                "notes" => 2,
                _ => 0,
            },
            tint: avatar_tint(&c.name),
            name: c.name.clone(),
            preview: c.preview.clone(),
            unread: c.unread as i32,
            presence: match c.presence.as_str() {
                "online" => 1,
                "away" => 2,
                _ => 0,
            },
        })
        .collect()
}

/// Erster Web-Link im Text (für die Vorschau).
pub fn first_link(text: &str) -> Option<String> {
    let start = text.find("https://").or_else(|| text.find("http://"))?;
    let rest = &text[start..];
    let end = rest.find(|c: char| c.is_whitespace() || "<>\"'`".contains(c)).unwrap_or(rest.len());
    Some(rest[..end].trim_end_matches(['.', ',', ';', ':', '!', '?', ')', ']', '}']).to_string())
}

fn text(v: &Value) -> &str {
    v.as_str().unwrap_or("")
}

fn extra(m: &Message) -> String {
    let d = &m.data;
    let mut lines: Vec<String> = m.attachments.iter().filter(|a| !a.voice).map(|a| format!("Datei: {}", a.name)).collect();
    let ev = &d["event"];
    if ev.is_object() {
        let when = if ev["all_day"] == true { text(&ev["start_date"]).to_string() } else { local_time(text(&ev["starts_at"])) };
        lines.push(format!("Termin{}: {when} {}", if ev["cancelled"] == true { " (abgesagt)" } else { "" }, text(&ev["location"])));
        lines.push(format!("Zusagen: {}, vielleicht: {}, Absagen: {}", ev["counts"]["yes"].as_i64().unwrap_or(0), ev["counts"]["maybe"].as_i64().unwrap_or(0), ev["counts"]["no"].as_i64().unwrap_or(0)));
    }
    if d["meeting"].is_object() {
        lines.push("Videomeeting (nicht Ende-zu-Ende-verschlüsselt)".into());
    }
    let reactions: Vec<String> = d["reactions"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|r| {
            let word = REACTIONS.iter().find(|(e, _)| *e == text(&r["emoji"])).map(|x| x.1).unwrap_or("Reaktion");
            format!("{word} {}", r["count"])
        })
        .collect();
    if !reactions.is_empty() {
        lines.push(reactions.join("  "));
    }
    if let Some(n) = d["thread"]["count"].as_i64().filter(|n| *n > 0) {
        lines.push(format!("{n} Antworten im Thread"));
    }
    if d["pinned"] == true {
        lines.push("Angeheftet".into());
    }
    lines.join("\n")
}

/// Antworten einer Umfrage mit Anteil an allen Abstimmenden.
fn poll_options(poll: &Value) -> Vec<(i32, String, i32, i32, bool)> {
    let total = poll["total_voters"].as_i64().unwrap_or(0);
    poll["options"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|o| {
            let votes = o["votes"].as_i64().unwrap_or(0);
            let percent = if total > 0 { (votes * 100 + total / 2) / total } else { 0 };
            (o["id"].as_i64().unwrap_or(0) as i32, text(&o["label"]).to_string(), votes as i32, percent as i32, o["mine"] == true)
        })
        .collect()
}

pub fn messages(list: &[Message]) -> Vec<MsgData> {
    list.iter()
        .map(|m| {
            let reply = &m.data["reply_to"];
            let quote = reply["id"].as_i64().map(|id| {
                let body = list.iter().find(|x| x.id == id).map(|x| x.text.as_str()).unwrap_or(text(&reply["text"]));
                format!("Antwort auf {}: {}", text(&reply["sender_name"]), body.split_whitespace().collect::<Vec<_>>().join(" "))
            });
            let mut time = local_time(&m.time);
            if m.edited {
                time.push_str(" (bearbeitet)");
            }
            let voice = m
                .attachments
                .iter()
                .find(|a| a.voice && !m.deleted)
                .map(|a| format!("Sprachnachricht abspielen ({}:{:02})", a.duration_ms / 60000, a.duration_ms / 1000 % 60))
                .unwrap_or_default();
            let poll = if m.deleted { &Value::Null } else { &m.data["poll"] };
            let total = poll["total_voters"].as_i64().unwrap_or(0);
            MsgData {
                poll: poll_options(poll),
                poll_info: if poll.is_object() { format!("{total} {} abgestimmt", if total == 1 { "Person hat" } else { "Personen haben" }) } else { String::new() },
                poll_closed: poll["closed"] == true,
                poll_multiple: poll["multiple"] == true,
                id: m.id as i32,
                sender: m.sender.clone(),
                text: m.text.clone(),
                time,
                voice,
                own: m.own,
                system: m.system,
                encrypted: m.encrypted,
                quote: quote.unwrap_or_default(),
                extra: if m.deleted { String::new() } else { extra(m) },
            }
        })
        .collect()
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn umfrage_avatar_und_menue() {
        let poll = serde_json::json!({ "total_voters": 3, "options": [{ "id": 1, "label": "Montag", "votes": 2, "mine": true }, { "id": 2, "label": "Dienstag", "votes": 1 }] });
        assert_eq!(poll_options(&poll), vec![(1, "Montag".into(), 2, 67, true), (2, "Dienstag".into(), 1, 33, false)]);
        assert_eq!(initials("Anna Maria Muster"), "AM");
        assert_eq!(avatar_tint("David Huber"), avatar_tint("David Huber"));
        assert!(!menu_glyph("n:search:chat").is_empty() && !menu_glyph("mute:60").is_empty());
        assert!(menu_glyph("none").is_empty());
    }
}
