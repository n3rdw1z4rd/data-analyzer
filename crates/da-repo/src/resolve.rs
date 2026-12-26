//! Works out which of a repository's files an import means.
//!
//! Without building the code this can't always be known. Where several files fit
//! equally well, none is chosen: a missing link is better than a wrong one.

use std::collections::HashMap;

use crate::aliases::{Alias, apply};
use crate::imports::{Contents, Import, Language, language};

/// A repository's files at one moment, ready for looking up imports.
pub struct Resolver<'a> {
    paths: Vec<&'a str>,
    by_path: HashMap<&'a str, u32>,
    /// By the last part of the path, in lower case.
    by_name: HashMap<String, Vec<u32>>,
    /// The same without its ending.
    by_stem: HashMap<String, Vec<u32>>,
    /// By what they call themselves, in lower case.
    declared: HashMap<String, Vec<u32>>,
    /// Folders with a name of their own, from files such as `package.json`.
    packages: HashMap<&'a str, Vec<u32>>,
    /// Names that projects make up for what's in them, by the folder with the settings.
    /// Those that say the most come first.
    aliases: HashMap<&'a str, Vec<&'a Alias>>,
    /// Go files that aren't tests, by folder.
    go: HashMap<&'a str, Vec<u32>>,
}

/// The folder of a path, without a slash at its end.
pub fn folder_of(path: &str) -> &str {
    path.rsplit_once('/').map_or("", |(folder, _)| folder)
}

/// The last part of a path.
fn name_of(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

/// Follow a path from a folder. `None` if it leaves the repository.
fn join(folder: &str, path: &str) -> Option<String> {
    let mut parts: Vec<&str> = folder.split('/').filter(|p| !p.is_empty()).collect();
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            _ => parts.push(part),
        }
    }
    Some(parts.join("/"))
}

/// A folder and all those it's in, closest first. The last is the top, "".
fn upwards(folder: &str) -> impl Iterator<Item = &str> {
    std::iter::successors(Some(folder), |f| (!f.is_empty()).then(|| folder_of(f)))
}

/// Files that come with every C compiler. A repository can have some with the same
/// names, for tests or for systems that lack them.
const STANDARD: [&str; 24] = [
    "assert.h",
    "complex.h",
    "ctype.h",
    "errno.h",
    "fenv.h",
    "float.h",
    "inttypes.h",
    "limits.h",
    "locale.h",
    "math.h",
    "memory.h",
    "setjmp.h",
    "signal.h",
    "stdarg.h",
    "stdatomic.h",
    "stdbool.h",
    "stddef.h",
    "stdint.h",
    "stdio.h",
    "stdlib.h",
    "string.h",
    "strings.h",
    "time.h",
    "wchar.h",
];

/// Endings that may be left out in JavaScript and TypeScript.
const SCRIPT: [&str; 11] = [
    ".ts", ".tsx", ".d.ts", ".mts", ".cts", ".js", ".jsx", ".mjs", ".vue", ".svelte", ".json",
];
const SCRIPT_INDEX: [&str; 4] = ["/index.ts", "/index.tsx", "/index.js", "/index.jsx"];

impl<'a> Resolver<'a> {
    /// Prepare these files, with what's in each.
    pub fn new(files: &[(&'a str, Option<&'a Contents>)]) -> Self {
        let mut all = Self {
            paths: files.iter().map(|f| f.0).collect(),
            by_path: HashMap::new(),
            by_name: HashMap::new(),
            by_stem: HashMap::new(),
            declared: HashMap::new(),
            packages: HashMap::new(),
            aliases: HashMap::new(),
            go: HashMap::new(),
        };
        for (i, (path, contents)) in files.iter().enumerate() {
            let i = i as u32;
            all.by_path.insert(path, i);
            let name = name_of(path).to_lowercase();
            let stem = name.split('.').next().unwrap_or("").to_string();
            all.by_stem.entry(stem).or_default().push(i);
            all.by_name.entry(name).or_default().push(i);
            for own in contents.iter().flat_map(|c| &c.declares) {
                if language(path) == Some(Language::Package) {
                    all.packages.entry(own).or_default().push(i);
                } else {
                    all.declared.entry(own.to_lowercase()).or_default().push(i);
                }
            }
            let made_up = contents.iter().flat_map(|c| &c.aliases);
            for alias in made_up {
                all.aliases.entry(folder_of(path)).or_default().push(alias);
            }
            if path.ends_with(".go") && !path.ends_with("_test.go") {
                all.go.entry(folder_of(path)).or_default().push(i);
            }
        }
        for made_up in all.aliases.values_mut() {
            // Whole names first, then by how much is before the "*".
            let says = |a: &&Alias| a.0.find('*').unwrap_or(usize::MAX);
            made_up.sort_by_key(|a| std::cmp::Reverse(says(a)));
        }
        all
    }

    /// The files that an import in the file `from` means, if it's any of these.
    pub fn find(&self, from: &str, import: &Import) -> Vec<u32> {
        let Some(kind) = language(from) else {
            return Vec::new();
        };
        if let (Language::Go, Import::Path(path)) = (kind, import) {
            return self.go_package(from, path);
        }
        let found = match import {
            Import::Path(path) => self.path(kind, from, path),
            Import::System(path) => self.system(from, path),
            Import::Module(name) => self.rust_module(from, name),
            Import::Name(parts) => self.name(kind, from, parts),
            Import::Relative(up, parts) => self.relative(kind, from, *up, parts),
        };
        // Importing itself means that something was misunderstood.
        let found = found.filter(|&i| self.paths[i as usize] != from);
        found.into_iter().collect()
    }

    fn at(&self, path: &str) -> Option<u32> {
        self.by_path.get(path).copied()
    }

    /// The first of several endings that gives a file.
    fn with(&self, path: &str, endings: &[&str]) -> Option<u32> {
        endings.iter().find_map(|e| self.at(&format!("{path}{e}")))
    }

    /// Of several files, the one with most of its path in common with `from`.
    /// `None` if there are more of those.
    fn closest(&self, from: &str, files: impl Iterator<Item = u32>) -> Option<u32> {
        let from: Vec<&str> = folder_of(from).split('/').collect();
        let mut best: Option<(usize, u32)> = None;
        let mut is_tied = false;
        for i in files {
            let other = folder_of(self.paths[i as usize]).split('/');
            let shared = other.zip(&from).take_while(|(a, b)| a == *b).count();
            match best {
                Some((most, _)) if shared < most => {}
                Some((most, _)) if shared == most => is_tied = true,
                _ => {
                    best = Some((shared, i));
                    is_tied = false;
                }
            }
        }
        best.filter(|_| !is_tied).map(|(_, i)| i)
    }

    /// The closest file whose path ends in `path`, ignoring upper and lower case as
    /// Windows does.
    fn ending_in(&self, from: &str, path: &str) -> Option<u32> {
        let path = join("", path.trim_start_matches("../"))?.to_lowercase();
        let named = self.by_name.get(name_of(&path))?;
        let fits = |i: &u32| {
            let whole = self.paths[*i as usize].to_lowercase();
            let before = whole.strip_suffix(&*path);
            before.is_some_and(|b| b.is_empty() || b.ends_with('/'))
        };
        self.closest(from, named.iter().copied().filter(fits))
    }

    /// The closest file with a name, whatever its ending, in certain languages.
    fn called(&self, from: &str, name: &str, languages: &[Language]) -> Option<u32> {
        let name = name.to_lowercase();
        let fits = |i: &u32| {
            let kind = language(self.paths[*i as usize]);
            kind.is_some_and(|k| languages.contains(&k))
        };
        let own = self.declared.get(&name).into_iter().flatten().copied();
        let by_name = || {
            let same = self.by_stem.get(&name).into_iter().flatten().copied();
            self.closest(from, same.filter(fits))
        };
        self.closest(from, own.filter(fits)).or_else(by_name)
    }

    fn path(&self, kind: Language, from: &str, path: &str) -> Option<u32> {
        let folder = folder_of(from);
        let near = join(folder, path);
        let near = near.as_deref();
        let exact = || self.at(near?);
        match kind {
            Language::Script => self.script(from, path),
            Language::Css => {
                let near = near?;
                // Sass files that are only parts have a "_" before their name.
                let part = join(folder_of(near), &format!("_{}", name_of(near)))?;
                let endings = ["", ".scss", ".sass", ".less", ".css"];
                let found = self.with(near, &endings);
                found.or_else(|| self.with(&part, &endings))
            }
            Language::Html if path.starts_with('/') => {
                let tops = ["", "public", "static", "www", "src"];
                tops.iter().find_map(|top| self.at(&join(top, path)?))
            }
            Language::Html | Language::Zig => exact(),
            Language::Dart => match path.strip_prefix("package:") {
                Some(rest) => self.ending_in(from, &format!("lib/{}", rest.split_once('/')?.1)),
                None => exact(),
            },
            Language::Ruby => {
                let path = path.strip_suffix(".rb").unwrap_or(path);
                let in_lib = |f| self.at(&join(f, &format!("lib/{path}.rb"))?);
                upwards(folder).find_map(in_lib)
            }
            _ => exact().or_else(|| self.ending_in(from, path)),
        }
    }

    fn script(&self, from: &str, path: &str) -> Option<u32> {
        let is_typed = [".ts", ".tsx", ".mts", ".cts"]
            .iter()
            .any(|e| from.ends_with(e));
        let try_at = |path: &str| {
            // TypeScript is imported by the name it has once it's JavaScript.
            let original = || {
                let (base, ending) = path.rsplit_once('.')?;
                match ending {
                    "js" | "jsx" => self.with(base, &[".ts", ".tsx"]),
                    "mjs" => self.with(base, &[".mts"]),
                    "cjs" => self.with(base, &[".cts"]),
                    _ => None,
                }
            };
            // If both are there, TypeScript means its own.
            let first = is_typed.then(original).flatten();
            let found = first.or_else(|| self.at(path));
            let found = found.or_else(|| self.with(path, &SCRIPT));
            let found = found.or_else(original);
            found.or_else(|| self.with(path, &SCRIPT_INDEX))
        };
        let folder = folder_of(from);
        if path.starts_with('.') {
            return try_at(&join(folder, path)?);
        }
        // Names the project made up, by the closest settings that lead somewhere. That
        // way it doesn't matter which settings extend which.
        let made_up = upwards(folder).find_map(|f| {
            let mut all = self.aliases.get(f)?.iter();
            all.find_map(|alias| try_at(&join(f, &apply(alias, path)?)?))
        });
        if made_up.is_some() {
            return made_up;
        }
        // Short for the folder with the sources, by custom.
        if let Some(rest) = path.strip_prefix("@/").or(path.strip_prefix("~/")) {
            return upwards(folder).find_map(|f| {
                let in_source = try_at(&join(f, &format!("src/{rest}"))?);
                in_source.or_else(|| try_at(&join(f, rest)?))
            });
        }
        // Another package of the same repository, as "name" or "@scope/name".
        let parts: Vec<&str> = path.split('/').collect();
        let length = if path.starts_with('@') { 2 } else { 1 };
        let own = parts.get(..length)?.join("/");
        let package = self.packages.get(&*own).into_iter().flatten().copied();
        if let Some(package) = self.closest(from, package) {
            let folder = folder_of(self.paths[package as usize]);
            let rest = parts[length..].join("/");
            let places = match rest.is_empty() {
                true => vec!["src/index".into(), "index".into(), "src/main".into()],
                false => vec![rest.clone(), format!("src/{rest}")],
            };
            let found = places.iter().find_map(|p| try_at(&join(folder, p)?));
            return found.or(Some(package));
        }
        // From the folder with the sources, which some projects set up.
        (parts.len() > 1).then(|| {
            upwards(folder).find_map(|f| {
                let found = try_at(&join(f, path)?);
                found.or_else(|| try_at(&join(f, &format!("src/{path}"))?))
            })
        })?
    }

    /// C's `<file.h>` is mostly from elsewhere, so be stricter.
    fn system(&self, from: &str, path: &str) -> Option<u32> {
        if STANDARD.contains(&path) {
            return None;
        }
        let found = self.ending_in(from, path)?;
        let folder = folder_of(self.paths[found as usize]);
        let is_for_others = folder
            .split('/')
            .any(|f| ["include", "inc", "includes"].contains(&f));
        (path.contains('/') || is_for_others).then_some(found)
    }

    /// Go imports a folder, which means all files in it.
    fn go_package(&self, from: &str, path: &str) -> Vec<u32> {
        let find = || {
            // The longest name wins, for modules within modules.
            let mut modules: Vec<&str> = self.packages.keys().copied().collect();
            modules.retain(|m| {
                path.strip_prefix(m)
                    .is_some_and(|r| r.is_empty() || r.starts_with('/'))
            });
            let module = modules.into_iter().max_by_key(|m| m.len())?;
            let file = self.closest(from, self.packages[module].iter().copied())?;
            let folder = join(folder_of(self.paths[file as usize]), &path[module.len()..])?;
            self.go.get(&*folder)
        };
        find().cloned().unwrap_or_default()
    }

    /// Where the submodules of a Rust file are.
    fn rust_below(&self, file: &str) -> String {
        let folder = folder_of(file);
        let is_top = ["mod.rs", "lib.rs", "main.rs", "build.rs"].contains(&name_of(file));
        let is_alone = ["tests", "examples", "benches", "bin"].contains(&name_of(folder));
        if is_top || is_alone {
            return folder.into();
        }
        file.strip_suffix(".rs").unwrap_or(file).into()
    }

    fn rust_module(&self, from: &str, name: &str) -> Option<u32> {
        let below = join(&self.rust_below(from), name)?;
        self.with(&below, &[".rs", "/mod.rs"])
    }

    /// The file for the module whose submodules are in `folder`.
    fn rust_top(&self, folder: &str) -> Option<u32> {
        self.with(folder, &["/mod.rs", ".rs", "/lib.rs", "/main.rs"])
            .or_else(|| {
                self.with("", &["lib.rs", "main.rs"])
                    .filter(|_| folder.is_empty())
            })
    }

    /// Follow names down from a folder of modules, as far as there are files.
    fn rust_walk(&self, folder: &str, names: &[String]) -> Option<u32> {
        let mut best = None;
        let mut folder = folder.to_string();
        for name in names {
            folder = join(&folder, name)?;
            match self.with(&folder, &[".rs", "/mod.rs"]) {
                Some(found) => best = Some(found),
                None => break,
            }
        }
        best
    }

    fn rust(&self, from: &str, parts: &[String]) -> Option<u32> {
        let below = self.rust_below(from);
        let (first, rest) = parts.split_first()?;
        match first.as_str() {
            "crate" => {
                let has_top = |f: &&str| {
                    let file = |name| self.at(&join(f, name).unwrap_or_default()).is_some();
                    file("lib.rs") || file("main.rs")
                };
                let top = upwards(folder_of(from)).find(has_top)?;
                self.rust_walk(top, rest).or_else(|| {
                    let file = |name| self.at(&join(top, name)?);
                    file("lib.rs").or_else(|| file("main.rs"))
                })
            }
            "self" => self.rust_walk(&below, rest),
            "super" => {
                let ups = parts.iter().take_while(|p| *p == "super").count();
                let above = upwards(&below).nth(ups)?;
                let found = self.rust_walk(above, &parts[ups..]);
                found.or_else(|| self.rust_top(above))
            }
            name => {
                // Another crate here, whose name may have been written with "-".
                let dashed = name.replace('_', "-");
                let named = [name, &dashed]
                    .into_iter()
                    .find_map(|n| self.packages.get(n));
                if let Some(package) = named.and_then(|p| self.closest(from, p.iter().copied())) {
                    let folder = folder_of(self.paths[package as usize]);
                    let source = join(folder, "src")?;
                    let found = self.rust_walk(&source, rest);
                    return found.or_else(|| self.with(&source, &["/lib.rs", "/main.rs"]));
                }
                self.rust_walk(&below, parts)
            }
        }
    }

    /// A Python module below a folder. The last names may be things in it.
    fn python(&self, folder: &str, parts: &[String]) -> Option<u32> {
        let endings = [".py", "/__init__.py", ".pyi"];
        (1..=parts.len()).rev().find_map(|length| {
            let path = join(folder, &parts[..length].join("/"))?;
            self.with(&path, &endings)
        })
    }

    fn name(&self, kind: Language, from: &str, parts: &[String]) -> Option<u32> {
        // The path these names stand for, leaving out some at the end.
        let suffix = |leave_out: usize, endings: &[&str]| {
            let path = parts.get(..parts.len().checked_sub(leave_out)?)?.join("/");
            let find = |e: &&str| self.ending_in(from, &format!("{path}{e}"));
            endings.iter().find_map(find)
        };
        let last = parts.last()?;
        match kind {
            Language::Rust => self.rust(from, parts),
            // Packages aren't searched for whole names, only the folders they're in.
            // Or `import json` would find a json.py that's beside it.
            Language::Python => upwards(folder_of(from))
                .filter(|f| {
                    self.at(&join(f, "__init__.py").unwrap_or_default())
                        .is_none()
                })
                .find_map(|f| {
                    let found = self.python(f, parts);
                    found.or_else(|| self.python(&join(f, "src")?, parts))
                }),
            Language::Java => {
                let endings = [".java", ".kt", ".scala", ".groovy"];
                // A name alone says too little.
                let most = parts.len().saturating_sub(1).min(3);
                (0..most).find_map(|out| suffix(out, &endings))
            }
            Language::Php => {
                // The first names often stand for a folder with another name.
                let find = |skip: usize| {
                    let path = parts[skip..].join("/");
                    self.ending_in(from, &format!("{path}.php"))
                };
                (0..parts.len().saturating_sub(1)).find_map(find)
            }
            Language::Perl => suffix(0, &[".pm"]),
            Language::Lua => suffix(0, &[".lua", "/init.lua"]),
            Language::Cobol => self.called(from, last, &[Language::Cobol]),
            Language::Fortran => self.called(from, last, &[Language::Fortran]),
            Language::Pascal => self.called(from, last, &[Language::Pascal]),
            Language::Ada => (0..parts.len()).find_map(|out| {
                let name = parts[..parts.len() - out].join("-");
                self.ending_in(from, &format!("{name}.ads"))
            }),
            _ => None,
        }
    }

    fn relative(&self, kind: Language, from: &str, up: usize, parts: &[String]) -> Option<u32> {
        let folder = upwards(folder_of(from)).nth(up.checked_sub(1)?)?;
        if kind == Language::Ruby {
            return self.with(&join(folder, parts.first()?)?, &["", ".rb"]);
        }
        let own = || self.at(&join(folder, "__init__.py")?);
        self.python(folder, parts).or_else(own)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::imports::look;

    /// The links between some files, as "from > to".
    fn links(files: &[(&str, &str)]) -> Vec<String> {
        let contents: Vec<Contents> = files.iter().map(|(p, t)| look(p, t.as_bytes())).collect();
        let all: Vec<_> = files
            .iter()
            .zip(&contents)
            .map(|(f, c)| (f.0, Some(c)))
            .collect();
        let resolver = Resolver::new(&all);
        let mut found = Vec::new();
        for ((path, _), contents) in files.iter().zip(&contents) {
            for i in contents.imports.iter().flat_map(|i| resolver.find(path, i)) {
                found.push(format!("{path} > {}", files[i as usize].0));
            }
        }
        found.sort();
        found.dedup();
        found
    }

    #[test]
    fn typescript() {
        let found = links(&[
            ("package.json", "{\n  \"name\": \"top\"\n}"),
            (
                "app/src/a.ts",
                "import './b.js'\nimport x from '@/lib'\nimport y from '@me/ui'\nimport z from 'react'",
            ),
            (
                "app/src/b.ts",
                "import '../../outside'\nimport '../../../too/far'",
            ),
            ("app/src/lib/index.tsx", "export * from '@me/ui/deep'"),
            ("ui/package.json", "{\n  \"name\": \"@me/ui\"\n}"),
            ("ui/src/index.ts", ""),
            ("ui/src/deep.ts", ""),
        ]);
        assert_eq!(
            found,
            [
                "app/src/a.ts > app/src/b.ts",
                "app/src/a.ts > app/src/lib/index.tsx",
                "app/src/a.ts > ui/src/index.ts",
                "app/src/lib/index.tsx > ui/src/deep.ts",
            ]
        );
    }

    #[test]
    fn typescript_with_names_of_its_own() {
        let found = links(&[
            (
                "tsconfig.base.json",
                "{ // all\n\"compilerOptions\": { \"paths\": {\n\"@x/*\": [\"libs/*/main\"], \"@x/deep\": [\"./deep.ts\"], } } }",
            ),
            (
                "app/tsconfig.json",
                "{ \"compilerOptions\": { \"baseUrl\": \".\" } }",
            ),
            (
                "app/package.json",
                "{ \"imports\": { \"#c\": \"./parts/c.js\" } }",
            ),
            (
                "app/a.ts",
                "import '@x/one'\nimport '@x/deep'\nimport 'parts/b'\nimport '#c'\nimport '@x/none'",
            ),
            ("app/parts/b.ts", "import './both.js'"),
            ("app/parts/both.js", ""),
            ("app/parts/both.ts", ""),
            ("app/parts/c.ts", ""),
            ("app/parts/d.js", "import './both.js'"),
            ("deep.ts", ""),
            ("libs/one/main.ts", ""),
        ]);
        assert_eq!(
            found,
            [
                "app/a.ts > app/parts/b.ts",
                "app/a.ts > app/parts/c.ts",
                "app/a.ts > deep.ts",
                "app/a.ts > libs/one/main.ts",
                "app/parts/b.ts > app/parts/both.ts",
                "app/parts/d.js > app/parts/both.js",
            ]
        );
    }

    #[test]
    fn rust() {
        let found = links(&[
            (
                "one/Cargo.toml",
                "[package]\nname = \"my-one\"\n[lib]\nname = \"my_one\"\n",
            ),
            (
                "one/src/lib.rs",
                "mod a;\npub mod b;\nuse b::c::D;\nuse std::fmt;",
            ),
            (
                "one/src/a.rs",
                "use super::b;\nuse crate::Thing;\nmod tests {\n    use super::*;\n}",
            ),
            ("one/src/b/mod.rs", "mod c;"),
            ("one/src/b/c.rs", "use super::super::a::X;"),
            (
                "two/Cargo.toml",
                "[package]\nname = \"two\"\n[lib]\nname = \"two\"\n",
            ),
            ("two/src/main.rs", "use my_one::{a::Y, Thing};"),
            (
                "two/src/bin/other.rs",
                "fn main() { my_one::b::c::go(); two::go::now(); }",
            ),
            ("two/src/lib.rs", ""),
        ]);
        assert_eq!(
            found,
            [
                "one/src/a.rs > one/src/b/mod.rs",
                "one/src/a.rs > one/src/lib.rs",
                "one/src/b/c.rs > one/src/a.rs",
                "one/src/b/mod.rs > one/src/b/c.rs",
                "one/src/lib.rs > one/src/a.rs",
                "one/src/lib.rs > one/src/b/c.rs",
                "one/src/lib.rs > one/src/b/mod.rs",
                "two/src/bin/other.rs > one/src/b/c.rs",
                "two/src/bin/other.rs > two/src/lib.rs",
                "two/src/main.rs > one/src/a.rs",
                "two/src/main.rs > one/src/lib.rs",
            ]
        );
    }

    #[test]
    fn python_go_and_java() {
        let found = links(&[
            ("src/p/__init__.py", ""),
            (
                "src/p/a.py",
                "from . import b\nfrom .b import thing\nimport p.q.c\nimport os",
            ),
            ("src/p/b.py", "from p.q import c"),
            ("src/p/q/c.py", "from .. import nothing"),
            ("go.mod", "module x.org/m\n"),
            ("main.go", "import \"x.org/m/in\"\nimport \"fmt\""),
            ("in/a.go", ""),
            ("in/b.go", ""),
            ("in/b_test.go", ""),
            (
                "j/src/com/x/A.java",
                "import com.x.y.B;\nimport static com.x.y.B.go;\nimport java.util.List;",
            ),
            ("j/src/com/x/y/B.java", ""),
        ]);
        assert_eq!(
            found,
            [
                "j/src/com/x/A.java > j/src/com/x/y/B.java",
                "main.go > in/a.go",
                "main.go > in/b.go",
                "src/p/a.py > src/p/b.py",
                "src/p/a.py > src/p/q/c.py",
                "src/p/b.py > src/p/q/c.py",
                "src/p/q/c.py > src/p/__init__.py",
            ]
        );
    }

    #[test]
    fn older_languages() {
        let found = links(&[
            (
                "SRC/MAIN.C",
                "#include \"util.h\"\n#include <stdio.h>\n#include \"twice.h\"",
            ),
            ("INC/UTIL.H", ""),
            ("a/twice.h", ""),
            ("b/twice.h", ""),
            ("lib/stdio.h", ""),
            ("pay.cbl", "       COPY EMPREC.\n           CALL 'TAXCALC'."),
            ("copy/EMPREC.cpy", ""),
            ("tax01.cob", "       PROGRAM-ID. TAXCALC."),
            ("grid.f", "      module mesh\n      end"),
            ("run.f90", "use mesh\nuse omp_lib"),
            ("Main.pas", "uses SysUtils, Orders;"),
            ("units/orders.pas", ""),
            ("t.pl", "use My::Db;\nuse strict;"),
            ("lib/My/Db.pm", ""),
        ]);
        assert_eq!(
            found,
            [
                "Main.pas > units/orders.pas",
                "SRC/MAIN.C > INC/UTIL.H",
                "pay.cbl > copy/EMPREC.cpy",
                "pay.cbl > tax01.cob",
                "run.f90 > grid.f",
                "t.pl > lib/My/Db.pm",
            ]
        );
    }
}
