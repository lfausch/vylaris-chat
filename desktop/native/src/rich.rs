//! Formatierung wie in der Webversion (**fett**, _kursiv_, ~~durchgestrichen~~, `Code`, Links, @Erwähnungen).
use slint::StyledText;

/// Alle Sonderzeichen entschärfen: der Nachrichtentext darf nie selbst Markdown einschleusen.
fn escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        if c.is_ascii_punctuation() {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

fn word(c: Option<char>) -> bool {
    c.is_some_and(|c| c.is_alphanumeric() || c == '_' || c == '*')
}

/// Ein Abschnitt zwischen zwei Markierungen, falls er auf derselben Zeile geschlossen wird.
fn between<'a>(rest: &'a str, mark: &str) -> Option<&'a str> {
    let inner = rest.strip_prefix(mark)?;
    let end = inner.find(mark)?;
    let body = &inner[..end];
    (!body.is_empty() && !body.contains('\n') && body.trim() == body).then_some(body)
}

/// Eine Zeile in Markdown übersetzen; `marked` meldet, ob es etwas zu formatieren gab.
fn line(text: &str, marked: &mut bool, depth: u8) -> String {
    let mut out = String::new();
    let mut i = 0;
    let mut prev: Option<char> = None;
    while i < text.len() {
        let rest = &text[i..];
        let c = rest.chars().next().unwrap();
        let styled = if let Some(code) = between(rest, "`") {
            Some((code.len() + 2, format!("`{code}`")))
        } else if rest.starts_with("https://") || rest.starts_with("http://") {
            let end = rest.find(|c: char| c.is_whitespace() || "<>\"'".contains(c)).unwrap_or(rest.len());
            let url = rest[..end].trim_end_matches(['.', ',', ';', ':', '!', '?', ')', ']', '}']);
            let target = url.replace('(', "%28").replace(')', "%29").replace('\\', "%5C");
            Some((url.len(), format!("[{}]({target})", escape(url))))
        } else if c == '@' && !word(prev) {
            let end = rest[1..].find(|c: char| !(c.is_ascii_alphanumeric() || "._-".contains(c))).map(|n| n + 1).unwrap_or(rest.len());
            let name = rest[..end].trim_end_matches('.');
            (name.len() > 2).then(|| (name.len(), format!("**{}**", escape(name))))
        } else if depth < 2 {
            if let Some(b) = between(rest, "**") {
                Some((b.len() + 4, format!("**{}**", line(b, marked, depth + 1))))
            } else if let Some(b) = between(rest, "~~") {
                Some((b.len() + 4, format!("~~{}~~", line(b, marked, depth + 1))))
            } else if let Some(b) = between(rest, "_").filter(|b| !word(prev) && !word(rest[b.len() + 2..].chars().next())) {
                Some((b.len() + 2, format!("*{}*", line(b, marked, depth + 1))))
            } else {
                None
            }
        } else {
            None
        };
        match styled {
            Some((len, md)) => {
                *marked = true;
                out.push_str(&md);
                i += len;
                prev = text[..i].chars().last();
            }
            None => {
                out.push_str(&escape(&c.to_string()));
                i += c.len_utf8();
                prev = Some(c);
            }
        }
    }
    out
}

pub fn styled(text: &str) -> StyledText {
    let mut marked = false;
    let mut code = false;
    let mut paragraphs = Vec::new();
    for raw in text.split('\n') {
        if raw.trim() == "```" {
            code = !code;
            marked = true;
        } else if code {
            paragraphs.push(if raw.trim().is_empty() || raw.contains('`') { escape(raw) } else { format!("`{raw}`") });
        } else {
            paragraphs.push(line(raw, &mut marked, 0));
        }
    }
    if !marked {
        return StyledText::from_plain_text(text);
    }
    let markdown = paragraphs.iter().map(|p| if p.trim().is_empty() { "\u{a0}".to_string() } else { p.clone() }).collect::<Vec<_>>().join("\n\n");
    StyledText::from_markdown(&markdown).unwrap_or_else(|_| StyledText::from_plain_text(text))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn markdown_wird_entschaerft_und_formatiert() {
        let mut marked = false;
        assert_eq!(line("# [x](y) <b>", &mut marked, 0), r"\# \[x\]\(y\) \<b\>");
        assert!(!marked);
        assert_eq!(line("**a** snake_case_name", &mut marked, 0), r"**a** snake\_case\_name");
        for text in ["**fett** _schräg_ ~~weg~~ `x < y`", "Siehe https://example.org/a_(b). Danke @anna", "```\nlet a = 1;\n```\n\n# kein Titel"] {
            let mut marked = false;
            let md = text.split('\n').filter(|l| l.trim() != "```" && !l.is_empty()).map(|l| line(l, &mut marked, 0)).collect::<Vec<_>>().join("\n\n");
            assert!(StyledText::from_markdown(&md).is_ok(), "{md}");
        }
    }
}
