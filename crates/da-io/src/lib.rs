//! Networks in and out of files. No GPU or UI dependency.
//!
//! - [`cargo_lock`]: the packages a Rust project depends on.
//! - [`graphml`], [`gexf`] and [`graph_json`]: networks from other programs.
//! - [`links_csv`]: any network, as a table with one link per row.
//! - [`rows_csv`]: any table where each row is a thing.
//! - [`versions`]: a network at several moments, from files or from Git.
//! - [`project`]: saves everything to one file, to open again later.
//!
//! Files come from anywhere, so nothing in them is trusted: sizes and ranges are
//! checked, and rows that make no sense are reported instead of guessed at.

mod builder;
pub mod cargo_lock;
pub mod gexf;
pub mod graph_json;
pub mod graphml;
pub mod links_csv;
pub mod project;
pub mod rows_csv;
pub mod versions;
mod xml;

use std::borrow::Cow;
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
    /// What wasn't, or isn't certain.
    pub problems: Problems,
    /// How the rows of a table were read, if the file was one.
    pub rows: Option<Rows>,
    /// Whether links go from one end to the other, rather than just between them.
    pub is_directed: bool,
}

/// What a row of a table stands for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rows {
    /// A link between two nodes.
    Links,
    /// A node, with its details.
    Nodes,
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

/// Read a table, as `rows` says or else as its headings suggest.
fn read_table(bytes: &[u8], separator: u8, rows: Option<Rows>) -> Result<Import, String> {
    let rows = match rows {
        Some(rows) => rows,
        None => {
            let mut reader = reader(bytes, separator);
            let headings = reader.headers().map_err(|e| e.to_string())?;
            if links_csv::is_links(headings) {
                Rows::Links
            } else {
                Rows::Nodes
            }
        }
    };
    let import = match rows {
        Rows::Links => links_csv::read(bytes, separator)?,
        Rows::Nodes => rows_csv::read(bytes, separator)?,
    };
    Ok(Import {
        rows: Some(rows),
        ..import
    })
}

/// A reader for tables, which leaves rows of the wrong length to be reported.
fn reader(bytes: &[u8], separator: u8) -> csv::Reader<&[u8]> {
    csv::ReaderBuilder::new()
        .delimiter(separator)
        .trim(csv::Trim::All)
        .flexible(true)
        // Some programs start text files with this invisible mark.
        .from_reader(bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes))
}

/// Import a file, choosing how by its name; see [`KINDS`]. `rows` says what a table's rows are; without it, the
/// headings decide.
pub fn import(path: &Path, rows: Option<Rows>) -> Result<Import, String> {
    format_of(path)?;
    let size = std::fs::metadata(path).map_err(|e| e.to_string())?.len();
    if size > MAX_FILE {
        return Err(format!("the file is over {} GB", MAX_FILE >> 30));
    }
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    import_bytes(path, &bytes, rows)
}

/// The endings of files that can be imported.
pub const KINDS: [&str; 6] = ["lock", "csv", "tsv", "graphml", "gexf", "json"];

/// What a file can be.
enum Format {
    /// A table, with this between its cells.
    Table(u8),
    CargoLock,
    GraphMl,
    Gexf,
    Json,
}

/// What a file is, going by its name.
fn format_of(path: &Path) -> Result<Format, String> {
    let extension = path.extension().unwrap_or_default().to_ascii_lowercase();
    match extension.to_str() {
        Some("csv") => Ok(Format::Table(b',')),
        Some("tsv") => Ok(Format::Table(b'\t')),
        Some("lock") => Ok(Format::CargoLock),
        Some("graphml") => Ok(Format::GraphMl),
        Some("gexf") => Ok(Format::Gexf),
        Some("json") => Ok(Format::Json),
        _ => Err(format!(
            "only files that end in .{} can be imported",
            KINDS.join(", .")
        )),
    }
}

/// A file as text. Windows programs may write it with two bytes a letter.
fn text_of(bytes: &[u8]) -> Result<Cow<'_, str>, String> {
    let wide = |rest: &[u8], read: fn([u8; 2]) -> u16| {
        // Rust: `as_chunks` cuts into pairs, and gives what's left over apart.
        let letters: Vec<u16> = rest.as_chunks().0.iter().map(|&pair| read(pair)).collect();
        String::from_utf16_lossy(&letters).into()
    };
    match bytes {
        [0xFF, 0xFE, rest @ ..] => Ok(wide(rest, u16::from_le_bytes)),
        [0xFE, 0xFF, rest @ ..] => Ok(wide(rest, u16::from_be_bytes)),
        _ => std::str::from_utf8(bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes))
            .map(Cow::from)
            .map_err(|_| "it isn't text in UTF-8; save it that way first".into()),
    }
}

/// Like [`import`], for what was in a file of that name.
fn import_bytes(path: &Path, bytes: &[u8], rows: Option<Rows>) -> Result<Import, String> {
    match format_of(path)? {
        Format::Table(separator) => read_table(bytes, separator, rows),
        Format::CargoLock => cargo_lock::read(&text_of(bytes)?),
        Format::GraphMl => graphml::read(&text_of(bytes)?),
        Format::Gexf => gexf::read(&text_of(bytes)?),
        Format::Json => graph_json::read(&text_of(bytes)?),
    }
}

/// What to call the network in a file: the file's name, or the folder's if it's a
/// `Cargo.lock`, since those all have the same name.
pub fn title_of(path: &Path) -> String {
    let path = std::path::absolute(path).unwrap_or(path.to_path_buf());
    let name = match path.file_name() {
        Some(name) if name == "Cargo.lock" => path.parent().and_then(Path::file_name),
        _ => path.file_stem(),
    };
    name.map_or("Network".into(), |n| n.to_string_lossy().into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn headings_decide_what_rows_are() {
        for (headings, expected) in [
            ("source,target", Rows::Links),
            ("weight,To,From", Rows::Links),
            ("SOURCE_SUBREDDIT,TARGET_SUBREDDIT,TIMESTAMP", Rows::Links),
            ("id_1,id_2", Rows::Links),
            ("date_time,city_area,latitude", Rows::Nodes),
            ("name,source,size", Rows::Nodes),
            ("from,size,price", Rows::Nodes),
        ] {
            let cells = headings.split(',').enumerate();
            let row: Vec<_> = cells.map(|(i, _)| i.to_string()).collect();
            let text = format!("{headings}\n{}\n", row.join(","));
            let import = read_table(text.as_bytes(), b',', None).unwrap();
            assert_eq!(import.rows, Some(expected), "{headings}");
        }
    }

    #[test]
    fn reads_text_however_its_stored() {
        let wide = |write: fn(u16) -> [u8; 2]| -> Vec<u8> {
            "\u{feff}né".encode_utf16().flat_map(write).collect()
        };
        for bytes in [
            "né".as_bytes().to_vec(),
            "\u{feff}né".as_bytes().to_vec(),
            wide(u16::to_le_bytes),
            wide(u16::to_be_bytes),
        ] {
            assert_eq!(text_of(&bytes).unwrap(), "né");
        }
        assert!(text_of(b"n\xe9").is_err());
    }

    #[test]
    fn the_choice_can_be_overruled() {
        let text = b"source,target,size\na,b,1\n";
        let nodes = read_table(text, b',', Some(Rows::Nodes)).unwrap().network;
        assert_eq!((nodes.names.len(), nodes.graph.links().len()), (1, 0));
        let text = b"who,whom,size\na,b,1\n";
        let links = read_table(text, b',', Some(Rows::Links)).unwrap().network;
        assert_eq!((links.names.len(), links.graph.links().len()), (2, 1));
    }
}
