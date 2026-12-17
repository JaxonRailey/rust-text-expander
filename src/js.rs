//! Funzioni utente in functions.js, eseguite con QuickJS e ricaricate a caldo.

use rquickjs::{function::Rest, Context, Function, Runtime, Value};
use std::{fs, path::PathBuf, time::SystemTime};

pub struct Js {
    path: PathBuf,
    mtime: Option<SystemTime>,
    context: Option<Context>,
}

impl Js {
    pub fn new(path: PathBuf) -> Self {
        Js { path, mtime: None, context: None }
    }

    fn reload(&mut self) {
        let Ok(mtime) = fs::metadata(&self.path).and_then(|m| m.modified()) else { return };
        if self.mtime == Some(mtime) {
            return;
        }
        let Ok(code) = fs::read_to_string(&self.path) else { return };
        self.mtime = Some(mtime);
        let Ok(context) = Runtime::new().and_then(|rt| Context::full(&rt)) else { return };
        // se functions.js ha un errore teniamo l'ultima versione valida
        if context.with(|ctx| ctx.eval::<(), _>(code).is_ok()) {
            self.context = Some(context);
        }
    }

    /// Chiama name(...params); se fallisce riprova senza argomenti.
    pub fn call(&mut self, name: &str, params: &[String]) -> Option<String> {
        self.reload();
        self.context.as_ref()?.with(|ctx| {
            let function: Function = ctx.globals().get(name).ok()?;
            let result: Value = match function.call((Rest(params.to_vec()),)) {
                Ok(v) => v,
                Err(_) => {
                    ctx.catch();
                    function.call(()).ok()?
                }
            };
            if result.is_undefined() || result.is_null() {
                return None;
            }
            let to_string: Function = ctx.globals().get("String").ok()?;
            to_string.call((result,)).ok()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bundled_functions() {
        let mut js = Js::new(PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/config/functions.js")));
        let mut call = |name: &str, params: &[&str]| {
            js.call(name, &params.iter().map(|p| p.to_string()).collect::<Vec<_>>())
        };
        assert_eq!(call("sum", &["3", "4", "5"]).as_deref(), Some("12"));
        assert_eq!(call("sum", &["0,1", "0,2"]).as_deref(), Some("0.3"));
        assert_eq!(call("vat", &["100"]).as_deref(), Some("122.00"));
        assert_eq!(call("discount", &["20", "150"]).as_deref(), Some("120.00"));
        assert_eq!(call("discount", &["12,5", "80"]).as_deref(), Some("70.00"));
        for name in ["vat", "sum", "discount", "non_esiste"] {
            assert_eq!(call(name, &[]), None, "{name}");
        }
    }

    /// config.json e functions.js sono i file di partenza di ogni utente.
    #[test]
    fn bundled_shortcuts_all_work() {
        use crate::logic::{find, Action, Config};

        let config = Config::parse(include_str!("../config/config.json")).expect("config.json non valido");
        let mut js = Js::new(PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/config/functions.js")));
        // l'esempio scritto in _help
        assert!(find(&config, ":meet-lunedì-15.00").is_some());
        for key in config.shortcuts.keys() {
            // prima senza parametri, poi con due
            let action = find(&config, &format!(":{key}")).or_else(|| find(&config, &format!(":{key}-2-3")));
            match action {
                Some((Action::Text(text), _)) => assert!(!text.is_empty(), "{key}"),
                Some((Action::Js { name, params }, _)) => {
                    let out = js.call(&name, &params).or_else(|| js.call(&name, &["2".into(), "3".into()]));
                    assert!(out.is_some_and(|o| !o.contains("NaN")), "{key}");
                }
                None => panic!("{key} non si espande"),
            }
        }
    }
}
