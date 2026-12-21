//! Installation und Deinstallation pro Benutzer (ohne Administratorrechte).
use std::io;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};

use vylaris_common as common;
use windows::core::{Interface, HSTRING};
use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, IPersistFile, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED};
use windows::Win32::System::Threading::{OpenMutexW, SYNCHRONIZATION_SYNCHRONIZE};
use windows::Win32::UI::Shell::{FOLDERID_Desktop, FOLDERID_Programs, IShellLinkW, SHGetKnownFolderPath, ShellLink, KF_FLAG_DEFAULT};
use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
use winreg::RegKey;

const APP: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/VylarisChat.exe"));
const LOADER: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/WebView2Loader.dll"));
const UNINSTALL_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\VylarisChat";
const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";

pub struct Options {
    pub desktop_shortcut: bool,
    pub autostart: bool,
    /// Bereits geprüfte Adresse oder leer (dann fragt die App beim ersten Start).
    pub server: String,
}

pub fn app_running() -> bool {
    unsafe { OpenMutexW(SYNCHRONIZATION_SYNCHRONIZE, false, &HSTRING::from(common::MUTEX_NAME)).is_ok() }
}

pub fn webview2_installed() -> bool {
    const ID: &str = r"Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}";
    [
        (HKEY_LOCAL_MACHINE, format!(r"SOFTWARE\WOW6432Node\{ID}")),
        (HKEY_LOCAL_MACHINE, format!(r"SOFTWARE\{ID}")),
        (HKEY_CURRENT_USER, format!(r"Software\{ID}")),
    ]
    .iter()
    .any(|(root, path)| {
        RegKey::predef(*root)
            .open_subkey(path)
            .and_then(|k| k.get_value::<String, _>("pv"))
            .map(|v| !v.is_empty() && v != "0.0.0.0")
            .unwrap_or(false)
    })
}

fn known_folder(id: &windows::core::GUID) -> io::Result<PathBuf> {
    unsafe {
        let p = SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None).map_err(io::Error::other)?;
        let s = p.to_string().map_err(io::Error::other);
        windows::Win32::System::Com::CoTaskMemFree(Some(p.0 as *const _));
        Ok(PathBuf::from(s?))
    }
}

fn shortcut(link: &Path, target: &Path, args: &str) -> io::Result<()> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let run = || -> windows::core::Result<()> {
            let sl: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
            sl.SetPath(&HSTRING::from(target.as_os_str()))?;
            sl.SetArguments(&HSTRING::from(args))?;
            if let Some(dir) = target.parent() {
                sl.SetWorkingDirectory(&HSTRING::from(dir.as_os_str()))?;
            }
            sl.cast::<IPersistFile>()?.Save(&HSTRING::from(link.as_os_str()), true)
        };
        run().map_err(io::Error::other)
    }
}

fn links() -> io::Result<[PathBuf; 3]> {
    let programs = known_folder(&FOLDERID_Programs)?;
    let desktop = known_folder(&FOLDERID_Desktop)?;
    Ok([
        programs.join("VylarisChat.lnk"),
        programs.join("VylarisChat Serveradresse.lnk"),
        desktop.join("VylarisChat.lnk"),
    ])
}

pub fn install(o: &Options) -> io::Result<()> {
    if app_running() {
        return Err(io::Error::other("VylarisChat läuft noch. Bitte zuerst schliessen."));
    }
    let dir = common::install_dir();
    std::fs::create_dir_all(&dir)?;
    let exe = dir.join(common::APP_EXE);
    std::fs::write(&exe, APP)?;
    std::fs::write(dir.join("WebView2Loader.dll"), LOADER)?;
    let uninstaller = dir.join("uninstall.exe");
    let me = std::env::current_exe()?;
    if me != uninstaller {
        std::fs::copy(&me, &uninstaller)?;
    }

    let [start, server_link, desk] = links()?;
    shortcut(&start, &exe, "")?;
    shortcut(&server_link, &exe, "--server")?;
    if o.desktop_shortcut {
        shortcut(&desk, &exe, "")?;
    }

    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let (key, _) = hkcu.create_subkey(UNINSTALL_KEY)?;
    key.set_value("DisplayName", &common::APP_NAME)?;
    key.set_value("DisplayVersion", &env!("CHAT_VERSION"))?;
    key.set_value("Publisher", &"VylarisGroup")?;
    key.set_value("DisplayIcon", &exe.display().to_string())?;
    key.set_value("InstallLocation", &dir.display().to_string())?;
    key.set_value("UninstallString", &format!("\"{}\" --uninstall", uninstaller.display()))?;
    key.set_value("QuietUninstallString", &format!("\"{}\" --uninstall --silent", uninstaller.display()))?;
    key.set_value("EstimatedSize", &(((APP.len() + LOADER.len()) / 1024) as u32))?;
    key.set_value("NoModify", &1u32)?;
    key.set_value("NoRepair", &1u32)?;

    let (run, _) = hkcu.create_subkey(RUN_KEY)?;
    if o.autostart {
        run.set_value(common::APP_NAME, &format!("\"{}\"", exe.display()))?;
    } else {
        let _ = run.delete_value(common::APP_NAME);
    }

    if !o.server.is_empty() {
        common::save_server(&o.server)?;
    }
    Ok(())
}

pub fn uninstall(delete_data: bool) -> io::Result<()> {
    if app_running() {
        return Err(io::Error::other("VylarisChat läuft noch. Bitte zuerst schliessen."));
    }
    for link in links()? {
        let _ = std::fs::remove_file(link);
    }
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    if let Ok(run) = hkcu.open_subkey_with_flags(RUN_KEY, winreg::enums::KEY_SET_VALUE) {
        let _ = run.delete_value(common::APP_NAME);
    }
    let _ = hkcu.delete_subkey_all(UNINSTALL_KEY);
    let dir = common::install_dir();
    let _ = std::fs::remove_file(dir.join(common::APP_EXE));
    let _ = std::fs::remove_file(dir.join("WebView2Loader.dll"));
    if delete_data {
        for d in [common::data_dir(), common::config_dir()] {
            if d.exists() {
                std::fs::remove_dir_all(d)?;
            }
        }
    }
    Ok(())
}

pub fn launch_app() {
    let _ = std::process::Command::new(common::install_dir().join(common::APP_EXE)).spawn();
}

/// Die laufende uninstall.exe kann sich nicht selbst löschen: nach dem Beenden erledigt das cmd.
/// Es werden nur die eigene Datei und der dann leere Ordner entfernt.
pub fn remove_self_later() {
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let dir = common::install_dir();
    let exe = dir.join("uninstall.exe");
    if std::env::current_exe().map(|me| me != exe).unwrap_or(true) {
        return;
    }
    let _ = std::process::Command::new("cmd")
        .raw_arg(format!("/d /s /c \"ping 127.0.0.1 -n 3 >nul & del /f /q \"{}\" & rmdir \"{}\"\"", exe.display(), dir.display()))
        .current_dir(std::env::temp_dir())
        .creation_flags(CREATE_NO_WINDOW)
        .spawn();
}
