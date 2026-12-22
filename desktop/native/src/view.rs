//! Umwandlung der Daten in Anzeigezeilen.
use serde_json::Value;
use slint::{ModelRc, VecModel};
use vylaris_core::client::{Conversation, Message};

use crate::{Action, AppWindow, Conv, Item, Msg};

/// Reaktionen des Servers, als Wörter dargestellt.
pub const REACTIONS: [(&str, &str); 6] = [("👍", "Gefällt"), ("👎", "Gefällt nicht"), ("❤️", "Herz"), ("✅", "Erledigt"), ("👀", "Gesehen"), ("🎉", "Gefeiert")];

pub fn model<T: Clone + 'static>(v: Vec<T>) -> ModelRc<T> {
    ModelRc::new(VecModel::from(v))
}

pub fn action(id: impl Into<String>, label: impl Into<String>) -> Action {
    Action { id: id.into().into(), label: label.into().into() }
}

pub fn item(id: impl Into<String>, label: impl Into<String>, sub: impl Into<String>) -> Item {
    Item { id: id.into().into(), label: label.into().into(), sub: sub.into().into() }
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

pub fn conversations(list: &[Conversation]) -> Vec<Conv> {
    list.iter()
        .filter(|c| !c.archived)
        .map(|c| Conv {
            id: c.id as i32,
            initial: c.name.chars().next().map(|x| x.to_uppercase().to_string()).unwrap_or_default().into(),
            name: c.name.clone().into(),
            preview: c.preview.clone().into(),
            unread: c.unread as i32,
        })
        .collect()
}

fn text(v: &Value) -> &str {
    v.as_str().unwrap_or("")
}

fn extra(m: &Message) -> String {
    let d = &m.data;
    let mut lines: Vec<String> = m.attachments.iter().map(|a| format!("Datei: {}", a.name)).collect();
    let poll = &d["poll"];
    if poll.is_object() {
        lines.push(format!("Umfrage{}", if poll["closed"] == true { " (beendet)" } else { "" }));
        for o in poll["options"].as_array().into_iter().flatten() {
            lines.push(format!("{} {}: {}", if o["mine"] == true { "[x]" } else { "[ ]" }, text(&o["label"]), o["votes"]));
        }
    }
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

pub fn messages(list: &[Message]) -> Vec<Msg> {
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
            Msg {
                id: m.id as i32,
                sender: m.sender.clone().into(),
                text: m.text.clone().into(),
                time: time.into(),
                own: m.own,
                system: m.system,
                encrypted: m.encrypted,
                quote: quote.unwrap_or_default().into(),
                extra: if m.deleted { String::new() } else { extra(m) }.into(),
            }
        })
        .collect()
}

pub fn clear_fields(w: &AppWindow) {
    w.set_field1("".into());
    w.set_field2("".into());
    w.set_field3("".into());
}
