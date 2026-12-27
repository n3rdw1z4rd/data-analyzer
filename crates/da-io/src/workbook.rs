//! Reads a sheet from Excel or OpenDocument. Only values are read: formulas give the
//! result that was saved with them, and nothing in the file is run.

use std::collections::BTreeMap;
use std::io::Cursor;

use calamine::{
    Data, DataRef, ExcelDateTime, Ods, Range, Reader, SheetType, SheetVisible, Sheets, Xls, Xlsb,
    Xlsx,
};

use crate::tables::{self, Picked, Tables, Writer};
use crate::{MAX_FILE, Problems};

/// Most cells in a table, counting the empty ones.
const MAX_CELLS: usize = 100_000_000;
/// The headings are among this many rows from the top.
const HEADINGS_WITHIN: usize = 20;

/// The filled cells of a sheet by row, each with its column.
// Rust: a `BTreeMap` keeps its keys in order. Rows can be far apart, or come in any
// order, without needing room for those between.
#[derive(Default)]
struct Cells {
    rows: BTreeMap<u32, Vec<(u32, String)>>,
    text: u64,
}

impl Cells {
    fn add(&mut self, (row, column): (u32, u32), text: String) -> Result<(), String> {
        if text.trim().is_empty() {
            return Ok(());
        }
        self.text += text.len() as u64;
        if self.text > MAX_FILE {
            return Err(format!("a sheet has over {} GB of text", MAX_FILE >> 30));
        }
        self.rows.entry(row).or_default().push((column, text));
        Ok(())
    }

    /// How many columns have something in them.
    fn columns(&self) -> Vec<u32> {
        let mut columns: Vec<u32> = self.rows.values().flatten().map(|(at, _)| *at).collect();
        columns.sort_unstable();
        columns.dedup();
        columns
    }

    /// How many rows are above the headings, such as a title. Headings fill most of the
    /// columns, or at least the last: a table may have no word for what's in its first.
    fn above_headings(&self) -> usize {
        let top = || self.rows.values().take(HEADINGS_WITHIN);
        let widest = top().map(Vec::len).max().unwrap_or(0);
        let last = top().flatten().map(|(column, _)| *column).max();
        let is_headings = |row: &Vec<(u32, String)>| {
            let reaches_last = row.iter().any(|(column, _)| Some(*column) == last);
            row.len() * 2 > widest || (row.len() * 2 == widest && reaches_last)
        };
        top().position(is_headings).unwrap_or(0)
    }

    fn write(&self, columns: &[u32], skip: usize) -> Result<Vec<u8>, String> {
        if self.rows.len().saturating_mul(columns.len()) > MAX_CELLS {
            return Err(format!("the sheet has over {MAX_CELLS} cells"));
        }
        let mut csv = Writer::new();
        for row in self.rows.values().skip(skip) {
            let mut line = vec![""; columns.len()];
            for (column, text) in row {
                if let Ok(at) = columns.binary_search(column) {
                    line[at] = text;
                }
            }
            csv.row(&line)?;
        }
        csv.finish()
    }
}

/// Read the sheet called `wanted`, or else the one that looks most like a table.
/// `extension` is the file's, in small letters.
pub(crate) fn read(bytes: &[u8], extension: &str, wanted: Option<&str>) -> Result<Picked, String> {
    let mut book = open(bytes, extension)?;
    let sheets = book.sheets_metadata().iter();
    let sheets = sheets.filter(|sheet| sheet.typ == SheetType::WorkSheet);
    let (names, shown): (Vec<String>, Vec<bool>) = sheets
        .map(|sheet| (sheet.name.clone(), sheet.visible == SheetVisible::Visible))
        .unzip();

    let (chosen, cells) = match wanted {
        Some(wanted) => {
            let at = tables::find(&names, "sheet", wanted)?;
            (at, cells_of(&mut book, &names[at])?)
        }
        None => {
            let mut best: Option<((bool, u32), usize, Cells)> = None;
            for (at, name) in names.iter().enumerate().filter(|(at, _)| shown[*at]) {
                let cells = cells_of(&mut book, name)?;
                let promise = tables::promise(cells.columns().len(), cells.rows.len() as u32);
                // The first of equals.
                if best.as_ref().is_none_or(|(most, ..)| promise > *most) {
                    best = Some((promise, at, cells));
                }
            }
            let (_, at, cells) = best.ok_or("there are no sheets in this file")?;
            (at, cells)
        }
    };

    let mut problems = Problems::default();
    let skip = cells.above_headings();
    if skip > 0 {
        let rows = if skip == 1 { "row" } else { "rows" };
        problems.add(|| format!("{skip} {rows} above the headings left out"));
    }
    Ok(Picked {
        csv: cells.write(&cells.columns(), skip)?,
        tables: Tables {
            what: "sheet",
            names,
            chosen,
        },
        rows: None,
        problems,
    })
}

type Book<'a> = Sheets<Cursor<&'a [u8]>>;

fn open<'a>(bytes: &'a [u8], extension: &str) -> Result<Book<'a>, String> {
    let file = Cursor::new(bytes);
    // Newer formats are ZIP files. Some programs give those the old ending.
    let is_zip = bytes.starts_with(b"PK");
    Ok(match extension {
        "xls" if !is_zip => Sheets::Xls(Xls::new(file).map_err(|e| e.to_string())?),
        "ods" => Sheets::Ods(Ods::new(file).map_err(|e| e.to_string())?),
        "xlsb" => Sheets::Xlsb(Xlsb::new(file).map_err(|e| e.to_string())?),
        _ => Sheets::Xlsx(Xlsx::new(file).map_err(|e| e.to_string())?),
    })
}

fn cells_of(book: &mut Book, name: &str) -> Result<Cells, String> {
    let mut cells = Cells::default();
    // Cell by cell where possible. Otherwise one cell at the far end of a sheet would need
    // room for all those before it.
    match book {
        Sheets::Xlsx(book) => {
            let mut reader = book
                .worksheet_cells_reader(name)
                .map_err(|e| e.to_string())?;
            while let Some(cell) = reader.next_cell().map_err(|e| e.to_string())? {
                cells.add(cell.get_position(), text_of(cell.get_value()))?;
            }
        }
        Sheets::Xlsb(book) => {
            let mut reader = book
                .worksheet_cells_reader(name)
                .map_err(|e| e.to_string())?;
            while let Some(cell) = reader.next_cell().map_err(|e| e.to_string())? {
                cells.add(cell.get_position(), text_of(cell.get_value()))?;
            }
        }
        Sheets::Xls(book) => add_all(
            &mut cells,
            &book.worksheet_range(name).map_err(|e| e.to_string())?,
        )?,
        Sheets::Ods(book) => add_all(
            &mut cells,
            &book.worksheet_range(name).map_err(|e| e.to_string())?,
        )?,
    }
    Ok(cells)
}

fn add_all(cells: &mut Cells, range: &Range<Data>) -> Result<(), String> {
    let (top, left) = range.start().unwrap_or_default();
    for (row, column, value) in range.used_cells() {
        let at = (top + row as u32, left + column as u32);
        cells.add(at, text_of(&borrowed(value)))?;
    }
    Ok(())
}

/// The library has two types for the same thing; this makes one of the other.
fn borrowed(value: &Data) -> DataRef<'_> {
    match value {
        Data::Int(n) => DataRef::Int(*n),
        Data::Float(n) => DataRef::Float(*n),
        Data::String(text) => DataRef::SharedString(text),
        Data::Bool(is) => DataRef::Bool(*is),
        Data::DateTime(time) => DataRef::DateTime(*time),
        Data::DateTimeIso(text) => DataRef::DateTimeIso(text.clone()),
        Data::DurationIso(text) => DataRef::DurationIso(text.clone()),
        Data::Error(_) | Data::Empty => DataRef::Empty,
    }
}

/// A cell the way a CSV file would have it.
fn text_of(value: &DataRef) -> String {
    match value {
        DataRef::Int(n) => n.to_string(),
        DataRef::Float(n) => n.to_string(),
        DataRef::String(text) => text.clone(),
        DataRef::SharedString(text) => text.to_string(),
        DataRef::Bool(true) => "TRUE".into(),
        DataRef::Bool(false) => "FALSE".into(),
        DataRef::DateTime(time) => time_text(time),
        DataRef::DateTimeIso(text) => text.clone(),
        DataRef::DurationIso(text) => iso_time(text).unwrap_or(text.clone()),
        // Such as #DIV/0!.
        DataRef::Error(_) | DataRef::Empty => String::new(),
    }
}

/// OpenDocument writes a time like `PT09H05M00S`.
fn iso_time(text: &str) -> Option<String> {
    let (hours, rest) = text.strip_prefix("PT")?.split_once('H')?;
    let (minutes, rest) = rest.split_once('M')?;
    let seconds = rest.strip_suffix('S')?;
    let number = |text: &str| text.parse::<f64>().ok().filter(|n| *n >= 0.0);
    let days = (number(hours)? * 3_600.0 + number(minutes)? * 60.0 + number(seconds)?) / 86_400.0;
    Some(clock(days))
}

/// Hours, minutes and seconds.
fn clock(days: f64) -> String {
    let seconds = (days.abs() * 86_400.0).round() as u64;
    let sign = if days < 0.0 { "-" } else { "" };
    let (hours, minutes) = (seconds / 3_600, seconds / 60 % 60);
    format!("{sign}{hours:02}:{minutes:02}:{:02}", seconds % 60)
}

/// Excel stores a time as a number of days, and one without a date as part of a day.
fn time_text(time: &ExcelDateTime) -> String {
    let days = time.as_f64();
    if time.is_duration() || (0.0..1.0).contains(&days) {
        return clock(days);
    }
    let (year, month, day, hour, minute, second, _) = time.to_ymd_hms_milli();
    format!("{year:04}-{month:02}-{day:02} {hour:02}:{minute:02}:{second:02}")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cells(rows: &[&[&str]]) -> Cells {
        let mut cells = Cells::default();
        for (y, row) in (0..).zip(rows) {
            for (x, text) in (0..).zip(*row) {
                cells.add((y, x), text.to_string()).unwrap();
            }
        }
        cells
    }

    #[test]
    fn finds_the_headings_below_a_title() {
        let data: &[&str] = &["1", "2", "3"];
        for (above, rows) in [
            (0, vec![&["a", "b", "c"] as &[&str], data]),
            (0, vec![&["", "b", "c"], data]),
            (1, vec![&["Sales in 2020"], &[], &["a", "b", "c"], data]),
            (
                2,
                vec![&["Sales"], &["By me", "x"], &["a", "b", "c", "d"], data],
            ),
            // With two columns, a title is on the left and a missing heading too.
            (1, vec![&["Sales"], &["a", "b"], &["1", "2"]]),
            (0, vec![&["", "b"], &["1", "2"]]),
            (0, vec![&["a"], &["1"]]),
        ] {
            assert_eq!(cells(&rows).above_headings(), above, "{rows:?}");
        }
    }

    #[test]
    fn empty_columns_and_rows_are_left_out() {
        let cells = cells(&[&["", "a", "", "b"], &[], &["", "1", " ", "2, 3"]]);
        let csv = cells.write(&cells.columns(), 0).unwrap();
        assert_eq!(String::from_utf8(csv).unwrap(), "a,b\n1,\"2, 3\"\n");
    }
}
