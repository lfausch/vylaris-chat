//! Gleiches Format wie public/assets/js/e2ee.js. Änderungen dort müssen hier nachgeführt werden.
use aes_gcm::aead::{Aead, KeyInit, Payload};
use aes_gcm::{Aes256Gcm, Nonce};
use base64::{engine::general_purpose::STANDARD as B64, Engine};
use p256::pkcs8::DecodePrivateKey;
use p256::{ecdh, elliptic_curve::sec1::ToEncodedPoint, PublicKey, SecretKey};
use rand::{rngs::OsRng, RngCore};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use unicode_normalization::UnicodeNormalization;

pub type Res<T> = Result<T, String>;
pub type Key = [u8; 32];

pub fn random<const N: usize>() -> [u8; N] {
    let mut b = [0u8; N];
    OsRng.fill_bytes(&mut b);
    b
}

pub fn b64(data: &[u8]) -> String {
    B64.encode(data)
}

pub fn unb64(s: &str) -> Res<Vec<u8>> {
    B64.decode(s).map_err(|_| "Ungültige Daten.".to_string())
}

fn seal(key: &Key, iv: &[u8], aad: &str, data: &[u8]) -> Res<Vec<u8>> {
    Aes256Gcm::new(key.into())
        .encrypt(Nonce::from_slice(iv), Payload { msg: data, aad: aad.as_bytes() })
        .map_err(|_| "Verschlüsseln fehlgeschlagen.".to_string())
}

fn open(key: &Key, iv: &[u8], aad: &str, data: &[u8]) -> Res<Vec<u8>> {
    if iv.len() != 12 {
        return Err("Ungültige Daten.".into());
    }
    Aes256Gcm::new(key.into())
        .decrypt(Nonce::from_slice(iv), Payload { msg: data, aad: aad.as_bytes() })
        .map_err(|_| "Entschlüsseln fehlgeschlagen.".to_string())
}

fn field(env: &Value, name: &str) -> Res<Vec<u8>> {
    unb64(env[name].as_str().ok_or("Ungültige Daten.")?)
}

/// Privaten Schlüssel (PKCS#8) mit der Passphrase auspacken.
pub fn unlock_private(passphrase: &str, envelope: &str) -> Res<Vec<u8>> {
    let env: Value = serde_json::from_str(envelope).map_err(|_| "Ungültige Daten.")?;
    let iterations = env["n"].as_u64().unwrap_or(600_000).clamp(1, 5_000_000) as u32;
    let phrase: String = passphrase.nfkc().collect();
    let mut key = [0u8; 32];
    pbkdf2::pbkdf2_hmac::<Sha256>(phrase.as_bytes(), &field(&env, "s")?, iterations, &mut key);
    open(&key, &field(&env, "i")?, "vl1|private", &field(&env, "c")?).map_err(|_| "Die Passphrase ist falsch.".to_string())
}

pub fn secret_from_pkcs8(der: &[u8]) -> Res<SecretKey> {
    SecretKey::from_pkcs8_der(der).map_err(|_| "Der private Schlüssel ist ungültig.".to_string())
}

fn wrap_key(secret: &SecretKey, public: &PublicKey, info: &str) -> Res<Key> {
    let shared = ecdh::diffie_hellman(secret.to_nonzero_scalar(), public.as_affine());
    let hk = hkdf::Hkdf::<Sha256>::new(Some(&[0u8; 32]), shared.raw_secret_bytes());
    let mut key = [0u8; 32];
    hk.expand(info.as_bytes(), &mut key).map_err(|_| "Schlüsselableitung fehlgeschlagen.")?;
    Ok(key)
}

fn parse_public(b: &str) -> Res<PublicKey> {
    PublicKey::from_sec1_bytes(&unb64(b)?).map_err(|_| "Ungültiger öffentlicher Schlüssel.".to_string())
}

/// Unterhaltungsschlüssel für ein Mitglied umhüllen.
pub fn wrap_conv_key(raw: &Key, recipient_public: &str, cid: i64, epoch: i64, recipient: i64, me: i64) -> Res<String> {
    let eph = SecretKey::random(&mut OsRng);
    let info = format!("vl1|wrap|{cid}|{epoch}|{recipient}");
    let key = wrap_key(&eph, &parse_public(recipient_public)?, &info)?;
    let iv = random::<12>();
    let ct = seal(&key, &iv, &info, raw)?;
    let epk = eph.public_key().to_encoded_point(false);
    Ok(json!({ "v": 1, "e": b64(epk.as_bytes()), "i": b64(&iv), "c": b64(&ct), "w": me }).to_string())
}

pub fn unwrap_conv_key(secret: &SecretKey, envelope: &str, cid: i64, epoch: i64, me: i64) -> Res<Key> {
    let env: Value = serde_json::from_str(envelope).map_err(|_| "Ungültige Daten.")?;
    let info = format!("vl1|wrap|{cid}|{epoch}|{me}");
    let key = wrap_key(secret, &parse_public(env["e"].as_str().unwrap_or(""))?, &info)?;
    open(&key, &field(&env, "i")?, &info, &field(&env, "c")?)?.try_into().map_err(|_| "Ungültiger Schlüssel.".to_string())
}

pub fn encrypt_message(key: &Key, cid: i64, epoch: i64, sender: i64, text: &str, attachments: &[Value]) -> Res<String> {
    let payload = json!({ "v": 1, "t": text, "s": sender, "a": attachments }).to_string();
    let iv = random::<12>();
    let mut out = iv.to_vec();
    out.extend(seal(key, &iv, &format!("vl1|{cid}|{epoch}|{sender}"), payload.as_bytes())?);
    Ok(b64(&out))
}

/// Liefert den entschlüsselten Inhalt ({v,t,s,a}).
pub fn decrypt_message(key: &Key, cid: i64, epoch: i64, sender: i64, body: &str) -> Res<Value> {
    let raw = unb64(body)?;
    if raw.len() < 29 {
        return Err("Ungültige Daten.".into());
    }
    let plain = open(key, &raw[..12], &format!("vl1|{cid}|{epoch}|{sender}"), &raw[12..])?;
    let v: Value = serde_json::from_slice(&plain).map_err(|_| "Ungültige Daten.")?;
    if v["s"].as_i64() != Some(sender) {
        return Err("Der Absender stimmt nicht.".into());
    }
    Ok(v)
}

/// Anhang verschlüsseln: liefert (IV + Chiffretext, Dateischlüssel).
pub fn encrypt_file(cid: i64, data: &[u8]) -> Res<(Vec<u8>, String)> {
    let key = random::<32>();
    let iv = random::<12>();
    let mut out = iv.to_vec();
    out.extend(seal(&key, &iv, &format!("vl1f|{cid}"), data)?);
    Ok((out, b64(&key)))
}

pub fn decrypt_file(cid: i64, key: &str, data: &[u8]) -> Res<Vec<u8>> {
    let key: Key = unb64(key)?.try_into().map_err(|_| "Ungültiger Dateischlüssel.".to_string())?;
    if data.len() < 29 {
        return Err("Die Datei ist beschädigt.".into());
    }
    open(&key, &data[..12], &format!("vl1f|{cid}"), &data[12..])
}

/// Neues Schlüsselpaar: (öffentlicher Schlüssel, privater Schlüssel als PKCS#8).
pub fn generate_keypair() -> Res<(String, Vec<u8>)> {
    use p256::pkcs8::EncodePrivateKey;
    let secret = SecretKey::random(&mut OsRng);
    let public = b64(secret.public_key().to_encoded_point(false).as_bytes());
    let der = secret.to_pkcs8_der().map_err(|_| "Schlüssel konnte nicht erzeugt werden.")?;
    Ok((public, der.as_bytes().to_vec()))
}

/// Privaten Schlüssel mit der Passphrase umhüllen (Format wie in der Webversion).
pub fn wrap_private(passphrase: &str, der: &[u8]) -> Res<String> {
    let salt = random::<16>();
    let iv = random::<12>();
    let phrase: String = passphrase.nfkc().collect();
    let mut key = [0u8; 32];
    pbkdf2::pbkdf2_hmac::<Sha256>(phrase.as_bytes(), &salt, 600_000, &mut key);
    let ct = seal(&key, &iv, "vl1|private", der)?;
    Ok(json!({ "v": 1, "n": 600_000, "s": b64(&salt), "i": b64(&iv), "c": b64(&ct) }).to_string())
}

/// Entwurf im Format `e2ee1:<Epoche>:<Base64>`, lesbar nur mit dem Unterhaltungsschlüssel.
pub fn encrypt_draft(key: &Key, cid: i64, epoch: i64, me: i64, text: &str) -> Res<String> {
    let iv = random::<12>();
    let mut out = iv.to_vec();
    out.extend(seal(key, &iv, &format!("vl1d|{cid}|{epoch}|{me}"), text.as_bytes())?);
    Ok(format!("e2ee1:{epoch}:{}", b64(&out)))
}

pub fn decrypt_draft(key: &Key, cid: i64, epoch: i64, me: i64, data: &str) -> Res<String> {
    let raw = unb64(data)?;
    if raw.len() < 29 {
        return Err("Der Entwurf ist beschädigt.".into());
    }
    let plain = open(key, &raw[..12], &format!("vl1d|{cid}|{epoch}|{me}"), &raw[12..])?;
    String::from_utf8(plain).map_err(|_| "Der Entwurf ist beschädigt.".into())
}

/// Sicherheitsnummer wie in der Webversion.
pub fn fingerprint(public: &str) -> Res<String> {
    let d = Sha256::digest(unb64(public)?);
    Ok((0..12).map(|i| format!("{:05}", ((u32::from(d[i * 2]) << 8) | u32::from(d[i * 2 + 1])) % 100_000)).collect::<Vec<_>>().join(" "))
}

#[cfg(test)]
mod tests {
    use super::*;
    use p256::pkcs8::EncodePrivateKey;

    #[test]
    fn umhuellen_und_nachricht() {
        let me = SecretKey::random(&mut OsRng);
        let public = b64(me.public_key().to_encoded_point(false).as_bytes());
        let raw = random::<32>();
        let env = wrap_conv_key(&raw, &public, 5, 1, 7, 3).unwrap();
        assert_eq!(unwrap_conv_key(&me, &env, 5, 1, 7).unwrap(), raw);
        assert!(unwrap_conv_key(&me, &env, 6, 1, 7).is_err());
        let ct = encrypt_message(&raw, 5, 1, 7, "Grüezi", &[]).unwrap();
        assert_eq!(decrypt_message(&raw, 5, 1, 7, &ct).unwrap()["t"], "Grüezi");
        assert!(decrypt_message(&raw, 5, 1, 8, &ct).is_err());
        let (blob, k) = encrypt_file(5, b"Datei").unwrap();
        assert_eq!(decrypt_file(5, &k, &blob).unwrap(), b"Datei");
        assert!(decrypt_file(6, &k, &blob).is_err());
        let (_, der) = generate_keypair().unwrap();
        assert_eq!(unlock_private("Passphrase-123", &wrap_private("Passphrase-123", &der).unwrap()).unwrap(), der);
        assert!(secret_from_pkcs8(me.to_pkcs8_der().unwrap().as_bytes()).is_ok());
    }
}
