//! Betriebssystem-Besonderheiten: nur eine Instanz, Neustart, Installation unter Linux.
#[cfg(windows)]
use std::os::windows::process::CommandExt;
use std::path::PathBuf;

#[cfg(windows)]
pub fn single_instance() -> bool {
    use windows_sys::Win32::Foundation::{GetLastError, ERROR_ALREADY_EXISTS};
    use windows_sys::Win32::System::Threading::CreateMutexW;
    let name: Vec<u16> = vylaris_common::MUTEX_NAME.encode_utf16().chain(Some(0)).collect();
    // SAFETY: gültiger, nullterminierter Name; das Handle bleibt bis zum Prozessende offen.
    unsafe {
        CreateMutexW(std::ptr::null(), 0, name.as_ptr());
        GetLastError() != ERROR_ALREADY_EXISTS
    }
}

#[cfg(not(windows))]
pub fn single_instance() -> bool {
    true
}

pub fn exe() -> Option<PathBuf> {
    // Nach einem Update zeigt current_exe unter Linux auf die umbenannte Datei.
    static EXE: std::sync::OnceLock<Option<PathBuf>> = std::sync::OnceLock::new();
    EXE.get_or_init(|| std::env::current_exe().ok()).clone()
}

pub fn restart() {
    if let Some(e) = exe() {
        let _ = std::process::Command::new(e).arg("--restarted").spawn();
    }
}

/// Linux: `--install` richtet Programm, Menüeintrag und Symbol für den Benutzer ein, `--uninstall` entfernt sie.
#[cfg(not(windows))]
pub fn handle_install_args(args: &[String]) -> bool {
    let install = args.iter().any(|a| a == "--install");
    let uninstall = args.iter().any(|a| a == "--uninstall");
    if !install && !uninstall {
        return false;
    }
    let Some(home) = std::env::var_os("HOME").map(PathBuf::from) else { return true };
    let bin = home.join(".local/bin/vylarischat");
    let entry = home.join(".local/share/applications/vylarischat.desktop");
    let icon = home.join(".local/share/icons/hicolor/192x192/apps/vylarischat.png");
    let result = if uninstall {
        for f in [&bin, &entry, &icon] {
            let _ = std::fs::remove_file(f);
        }
        Ok(())
    } else {
        (|| -> std::io::Result<()> {
            for f in [&bin, &entry, &icon] {
                std::fs::create_dir_all(f.parent().unwrap())?;
            }
            std::fs::copy(std::env::current_exe()?, &bin)?;
            std::fs::write(&icon, include_bytes!("../../../public/assets/icons/icon-192.png"))?;
            std::fs::write(&entry, format!("[Desktop Entry]\nType=Application\nName=VylarisChat\nExec=\"{}\"\nIcon=vylarischat\nTerminal=false\nCategories=Network;InstantMessaging;\n", bin.display()))
        })()
    };
    match result {
        Ok(()) => println!("{}", if uninstall { "VylarisChat wurde entfernt." } else { "VylarisChat ist installiert (Anwendungsmenü und ~/.local/bin/vylarischat)." }),
        Err(e) => {
            eprintln!("Fehlgeschlagen: {e}");
            std::process::exit(1);
        }
    }
    true
}

#[cfg(windows)]
pub fn handle_install_args(_: &[String]) -> bool {
    false
}

/// Kennung, unter der Windows die Mitteilungen der App führt.
#[cfg(windows)]
pub const APP_ID: &str = "Vylaris.VylarisChat";

/// Meldet Name und Symbol der App bei Windows an (auch für die portable Fassung ohne Installer).
#[cfg(windows)]
pub fn register_notifications() {
    let dir = vylaris_common::config_dir();
    let icon = dir.join("notify.png");
    let _ = std::fs::create_dir_all(&dir);
    let _ = std::fs::write(&icon, include_bytes!("../../../public/assets/icons/icon-192.png"));
    let hkcu = winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER);
    if let Ok((key, _)) = hkcu.create_subkey(format!(r"Software\Classes\AppUserModelId\{APP_ID}")) {
        let _ = key.set_value("DisplayName", &"VylarisChat");
        let _ = key.set_value("IconUri", &icon.to_string_lossy().to_string());
    }
}

#[cfg(not(windows))]
pub fn register_notifications() {}

/// Folgt das System dem dunklen Farbschema?
pub fn system_dark() -> bool {
    #[cfg(windows)]
    let out = std::process::Command::new("reg")
        .args(["query", r"HKCU\Software\Microsoft\Windows\CurrentVersion\Themes\Personalize", "/v", "AppsUseLightTheme"])
        .creation_flags(0x0800_0000)
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().ends_with("0x0"));
    #[cfg(not(windows))]
    let out = std::process::Command::new("gsettings")
        .args(["get", "org.gnome.desktop.interface", "color-scheme"])
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).contains("dark"));
    out.unwrap_or(false)
}
