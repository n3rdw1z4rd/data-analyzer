//! Finds what a Rust file uses: in `mod` and `use` lines, and by paths written where
//! they're needed, such as `ignore::WalkBuilder::new()`.

use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::sync::LazyLock;

use regex::Regex;

use crate::imports::Import;

/// Declares a pattern, prepared the first time it's used.
macro_rules! pattern {
    ($name:ident = $pattern:expr) => {
        static $name: LazyLock<Regex> =
            LazyLock::new(|| Regex::new($pattern).expect("it's a proper pattern"));
    };
}

// (?m) lets ^ match at the start of every line.
pattern!(MOD_FILE = r"(?m)^\s*(?:pub(?:\([^)]*\))?\s+)?mod\s+(?:r#)?(\w+)\s*;");
pattern!(MOD_HERE = r"\bmod\s+(?:r#)?(\w+)\s*\{");
pattern!(USE = r"(?m)^\s*(?:pub(?:\([^)]*\))?\s+)?use\s+([^;]+);");
// At least two names, of which the first isn't a type: those come from a `use`.
pattern!(PATH = r"\b[a-z_]\w*(?:\s*::\s*(?:r#)?[A-Za-z_]\w*)+");

pattern!(CRATE = r"\bextern\s+crate\s+(?:r#)?(\w+)(?:\s+as\s+(\w+))?\s*;");

/// Crates that come with the language.
const BUILT_IN: [&str; 3] = ["std", "core", "alloc"];

/// Everything a file uses, as it's written. May have the same more than once.
pub(crate) fn imports(text: &str) -> Vec<Import> {
    let code = only_code(text);
    let first = |pattern: &Regex| -> Vec<String> {
        let found = pattern.captures_iter(&code);
        found.map(|c| c[1].to_string()).collect()
    };
    let files = first(&MOD_FILE);
    let modules = modules(&code);
    let mut found: Vec<Import> = files.iter().cloned().map(Import::Module).collect();

    // What `use` gives a short name to, and where those lines are.
    let mut known: HashMap<String, Vec<String>> = HashMap::new();
    let mut lines: Vec<Range<usize>> = Vec::new();
    for c in USE.captures_iter(&code) {
        let (line, tree) = (c.get_match(), &c[1]);
        // The line may begin with white space from before a module's bracket.
        let at = line.end();
        lines.push(line.range());
        expand(tree, &[], &mut |name, short| {
            let Some(name) = seen_from_file(name, depth(&modules, at)) else {
                return;
            };
            if let Some(short) = short {
                known.insert(short, name.clone());
            }
            found.push(Import::Name(name));
        });
    }

    for c in CRATE.captures_iter(&code) {
        let name = vec![c[1].to_string()];
        if let Some(short) = c.get(2) {
            known.insert(short.as_str().into(), name.clone());
        }
        found.push(Import::Name(name));
    }

    // Modules written in this same file lead nowhere else.
    let here: HashSet<String> = first(&MOD_HERE).into_iter().collect();
    // Both come in order, so the lines are passed by once.
    let mut lines = lines.into_iter().peekable();
    for path in PATH.find_iter(&code) {
        while lines.next_if(|l| l.end <= path.start()).is_some() {}
        let is_in_use = lines.peek().is_some_and(|l| l.contains(&path.start()));
        if is_in_use || !is_whole(&code[..path.start()]) {
            continue;
        }
        let mut names: Vec<String> = Vec::new();
        for name in path.as_str().split("::") {
            let name = name.trim().trim_start_matches("r#");
            names.push(name.into());
            // What's in a type is in the same file as the type.
            if name.starts_with(char::is_uppercase) {
                break;
            }
        }
        let start = names[0].as_str();
        let whole = if ["crate", "self", "super"].contains(&start) {
            seen_from_file(names, depth(&modules, path.start()))
        } else if let Some(before) = known.get(start) {
            Some([before, &names[1..]].concat())
        } else if files.iter().any(|f| f == start) {
            Some([&["self".to_string()], &names[..]].concat())
        } else {
            let is_known = here.contains(start) || BUILT_IN.contains(&start);
            (!is_known).then_some(names)
        };
        found.extend(whole.map(Import::Name));
    }
    found
}

/// Whether a path begins where a match does, rather than being the end of a longer
/// one, or saying who may see something.
fn is_whole(before: &str) -> bool {
    let before = before.trim_end();
    if before.ends_with("(in") {
        return false;
    }
    match before.strip_suffix("::") {
        // `::name` is a crate, but `Type::name` and `<T>::name` go on.
        Some(rest) => !rest.ends_with(|c: char| c.is_alphanumeric() || ['_', '>'].contains(&c)),
        None => true,
    }
}

/// Where the modules are that have their code in this file.
fn modules(code: &str) -> Vec<Range<usize>> {
    let mut found = Vec::new();
    let mut starts = MOD_HERE.find_iter(code).map(|m| m.end() - 1).peekable();
    // For every open bracket, where it is if a module begins there.
    let mut open: Vec<Option<usize>> = Vec::new();
    for (at, c) in code.bytes().enumerate() {
        match c {
            b'{' => open.push(starts.next_if_eq(&at)),
            b'}' => found.extend(open.pop().flatten().map(|start| start..at)),
            _ => {}
        }
    }
    found
}

/// How many modules within the file a place is in.
fn depth(modules: &[Range<usize>], at: usize) -> usize {
    modules.iter().filter(|m| m.contains(&at)).count()
}

/// What a path from some modules deep means for the file as a whole. `None` if it
/// leads to something in one of those modules.
fn seen_from_file(mut names: Vec<String>, depth: usize) -> Option<Vec<String>> {
    if names[0] == "self" && depth > 0 {
        names.remove(0);
        if names.first().is_none_or(|n| n != "super") {
            return None;
        }
    }
    let ups = names.iter().take_while(|n| *n == "super").count();
    if ups == 0 || depth == 0 {
        return Some(names);
    }
    if ups < depth {
        return None;
    }
    names.drain(..depth);
    if ups == depth {
        names.insert(0, "self".into());
    }
    Some(names)
}

/// The same text with spaces for everything in comments and quotes.
fn only_code(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut code = bytes.to_vec();
    let is_word = |b: u8| b.is_ascii_alphanumeric() || b == b'_' || b >= 0x80;
    let mut at = 0;
    while at < bytes.len() {
        let rest = &bytes[at..];
        let is_new_word = at == 0 || !is_word(bytes[at - 1]);
        let length = match rest[0] {
            b'/' if rest.starts_with(b"//") => rest.iter().position(|&b| b == b'\n'),
            b'/' if rest.starts_with(b"/*") => Some(comment(rest)),
            b'"' => Some(quoted(rest)),
            b'r' | b'b' | b'c' if is_new_word => match raw(rest) {
                Some(length) => Some(length),
                None => {
                    at += 1;
                    continue;
                }
            },
            b'\'' => match character(&text[at..]) {
                Some(length) => Some(length),
                None => {
                    at += 1;
                    continue;
                }
            },
            _ => {
                at += 1;
                continue;
            }
        };
        let end = length.map_or(bytes.len(), |l| (at + l).min(bytes.len()));
        for b in &mut code[at..end] {
            // Lines stay lines.
            if *b != b'\n' {
                *b = b' ';
            }
        }
        at = end;
    }
    // Only whole characters were replaced, but files can hold anything.
    String::from_utf8_lossy(&code).into_owned()
}

/// How long a comment between `/*` and `*/` is. There can be others in it.
fn comment(text: &[u8]) -> usize {
    let (mut at, mut depth) = (0, 0);
    while at < text.len() {
        if text[at..].starts_with(b"/*") {
            depth += 1;
            at += 2;
        } else if text[at..].starts_with(b"*/") {
            depth -= 1;
            at += 2;
            if depth == 0 {
                break;
            }
        } else {
            at += 1;
        }
    }
    at
}

/// How long a text in quotes is.
fn quoted(text: &[u8]) -> usize {
    let mut at = 1;
    while at < text.len() {
        match text[at] {
            b'\\' => at += 2,
            b'"' => return at + 1,
            _ => at += 1,
        }
    }
    at
}

/// How long a raw text such as `r#"…"#` is, if one begins here.
fn raw(text: &[u8]) -> Option<usize> {
    let letters = [&b"br"[..], b"cr", b"r"];
    let start = letters.into_iter().find(|l| text.starts_with(l))?.len();
    let hashes = text[start..].iter().take_while(|&&b| b == b'#').count();
    let inside = start + hashes + 1;
    if text.get(inside - 1) != Some(&b'"') {
        return None;
    }
    let mut end = vec![b'"'];
    end.resize(hashes + 1, b'#');
    let length = text[inside..].windows(end.len()).position(|w| w == end);
    Some(length.map_or(text.len(), |l| inside + l + end.len()))
}

/// How long a character in quotes is. `None` for a lifetime such as `'a`.
fn character(text: &str) -> Option<usize> {
    let mut chars = text.char_indices().skip(1);
    let (_, first) = chars.next()?;
    if first == '\\' {
        // Whatever comes right after belongs to it, even a quote.
        chars.next()?;
        let end = chars.take(12).find(|&(_, c)| c == '\'');
        return end.map(|(at, _)| at + 1);
    }
    let (at, second) = chars.next()?;
    (second == '\'').then_some(at + 1)
}

/// Take apart what's imported, such as `a::{b, c::{d, e as f}}`. Gives each path and
/// the name it goes by from then on, if it has one.
fn expand(tree: &str, before: &[String], found: &mut dyn FnMut(Vec<String>, Option<String>)) {
    // Deep nesting comes only from files made to cause trouble.
    if before.len() > 32 {
        return;
    }
    let mut depth = 0;
    let mut start = 0;
    let mut pieces = Vec::new();
    for (i, c) in tree.char_indices() {
        match c {
            '{' => depth += 1,
            '}' => depth -= 1,
            ',' if depth == 0 => {
                pieces.push(&tree[start..i]);
                start = i + 1;
            }
            _ => {}
        }
    }
    pieces.push(&tree[start..]);
    for piece in pieces {
        let (names, inside) = match piece.split_once('{') {
            Some((names, rest)) => (names, rest.rsplit_once('}').map(|r| r.0)),
            None => (piece, None),
        };
        let mut whole = before.to_vec();
        let mut short = None;
        for name in names.split("::") {
            let mut words = name.split_whitespace();
            let name = words.next().unwrap_or("").trim_start_matches("r#");
            let other = words.nth(1).map(String::from);
            if !name.is_empty() && name != "*" {
                whole.push(name.into());
            }
            // In `a::{self}` that's what it's in.
            short = match name {
                "*" | "" => None,
                "self" => other.or_else(|| before.last().cloned()),
                name => other.or_else(|| Some(name.into())),
            };
        }
        match inside {
            Some(inside) => expand(inside, &whole, found),
            None if !whole.is_empty() && !names.trim().is_empty() => {
                // A `self` at the end adds nothing.
                if whole.len() > 1 && whole.last().is_some_and(|n| n == "self") {
                    whole.pop();
                }
                found(whole, short);
            }
            None => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(text: &str) -> Vec<String> {
        let show = |i: &Import| match i {
            Import::Module(name) => format!("mod {name}"),
            Import::Name(names) => names.join("."),
            other => format!("{other:?}"),
        };
        let mut found: Vec<String> = imports(text).iter().map(show).collect();
        found.sort();
        found.dedup();
        found
    }

    #[test]
    fn takes_lines_that_import_apart() {
        let text = "mod a;\npub(crate) mod b;\nmod tests {}\n\
                    use crate::{x::{self, Y as Z}, w::*};\npub use super::q;\n";
        let expected = [
            "crate.w",
            "crate.x",
            "crate.x.Y",
            "mod a",
            "mod b",
            "super.q",
        ];
        assert_eq!(found(text), expected);
    }

    #[test]
    fn finds_paths_within_code() {
        let text = "fn f(a: &ignore::types::Types) -> ::other::X<'a> {\n\
                    let b = crate::y::new::<my::T>();\n\
                    std::mem::swap(a, b); u32::from(1); Vec::<u8>::new();\n\
                    Kind::part::<T>(); <T as a::Trait>::go::on(); }\n\
                    pub(in crate::z) fn g() {}\n#[derive(serde::Serialize)]\nstruct S;";
        let expected = [
            "a.Trait",
            "crate.y.new",
            "ignore.types.Types",
            "my.T",
            "other.X",
            "serde.Serialize",
            "u32.from",
        ];
        assert_eq!(found(text), expected);
    }

    #[test]
    fn follows_short_names() {
        let text = "mod own;\nmod here { pub fn x() {} }\n\
                    use crate::flags::{self, low as l};\nuse grep::Matcher;\nextern crate my_db as db;\n\
                    fn f() { flags::hi::go(); l::Args::new(); own::go(); here::x(); Matcher::new(); db::open::now(); }";
        let expected = [
            "crate.flags",
            "crate.flags.hi.go",
            "crate.flags.low",
            "crate.flags.low.Args",
            "grep.Matcher",
            "mod own",
            "my_db",
            "my_db.open.now",
            "self.own.go",
        ];
        assert_eq!(found(text), expected);
    }

    #[test]
    fn leaves_out_comments_and_quotes() {
        let text = "// a::b\n/* c::d /* e::f */ g::h */\n/// [`i::j`]\n\
                    const X: &str = \"k::l \\\" m::n\";\n\
                    const Y: &str = r#\"o::p \" q::r\"#; // '\n\
                    fn f<'a>(x: &'a char) { ['\"', '\\'', '\\u{1f600}', 'é', '{']; yes::it::is(); }\n\
                    const Z: &[u8] = br\"s::t\"; /* never closed u::v";
        assert_eq!(found(text), ["yes.it.is"]);
        // Broken off anywhere, it still doesn't panic.
        for end in (0..text.len()).filter(|&i| text.is_char_boundary(i)) {
            imports(&text[..end]);
        }
    }

    #[test]
    fn knows_what_super_is_within_the_file() {
        let text = "fn f() {\n    use super::a::X;\n    super::b::go();\n}\n\
                    mod tests {\n    use super::*;\n    use super::c::Y;\n\
                    fn g() { super::d::go(); super::super::e::go(); self::no::go(); }\n\
                    mod deeper {\n    fn h() { super::no::go(); super::super::i::go(); }\n}\n}\n\
                    fn after() { super::j::go(); }";
        let expected = [
            "self",
            "self.c.Y",
            "self.d.go",
            "self.i.go",
            "super.a.X",
            "super.b.go",
            "super.e.go",
            "super.j.go",
        ];
        assert_eq!(found(text), expected);
    }
}
