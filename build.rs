fn main() {
    // icona dell'exe (Esplora file) e della tray
    println!("cargo:rerun-if-changed=resources/icon.ico");
    embed_resource::compile("resources/app.rc", embed_resource::NONE).manifest_optional().unwrap();
}
