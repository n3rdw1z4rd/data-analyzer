//! Files that hold several tables: workbooks and databases. One of their tables is
//! picked and written as CSV, so that it's understood in the same way as any other.

use crate::{MAX_FILE, Problems, Rows};

/// The tables in a file, and which of them was read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tables {
    /// What this kind of file calls them: "sheet" or "table".
    pub what: &'static str,
    /// What each is called, in the file's own order.
    pub names: Vec<String>,
    /// Which one was read.
    pub chosen: usize,
}

/// One table out of a file.
pub(crate) struct Picked {
    pub tables: Tables,
    pub csv: Vec<u8>,
    /// What its rows are, if the file says so itself.
    pub rows: Option<Rows>,
    pub problems: Problems,
}

/// How likely it is that a table is the one people want to see: the one with most
/// rows. Two columns are often only there to connect other tables, so those come last.
pub(crate) fn promise(columns: usize, rows: u32) -> (bool, u32) {
    (columns > 2, rows)
}

/// Find a table by its name.
pub(crate) fn find(names: &[String], what: &str, wanted: &str) -> Result<usize, String> {
    let found = names.iter().position(|name| name == wanted);
    found.ok_or_else(|| format!("there's no {what} called {wanted:?}"))
}

/// Writes rows as CSV, up to a limit.
pub(crate) struct Writer(csv::Writer<Vec<u8>>);

impl Writer {
    pub fn new() -> Self {
        Self(csv::Writer::from_writer(Vec::new()))
    }

    pub fn row<T: AsRef<[u8]>>(&mut self, cells: &[T]) -> Result<(), String> {
        self.0.write_record(cells).map_err(|e| e.to_string())?;
        if self.0.get_ref().len() as u64 > MAX_FILE {
            return Err(format!("the table has over {} GB of text", MAX_FILE >> 30));
        }
        Ok(())
    }

    pub fn finish(self) -> Result<Vec<u8>, String> {
        self.0.into_inner().map_err(|e| e.to_string())
    }
}
