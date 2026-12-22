//! Automatische Updates aus den GitHub-Releases. Kanäle: Stable (reguläre Releases) und Beta (auch Vorabversionen).
use std::io::Read;
use std::path::Path;
use std::time::Duration;

use serde_json::Value;
use sha2::{Digest, Sha256};

const API: &str = "https://api.github.com/repos/lfausch/vylaris-chat/releases?per_page=30";
const MAX_BYTES: u64 = 200 * 1024 * 1024;

pub const ASSET: &str = if cfg!(windows) { "VylarisChat-windows-x86_64.exe" } else { "VylarisChat-linux-x86_64" };

#[derive(Debug, Clone, PartialEq)]
pub struct Release {
    pub tag: String,
    pub asset_url: String,
    pub sums_url: String,
}

/// «v2.5.0-beta.3» -> (2,5,0,3); ein reguläres Release steht über allen Betas derselben Version.
pub fn version_key(tag: &str) -> Option<(u64, u64, u64, u64)> {
    let t = tag.trim().trim_start_matches(['v', 'V']);
    let (base, pre) = match t.split_once('-') {
        Some((b, p)) => (b, Some(p)),
        None => (t, None),
    };
    let mut n = base.split('.').map(|x| x.parse::<u64>().ok());
    let (a, b, c) = (n.next()??, n.next()??, n.next()??);
    let rank = match pre {
        None => u64::MAX,
        Some(p) => p.rsplit('.').next().and_then(|x| x.parse().ok()).unwrap_or(0),
    };
    n.next().is_none().then_some((a, b, c, rank))
}

/// Neuestes Release des Kanals, das Programme für diese Plattform enthält.
pub fn pick(list: &Value, beta: bool) -> Option<Release> {
    list.as_array()?
        .iter()
        .filter(|r| r["draft"] != true && (beta || r["prerelease"] != true))
        .filter_map(|r| {
            let tag = r["tag_name"].as_str()?;
            let url = |name: &str| r["assets"].as_array()?.iter().find(|a| a["name"] == name)?["browser_download_url"].as_str().map(str::to_string);
            Some((version_key(tag)?, Release { tag: tag.to_string(), asset_url: url(ASSET)?, sums_url: url("SHA256SUMS")? }))
        })
        .max_by_key(|(k, _)| *k)
        .map(|(_, r)| r)
}

pub fn sha256_hex(data: &[u8]) -> String {
    Sha256::digest(data).iter().map(|b| format!("{b:02x}")).collect()
}

pub fn sum_for(sums: &str, name: &str) -> Option<String> {
    sums.lines().find_map(|l| {
        let (hash, file) = l.split_once(char::is_whitespace)?;
        (file.trim().trim_start_matches('*') == name && hash.len() == 64).then(|| hash.to_lowercase())
    })
}

fn get(url: &str) -> Result<Vec<u8>, String> {
    if !url.starts_with("https://github.com/") && !url.starts_with("https://api.github.com/") {
        return Err("Unerwartete Update-Adresse.".into());
    }
    let res = ureq::AgentBuilder::new()
        .timeout(Duration::from_secs(600))
        .https_only(true)
        .user_agent("VylarisChat-Updater")
        .build()
        .get(url)
        .call()
        .map_err(|e| format!("Update-Server nicht erreichbar ({e})."))?;
    let mut data = Vec::new();
    res.into_reader().take(MAX_BYTES).read_to_end(&mut data).map_err(|e| format!("Download abgebrochen ({e})."))?;
    Ok(data)
}

/// Ein Update liegt vor, wenn das Release nicht älter als die laufende Version ist und ein anderes Programm enthält.
pub fn is_newer(release_tag: &str, current_version: &str, release_hash: &str, own_hash: &str) -> bool {
    let base = |k: (u64, u64, u64, u64)| (k.0, k.1, k.2);
    match (version_key(release_tag), version_key(current_version)) {
        (Some(r), Some(c)) => base(r) >= base(c) && release_hash != own_hash,
        _ => false,
    }
}

/// Sucht, lädt und ersetzt das Programm. Liefert den Tag, wenn nach einem Neustart die neue Version läuft.
pub fn check_and_install(exe: &Path, current_version: &str, beta: bool) -> Result<Option<String>, String> {
    let list: Value = serde_json::from_slice(&get(API)?).map_err(|_| "Unverständliche Antwort des Update-Servers.")?;
    let Some(release) = pick(&list, beta) else { return Ok(None) };
    let sums = String::from_utf8(get(&release.sums_url)?).map_err(|_| "Prüfsummen unlesbar.")?;
    let expected = sum_for(&sums, ASSET).ok_or("Im Release fehlt die Prüfsumme.")?;
    let own = sha256_hex(&std::fs::read(exe).map_err(|e| e.to_string())?);
    if !is_newer(&release.tag, current_version, &expected, &own) {
        return Ok(None);
    }
    let data = get(&release.asset_url)?;
    if sha256_hex(&data) != expected {
        return Err("Die Prüfsumme des Downloads stimmt nicht. Das Update wurde verworfen.".into());
    }
    replace(exe, &data).map_err(|e| format!("Das Programm konnte nicht ersetzt werden ({e})."))?;
    Ok(Some(release.tag))
}

/// Laufendes Programm austauschen (Windows erlaubt Umbenennen, aber nicht Überschreiben).
pub fn replace(exe: &Path, data: &[u8]) -> std::io::Result<()> {
    let new = exe.with_extension("new");
    let old = exe.with_extension("old");
    std::fs::write(&new, data)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&new, std::fs::Permissions::from_mode(0o755))?;
    }
    let _ = std::fs::remove_file(&old);
    std::fs::rename(exe, &old)?;
    if let Err(e) = std::fs::rename(&new, exe) {
        std::fs::rename(&old, exe)?;
        return Err(e);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn rel(tag: &str, pre: bool, draft: bool) -> Value {
        json!({ "tag_name": tag, "prerelease": pre, "draft": draft, "assets": [
            { "name": ASSET, "browser_download_url": format!("https://github.com/x/{tag}") },
            { "name": "SHA256SUMS", "browser_download_url": "https://github.com/x/sums" } ] })
    }

    #[test]
    fn kanaele() {
        let list = json!([rel("v2.6.0-beta.2", true, false), rel("v2.6.0-beta.10", true, false), rel("v2.5.0", false, false), rel("v9.0.0", false, true), { "tag_name": "v3.0.0", "assets": [] }]);
        assert_eq!(pick(&list, false).unwrap().tag, "v2.5.0");
        assert_eq!(pick(&list, true).unwrap().tag, "v2.6.0-beta.10");
        assert!(version_key("v2.6.0") > version_key("v2.6.0-beta.10"));
    }

    #[test]
    fn nur_neueres_und_anderes() {
        assert!(is_newer("v2.6.0", "2.5.0", "a", "b"));
        assert!(is_newer("v2.5.0-beta.2", "2.5.0", "a", "b"));
        assert!(!is_newer("v2.5.0", "2.5.0", "a", "a"));
        assert!(!is_newer("v2.4.0", "2.5.0", "a", "b"));
    }

    #[test]
    fn ersetzen() {
        let dir = std::env::temp_dir().join(format!("vl-upd-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let exe = dir.join("app");
        std::fs::write(&exe, "alt").unwrap();
        replace(&exe, b"neu").unwrap();
        assert_eq!(std::fs::read(&exe).unwrap(), b"neu");
        assert_eq!(sum_for(&format!("{}  app\n", sha256_hex(b"neu")), "app").unwrap(), sha256_hex(b"neu"));
        std::fs::remove_dir_all(dir).unwrap();
    }
}
