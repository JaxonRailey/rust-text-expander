//! Text Expander per Windows.
//!
//! Il thread principale possiede hook di tastiera e icona nella tray.
//! Un thread di lavoro riconosce la scorciatoia e inietta il testo, così la
//! callback dell'hook resta immediata.
#![windows_subsystem = "windows"]

mod js;
mod logic;
mod update;
mod win;

use std::{
    cell::RefCell,
    fs,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering::SeqCst},
        mpsc::{self, Receiver, Sender},
    },
    time::SystemTime,
};

/// true mentre stiamo iniettando: i tasti digitati nel frattempo sono ignorati
pub static BUSY: AtomicBool = AtomicBool::new(false);
/// true dopo un'espansione: il buffer va svuotato
pub static RESET: AtomicBool = AtomicBool::new(false);
pub static ENABLED: AtomicBool = AtomicBool::new(true);

const BUFFER_MAX: usize = 256;

const DEFAULT_CONFIG: &str = include_str!("../config/config.json");
const DEFAULT_FUNCTIONS: &str = include_str!("../config/functions.js");

pub enum Key {
    Char(char),
    Space,
    Backspace,
    Reset,
}

thread_local! {
    static TYPED: RefCell<(String, Option<Sender<String>>)> = RefCell::new(Default::default());
}

/// Chiamata dall'hook per ogni tasto: deve restare velocissima.
pub fn on_key(key: Key) {
    TYPED.with_borrow_mut(|(buffer, sender)| {
        if RESET.swap(false, SeqCst) {
            buffer.clear();
        }
        match key {
            Key::Char(c) => buffer.push(c),
            Key::Space => {
                if ENABLED.load(SeqCst) {
                    if let Some(sender) = sender {
                        let _ = sender.send(buffer.clone());
                    }
                }
                buffer.push(' ');
            }
            Key::Backspace => {
                buffer.pop();
            }
            Key::Reset => buffer.clear(),
        }
        if buffer.chars().count() > BUFFER_MAX {
            buffer.remove(0);
        }
    });
}

fn worker(dir: PathBuf, window: usize, jobs: Receiver<String>) {
    let config_path = dir.join("config.json");
    let mut config = logic::Config::default();
    let mut mtime: Option<SystemTime> = None;
    let mut js = js::Js::new(dir.join("functions.js"));

    for buffer in jobs {
        // ricarica solo quando serve: nessun polling a riposo
        if let Ok(modified) = fs::metadata(&config_path).and_then(|m| m.modified()) {
            if mtime != Some(modified) {
                if let Ok(text) = fs::read_to_string(&config_path) {
                    mtime = Some(modified);
                    // config rotta: teniamo quella già caricata
                    if let Some(new) = logic::Config::parse(&text) {
                        config = new;
                    }
                }
            }
        }
        let Some((action, erase)) = logic::find(&config, &buffer) else { continue };
        let text = match action {
            logic::Action::Text(text) => text,
            logic::Action::Js { name, params } => match js.call(&name, &params) {
                Some(text) => text,
                None => continue,
            },
        };
        let (text, back) = logic::finish(&text);
        BUSY.store(true, SeqCst);
        win::replace(window, erase, &text, back);
        RESET.store(true, SeqCst);
        BUSY.store(false, SeqCst);
    }
}

fn create_if_missing(path: &Path, content: &str) {
    if !path.exists() {
        let _ = fs::write(path, content);
    }
}

pub fn ensure_files(dir: &Path) {
    create_if_missing(&dir.join("config.json"), DEFAULT_CONFIG);
    create_if_missing(&dir.join("functions.js"), DEFAULT_FUNCTIONS);
}

fn main() {
    // cartella di config.json e functions.js: primo argomento, o quella dell'exe
    let dir = std::env::args_os()
        .nth(1)
        .map(PathBuf::from)
        .or_else(|| std::env::current_exe().ok()?.parent().map(Path::to_path_buf))
        .unwrap_or_default();

    if !win::single_instance() {
        return;
    }
    ensure_files(&dir);
    update::start();

    let (sender, jobs) = mpsc::channel();
    TYPED.with_borrow_mut(|typed| typed.1 = Some(sender));
    win::run(dir, |dir, window| {
        std::thread::spawn(move || worker(dir, window, jobs));
    });

    // aggiornamento installato: avvia la nuova versione con gli stessi argomenti
    if let Some(exe) = update::RESTART.get() {
        win::release_instance();
        let _ = std::process::Command::new(exe).args(std::env::args_os().skip(1)).spawn();
    }
}
