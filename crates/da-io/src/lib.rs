//! Networks in and out of files. No GPU or UI dependency.
//!
//! - [`cargo_lock`]: the packages a Rust project depends on.
//! - [`links_csv`]: any network, as a table with one link per row.
//! - [`project`]: saves everything to one file, to open again later.
//!
//! Files come from anywhere, so nothing in them is trusted: sizes and ranges are
//! checked, and rows that make no sense are reported instead of guessed at.

pub mod cargo_lock;
pub mod links_csv;
pub mod project;

use std::path::Path;

use da_core::Network;

pub use project::Project;

/// The largest text file that will be read, in bytes.
const MAX_FILE: u64 = 2 << 30;

/// A network read from a file, and what couldn't be read.
#[derive(Clone, Debug)]
pub struct Import {
    /// What was understood.
    pub network: Network,
    /// What wasn't.
    pub problems: Problems,
}

/// Things that were wrong with a file. Counts them all but keeps only the first
/// few messages, since a bad file can have millions.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Problems {
    /// The first few, in words.
    pub messages: Vec<String>,
    /// How many there were.
    pub count: usize,
}

impl Problems {
    /// Messages kept.
    const KEPT: usize = 100;

    fn add(&mut self, message: impl FnOnce() -> String) {
        self.count += 1;
        if self.messages.len() < Self::KEPT {
            self.messages.push(message());
        }
    }
}

/// Import a file, choosing how by its name: `.csv` and `.tsv` are tables of
/// links, `.lock` is a `Cargo.lock`.
pub fn import(path: &Path) -> Result<Import, String> {
    let extension = path.extension().unwrap_or_default().to_ascii_lowercase();
    let read = match extension.to_str() {
        Some("csv") => |bytes: &[u8]| links_csv::read(bytes, b','),
        Some("tsv") => |bytes: &[u8]| links_csv::read(bytes, b'\t'),
        Some("lock") => |bytes: &[u8]| {
            let text = std::str::from_utf8(bytes).map_err(|_| "the file isn't text")?;
            cargo_lock::read(text)
        },
        _ => return Err("only Cargo.lock, .csv and .tsv files can be imported".into()),
    };
    let size = std::fs::metadata(path).map_err(|e| e.to_string())?.len();
    if size > MAX_FILE {
        return Err(format!("the file is over {} GB", MAX_FILE >> 30));
    }
    read(&std::fs::read(path).map_err(|e| e.to_string())?)
}
