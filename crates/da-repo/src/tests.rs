//! Tests with real repositories, made by each system's own program. Those that
//! aren't installed are skipped, unless `DA_REQUIRE_VCS` is set, as it is in CI.

use std::path::{Path, PathBuf};
use std::process::Command;

use da_core::history::LinkSpan;

use da_core::time::DateOrder;

use crate::search::{Query, Texts};
use crate::{Control, Found, Scratch, read};

/// Run something, and stop the test if it fails.
fn run(folder: &Path, line: &[&str], date: Option<&str>) {
    let mut command = Command::new(line[0]);
    command.args(&line[1..]).current_dir(folder);
    // The settings of whoever runs the tests don't matter.
    command
        .env("GIT_CONFIG_GLOBAL", folder.join("none"))
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("HGRCPATH", "");
    if let Some(date) = date {
        command
            .env("GIT_AUTHOR_DATE", date)
            .env("GIT_COMMITTER_DATE", date);
    }
    let output = command.output().unwrap();
    assert!(output.status.success(), "{line:?}: {output:?}");
}

fn has(program: &str) -> bool {
    let is_there = Command::new(program)
        .arg("--version")
        .output()
        .is_ok_and(|o| o.status.success());
    assert!(
        is_there || std::env::var_os("DA_REQUIRE_VCS").is_none(),
        "{program} is missing"
    );
    is_there
}

fn write(folder: &Path, path: &str, text: &str) {
    let path = folder.join(path);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

/// What each version has, and its links, as text.
fn shown(found: &Found, links: &[LinkSpan]) -> Vec<String> {
    let h = &found.history;
    let name = |n: u32| h.names[n as usize].as_str();
    let version = |v: usize| {
        let present = h.present(v);
        let mut files: Vec<&str> = (0..h.names.len())
            .filter(|&n| present[n])
            .map(|n| name(n as u32))
            .collect();
        files.sort_unstable();
        let now = links.iter().filter(|l| l.span.contains(v));
        let mut now: Vec<String> = now
            .map(|l| format!("{}>{}", name(l.ends[0]), name(l.ends[1])))
            .collect();
        now.sort_unstable();
        format!(
            "{}: {} | {}",
            h.versions[v].name,
            files.join(" "),
            now.join(" ")
        )
    };
    (0..h.versions.len()).map(version).collect()
}

/// Search the files as they were at some moment, for the name of one of them.
fn check_search(folder: &Path, found: &Found, time: Option<i64>, expected: &[&str]) {
    let names = &found.history.names;
    let mut calls = Vec::new();
    let texts = Texts::read(folder, names, true, time, &mut |done, all| {
        calls.push((done, all));
        true
    });
    let texts = texts.unwrap();
    assert_eq!(calls.last().unwrap().0, calls.len() - 1);
    let query = Query {
        text: "UTIL.H".into(),
        ..Query::default()
    };
    let finder = query.finder().unwrap();
    let files = texts.count(&finder, || true);
    let names: Vec<&str> = files.iter().map(|f| &*names[f.0 as usize]).collect();
    assert_eq!(names, expected);
    for (file, _) in files {
        let line = &texts.lines(&finder, file, 1)[0];
        assert_eq!(line.text[line.found.clone()].to_lowercase(), "util.h");
    }
    assert!(texts.count(&finder, || false).is_empty());
}

/// Every system goes through the same three days: two files where one includes the
/// other, then a third, then one gets another name and one goes.
fn check(found: &Found, system: &str, keeps_names: bool) {
    assert_eq!(found.repository.system, system);
    found.history.check().unwrap();
    found.repository.check(&found.history).unwrap();
    let main = if keeps_names {
        "src/start.c"
    } else {
        "src/main.c"
    };
    let expected = [
        format!("2001-02-03: {main} src/util.h | {main}>src/util.h"),
        format!("2001-02-04: a b.h.txt {main} src/util.h | {main}>src/util.h"),
        "2001-02-05: b.h.txt src/start.c src/util.h | src/start.c>src/util.h".into(),
    ];
    assert_eq!(shown(found, &found.repository.imports), expected);
    let subjects: Vec<&str> = found
        .repository
        .commits
        .iter()
        .map(|c| c.subject.as_str())
        .collect();
    assert_eq!(subjects, ["First & <best>", "More", "Moved"]);
    // Both changed in the first and second commit, which is often enough here.
    let together = shown(found, &found.repository.together);
    assert!(
        together[1].ends_with(&format!("| {main}>src/util.h")),
        "{together:?}"
    );
    let network = found.history.at(1);
    let main = network.names.iter().position(|n| n == main).unwrap();
    let value = |name: &str| {
        network
            .columns
            .iter()
            .find(|c| c.name == name)
            .unwrap()
            .values
            .show(main as u32)
    };
    assert_eq!(value("commits"), "2");
    assert_eq!(value("people"), "1");
    assert_eq!(value("lines"), "2");
    assert_eq!(value("folder"), "src");
    assert_eq!(value("size"), (MAIN.len() + "int a;\n".len()).to_string());
    assert!(value("last changed").starts_with("2001-02-04"));
    let is_first_day = value("created").starts_with("2001-02-03");
    assert!(is_first_day, "{}", value("created"));
    assert!(!value("main author").is_empty());
    assert_eq!(value("main author"), value("last author"));
}

const MAIN: &str = "#include \"util.h\"\n";

fn first(folder: &Path) {
    write(folder, "src/main.c", MAIN);
    write(folder, "src/util.h", "// one @ two\n");
}

fn second(folder: &Path) {
    write(folder, "src/main.c", &format!("{MAIN}int a;\n"));
    write(folder, "src/util.h", "// one @@ two\nint b;\n");
    write(folder, "a", "will go");
    write(folder, "b.h.txt", "é\n");
}

const DAYS: [&str; 3] = [
    "2001-02-03T10:00:00Z",
    "2001-02-04T10:00:00Z",
    "2001-02-05T10:00:00Z",
];

#[test]
fn git() {
    let top = Scratch::new().unwrap();
    let f = &top.0;
    let commit = |message: &str, day: usize| {
        run(f, &["git", "add", "-A"], None);
        let who = ["-c", "user.name=T", "-c", "user.email=t@example.com"];
        let line = [&["git"], &who[..], &["commit", "-q", "-m", message]].concat();
        run(f, &line, Some(DAYS[day]));
    };
    run(f, &["git", "init", "-q"], None);
    first(f);
    commit("First & <best>", 0);
    second(f);
    commit("More", 1);
    run(f, &["git", "mv", "src/main.c", "src/start.c"], None);
    run(f, &["git", "rm", "-q", "a"], None);
    commit("Moved", 2);
    let found = read(f, true).unwrap();
    check(&found, "Git", true);
    check_search(f, &found, None, &["src/start.c"]);
    // A folder in it is only about what's there.
    let inner = read(&f.join("src"), true).unwrap();
    let mut names = inner.history.names.clone();
    names.sort_unstable();
    assert_eq!(names, ["start.c", "util.h"]);
    let changed = |c: &da_core::repository::Commit| !c.nodes.is_empty();
    assert!(inner.repository.commits.iter().all(changed));
    check_search(&f.join("src"), &inner, None, &["start.c"]);
    let up = read(&f.join("src/.."), true).unwrap();
    assert_eq!(up.history.names, found.history.names);
    // Without the history it's only what's on the disk.
    let control = Some(Control {
        system: "Git",
        is_bare: false,
    });
    assert_eq!(
        (crate::control(f), crate::control(&f.join("src"))),
        (control, control)
    );
    assert!(crate::control(&f.join(".git")).unwrap().is_bare);
    write(f, "new.txt", "");
    let now = read(f, false).unwrap();
    assert!(now.repository.system.is_empty() && now.repository.commits.is_empty());
    assert!(now.history.names.iter().any(|n| n == "new.txt"));
    std::fs::remove_file(f.join("new.txt")).unwrap();
    std::fs::create_dir(f.join("other")).unwrap();
    let why = read(&f.join("other"), true).unwrap_err();
    assert_eq!(why, "Git has no files from this folder");
    // As it was when it was read, even if there's more by now.
    let found = read(f, true).unwrap();
    let last = found.repository.commits.last().unwrap().time;
    write(f, "src/start.c", "int a;\n");
    write(f, "b.h.txt", "util.h");
    run(f, &["git", "add", "-A"], None);
    let who = ["-c", "user.name=T", "-c", "user.email=t@example.com"];
    let line = [&["git"], &who[..], &["commit", "-q", "-m", "Later"]].concat();
    run(f, &line, Some("2001-02-06T10:00:00Z"));
    check_search(f, &found, Some(last), &["src/start.c"]);
    check_search(f, &found, None, &["b.h.txt"]);
    let others = Texts::read(f, &["else".into()], true, None, &mut |_, _| true);
    assert_eq!(others.unwrap_err(), "none of these files are in it");
}

#[test]
fn mercurial() {
    if !has("hg") {
        return;
    }
    let top = Scratch::new().unwrap();
    let f = &top.0;
    let commit = |message: &str, day: usize| {
        let date = DAYS[day].replace('T', " ").replace('Z', " +0000");
        run(
            f,
            &[
                "hg", "commit", "-A", "-q", "-u", "T", "-m", message, "-d", &date,
            ],
            None,
        );
    };
    run(f, &["hg", "init"], None);
    first(f);
    commit("First & <best>", 0);
    second(f);
    commit("More", 1);
    run(f, &["hg", "mv", "src/main.c", "src/start.c"], None);
    run(f, &["hg", "rm", "a"], None);
    commit("Moved", 2);
    let found = read(f, true).unwrap();
    check(&found, "Mercurial", true);
    check_search(f, &found, None, &["src/start.c"]);
}

/// A file address, for paths without anything special.
fn address(path: &Path) -> String {
    format!("file://{}", path.display())
}

#[test]
fn subversion() {
    if !has("svn") {
        return;
    }
    let top = Scratch::new().unwrap();
    let (store, copy) = (top.0.join("store"), top.0.join("copy"));
    run(&top.0, &["svnadmin", "create", "store"], None);
    // Dates can only be set afterwards, and only if a script allows it.
    let hook = store.join("hooks/pre-revprop-change");
    std::fs::write(&hook, "#!/bin/sh\nexit 0\n").unwrap();
    run(&top.0, &["chmod", "+x", hook.to_str().unwrap()], None);
    let url = address(&store);
    let trunk = format!("{url}/trunk");
    run(
        &top.0,
        &["svn", "mkdir", "-q", "-m", "Folders", &trunk],
        None,
    );
    run(&top.0, &["svn", "checkout", "-q", &trunk, "copy"], None);
    let commit = |message: &str, day: usize| {
        run(&copy, &["svn", "add", "-q", "--force", "."], None);
        run(&copy, &["svn", "commit", "-q", "-m", message], None);
        let number = (day + 2).to_string();
        let date = DAYS[day].replace('Z', ".000000Z");
        run(
            &top.0,
            &[
                "svn",
                "propset",
                "-q",
                "--revprop",
                "-r",
                &number,
                "svn:date",
                &date,
                &url,
            ],
            None,
        );
    };
    run(
        &top.0,
        &[
            "svn",
            "propset",
            "-q",
            "--revprop",
            "-r",
            "1",
            "svn:date",
            "2001-02-03T09:00:00.000000Z",
            &url,
        ],
        None,
    );
    first(&copy);
    commit("First & <best>", 0);
    second(&copy);
    commit("More", 1);
    run(
        &copy,
        &["svn", "mv", "-q", "src/main.c", "src/start.c"],
        None,
    );
    run(&copy, &["svn", "rm", "-q", "a"], None);
    commit("Moved", 2);
    run(&copy, &["svn", "update", "-q"], None);
    // Both the working copy and the repository itself.
    for folder in [&copy, &store] {
        let found = read(folder, true).unwrap();
        check(&found, "Subversion", true);
        check_search(folder, &found, None, &["src/start.c"]);
    }
    // Moving a folder moves what's in it.
    run(&copy, &["svn", "mv", "-q", "src", "code"], None);
    run(&copy, &["svn", "commit", "-q", "-m", "Folder"], None);
    let found = read(&copy, true).unwrap();
    assert!(found.history.names.iter().any(|n| n == "code/start.c"));
    assert!(found.history.names.iter().all(|n| !n.starts_with("src/")));
}

#[test]
fn cvs() {
    // Made by hand, so there's no need for the program. The latest text is whole,
    // and earlier ones say how to get back to them.
    let top = Scratch::new().unwrap();
    let f = &top.0;
    let days = ["2001.02.03.10.00", "2001.02.04.10.00", "2001.02.05.10.00"];
    let messages = ["First & <best>\n", "More\n", "Moved\n"];
    // For each revision, latest first: its day, whether it's gone, and its text.
    let master = |path: &str, revisions: &[(usize, bool, &str)]| {
        let count = revisions.len();
        let number = |i: usize| format!("1.{}", count - i);
        let mut text = format!(
            "head\t{};\naccess;\nsymbols;\nlocks; strict;\ncomment\t@ * @;\n\n",
            number(0)
        );
        for (i, (day, is_gone, _)) in revisions.iter().enumerate() {
            let state = if *is_gone { "dead" } else { "Exp" };
            let next = if i + 1 < count {
                number(i + 1)
            } else {
                String::new()
            };
            text += &format!(
                "\n{}\ndate\t{}.0{};\tauthor t;\tstate {state};\nbranches;\nnext\t{next};\n",
                number(i),
                days[*day],
                path.len() % 10
            );
        }
        text += "\n\ndesc\n@@\n";
        for (i, (day, _, body)) in revisions.iter().enumerate() {
            text += &format!(
                "\n\n{}\nlog\n@{}@\ntext\n@{body}@\n",
                number(i),
                messages[*day]
            );
        }
        write(f, path, &text);
    };
    std::fs::create_dir(f.join("CVSROOT")).unwrap();
    write(f, "CVSROOT/modules,v", "not a history");
    let main = "#include \"util.h\"\n";
    master(
        "src/Attic/main.c,v",
        &[
            (2, true, &format!("{main}int a;\n")),
            (1, false, ""),
            (0, false, "d2 1\n"),
        ],
    );
    master("src/start.c,v", &[(2, false, &format!("{main}int a;\n"))]);
    master(
        "src/util.h,v",
        &[
            (1, false, "// one @@@@ two\nint b;\n"),
            (0, false, "d1 2\na2 1\n// one @@ two\n"),
        ],
    );
    master("Attic/a,v", &[(2, true, "will go"), (1, false, "")]);
    master("b.h.txt,v", &[(1, false, "\u{e9}\n")]);
    let found = read(f, true).unwrap();
    check(&found, "CVS", false);
    check_search(f, &found, None, &["src/start.c"]);
    let earlier = found.repository.commits[1].time;
    check_search(f, &found, Some(earlier), &["src/main.c"]);

    // A working copy leads to it, and one of a server says what to do.
    let copy = Scratch::new().unwrap();
    write(&copy.0, "CVS/Root", &format!("{}\n", f.display()));
    write(&copy.0, "CVS/Repository", ".\n");
    assert_eq!(
        read(&copy.0, true).unwrap().history.names,
        found.history.names
    );
    write(
        &copy.0,
        "CVS/Root",
        ":pserver:me:secret@old.example.com:/cvs\n",
    );
    let why = read(&copy.0, true).unwrap_err();
    assert!(
        why.contains("old.example.com") && !why.contains("secret"),
        "{why}"
    );
}

#[test]
fn cvs_as_the_program_writes_it() {
    if !has("cvs") {
        return;
    }
    let top = Scratch::new().unwrap();
    let store = top.0.join("store");
    let store_name = store.to_str().unwrap();
    let work = top.0.join("work");
    std::fs::create_dir(&work).unwrap();
    run(&top.0, &["cvs", "-d", store_name, "init"], None);
    std::fs::create_dir(store.join("m")).unwrap();
    run(
        &work,
        &["cvs", "-Q", "-d", store_name, "checkout", "m"],
        None,
    );
    let m: PathBuf = work.join("m");
    write(&m, "main.c", "#include \"util.h\"\nint @;\n");
    write(&m, "util.h", "");
    run(&m, &["cvs", "-Q", "add", "main.c", "util.h"], None);
    run(&m, &["cvs", "-Q", "commit", "-m", "One"], None);
    write(&m, "main.c", "int @;\nint c;\n");
    run(
        &m,
        &["cvs", "-Q", "commit", "-f", "-m", "Two", "main.c"],
        None,
    );
    let mut source = crate::open(&m, true).unwrap();
    let commits = source.commits().unwrap();
    let count = |i: usize| (commits[i].subject.as_str(), commits[i].changes.len());
    assert_eq!([count(0), count(1)], [("One", 2), ("Two", 1)]);
    // Goes back over real instructions.
    let files = source.files(Some(commits[0].time)).unwrap();
    let mut texts = Vec::new();
    source
        .contents(Some(commits[0].time), &files, &mut |_, b| texts.push(b))
        .unwrap();
    // Both can fall in the same second, when the first is no longer to be seen.
    if commits[0].time < commits[1].time {
        assert_eq!(texts[0], b"#include \"util.h\"\nint @;\n");
    }
}

#[test]
fn a_plain_folder() {
    let top = Scratch::new().unwrap();
    first(&top.0);
    write(&top.0, "node_modules/x/index.js", "");
    let found = read(&top.0, false).unwrap();
    assert_eq!(
        shown(&found, &found.repository.imports),
        ["now: src/main.c src/util.h | src/main.c>src/util.h"]
    );
    let network = found.history.at(0);
    let names: Vec<&str> = network.columns.iter().map(|c| c.name.as_str()).collect();
    // Some disks don't know when a file was created.
    let known: Vec<&str> = names.iter().copied().filter(|n| *n != "created").collect();
    let mut expected = vec!["area", "folder", "type", "lines", "size", "last saved"];
    if cfg!(unix) {
        expected.push("owner");
    }
    expected.push("permissions");
    assert_eq!(known, expected);
    let value = |name: &str| {
        let column = network.columns.iter().find(|c| c.name == name).unwrap();
        column.values.show(0)
    };
    assert_eq!(value("size"), MAIN.len().to_string());
    let now = std::time::UNIX_EPOCH.elapsed().unwrap().as_secs() as i64;
    let saved = da_core::time::parse(&value("last saved"), DateOrder::DayFirst).unwrap();
    assert!((now - saved).abs() < 100, "{saved} is long before {now}");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let path = top.0.join("src/main.c");
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o640)).unwrap();
        let network = read(&top.0, false).unwrap().history.at(0);
        let last = network.columns.last().unwrap();
        assert_eq!(last.values.show(0), "rw-r-----");
        assert!(!value("owner").is_empty());
    }
    assert!(crate::control(&top.0).is_none() && read(&top.0, true).is_err());
    assert!(read(&top.0.join("nothing"), false).is_err());
    std::fs::create_dir(top.0.join("empty")).unwrap();
    assert!(read(&top.0.join("empty"), false).is_err());
}

#[test]
fn knows_who_changed_a_file_most_and_last() {
    let top = Scratch::new().unwrap();
    let f = &top.0;
    run(f, &["git", "init", "-q"], None);
    for (i, name) in ["One", "Two", "Two", "Three"].into_iter().enumerate() {
        write(f, "a", &"x".repeat(i + 1));
        run(f, &["git", "add", "-A"], None);
        let name = format!("user.name={name}");
        let who = ["-c", &name, "-c", "user.email=t@example.com"];
        let line = [&["git"], &who[..], &["commit", "-q", "-m", "x"]].concat();
        run(f, &line, Some(DAYS[0]));
    }
    let network = read(f, true).unwrap().history.at(0);
    let value = |name: &str| {
        let column = network.columns.iter().find(|c| c.name == name).unwrap();
        column.values.show(0)
    };
    let found = ["people", "main author", "last author"].map(value);
    assert_eq!(found, ["3", "Two", "Three"]);
}

#[test]
fn a_git_repository_runs_nothing_of_its_own() {
    let top = Scratch::new().unwrap();
    let f = &top.0;
    run(f, &["git", "init", "-q"], None);
    first(f);
    run(f, &["git", "add", "-A"], None);
    let who = ["-c", "user.name=T", "-c", "user.email=t@example.com"];
    run(
        f,
        &[&["git"], &who[..], &["commit", "-q", "-m", "x"]].concat(),
        None,
    );
    let mark = f.join("ran");
    let script = format!("touch {}", mark.display());
    for name in [
        "core.fsmonitor",
        "diff.external",
        "core.pager",
        "diff.x.textconv",
        "core.sshCommand",
    ] {
        run(f, &["git", "config", name, &script], None);
    }
    write(f, ".gitattributes", "* diff=x\n");
    read(f, true).unwrap();
    assert!(!mark.exists());
}
