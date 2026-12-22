//! Geheimnisse (Sitzung, Geräteschlüssel) auf diesem Gerät ablegen.
//! Windows: mit DPAPI an das Benutzerkonto gebunden. Linux: Datei, die nur der eigene Benutzer lesen darf (0600).
use std::path::PathBuf;

fn path(name: &str) -> PathBuf {
    vylaris_common::config_dir().join(name)
}

pub fn save(name: &str, data: &[u8]) -> std::io::Result<()> {
    let dir = vylaris_common::config_dir();
    std::fs::create_dir_all(&dir)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700))?;
    }
    let file = path(name);
    let sealed = protect(data)?;
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    std::io::Write::write_all(&mut options.open(file)?, &sealed)
}

pub fn load(name: &str) -> Option<Vec<u8>> {
    unprotect(&std::fs::read(path(name)).ok()?).ok()
}

pub fn remove(name: &str) {
    let _ = std::fs::remove_file(path(name));
}

#[cfg(not(windows))]
fn protect(d: &[u8]) -> std::io::Result<Vec<u8>> {
    Ok(d.to_vec())
}
#[cfg(not(windows))]
fn unprotect(d: &[u8]) -> std::io::Result<Vec<u8>> {
    Ok(d.to_vec())
}

#[cfg(windows)]
fn dpapi(d: &[u8], encrypt: bool) -> std::io::Result<Vec<u8>> {
    use windows_sys::Win32::Foundation::LocalFree;
    use windows_sys::Win32::Security::Cryptography::{CryptProtectData, CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB};
    let input = CRYPT_INTEGER_BLOB { cbData: d.len() as u32, pbData: d.as_ptr() as *mut u8 };
    let mut out = CRYPT_INTEGER_BLOB { cbData: 0, pbData: std::ptr::null_mut() };
    // SAFETY: Eingabe und Ausgabe sind gültige Blobs; die Ausgabe wird kopiert und mit LocalFree freigegeben.
    unsafe {
        let ok = if encrypt {
            CryptProtectData(&input, std::ptr::null(), std::ptr::null(), std::ptr::null(), std::ptr::null(), CRYPTPROTECT_UI_FORBIDDEN, &mut out)
        } else {
            CryptUnprotectData(&input, std::ptr::null_mut(), std::ptr::null(), std::ptr::null(), std::ptr::null(), CRYPTPROTECT_UI_FORBIDDEN, &mut out)
        };
        if ok == 0 {
            return Err(std::io::Error::last_os_error());
        }
        let result = std::slice::from_raw_parts(out.pbData, out.cbData as usize).to_vec();
        LocalFree(out.pbData as *mut _);
        Ok(result)
    }
}
#[cfg(windows)]
fn protect(d: &[u8]) -> std::io::Result<Vec<u8>> {
    dpapi(d, true)
}
#[cfg(windows)]
fn unprotect(d: &[u8]) -> std::io::Result<Vec<u8>> {
    dpapi(d, false)
}
