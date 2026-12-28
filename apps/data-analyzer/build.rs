//! Tells the app which version it is, and puts its icon in the program file on Windows.

use std::process::Command;

/// Ask Git something. `None` without Git or a repository, as in a downloaded archive.
fn git(question: &[&str]) -> Option<String> {
    let answer = Command::new("git").args(question).output().ok()?;
    let text = String::from_utf8(answer.stdout).ok()?;
    let text = text.trim();
    (answer.status.success() && !text.is_empty()).then(|| text.to_string())
}

fn main() {
    // Like 0.1.0-d24f209: the version, and the commit it was built from.
    let version = env!("CARGO_PKG_VERSION");
    let commit = git(&["rev-parse", "--short=7", "HEAD"]);
    let commit = commit.map_or(String::new(), |c| format!("-{c}"));
    println!("cargo::rustc-env=DA_VERSION={version}{commit}");
    // Written with every commit, pull and change of branch.
    let log = git(&["rev-parse", "--git-path", "logs/HEAD"]);
    if let Some(log) = log.filter(|log| std::path::Path::new(log).exists()) {
        println!("cargo::rerun-if-changed={log}");
    }
    println!("cargo::rerun-if-changed=icons/icon.ico");
    #[cfg(windows)]
    {
        // The version comes from Cargo.toml by itself.
        let mut resource = winresource::WindowsResource::new();
        resource
            .set_icon("icons/icon.ico")
            .set("ProductName", "Data Analyzer")
            .set("FileDescription", "Data Analyzer")
            .set("CompanyName", "n3rdw1z4rd")
            .set("LegalCopyright", "n3rdw1z4rd, AGPL version 3");
        resource.compile().expect("can't add the icon");
    }
}
