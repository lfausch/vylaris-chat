//! Prüfwerkzeug für tests/native_interop.py.
//! cli <server> <email> <passwort> <passphrase> read <id> | send <id> <text> | file <id> <pfad> | get <id> | edit <id> <text> | thread <id> <text> | resume <id>
use vylaris_core::client::{Client, Login};

fn main() -> Result<(), String> {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let mut c = Client::new(&a[0], None)?;
    if matches!(c.login(&a[1], &a[2])?, Login::NeedsCode) {
        return Err("2FA wird vom Prüfwerkzeug nicht unterstützt.".into());
    }
    if a[4] == "page" {
        use vylaris_core::client::Fetched;
        match c.open_page(&a[5])? {
            Fetched::Page(p) => {
                println!("== {} | {} Bausteine, {} Formulare", p.title, p.blocks.len(), p.forms.len());
                for b in p.blocks {
                    println!("{:?}|{}|{}|{}", b.kind, b.label.chars().take(90).collect::<String>(), b.name, b.action.chars().take(60).collect::<String>());
                }
            }
            Fetched::File(n, d) => println!("== Datei {n} ({} Bytes)", d.len()),
        }
        return Ok(());
    }
    let (_, has_keys, unlocked) = c.e2ee_state()?;
    if has_keys && !unlocked {
        c.unlock(&a[3])?;
    }
    let cid: i64 = a[5].parse().map_err(|_| "ID")?;
    let last = |c: &mut Client| c.messages(cid, None).map(|(m, _)| m.into_iter().rev().find(|m| m.own && !m.system));
    match a[4].as_str() {
        "send" => c.send(cid, &a[6], None, None)?,
        "file" => c.send_file(cid, "geheim.txt", &std::fs::read(&a[6]).map_err(|e| e.to_string())?, "Anbei", None)?,
        "get" => {
            let list = c.messages(cid, None)?.0;
            let att = list.iter().rev().flat_map(|m| m.attachments.iter()).next().ok_or("kein Anhang")?.clone();
            println!("{}|{}", att.name, String::from_utf8_lossy(&c.download(cid, &att)?));
        }
        "edit" => {
            let m = last(&mut c)?.ok_or("keine eigene Nachricht")?;
            c.edit(&m, &a[6])?;
        }
        "thread" => {
            let m = last(&mut c)?.ok_or("keine eigene Nachricht")?;
            c.send(cid, &a[6], None, Some(m.id))?;
            for x in c.thread(m.id)? {
                println!("thread|{}", x.text);
            }
        }
        "resume" => {
            let session = c.session();
            let mut d = Client::new(&a[0], None)?;
            d.resume(&session)?;
            println!("resume|{}", d.my_name);
        }
        _ => {
            for m in c.messages(cid, None)?.0 {
                println!("{}|{}|{}", m.encrypted, m.sender, m.text);
            }
            for conv in c.conversations()? {
                if conv.id == cid {
                    println!("preview|{}", conv.preview);
                }
            }
        }
    }
    Ok(())
}
