//! Gemeinsame Logik von App und Installer (plattformunabhängig, damit testbar).
use std::path::PathBuf;
use url::Url;

pub const APP_NAME: &str = "VylarisChat";
pub const APP_EXE: &str = "VylarisChat.exe";
pub const MUTEX_NAME: &str = "Local\\VylarisChatDesktop";

/// Prüft und normalisiert die Serveradresse. Ohne Schema wird https angenommen;
/// http ist nur für den eigenen Rechner erlaubt (die Verschlüsselung braucht HTTPS).
pub fn normalize_server(input: &str) -> Result<String, &'static str> {
    let s = input.trim();
    if s.is_empty() {
        return Err("Bitte eine Serveradresse eingeben.");
    }
    let full = if s.contains("://") { s.to_string() } else { format!("https://{s}") };
    let mut u = Url::parse(&full).map_err(|_| "Diese Adresse ist ungültig.")?;
    let host = u.host_str().ok_or("Diese Adresse ist ungültig.")?.to_string();
    let local = host == "localhost" || host == "127.0.0.1";
    match u.scheme() {
        "https" => {}
        "http" if local => {}
        _ => return Err("Die Adresse muss mit https:// beginnen."),
    }
    if !u.username().is_empty() || u.password().is_some() {
        return Err("Die Adresse darf keine Zugangsdaten enthalten.");
    }
    u.set_query(None);
    u.set_fragment(None);
    if !u.path().ends_with('/') {
        let p = format!("{}/", u.path());
        u.set_path(&p);
    }
    Ok(u.to_string())
}

/// Darf diese Adresse innerhalb des App-Fensters geladen werden (gleicher Ursprung)?
pub fn same_origin(server: &str, target: &str) -> bool {
    match (Url::parse(server), Url::parse(target)) {
        (Ok(a), Ok(b)) => a.origin() == b.origin(),
        _ => false,
    }
}

/// Nur diese Links werden an das System (Browser, Mailprogramm) weitergegeben.
pub fn may_open_externally(target: &str) -> bool {
    Url::parse(target).map(|u| matches!(u.scheme(), "https" | "http" | "mailto" | "tel")).unwrap_or(false)
}

fn env_dir(var: &str) -> PathBuf {
    std::env::var_os(var).map(PathBuf::from).unwrap_or_else(std::env::temp_dir)
}

/// Einstellungen (Serveradresse, Sitzung, Geräteschlüssel).
pub fn config_dir() -> PathBuf {
    if cfg!(windows) {
        return env_dir("APPDATA").join(APP_NAME);
    }
    // Linux: nie in ein gemeinsam genutztes Verzeichnis wie /tmp ausweichen.
    std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
        .unwrap_or_else(|| PathBuf::from(".config"))
        .join(APP_NAME)
}

pub fn server_file() -> PathBuf {
    config_dir().join("server.txt")
}

/// Browserdaten: Anmeldung und der Geräteschlüssel der Ende-zu-Ende-Verschlüsselung.
pub fn data_dir() -> PathBuf {
    env_dir("LOCALAPPDATA").join(APP_NAME)
}

pub fn install_dir() -> PathBuf {
    env_dir("LOCALAPPDATA").join("Programs").join(APP_NAME)
}

pub fn load_server() -> Option<String> {
    let s = std::fs::read_to_string(server_file()).ok()?;
    normalize_server(&s).ok()
}

pub fn save_server(url: &str) -> std::io::Result<()> {
    std::fs::create_dir_all(config_dir())?;
    std::fs::write(server_file(), url)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalisiert() {
        assert_eq!(normalize_server(" chat.example.ch ").unwrap(), "https://chat.example.ch/");
        assert_eq!(normalize_server("https://example.ch/chat?x=1#y").unwrap(), "https://example.ch/chat/");
        assert_eq!(normalize_server("http://localhost:8080").unwrap(), "http://localhost:8080/");
    }

    #[test]
    fn lehnt_unsicheres_ab() {
        for bad in ["", "http://chat.example.ch", "ftp://x.ch", "file:///c:/x", "https://a:b@x.ch", "javascript://x"] {
            assert!(normalize_server(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn ursprung_und_externe_links() {
        let s = "https://chat.example.ch/";
        assert!(same_origin(s, "https://chat.example.ch/a?b"));
        assert!(!same_origin(s, "https://chat.example.ch.evil.tld/"));
        assert!(!same_origin(s, "http://chat.example.ch/"));
        assert!(may_open_externally("mailto:a@b.ch"));
        assert!(!may_open_externally("file:///c:/windows/system32/cmd.exe"));
        assert!(!may_open_externally("ms-msdt:/id"));
    }
}
