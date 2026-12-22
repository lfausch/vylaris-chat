//! Prüfwerkzeug für tests/native_interop.py.
//! cli <server> <email> <passwort> <passphrase> read <id> | send <id> <text>
use vylaris_core::client::{Client, Login};

fn main() -> Result<(), String> {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let mut c = Client::new(&a[0], None)?;
    if matches!(c.login(&a[1], &a[2])?, Login::NeedsCode) {
        return Err("2FA wird vom Prüfwerkzeug nicht unterstützt.".into());
    }
    if c.needs_unlock()? {
        c.unlock(&a[3])?;
    }
    let cid: i64 = a[5].parse().map_err(|_| "ID")?;
    match a[4].as_str() {
        "send" => c.send(cid, &a[6])?,
        _ => {
            for m in c.messages(cid, true)? {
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
