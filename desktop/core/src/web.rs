//! Serverseiten (Administration, 2FA-Einrichtung, Registrierung usw.) in native Bausteine übersetzen.
//! Die Oberfläche folgt damit automatisch neuen Feldern und Seiten des Servers; es wird kein Skript ausgeführt.
use std::collections::HashMap;

use scraper::{ElementRef, Html, Node, Selector};

#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub enum Kind {
    Heading,
    #[default]
    Text,
    Code,
    Link,
    Button,
    Field,
    Check,
    Select,
    Area,
    File,
    Qr,
}

#[derive(Clone, Debug, Default)]
pub struct Block {
    pub kind: Kind,
    pub label: String,
    pub value: String,
    pub checked: bool,
    pub secret: bool,
    pub danger: bool,
    /// (Wert, Beschriftung)
    pub options: Vec<(String, String)>,
    /// Link: «go:<pfad>»; Schaltfläche: «submit»; eigene Seiten der App verwenden eigene Kennungen.
    pub action: String,
    pub name: String,
    pub form: Option<usize>,
}

#[derive(Clone, Debug, Default)]
pub struct Form {
    pub action: String,
    pub post: bool,
    pub multipart: bool,
    pub hidden: Vec<(String, String)>,
    id: String,
}

#[derive(Clone, Debug, Default)]
pub struct Page {
    pub title: String,
    pub blocks: Vec<Block>,
    pub forms: Vec<Form>,
}

impl Page {
    pub fn new(title: &str) -> Self {
        Self { title: title.into(), ..Self::default() }
    }
    pub fn heading(&mut self, t: impl Into<String>) {
        self.blocks.push(Block { kind: Kind::Heading, label: t.into(), ..Block::default() });
    }
    pub fn text(&mut self, t: impl Into<String>) {
        let t = t.into();
        if !t.is_empty() {
            self.blocks.push(Block { kind: Kind::Text, label: t, ..Block::default() });
        }
    }
    pub fn link(&mut self, label: impl Into<String>, action: impl Into<String>) {
        self.blocks.push(Block { kind: Kind::Link, label: label.into(), action: action.into(), ..Block::default() });
    }
    pub fn button(&mut self, label: impl Into<String>, action: impl Into<String>, danger: bool) {
        self.blocks.push(Block { kind: Kind::Button, label: label.into(), action: action.into(), danger, ..Block::default() });
    }
    pub fn input(&mut self, kind: Kind, name: &str, label: &str, value: &str) -> &mut Block {
        self.blocks.push(Block { kind, name: name.into(), label: label.into(), value: value.into(), ..Block::default() });
        self.blocks.last_mut().unwrap()
    }
    /// Aktueller Wert eines Feldes einer selbst gebauten Seite.
    pub fn value(&self, name: &str) -> String {
        self.blocks.iter().find(|b| b.name == name).map(|b| b.value.clone()).unwrap_or_default()
    }
    pub fn checked(&self, name: &str) -> bool {
        self.blocks.iter().any(|b| b.name == name && b.checked)
    }

    /// Formulardaten beim Klick auf die Schaltfläche `button`: (Ziel, POST, multipart, Felder, Dateien).
    pub fn submission(&self, button: usize) -> Option<Submission> {
        let pressed = self.blocks.get(button)?;
        let form_index = pressed.form?;
        let form = &self.forms[form_index];
        let mut fields = form.hidden.clone();
        let mut files = Vec::new();
        for b in self.blocks.iter().filter(|b| b.form == Some(form_index) && !b.name.is_empty()) {
            match b.kind {
                Kind::Field | Kind::Area => fields.push((b.name.clone(), b.value.clone())),
                Kind::Check if b.checked => fields.push((b.name.clone(), b.value.clone())),
                Kind::Select => fields.push((b.name.clone(), b.value.clone())),
                Kind::File if !b.value.is_empty() => files.push((b.name.clone(), b.value.clone())),
                _ => {}
            }
        }
        if !pressed.name.is_empty() {
            fields.push((pressed.name.clone(), pressed.value.clone()));
        }
        Some(Submission { action: form.action.clone(), post: form.post, multipart: form.multipart, fields, files })
    }
}

#[derive(Debug)]
pub struct Submission {
    pub action: String,
    pub post: bool,
    pub multipart: bool,
    pub fields: Vec<(String, String)>,
    /// (Feldname, lokaler Dateipfad)
    pub files: Vec<(String, String)>,
}

fn sel(s: &str) -> Selector {
    Selector::parse(s).expect("Selektor")
}

fn squash(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn skipped(e: ElementRef) -> bool {
    let v = e.value();
    matches!(v.name(), "script" | "style" | "svg" | "template" | "noscript" | "head" | "option")
        || v.attr("aria-hidden") == Some("true")
        // Elemente, die der Server für die App ausblendet (z. B. Hinweisbanner).
        || v.attr("data-app") == Some("skip")
        || v.has_class("sr-only", scraper::CaseSensitivity::CaseSensitive)
}

/// Sichtbarer Text ohne Bedienelemente.
fn text_of(e: ElementRef) -> String {
    fn walk(e: ElementRef, out: &mut String) {
        for child in e.children() {
            match child.value() {
                Node::Text(t) => out.push_str(t),
                Node::Element(_) => {
                    let c = ElementRef::wrap(child).unwrap();
                    if !skipped(c) && !matches!(c.value().name(), "select" | "textarea" | "input" | "button" | "form") {
                        out.push(' ');
                        walk(c, out);
                        out.push(' ');
                    }
                }
                _ => {}
            }
        }
    }
    let mut out = String::new();
    walk(e, &mut out);
    squash(&out).replace(" .", ".").replace(" ,", ",")
}

fn interactive(e: ElementRef) -> bool {
    e.select(&sel("form,input,select,textarea,button,a,h1,h2,h3,h4,summary,legend,p,li,tr,ul,ol,table,section,label,canvas")).next().is_some()
}

struct Parser {
    page: Page,
    labels: HashMap<String, String>,
    form: Option<usize>,
}

impl Parser {
    fn field_label(&self, e: ElementRef) -> String {
        let v = e.value();
        if let Some(l) = v.attr("id").and_then(|id| self.labels.get(id)) {
            return l.clone();
        }
        let mut parent = e.parent();
        for _ in 0..3 {
            let Some(p) = parent.and_then(ElementRef::wrap) else { break };
            if p.value().name() == "label" {
                return text_of(p);
            }
            if let Some(span) = p.select(&sel("span.label, label.label")).next() {
                return text_of(span);
            }
            parent = p.parent();
        }
        v.attr("aria-label").or(v.attr("placeholder")).or(v.attr("name")).unwrap_or("").to_string()
    }

    fn form_of(&self, e: ElementRef) -> Option<usize> {
        match e.value().attr("form") {
            Some(id) => self.page.forms.iter().position(|f| f.id == id),
            None => self.form,
        }
    }

    fn control(&mut self, e: ElementRef) {
        let v = e.value();
        let form = self.form_of(e);
        let name = v.attr("name").unwrap_or("").to_string();
        let mut b = Block { name: name.clone(), form, ..Block::default() };
        match v.name() {
            "input" => {
                let kind = v.attr("type").unwrap_or("text").to_ascii_lowercase();
                b.value = v.attr("value").unwrap_or("").to_string();
                match kind.as_str() {
                    "hidden" => {
                        if let Some(f) = form {
                            self.page.forms[f].hidden.push((name, b.value));
                        }
                        return;
                    }
                    "submit" => {
                        b.kind = Kind::Button;
                        b.label = b.value.clone();
                        b.action = "submit".into();
                    }
                    "checkbox" | "radio" => {
                        b.kind = Kind::Check;
                        b.checked = v.attr("checked").is_some();
                        if b.value.is_empty() {
                            b.value = "on".into();
                        }
                        // Radiofelder teilen sich den Namen: beim Anhaken werden die anderen gelöst.
                        b.action = if kind == "radio" { "radio".into() } else { String::new() };
                        b.label = self.field_label(e);
                    }
                    "file" => {
                        b.kind = Kind::File;
                        b.label = self.field_label(e);
                        b.value.clear();
                    }
                    "button" | "reset" | "image" => return,
                    other => {
                        b.kind = Kind::Field;
                        b.secret = other == "password";
                        b.label = self.field_label(e);
                        if other == "date" {
                            b.label.push_str(" (JJJJ-MM-TT)");
                        } else if other == "datetime-local" {
                            b.label.push_str(" (JJJJ-MM-TTTHH:MM)");
                        }
                        // Reine Filterfelder ohne Formular haben in der App keine Wirkung.
                        if form.is_none() {
                            return;
                        }
                    }
                }
            }
            "textarea" => {
                b.kind = Kind::Area;
                b.value = e.text().collect();
                b.label = self.field_label(e);
            }
            "select" => {
                b.kind = Kind::Select;
                b.label = self.field_label(e);
                for o in e.select(&sel("option")) {
                    let text = squash(&o.text().collect::<String>());
                    let value = o.value().attr("value").map(str::to_string).unwrap_or_else(|| text.clone());
                    if o.value().attr("selected").is_some() {
                        b.value = value.clone();
                    }
                    b.options.push((value, text));
                }
                if b.value.is_empty() {
                    b.value = b.options.first().map(|o| o.0.clone()).unwrap_or_default();
                }
            }
            "button" => {
                if v.attr("type").is_some_and(|t| t != "submit") || form.is_none() {
                    return;
                }
                b.kind = Kind::Button;
                b.value = v.attr("value").unwrap_or("").to_string();
                b.label = text_of_button(e);
                b.action = "submit".into();
                b.danger = v.attr("class").is_some_and(|c| c.contains("btn-danger") || c.contains("text-red"));
            }
            _ => return,
        }
        self.page.blocks.push(b);
    }

    fn element(&mut self, e: ElementRef) {
        if skipped(e) {
            return;
        }
        let v = e.value();
        match v.name() {
            "h1" | "h2" | "h3" | "h4" | "summary" | "legend" => {
                let t = text_of(e);
                if !t.is_empty() {
                    self.page.heading(t);
                }
            }
            "input" | "select" | "textarea" | "button" => self.control(e),
            "canvas" => {
                if let Some(uri) = v.attr("data-uri") {
                    self.page.blocks.push(Block { kind: Kind::Qr, value: uri.into(), ..Block::default() });
                }
            }
            "code" | "pre" => {
                let t = squash(&e.text().collect::<String>());
                self.page.blocks.push(Block { kind: Kind::Code, label: t, ..Block::default() });
            }
            "a" => {
                let href = v.attr("href").unwrap_or("");
                let mut label = text_of(e);
                if label.is_empty() {
                    label = v.attr("aria-label").or(v.attr("title")).unwrap_or("").to_string();
                }
                if !label.is_empty() && !href.is_empty() && !href.starts_with('#') {
                    self.page.link(label, format!("go:{href}"));
                }
            }
            "label" => {
                // Beschriftungen erscheinen beim Feld selbst.
                for c in e.select(&sel("input,select,textarea")) {
                    self.control(c);
                }
            }
            "form" => {
                let index = self.page.forms.len();
                self.page.forms.push(Form {
                    action: v.attr("action").unwrap_or("").into(),
                    post: v.attr("method").is_some_and(|m| m.eq_ignore_ascii_case("post")),
                    multipart: v.attr("enctype").is_some_and(|m| m.starts_with("multipart")),
                    hidden: Vec::new(),
                    id: v.attr("id").unwrap_or("").into(),
                });
                let outer = self.form.replace(index);
                self.children(e);
                self.form = outer;
            }
            "tr" => {
                let cells: Vec<String> = e.child_elements().filter(|c| !skipped(*c)).map(text_of).filter(|t| !t.is_empty()).collect();
                self.page.text(cells.join("  ·  "));
                for c in e.select(&sel("form,a")) {
                    // Links und Formulare in der Zeile bleiben bedienbar.
                    if c.value().name() == "form" || c.ancestors().filter_map(ElementRef::wrap).all(|a| a.value().name() != "form") {
                        self.element(c);
                    }
                }
            }
            "thead" => {}
            _ if !interactive(e) => {
                let t = text_of(e);
                self.page.text(t);
            }
            "p" | "li" => {
                let has_control = e.select(&sel("form,input,select,textarea,button")).next().is_some();
                if has_control {
                    self.children(e);
                } else {
                    self.page.text(text_of(e));
                    for a in e.select(&sel("a")) {
                        self.element(a);
                    }
                }
            }
            _ => self.children(e),
        }
    }

    fn children(&mut self, e: ElementRef) {
        for child in e.children() {
            match child.value() {
                Node::Text(t) => {
                    let t = squash(t);
                    if t.chars().count() > 1 {
                        self.page.text(t);
                    }
                }
                Node::Element(_) => self.element(ElementRef::wrap(child).unwrap()),
                _ => {}
            }
        }
    }
}

fn text_of_button(e: ElementRef) -> String {
    let t = squash(&e.text().collect::<String>());
    if t.is_empty() {
        e.value().attr("aria-label").or(e.value().attr("title")).unwrap_or("Ausführen").to_string()
    } else {
        t
    }
}

/// Inhalt der Seite (ohne Navigation und Rahmen) in Bausteine übersetzen.
pub fn parse(html: &str) -> Page {
    let doc = Html::parse_document(html);
    let mut labels = HashMap::new();
    for l in doc.select(&sel("label[for]")) {
        labels.insert(l.value().attr("for").unwrap().to_string(), text_of(l));
    }
    let mut parser = Parser { page: Page::default(), labels, form: None };
    parser.page.title = doc.select(&sel("title")).next().map(|t| squash(&t.text().collect::<String>())).unwrap_or_default();
    let root = doc.select(&sel("main")).next().or_else(|| doc.select(&sel("body")).next());
    if let Some(root) = root {
        parser.children(root);
    }
    parser.page
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formular_und_tabelle() {
        let p = parse(r#"<title>T</title><main><h2>Konto</h2><table><tr><td>Anna</td><td><form method="post" action="/x/1"><input type="hidden" name="_csrf" value="c"><button class="btn btn-danger" name="a" value="del">Löschen</button></form></td></tr></table>
            <form method="post" action="/s"><label for="n">Name</label><input id="n" name="name" value="Alt"><label><input type="checkbox" name="ok" value="1" checked> Aktiv</label><select name="m"><option value="a">A</option><option value="b" selected>B</option></select><button type="submit">Speichern</button></form></main>"#);
        let delete = p.blocks.iter().position(|b| b.label == "Löschen").unwrap();
        assert!(p.blocks[delete].danger);
        let s = p.submission(delete).unwrap();
        assert_eq!(s.fields, vec![("_csrf".to_string(), "c".to_string()), ("a".to_string(), "del".to_string())]);
        let save = p.blocks.iter().position(|b| b.label == "Speichern").unwrap();
        let s = p.submission(save).unwrap();
        assert_eq!(s.action, "/s");
        assert_eq!(s.fields.iter().map(|f| f.1.as_str()).collect::<Vec<_>>(), ["Alt", "1", "b"]);
        assert!(p.blocks.iter().any(|b| b.label == "Anna"));
        assert_eq!(p.blocks.iter().find(|b| b.name == "name").unwrap().label, "Name");
    }
}
