//! Which language a file is in, going by its name.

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
    /// A file about a package: `package.json`, `tsconfig.json`, `Cargo.toml` or `go.mod`.
    Package,
}

/// Whether a file says how TypeScript or JavaScript finds what's imported.
pub fn is_settings(name: &str) -> bool {
    (name.starts_with("tsconfig") || name.starts_with("jsconfig")) && name.ends_with(".json")
}

/// The language a file is in, if it's one whose imports are known.
pub fn language(path: &str) -> Option<Language> {
    use Language::*;
    let name = path.rsplit('/').next().unwrap_or(path);
    if ["package.json", "Cargo.toml", "go.mod"].contains(&name) || is_settings(name) {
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

/// What the languages are called, in alphabetical order. A few that import each other all
/// the time share a name.
pub const NAMES: [&str; 24] = [
    "Ada",
    "Assembler",
    "C and C++",
    "COBOL",
    "CSS",
    "Dart",
    "Fortran",
    "Go",
    "HTML",
    "Java and Kotlin",
    "JavaScript",
    "Lua",
    "Pascal",
    "Perl",
    "PHP",
    "Protocol Buffers",
    "Python",
    "Ruby",
    "Rust",
    "Shell",
    "Svelte",
    "TypeScript",
    "Vue",
    "Zig",
];

/// What the language of a file is called: one of [`NAMES`]. `None` if it can't import
/// anything.
pub fn name_of(path: &str) -> Option<&'static str> {
    use Language::*;
    Some(match language(path)? {
        // They're read the same way, but people tell them apart.
        Script => {
            let ending = path.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
            match ending.as_str() {
                "ts" | "tsx" | "mts" | "cts" => "TypeScript",
                "vue" => "Vue",
                "svelte" => "Svelte",
                _ => "JavaScript",
            }
        }
        Rust => "Rust",
        Python => "Python",
        C => "C and C++",
        Java => "Java and Kotlin",
        Go => "Go",
        Php => "PHP",
        Ruby => "Ruby",
        Perl => "Perl",
        Lua => "Lua",
        Shell => "Shell",
        Css => "CSS",
        Html => "HTML",
        Dart => "Dart",
        Proto => "Protocol Buffers",
        Zig => "Zig",
        Cobol => "COBOL",
        Fortran => "Fortran",
        Pascal => "Pascal",
        Ada => "Ada",
        Assembler => "Assembler",
        // They only say what others mean.
        Package => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn files_have_languages_with_names() {
        let names = ["a/x.tsx", "x.MJS", "x.vue", "x.h", "x.kt"];
        let found = names.map(|n| name_of(n).unwrap());
        assert_eq!(
            found,
            [
                "TypeScript",
                "JavaScript",
                "Vue",
                "C and C++",
                "Java and Kotlin"
            ]
        );
        assert!(found.iter().all(|n| NAMES.contains(n)));
        assert!(
            ["notes.md", "Cargo.toml"]
                .iter()
                .all(|n| name_of(n).is_none())
        );
    }
}
