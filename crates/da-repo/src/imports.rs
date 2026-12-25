//! Finds what a file imports, includes or uses, by looking for the lines that say
//! so. That's much less than understanding the language, but it works for code that
//! doesn't compile, and for languages nobody has tools for any more.

use std::sync::LazyLock;

use regex::Regex;

/// A language whose imports are known.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[expect(missing_docs, reason = "they're names of languages")]
pub enum Language {
    Script,
    Rust,
    Python,
    C,
    Java,
    Go,
    Php,
    Ruby,
    Perl,
    Lua,
    Shell,
    Css,
    Html,
    Dart,
    Proto,
    Zig,
    Cobol,
    Fortran,
    Pascal,
    Ada,
    Assembler,
    /// A file that names a package: `package.json`, `Cargo.toml` or `go.mod`.
    Package,
}

/// One import, as it's written.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Import {
    /// A path or name. What it's relative to depends on the language.
    Path(String),
    /// A path in angle brackets, as C has for other people's files.
    System(String),
    /// A file with a module, as in Rust's `mod x;`.
    Module(String),
    /// Something by its full name, with its parts.
    Name(Vec<String>),
    /// The same, from this many folders up: 1 is the file's own.
    Relative(usize, Vec<String>),
}

/// What there is to know about what's in a file.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Contents {
    /// How many lines it has.
    pub lines: u32,
    /// What it imports, each once.
    pub imports: Vec<Import>,
    /// Names it gives to what's in it, that others import it by.
    pub declares: Vec<String>,
}

/// The language a file is in, if it's one whose imports are known.
pub fn language(path: &str) -> Option<Language> {
    use Language::*;
    let name = path.rsplit('/').next().unwrap_or(path);
    if ["package.json", "Cargo.toml", "go.mod"].contains(&name) {
        return Some(Package);
    }
    let extension = name.rsplit_once('.')?.1.to_ascii_lowercase();
    Some(match extension.as_str() {
        "js" | "jsx" | "mjs" | "cjs" | "ts" | "tsx" | "mts" | "cts" | "vue" | "svelte" => Script,
        "rs" => Rust,
        "py" | "pyw" | "pyi" => Python,
        "c" | "h" | "cc" | "cpp" | "cxx" | "c++" | "hh" | "hpp" | "hxx" | "inl" | "ipp" | "m"
        | "mm" | "pc" | "idl" | "rc" => C,
        "java" | "kt" | "kts" | "scala" | "groovy" => Java,
        "go" => Go,
        "php" | "php3" | "php4" | "php5" | "phtml" | "inc" => Php,
        "rb" | "rake" => Ruby,
        "pl" | "pm" | "t" => Perl,
        "lua" => Lua,
        "sh" | "bash" | "ksh" | "zsh" | "csh" => Shell,
        "css" | "scss" | "sass" | "less" => Css,
        "html" | "htm" | "xhtml" | "asp" | "aspx" | "jsp" => Html,
        "dart" => Dart,
        "proto" => Proto,
        "zig" => Zig,
        "cbl" | "cob" | "cpy" | "cobol" => Cobol,
        "f" | "for" | "f77" | "f90" | "f95" | "f03" | "f08" | "ftn" => Fortran,
        "pas" | "pp" | "dpr" | "lpr" => Pascal,
        "ads" | "adb" => Ada,
        "asm" | "s" | "mac" => Assembler,
        _ => return None,
    })
}

/// Text from a file that may be in UTF-16, as Windows programs like to write.
/// `None` if it isn't text.
fn decode(bytes: &[u8]) -> Option<String> {
    let units = |of: fn([u8; 2]) -> u16| {
        let units: Vec<u16> = bytes[2..]
            .as_chunks::<2>()
            .0
            .iter()
            .map(|b| of(*b))
            .collect();
        String::from_utf16_lossy(&units)
    };
    if bytes.starts_with(&[0xff, 0xfe]) {
        return Some(units(u16::from_le_bytes));
    }
    if bytes.starts_with(&[0xfe, 0xff]) {
        return Some(units(u16::from_be_bytes));
    }
    (!bytes.contains(&0)).then(|| String::from_utf8_lossy(bytes).into_owned())
}

/// Declares a function that gives a pattern, prepared the first time it's used.
macro_rules! patterns {
    ($($name:ident = $pattern:expr;)*) => {
        // Rust: a `LazyLock` is filled in the first time it's read, by any thread.
        $(static $name: LazyLock<Regex> =
            LazyLock::new(|| Regex::new($pattern).expect("it's a proper pattern"));)*
    };
}

// (?m) lets ^ match at the start of every line, (?i) ignores upper and lower case.
patterns! {
    SCRIPT_FROM = r#"(?m)^\s*(?:import|export)\b[^;'"`]*?\bfrom\s*['"]([^'"\n]+)['"]"#;
    SCRIPT_BARE = r#"(?m)^\s*import\s*['"]([^'"\n]+)['"]"#;
    SCRIPT_CALL = r#"\b(?:require|import)\(\s*['"]([^'"\n]+)['"]"#;
    RUST_MOD = r"(?m)^\s*(?:pub(?:\([^)]*\))?\s+)?mod\s+(?:r#)?(\w+)\s*;";
    RUST_USE = r"(?m)^\s*(?:pub(?:\([^)]*\))?\s+)?use\s+([^;]+);";
    PYTHON_IMPORT = r"(?m)^\s*import\s+([\w., \t]+)";
    PYTHON_FROM = r"(?m)^\s*from\s+(\.*)([\w.]*)\s+import\s+(\([^)]*\)|[^\n]*)";
    C_INCLUDE = r#"(?m)^\s*#\s*(?:include|import)\s*(?:"([^"\n]+)"|<([^>\n]+)>)"#;
    JAVA = r"(?m)^\s*import\s+(?:static\s+)?([\w.]+\w)\s*(?:;|$|\{|as\b)";
    GO_BLOCK = r"(?ms)^import\s*\((.*?)^\)";
    GO_ONE = r#"(?m)^import\s+(?:[\w.]+\s+)?"([^"\n]+)""#;
    QUOTED = r#""([^"\n]+)""#;
    PHP_FILE = r#"(?im)^[^/#*\n]*?\b(?:require|include)(?:_once)?\b[^'"\n;]*['"]([^'"\n]+)['"]"#;
    PHP_USE = r"(?im)^\s*use\s+(?:function\s+|const\s+)?\\?([\w\\]+)";
    RUBY_NEAR = r#"(?m)^\s*require_relative\s*\(?\s*['"]([^'"\n]+)['"]"#;
    RUBY = r#"(?m)^\s*(?:require|load)\s*\(?\s*['"]([^'"\n]+)['"]"#;
    PERL = r"(?m)^\s*(?:use|require)\s+([A-Za-z]\w*(?:::\w+)*)\s*[;\s(]";
    PERL_FILE = r#"(?m)^\s*(?:require|do)\s*\(?\s*['"]([^'"\n]+)['"]"#;
    LUA = r#"(?m)^[^\n]*?\brequire\s*\(?\s*['"]([^'"\n]+)['"]"#;
    SHELL = r#"(?m)^\s*(?:source|\.)\s+["']?([^\s"';&|]+)"#;
    CSS = r#"(?m)^\s*@(?:import|use|forward)\s+(?:url\()?\s*['"]?([^'")\s;]+)"#;
    HTML = r#"(?i)<(?:script|link|frame|iframe|img)\b[^>]*?\b(?:src|href)\s*=\s*['"]([^'"?#\n]+)"#;
    PATH_IMPORT = r#"(?m)^\s*(?:import|export|part)\s+(?:public\s+|weak\s+)?['"]([^'"\n]+)['"]"#;
    ZIG = r#"@import\("([^"\n]+)"\)"#;
    COBOL_COPY = r#"(?i)\bCOPY\s+['"]?([\w$#@.-]*[\w$#@])"#;
    COBOL_CALL = r#"(?i)\bCALL\s+['"]([\w$#@-]+)['"]"#;
    COBOL_NAME = r#"(?i)\bPROGRAM-ID\s*\.\s*['"]?([\w$#@-]+)"#;
    FORTRAN_USE = r"(?im)^\s*use\b(?:\s*,\s*\w+\s*::)?\s*(?:::)?\s*(\w+)";
    FORTRAN_FILE = r#"(?im)^\s*#?\s*include\s*['"]([^'"\n]+)['"]"#;
    FORTRAN_NAME = r"(?im)^\s*module\s+(\w+)\s*$";
    PASCAL_USES = r"(?ims)^\s*uses\b([^;]+);";
    PASCAL_FILE = r"(?i)\{\$I(?:NCLUDE)?\s+'?([^'}\s]+)";
    ADA = r"(?im)^\s*(?:limited\s+|private\s+)*with\s+([\w.,\s]+);";
    ASSEMBLER = r#"(?im)^\s*[.%#]?include\s+["'<]?([^"'>\s;]+)"#;
    PACKAGE_JSON = r#"(?m)^\s{0,8}"name"\s*:\s*"([^"\n]+)""#;
    CARGO_NAME = r#"(?ms)^\[(?:package|lib)\][^\[]*?^name\s*=\s*"([^"\n]+)""#;
    GO_MODULE = r"(?m)^module\s+(\S+)";
}

/// Look through a file.
pub fn look(path: &str, bytes: &[u8]) -> Contents {
    use Language::*;
    let Some(text) = decode(bytes) else {
        return Contents::default();
    };
    let lines = text.lines().count() as u32;
    let mut imports = Vec::new();
    let mut declares = Vec::new();
    // The first group of every match.
    let all = |pattern: &Regex, text: &str| -> Vec<String> {
        let found = pattern.captures_iter(text);
        found.map(|c| c[1].trim().to_string()).collect()
    };
    let parts = |name: &str, between: &str| -> Vec<String> {
        let parts = name.split(between).map(str::trim);
        parts.filter(|p| !p.is_empty()).map(String::from).collect()
    };
    let mut paths = |patterns: &[&Regex]| {
        for pattern in patterns {
            imports.extend(all(pattern, &text).into_iter().map(Import::Path));
        }
    };
    match language(path) {
        None => {}
        Some(Script) => {
            paths(&[&SCRIPT_FROM, &SCRIPT_BARE]);
            // Several can be on one line, but not on one that's a comment.
            let is_comment = |l: &&str| l.trim_start().starts_with(['*', '/']);
            for line in text.lines().filter(|l| !is_comment(l)) {
                imports.extend(all(&SCRIPT_CALL, line).into_iter().map(Import::Path));
            }
        }
        Some(Css) => paths(&[&CSS]),
        Some(Html) => paths(&[&HTML]),
        Some(Dart | Proto) => paths(&[&PATH_IMPORT]),
        Some(Zig) => paths(&[&ZIG]),
        Some(Shell) => paths(&[&SHELL]),
        Some(Assembler) => paths(&[&ASSEMBLER]),
        Some(Rust) => {
            imports.extend(all(&RUST_MOD, &text).into_iter().map(Import::Module));
            for c in RUST_USE.captures_iter(&text) {
                // Indented, it's within a module written in the same file, as tests
                // often are. Then "super" is this file.
                let is_inside = c[0].trim_start_matches('\n').starts_with([' ', '\t']);
                expand(&c[1], &[], &mut |mut name| {
                    if is_inside && name[0] == "super" {
                        name[0] = "self".into();
                    }
                    imports.push(Import::Name(name));
                });
            }
        }
        Some(Python) => {
            for list in all(&PYTHON_IMPORT, &text) {
                for name in list.split(',') {
                    // Without "as something".
                    let name = name.split_whitespace().next().unwrap_or("");
                    imports.push(Import::Name(parts(name, ".")));
                }
            }
            for c in PYTHON_FROM.captures_iter(&text) {
                let (dots, from) = (c[1].len(), parts(&c[2], "."));
                // A comment may follow, and brackets surround long lists.
                let lines = c[3].lines().map(|l| l.split('#').next().unwrap_or(""));
                let list = lines.collect::<Vec<_>>().join(" ");
                for name in list.trim_matches(['(', ')', ' ']).split(',') {
                    let Some(name) = name.split_whitespace().next() else {
                        continue;
                    };
                    let mut whole = from.clone();
                    whole.push(name.trim_matches(['(', ')']).to_string());
                    imports.push(match dots {
                        0 => Import::Name(whole),
                        _ => Import::Relative(dots, whole),
                    });
                }
            }
        }
        Some(C) => {
            for c in C_INCLUDE.captures_iter(&text) {
                imports.push(match (c.get(1), c.get(2)) {
                    (Some(own), _) => Import::Path(own.as_str().replace('\\', "/")),
                    (_, Some(other)) => Import::System(other.as_str().into()),
                    _ => continue,
                });
            }
        }
        Some(Java) => {
            let names = all(&JAVA, &text).into_iter();
            imports.extend(names.map(|n| Import::Name(parts(&n, "."))));
        }
        Some(Go) => {
            imports.extend(all(&GO_ONE, &text).into_iter().map(Import::Path));
            for block in all(&GO_BLOCK, &text) {
                let lines = block.lines().filter(|l| !l.trim_start().starts_with("//"));
                for line in lines {
                    imports.extend(all(&QUOTED, line).into_iter().map(Import::Path));
                }
            }
        }
        Some(Php) => {
            imports.extend(all(&PHP_FILE, &text).into_iter().map(Import::Path));
            let names = all(&PHP_USE, &text).into_iter();
            imports.extend(names.map(|n| Import::Name(parts(&n, "\\"))));
        }
        Some(Ruby) => {
            let near = all(&RUBY_NEAR, &text).into_iter();
            imports.extend(near.map(|p| Import::Relative(1, vec![p])));
            imports.extend(all(&RUBY, &text).into_iter().map(Import::Path));
        }
        Some(Perl) => {
            imports.extend(all(&PERL_FILE, &text).into_iter().map(Import::Path));
            let names = all(&PERL, &text).into_iter();
            imports.extend(names.map(|n| Import::Name(parts(&n, "::"))));
        }
        Some(Lua) => {
            let names = all(&LUA, &text).into_iter();
            imports.extend(names.map(|n| Import::Name(parts(&n.replace('/', "."), "."))));
        }
        Some(Cobol) => {
            for line in text.lines() {
                // In the old form the seventh column says that a line is a comment.
                let mark = line.chars().nth(6);
                if matches!(mark, Some('*' | '/')) || line.trim_start().starts_with('*') {
                    continue;
                }
                let copied = all(&COBOL_COPY, line).into_iter();
                imports.extend(copied.map(|n| Import::Name(vec![n])));
                let called = all(&COBOL_CALL, line).into_iter();
                imports.extend(called.map(|n| Import::Name(vec![n])));
                declares.extend(all(&COBOL_NAME, line));
            }
        }
        Some(Fortran) => {
            imports.extend(all(&FORTRAN_FILE, &text).into_iter().map(Import::Path));
            let used = all(&FORTRAN_USE, &text).into_iter();
            imports.extend(used.map(|n| Import::Name(vec![n])));
            declares.extend(all(&FORTRAN_NAME, &text));
        }
        Some(Pascal) => {
            imports.extend(all(&PASCAL_FILE, &text).into_iter().map(Import::Path));
            for list in all(&PASCAL_USES, &text) {
                for name in list.split(',') {
                    // Without "in 'file.pas'".
                    let name = name.split_whitespace().next().unwrap_or("");
                    imports.push(Import::Name(vec![name.into()]));
                }
            }
        }
        Some(Ada) => {
            for list in all(&ADA, &text) {
                let names = list.split(',').map(|n| Import::Name(parts(n, ".")));
                imports.extend(names);
            }
        }
        Some(Package) => {
            let pattern: &Regex = match path.rsplit('/').next() {
                Some("package.json") => &PACKAGE_JSON,
                Some("Cargo.toml") => &CARGO_NAME,
                _ => &GO_MODULE,
            };
            declares.extend(all(pattern, &text));
        }
    }
    // A path leads nowhere if it's empty, on the web, or put together while running.
    imports.retain(|i| match i {
        Import::Path(p) | Import::System(p) | Import::Module(p) => {
            !p.is_empty() && !p.contains("://") && !p.contains(['$', '\n', '*'])
        }
        Import::Name(n) | Import::Relative(_, n) => !n.is_empty(),
    });
    imports.sort_unstable();
    imports.dedup();
    Contents {
        lines,
        imports,
        declares,
    }
}

/// Take apart a Rust import such as `a::{b, c::{d, e as f}}`.
fn expand(tree: &str, before: &[String], found: &mut dyn FnMut(Vec<String>)) {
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
        for name in names.split("::") {
            // Without "as something".
            let name = name.split_whitespace().next().unwrap_or("");
            let name = name.trim_start_matches("r#");
            if !name.is_empty() && name != "*" {
                whole.push(name.into());
            }
        }
        match inside {
            Some(inside) => expand(inside, &whole, found),
            None if !whole.is_empty() && !names.trim().is_empty() => found(whole),
            None => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What's found, in short: parts of names with dots between them.
    fn found(path: &str, text: &str) -> Vec<String> {
        let show = |i: &Import| match i {
            Import::Path(p) => p.clone(),
            Import::System(p) => format!("<{p}>"),
            Import::Module(p) => format!("mod {p}"),
            Import::Name(n) => n.join("."),
            Import::Relative(up, n) => format!("{}{}", "^".repeat(*up), n.join(".")),
        };
        look(path, text.as_bytes())
            .imports
            .iter()
            .map(show)
            .collect()
    }

    #[test]
    fn finds_imports_of_newer_languages() {
        let script = "import a, { b,\n c } from './a'\nimport './side.css'\n\
                      export * from \"../lib\"\n// import x from './not'\n\
                      const d = require('d'), e = await import('./lazy')\n";
        assert_eq!(
            found("x.ts", script),
            ["../lib", "./a", "./lazy", "./side.css", "d"]
        );
        let rust = "mod a;\npub(crate) mod b;\nmod tests {}\n\
                    use crate::{x::{self, Y as Z}, w::*};\npub use super::q;\n";
        assert_eq!(
            found("x.rs", rust),
            [
                "mod a",
                "mod b",
                "crate.w",
                "crate.x.Y",
                "crate.x.self",
                "super.q"
            ]
        );
        let python = "import os, a.b as c\nfrom . import d\nfrom ..e import (f,  # why\n  g)\n";
        assert_eq!(found("x.py", python), ["a.b", "os", "^d", "^^e.f", "^^e.g"]);
        let go = "import \"one\"\nimport (\n\t\"m/two\"\n\tx \"m/three\"\n\t// \"no\"\n)\n";
        assert_eq!(found("x.go", go), ["m/three", "m/two", "one"]);
        let java = "import a.b.C;\nimport static a.D.go;\nimport a.all.*;\n";
        assert_eq!(found("X.java", java), ["a.D.go", "a.b.C"]);
        let php = "use App\\Models\\User;\nrequire_once __DIR__ . '/lib/db.php';\n";
        assert_eq!(found("x.php", php), ["/lib/db.php", "App.Models.User"]);
    }

    #[test]
    fn finds_imports_of_older_languages() {
        let c = "#include \"sub\\a.h\"\n  # include <sys/b.h>\n// #include \"no.h\"\n";
        assert_eq!(found("x.c", c), ["sub/a.h", "<sys/b.h>"]);
        let cobol = "000100 IDENTIFICATION DIVISION.\n       PROGRAM-ID. PAYROLL.\n\
                     000200     COPY EMPREC.\n      *    COPY OLDREC.\n           CALL 'TAXCALC' USING X.\n";
        assert_eq!(found("p.cbl", cobol), ["EMPREC", "TAXCALC"]);
        assert_eq!(look("p.cbl", cobol.as_bytes()).declares, ["PAYROLL"]);
        let fortran = "      module grid\n      use, intrinsic :: iso_c_binding\n\
                       C     use nothing\n      use solver, only: step\n      include 'size.inc'\n";
        let names = ["size.inc", "iso_c_binding", "solver"];
        assert_eq!(found("g.f90", fortran), names);
        assert_eq!(look("g.f90", fortran.as_bytes()).declares, ["grid"]);
        let pascal = "unit Main;\nuses SysUtils, Orders in 'src\\Orders.pas';\n{$I config.inc}\n";
        assert_eq!(found("m.pas", pascal), ["config.inc", "Orders", "SysUtils"]);
        assert_eq!(
            found("x.adb", "with Ada.Text_IO, Stacks;\n"),
            ["Ada.Text_IO", "Stacks"]
        );
        let perl = "use strict;\nuse My::Db;\nrequire 'old.pl';\n";
        assert_eq!(found("x.pl", perl), ["old.pl", "My.Db", "strict"]);
    }

    #[test]
    fn copes_with_other_encodings() {
        let wide: Vec<u8> = "\u{feff}#include \"a.h\"\r\n"
            .encode_utf16()
            .flat_map(u16::to_le_bytes)
            .collect();
        let found = look("x.c", &wide);
        assert_eq!(found.imports, [Import::Path("a.h".into())]);
        // Latin-1, and no text at all.
        assert_eq!(look("x.c", b"/* caf\xe9 */\n#include \"b.h\"").lines, 2);
        assert_eq!(look("x.c", b"\x7fELF\0\0"), Contents::default());
    }
}
