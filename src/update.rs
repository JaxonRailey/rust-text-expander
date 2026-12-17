//! Aggiornamenti, controllati solo dal menu della tray.
//!
//! Il server pubblica `latest.json` e `latest.json.sig`.
//! La firma Ed25519 copre i byte esatti del manifest: versione, indirizzo e
//! SHA-256 dell'exe sono quindi autenticati insieme.
//! Un aggiornamento si installa solo se firma, versione e hash sono validi.

use crate::win;
use ed25519_dalek::{Signature, VerifyingKey};
use sha2::{Digest, Sha256};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering::SeqCst},
        OnceLock,
    },
    thread::sleep,
    time::Duration,
};

pub const CURRENT: &str = env!("CARGO_PKG_VERSION");

/// Server di produzione: ancora da creare.
const DEFAULT_URL: &str = "https://github.com/JaxonRailey/rust-text-expander/releases/latest/download/latest.json";
/// Sostituisce l'indirizzo del manifest, per le prove in locale.
const URL_ENV: &str = "TEXT_EXPANDER_UPDATE_URL";
/// Chiave pubblica Ed25519. La privata resta fuori dal progetto.
const PUBLIC_KEY: &str = "c0e8bef58d43afe9445d094a0b0c542c110140c8c97a650e4f0cb3d750c39893";

const MANIFEST_MAX: usize = 64 * 1024;
const SIGNATURE_MAX: usize = 1024;
const EXE_MAX: usize = 64 * 1024 * 1024;

/// Percorso dell'exe da avviare dopo l'installazione.
pub static RESTART: OnceLock<PathBuf> = OnceLock::new();
static CHECKING: AtomicBool = AtomicBool::new(false);

#[derive(Debug, PartialEq)]
pub struct Manifest {
    pub version: String,
    pub url: String,
    pub sha256: [u8; 32],
    pub notes: String,
}

// ---------------------------------------------------------------- logica pura

pub struct Url<'a> {
    pub secure: bool,
    pub host: &'a str,
    pub port: u16,
    pub path: &'a str,
}

pub fn split_url(url: &str) -> Option<Url<'_>> {
    let (secure, rest) = match url.strip_prefix("https://") {
        Some(rest) => (true, rest),
        None => (false, url.strip_prefix("http://")?),
    };
    let rest = rest.split('#').next()?;
    let (authority, path) = match rest.find('/') {
        Some(i) => (&rest[..i], &rest[i..]),
        None => (rest, "/"),
    };
    if authority.is_empty() || authority.contains('@') || authority.contains('[') {
        return None;
    }
    let (host, port) = match authority.split_once(':') {
        Some((host, port)) => (host, port.parse().ok()?),
        None => (authority, if secure { 443 } else { 80 }),
    };
    if host.is_empty() {
        return None;
    }
    Some(Url { secure, host, port, path })
}

/// HTTPS obbligatorio. HTTP è ammesso solo verso questo computer, per le prove.
pub fn allowed(url: &str) -> bool {
    split_url(url).is_some_and(|u| u.secure || matches!(u.host, "localhost" | "127.0.0.1"))
}

fn version_parts(version: &str) -> Option<Vec<u64>> {
    version.trim().split('.').map(|part| part.parse().ok()).collect()
}

/// Confronto numerico: 0.10.0 è più recente di 0.9.0.
pub fn newer(candidate: &str, current: &str) -> bool {
    let (Some(mut a), Some(mut b)) = (version_parts(candidate), version_parts(current)) else { return false };
    let len = a.len().max(b.len());
    a.resize(len, 0);
    b.resize(len, 0);
    a > b
}

pub fn hex_decode(text: &str) -> Option<Vec<u8>> {
    let text = text.trim().as_bytes();
    if text.len() % 2 != 0 {
        return None;
    }
    text.chunks(2).map(|pair| u8::from_str_radix(std::str::from_utf8(pair).ok()?, 16).ok()).collect()
}

#[cfg(test)]
pub fn hex_encode(data: &[u8]) -> String {
    data.iter().map(|b| format!("{b:02x}")).collect()
}

pub fn sha256(data: &[u8]) -> [u8; 32] {
    Sha256::digest(data).into()
}

/// Verifica la firma, poi legge il manifest. Nessun dato non firmato viene usato.
pub fn verify(manifest: &[u8], signature: &str, public_key: &str) -> Result<Manifest, String> {
    let key: [u8; 32] = hex_decode(public_key)
        .and_then(|k| k.try_into().ok())
        .ok_or("La chiave pubblica dell'aggiornamento non è configurata.")?;
    let key = VerifyingKey::from_bytes(&key).map_err(|_| "La chiave pubblica dell'aggiornamento non è valida.")?;
    let signature: [u8; 64] =
        hex_decode(signature).and_then(|s| s.try_into().ok()).ok_or("La firma dell'aggiornamento non è leggibile.")?;
    key.verify_strict(manifest, &Signature::from_bytes(&signature))
        .map_err(|_| "La firma dell'aggiornamento non è valida.")?;

    let data: serde_json::Value = serde_json::from_slice(manifest).map_err(|_| "Il manifest non è un JSON valido.")?;
    let field = |name: &str| data.get(name).and_then(|v| v.as_str()).map(str::to_string);
    let version = field("version").filter(|v| version_parts(v).is_some()).ok_or("Versione mancante o non valida.")?;
    let url = field("url").filter(|u| allowed(u)).ok_or("Indirizzo dell'exe mancante o non sicuro.")?;
    let sha256 = field("sha256")
        .and_then(|h| hex_decode(&h))
        .and_then(|h| h.try_into().ok())
        .ok_or("Hash SHA-256 mancante o non valido.")?;
    let notes = field("notes").unwrap_or_default();
    Ok(Manifest { version, url, sha256, notes })
}

// ---------------------------------------------------------------- rete e file

fn manifest_url() -> String {
    std::env::var(URL_ENV).ok().filter(|u| !u.trim().is_empty()).unwrap_or_else(|| DEFAULT_URL.to_string())
}

fn get(url: &str, max: usize) -> Result<Vec<u8>, String> {
    if !allowed(url) {
        return Err(format!("Indirizzo non sicuro: {url}"));
    }
    win::http_get(url, max)
}

/// `Ok(None)`: nessuna versione più recente.
fn fetch() -> Result<Option<Manifest>, String> {
    let url = manifest_url();
    let manifest = get(&url, MANIFEST_MAX)?;
    let signature = get(&format!("{url}.sig"), SIGNATURE_MAX)?;
    let signature = String::from_utf8(signature).map_err(|_| "La firma dell'aggiornamento non è leggibile.")?;
    let manifest = verify(&manifest, &signature, PUBLIC_KEY)?;
    Ok(newer(&manifest.version, CURRENT).then_some(manifest))
}

fn sibling(exe: &Path, suffix: &str) -> PathBuf {
    let mut name = exe.as_os_str().to_owned();
    name.push(suffix);
    PathBuf::from(name)
}

/// Scarica, verifica e sostituisce l'exe. Ritorna il percorso da riavviare.
fn install(manifest: &Manifest) -> Result<PathBuf, String> {
    let data = get(&manifest.url, EXE_MAX)?;
    if sha256(&data) != manifest.sha256 {
        return Err("Il file scaricato non corrisponde al manifest firmato.".into());
    }
    let exe = std::env::current_exe().map_err(|_| "Percorso del programma sconosciuto.")?;
    let new = sibling(&exe, ".new");
    let old = sibling(&exe, ".old");
    let denied = |_| format!("Impossibile scrivere nella cartella del programma:\n{}", exe.parent().unwrap_or(&exe).display());

    fs::write(&new, &data).map_err(denied)?;
    let _ = fs::remove_file(&old);
    // un exe in esecuzione non si sovrascrive, ma si rinomina
    if let Err(error) = fs::rename(&exe, &old) {
        let _ = fs::remove_file(&new);
        return Err(denied(error));
    }
    if let Err(error) = fs::rename(&new, &exe) {
        let _ = fs::rename(&old, &exe);
        let _ = fs::remove_file(&new);
        return Err(denied(error));
    }
    Ok(exe)
}

/// Elimina l'exe precedente. Il vecchio processo può impiegare un attimo a chiudersi.
fn cleanup() {
    let Ok(exe) = std::env::current_exe() else { return };
    let old = sibling(&exe, ".old");
    for _ in 0..20 {
        if !old.exists() || fs::remove_file(&old).is_ok() {
            break;
        }
        sleep(Duration::from_millis(500));
    }
    let _ = fs::remove_file(sibling(&exe, ".new"));
}

// ---------------------------------------------------------------- flusso

fn check(window: usize) {
    match fetch() {
        Err(error) => win::message(&format!("Controllo aggiornamenti non riuscito.\n\n{error}"), true),
        Ok(None) => win::message(&format!("Hai già l'ultima versione ({CURRENT})."), false),
        Ok(Some(manifest)) => {
            let notes: String = manifest.notes.chars().take(600).collect();
            let notes = if notes.is_empty() { String::new() } else { format!("\n\n{notes}") };
            let question = format!(
                "È disponibile la versione {} (attuale {CURRENT}).{notes}\n\nInstallarla ora? Il programma si riavvierà.",
                manifest.version
            );
            if !win::ask(&question) {
                return;
            }
            match install(&manifest) {
                Ok(exe) => {
                    let _ = RESTART.set(exe);
                    win::quit(window);
                }
                Err(error) => win::message(&format!("Aggiornamento non riuscito.\n\n{error}"), true),
            }
        }
    }
}

/// Dal menu della tray. Un solo controllo alla volta, fuori dal thread dell'hook.
pub fn check_now(window: usize) {
    if CHECKING.swap(true, SeqCst) {
        return;
    }
    std::thread::spawn(move || {
        check(window);
        CHECKING.store(false, SeqCst);
    });
}

/// All'avvio elimina solo i resti di un aggiornamento precedente. Nessun controllo in rete.
pub fn start() {
    std::thread::spawn(cleanup);
}

#[cfg(test)]
mod tests {
    use super::*;
    use ed25519_dalek::{Signer, SigningKey};

    fn key() -> SigningKey {
        SigningKey::from_bytes(&[7; 32])
    }

    fn public() -> String {
        hex_encode(key().verifying_key().as_bytes())
    }

    fn sign(body: &str) -> String {
        hex_encode(&key().sign(body.as_bytes()).to_bytes())
    }

    fn manifest(version: &str, url: &str) -> String {
        format!(r#"{{"version":"{version}","url":"{url}","sha256":"{}","notes":"Novità"}}"#, hex_encode(&sha256(b"exe")))
    }

    #[test]
    fn versions_compare_numerically() {
        assert!(newer("0.10.0", "0.9.0"));
        assert!(newer("0.1.1", "0.1.0"));
        assert!(newer("1.0", "0.9.9"));
        assert!(!newer("0.1.0", "0.1.0"));
        assert!(!newer("0.1", "0.1.0"));
        assert!(!newer("0.0.9", "0.1.0"));
        assert!(!newer("abc", "0.1.0"));
    }

    #[test]
    fn urls_require_https_except_local() {
        assert!(allowed("https://example.com/latest.json"));
        assert!(allowed("http://localhost:8000/latest.json"));
        assert!(allowed("http://127.0.0.1/latest.json"));
        assert!(!allowed("http://example.com/latest.json"));
        assert!(!allowed("ftp://example.com/latest.json"));
        assert!(!allowed("https://user@example.com/"));
        let url = split_url("https://example.com:8443/a/b?x=1#frag").unwrap();
        assert_eq!((url.secure, url.host, url.port, url.path), (true, "example.com", 8443, "/a/b?x=1"));
        assert_eq!(split_url("http://localhost").unwrap().path, "/");
    }

    #[test]
    fn valid_signature_is_accepted() {
        let body = manifest("0.2.0", "https://example.com/te.exe");
        let found = verify(body.as_bytes(), &sign(&body), &public()).unwrap();
        assert_eq!(found.version, "0.2.0");
        assert_eq!(found.sha256, sha256(b"exe"));
        assert_eq!(found.notes, "Novità");
    }

    #[test]
    fn tampered_manifest_is_rejected() {
        let body = manifest("0.2.0", "https://example.com/te.exe");
        let signature = sign(&body);
        for tampered in [body.replace("0.2.0", "9.9.9"), body.replace("example.com", "evil.com")] {
            assert!(verify(tampered.as_bytes(), &signature, &public()).is_err());
        }
        let other = hex_encode(SigningKey::from_bytes(&[8; 32]).verifying_key().as_bytes());
        assert!(verify(body.as_bytes(), &signature, &other).is_err());
        assert!(verify(body.as_bytes(), "zz", &public()).is_err());
        assert!(verify(body.as_bytes(), &signature, "PUBLIC_KEY_PLACEHOLDER").is_err());
    }

    #[test]
    fn signed_but_unsafe_manifest_is_rejected() {
        let body = manifest("0.2.0", "http://example.com/te.exe");
        assert!(verify(body.as_bytes(), &sign(&body), &public()).is_err());
        let body = manifest("nuova", "https://example.com/te.exe");
        assert!(verify(body.as_bytes(), &sign(&body), &public()).is_err());
    }
}
