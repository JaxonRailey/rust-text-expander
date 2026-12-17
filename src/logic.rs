//! Logica pura: configurazione, riconoscimento della scorciatoia, segnaposto.

use std::collections::HashMap;

pub const CURSOR: &str = "{$}";

#[derive(Default)]
pub struct Config {
    pub prefix: String,
    pub shortcuts: HashMap<String, String>,
}

impl Config {
    pub fn parse(text: &str) -> Option<Config> {
        // il Blocco note può salvare con il BOM
        let data: serde_json::Value = serde_json::from_str(text.trim_start_matches('\u{feff}')).ok()?;
        let data = data.as_object()?;
        let prefix = data.get("prefix").and_then(|p| p.as_str()).unwrap_or(":").to_string();
        let shortcuts = data
            .get("shortcuts")
            .and_then(|s| s.as_object())
            .map(|s| s.iter().filter_map(|(k, v)| Some((k.clone(), v.as_str()?.to_string()))).collect())
            .unwrap_or_default();
        Some(Config { prefix, shortcuts })
    }
}

#[derive(Debug, PartialEq)]
pub enum Action {
    Text(String),
    Js { name: String, params: Vec<String> },
}

/// `buffer` è quanto digitato prima dello spazio di conferma.
/// Ritorna l'azione e il numero di caratteri da cancellare (spazio incluso).
pub fn find(config: &Config, buffer: &str) -> Option<(Action, usize)> {
    if config.prefix.is_empty() {
        return None;
    }
    let token = &buffer[buffer.rfind(&config.prefix)?..];
    let mut parts = token[config.prefix.len()..].split('-');
    let base = parts.next()?;
    let params: Vec<&str> = parts.collect();
    let value = config.shortcuts.get(base)?;
    let erase = token.chars().count() + 1;

    if let Some(name) = value.strip_prefix("js:") {
        let params = params.iter().map(|p| p.to_string()).collect();
        return Some((Action::Js { name: name.trim().to_string(), params }, erase));
    }
    // un template ha bisogno di parametri, una scorciatoia statica non li accetta
    if has_placeholder(value) == params.is_empty() {
        return None;
    }
    let text = if params.is_empty() { value.clone() } else { fill(value, &params) };
    Some((Action::Text(text), erase))
}

/// Se `s` inizia con `{N}` ritorna N e la lunghezza del segnaposto.
fn placeholder(s: &str) -> Option<(usize, usize)> {
    let rest = s.strip_prefix('{')?;
    let end = rest.find(|c: char| !c.is_ascii_digit())?;
    if end == 0 || !rest[end..].starts_with('}') {
        return None;
    }
    Some((rest[..end].parse().unwrap_or(0), end + 2))
}

fn has_placeholder(s: &str) -> bool {
    s.match_indices('{').any(|(i, _)| placeholder(&s[i..]).is_some())
}

/// Sostituisce {1}, {2}, ... in un solo passaggio.
fn fill(template: &str, params: &[&str]) -> String {
    let mut out = String::new();
    let mut rest = template;
    while let Some(i) = rest.find('{') {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        match placeholder(rest) {
            Some((n, len)) => {
                out.push_str(n.checked_sub(1).and_then(|n| params.get(n)).copied().unwrap_or(""));
                rest = &rest[len..];
            }
            None => {
                out.push('{');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// Applica {$}. Ritorna il testo da incollare e
/// quante volte premere freccia sinistra dopo l'incolla.
pub fn finish(text: &str) -> (String, usize) {
    let (mut out, back) = match text.split_once(CURSOR) {
        None => (text.to_string(), 0),
        Some((before, after)) => {
            let after = after.replace(CURSOR, "");
            let back = after.replace("\r\n", "\n").chars().count();
            (format!("{before}{after}"), back)
        }
    };
    // le app Windows si aspettano \r\n negli appunti
    out = out.replace("\r\n", "\n").replace('\n', "\r\n");
    (out, back)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config() -> Config {
        Config::parse(
            r#"{"prefix": ":", "shortcuts": {
                "sign": "Mario", "eli": "hai {1} anni, {2}{9}", "somma": "js: somma", "è": "sì"}}"#,
        )
        .unwrap()
    }

    fn text(buffer: &str) -> Option<(String, usize)> {
        match find(&config(), buffer)? {
            (Action::Text(t), n) => Some((t, n)),
            _ => None,
        }
    }

    #[test]
    fn static_shortcut() {
        assert_eq!(text("ciao :sign"), Some(("Mario".into(), 6)));
        assert_eq!(text(":sign-1"), None);
        assert_eq!(text("sign"), None);
        assert_eq!(text(":"), None);
        assert_eq!(text(":boh"), None);
    }

    #[test]
    fn non_ascii_counts_characters() {
        assert_eq!(text(":è"), Some(("sì".into(), 3)));
    }

    #[test]
    fn template() {
        assert_eq!(text(":eli-12"), Some(("hai 12 anni, ".into(), 8)));
        assert_eq!(text(":eli-{2}-x").unwrap().0, "hai {2} anni, x");
        assert_eq!(text(":eli"), None);
    }

    #[test]
    fn javascript() {
        let action = Action::Js { name: "somma".into(), params: vec!["3".into(), "4".into()] };
        assert_eq!(find(&config(), ":somma-3-4"), Some((action, 11)));
    }

    #[test]
    fn placeholders_and_cursor() {
        assert_eq!(finish("a{$}bè{$}"), ("abè".into(), 2));
        assert_eq!(finish("a{$}\r\nb\nc"), ("a\r\nb\r\nc".into(), 4));
    }

    #[test]
    fn config_with_bom_or_broken() {
        assert!(Config::parse("\u{feff}{\"shortcuts\": {}}").is_some());
        assert!(Config::parse("{").is_none());
    }
}
