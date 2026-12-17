//! Firma degli aggiornamenti. Non entra nell'exe distribuito.
//!
//!   cargo run --release --example sign -- keygen <chiave.secret>
//!   cargo run --release --example sign -- pubkey <chiave.secret>
//!   cargo run --release --example sign -- sign <chiave.secret> <exe> <versione> <url-exe> [note]
//!
//! `sign` scrive `latest.json` e `latest.json.sig` accanto all'exe.

use ed25519_dalek::{Signer, SigningKey};
use sha2::{Digest, Sha256};
use std::{fs, path::Path, process::exit};
use windows_sys::Win32::Security::Cryptography::{BCryptGenRandom, BCRYPT_USE_SYSTEM_PREFERRED_RNG};

fn fail(message: &str) -> ! {
    eprintln!("{message}");
    exit(1);
}

fn hex(data: &[u8]) -> String {
    data.iter().map(|b| format!("{b:02x}")).collect()
}

fn load(path: &str) -> SigningKey {
    let text = fs::read_to_string(path).unwrap_or_else(|_| fail("Chiave privata non leggibile."));
    let text = text.trim();
    let seed: Vec<u8> = (0..text.len())
        .step_by(2)
        .map(|i| text.get(i..i + 2).and_then(|pair| u8::from_str_radix(pair, 16).ok()))
        .collect::<Option<_>>()
        .unwrap_or_else(|| fail("Chiave privata non valida."));
    let seed: [u8; 32] = seed.try_into().unwrap_or_else(|_| fail("Chiave privata non valida."));
    SigningKey::from_bytes(&seed)
}

fn keygen(path: &str) {
    if Path::new(path).exists() {
        fail("Il file esiste già: non lo sovrascrivo.");
    }
    let mut seed = [0u8; 32];
    let status = unsafe { BCryptGenRandom(std::ptr::null_mut(), seed.as_mut_ptr(), 32, BCRYPT_USE_SYSTEM_PREFERRED_RNG) };
    if status != 0 {
        fail("Generatore casuale di Windows non disponibile.");
    }
    if let Some(dir) = Path::new(path).parent() {
        let _ = fs::create_dir_all(dir);
    }
    fs::write(path, hex(&seed)).unwrap_or_else(|_| fail("Impossibile scrivere la chiave."));
    println!("Chiave privata: {path}");
    println!("Chiave pubblica (da copiare in src/update.rs): {}", hex(SigningKey::from_bytes(&seed).verifying_key().as_bytes()));
}

fn sign(key: &str, exe: &str, version: &str, url: &str, notes: &str) {
    if version.split('.').any(|part| part.parse::<u64>().is_err()) {
        fail("Versione non valida: usa numeri separati da punti, es. 0.2.0.");
    }
    if !url.starts_with("https://") {
        eprintln!("Attenzione: l'exe non usa HTTPS. Il programma accetta HTTP solo da localhost.");
    }
    let key = load(key);
    let data = fs::read(exe).unwrap_or_else(|_| fail("Exe non leggibile."));
    let manifest = serde_json::json!({
        "version": version,
        "url": url,
        "sha256": hex(&Sha256::digest(&data)),
        "size": data.len(),
        "notes": notes,
    });
    let body = serde_json::to_string_pretty(&manifest).unwrap();
    let dir = Path::new(exe).parent().unwrap_or(Path::new("."));
    // il programma verifica i byte esatti: il file non va modificato dopo la firma
    fs::write(dir.join("latest.json"), &body).unwrap_or_else(|_| fail("Impossibile scrivere latest.json."));
    fs::write(dir.join("latest.json.sig"), hex(&key.sign(body.as_bytes()).to_bytes()))
        .unwrap_or_else(|_| fail("Impossibile scrivere latest.json.sig."));
    println!("{body}");
    println!("Scritti latest.json e latest.json.sig in {}", dir.display());
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    match args.as_slice() {
        ["keygen", path] => keygen(path),
        ["pubkey", path] => println!("{}", hex(load(path).verifying_key().as_bytes())),
        ["sign", key, exe, version, url] => sign(key, exe, version, url, ""),
        ["sign", key, exe, version, url, notes] => sign(key, exe, version, url, notes),
        _ => fail("Uso: sign keygen <chiave> | pubkey <chiave> | sign <chiave> <exe> <versione> <url-exe> [note]"),
    }
}
