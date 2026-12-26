//! Reads the names that a JavaScript or TypeScript project makes up for its own
//! folders, from `paths` in `tsconfig.json` or `imports` in `package.json`.

use std::sync::LazyLock;

use regex::{Captures, Regex};
use serde_json::Value;

/// A name to import by and what it stands for, each with at most one `*` for
/// whatever is there. The second is a path from the folder the file is in.
pub type Alias = (String, String);

/// Whether a file has settings for TypeScript, by its name.
pub(crate) fn is_settings(name: &str) -> bool {
    (name.starts_with("tsconfig") || name.starts_with("jsconfig")) && name.ends_with(".json")
}

/// The names that a file with settings makes up, or `package.json`.
pub(crate) fn aliases(text: &str) -> Vec<Alias> {
    // What's broken makes up nothing.
    let Ok(all) = serde_json::from_str::<Value>(&plain_json(text)) else {
        return Vec::new();
    };
    let mut found = Vec::new();
    let options = &all["compilerOptions"];
    let base = options["baseUrl"].as_str();
    let mut add = |name: &str, target: &str| {
        if name.matches('*').count() <= 1 && target.matches('*').count() <= 1 {
            found.push((name.to_string(), target.to_string()));
        }
    };
    for (name, targets) in options["paths"].as_object().into_iter().flatten() {
        for target in targets.as_array().into_iter().flatten() {
            if let Some(target) = target.as_str() {
                add(name, &format!("{}/{target}", base.unwrap_or(".")));
            }
        }
    }
    if let Some(base) = base {
        add("*", &format!("{base}/*"));
    }
    for (name, target) in all["imports"].as_object().into_iter().flatten() {
        leaves(target, &mut |target| add(name, target));
    }
    found
}

/// Every text in here. There can be one for each way that a package is used.
fn leaves(value: &Value, see: &mut dyn FnMut(&str)) {
    match value {
        Value::String(text) => see(text),
        Value::Array(all) => all.iter().for_each(|v| leaves(v, see)),
        Value::Object(all) => all.values().for_each(|v| leaves(v, see)),
        _ => {}
    }
}

/// Settings may have comments, and commas after the last of a list. JSON may not.
fn plain_json(text: &str) -> String {
    // (?s) lets the dot stand for new lines too. Texts in quotes are matched so that
    // nothing within them is.
    static EXTRA: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r#"(?s)"(?:\\.|[^"\\])*"|//[^\n]*|/\*.*?\*/"#).expect("it's a proper pattern")
    });
    static COMMA: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r#"(?s)"(?:\\.|[^"\\])*"|,\s*[}\]]"#).expect("it's a proper pattern")
    });
    let text = text.trim_start_matches('\u{feff}');
    let text = EXTRA.replace_all(text, |c: &Captures| match c[0].starts_with('"') {
        true => c[0].to_string(),
        false => " ".to_string(),
    });
    let text = COMMA.replace_all(&text, |c: &Captures| match c[0].starts_with('"') {
        true => c[0].to_string(),
        false => c[0][1..].to_string(),
    });
    text.into_owned()
}

/// What a name stands for by this alias, if it's one of those it's for.
pub(crate) fn apply((name, target): &Alias, path: &str) -> Option<String> {
    let Some((before, after)) = name.split_once('*') else {
        return (name == path).then(|| target.clone());
    };
    let middle = path.strip_prefix(before)?.strip_suffix(after)?;
    Some(target.replacen('*', middle, 1))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_settings_as_people_write_them() {
        let text = r##"{
            // The "@ui/*" folder
            "compilerOptions": { /* all */
                "baseUrl": "src",
                "paths": {
                    "@ui/*": ["ui/*", "../old/ui/*",],
                    "url": ["http://not-a-comment, ]"],
                },
            },
        }"##;
        let found = aliases(text);
        let found: Vec<_> = found.iter().map(|(a, b)| (&**a, &**b)).collect();
        let expected = [
            ("@ui/*", "src/ui/*"),
            ("@ui/*", "src/../old/ui/*"),
            ("url", "src/http://not-a-comment, ]"),
            ("*", "src/*"),
        ];
        assert_eq!(found, expected);
        let package = r##"{ "imports": { "#db": { "node": "./db.js", "default": "./web.js" } } }"##;
        assert_eq!(aliases(package).len(), 2);
        for broken in ["", "{", "[1]", "{\"compilerOptions\": 3}", "\"\\"] {
            assert_eq!(aliases(broken), []);
        }
    }

    #[test]
    fn names_stand_for_paths() {
        let alias = |a: &str, b: &str| (a.to_string(), b.to_string());
        let ui = alias("@ui/*", "./src/ui/*");
        assert_eq!(apply(&ui, "@ui/a/b").as_deref(), Some("./src/ui/a/b"));
        assert_eq!(apply(&ui, "@uix/a"), None);
        assert_eq!(apply(&alias("a*a", "x"), "a"), None);
        assert_eq!(apply(&alias("lib", "l.ts"), "lib").as_deref(), Some("l.ts"));
        assert_eq!(apply(&alias("lib", "l.ts"), "lib/x"), None);
    }
}
