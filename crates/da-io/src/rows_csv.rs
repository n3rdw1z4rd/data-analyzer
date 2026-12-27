//! Reads a table where each row is a thing: a sighting, a person, an order.
//! Every row becomes a node, and every column a detail of it. There are no links
//! yet; those come from comparing the details.

use std::collections::HashSet;

use da_core::time::{self, DateOrder};
use da_core::{Column, Graph, Kind, Network, Values};

use crate::{Import, Problems};

/// How tables write "unknown". Words like "none" and "unknown" aren't here, since
/// they can be real answers.
const MISSING: [&str; 9] = ["", "NA", "N/A", "#N/A", "NULL", "null", "NaN", "nan", "\\N"];
/// A column is numbers or dates if this share of its known values are. The rest
/// become unknown, and are reported.
const NEARLY_ALL: f64 = 0.95;
/// Columns that hold the name of each row, if there is one called this.
const NAMES: [&str; 5] = ["name", "title", "label", "id", "key"];
/// Longest name for a node, in characters.
const MAX_NAME: usize = 80;

/// Read rows separated by `separator`, a comma for CSV or a tab for TSV.
pub fn read(bytes: &[u8], separator: u8) -> Result<Import, String> {
    let mut rows = crate::reader(bytes, separator);
    let headings = rows.byte_headers().map_err(|e| e.to_string())?.clone();
    if headings.is_empty() {
        return Err("the file is empty".into());
    }
    let headings = unique_headings(&headings);
    let mut problems = Problems::default();
    // One list of cells per column.
    let mut cells: Vec<Vec<String>> = vec![Vec::new(); headings.len()];
    let mut row = csv::ByteRecord::new();
    loop {
        let line = rows.position().line();
        match rows.read_byte_record(&mut row) {
            Ok(true) => {}
            Ok(false) => break,
            Err(e) => return Err(e.to_string()),
        }
        if row.len() != headings.len() {
            let (found, wanted) = (row.len(), headings.len());
            problems.add(|| format!("line {line}: {found} values instead of {wanted}"));
        }
        if std::str::from_utf8(row.as_slice()).is_err() {
            problems.add(|| format!("line {line}: some letters aren't valid UTF-8"));
        }
        for (i, column) in cells.iter_mut().enumerate() {
            let cell = String::from_utf8_lossy(row.get(i).unwrap_or_default());
            let known = !is_missing(&cell);
            column.push(if known {
                cell.into_owned()
            } else {
                String::new()
            });
        }
    }
    let count = cells[0].len();
    let nodes = u32::try_from(count).map_err(|_| "there are too many rows")?;
    if nodes == 0 {
        return Err("there are no rows in this file".into());
    }

    let (names, names_from) = names(&headings, &cells);
    let columns = (0..).zip(headings).zip(cells);
    let columns = columns
        // It would only repeat the names.
        .filter(|((i, _), _)| Some(*i) != names_from)
        .map(|((_, name), cells)| Column {
            values: recognise(&name, "row", cells, &mut problems),
            name,
        })
        .collect();
    let graph = Graph::new(nodes, vec![]).map_err(|e| e.to_string())?;
    let network = Network::new(graph, names, vec![], columns)?;
    Ok(Import {
        network,
        problems,
        rows: None,
        tables: None,
        is_directed: true,
    })
}

/// The headings as text, with a number added where two are the same or one is
/// empty.
fn unique_headings(headings: &csv::ByteRecord) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut unique = Vec::new();
    for (i, heading) in headings.iter().enumerate() {
        let heading = String::from_utf8_lossy(heading).into_owned();
        let mut name = heading.clone();
        if name.is_empty() {
            name = format!("column {}", i + 1);
        }
        let mut number = 2;
        while !seen.insert(name.clone()) {
            name = format!("{heading} {number}").trim().to_string();
            number += 1;
        }
        unique.push(name);
    }
    unique
}

/// Read a number the way people mean it. Codes like the postcode 02134 and long
/// account numbers aren't: as numbers they'd lose digits.
fn number(text: &str) -> Option<f64> {
    let plain = text.strip_prefix(['-', '+']).unwrap_or(text);
    let mut start = plain.bytes();
    let first = start.next()?;
    let is_code = first == b'0' && start.next().is_some_and(|b| b.is_ascii_digit());
    let is_long = plain.len() > 15 && plain.bytes().all(|b| b.is_ascii_digit());
    if is_code || is_long || !(first.is_ascii_digit() || first == b'.') {
        return None;
    }
    text.parse().ok().filter(|n: &f64| n.is_finite())
}

/// Whether this is a way to write "unknown".
pub(crate) fn is_missing(text: &str) -> bool {
    MISSING.contains(&text)
}

/// Work out what a column holds, and convert it. Empty cells are unknown. `what`
/// each cell belongs to, such as a row, is for telling about problems.
pub(crate) fn recognise(
    name: &str,
    what: &str,
    cells: Vec<String>,
    problems: &mut Problems,
) -> Values {
    let known = cells.iter().filter(|c| !c.is_empty()).count();
    let enough = |good: usize| good > 0 && good as f64 >= known as f64 * NEARLY_ALL;

    let numbers: Vec<Option<f64>> = cells.iter().map(|c| number(c)).collect();
    if enough(numbers.iter().flatten().count()) {
        report([name, what], "a number", &cells, &numbers, problems);
        return Values::Number(numbers);
    }

    // One date that only makes sense one way settles it for the whole column.
    let mut orders = cells.iter().filter_map(|c| time::order_of(c));
    let day_first = orders.next() == Some(DateOrder::DayFirst)
        && orders.all(|order| order == DateOrder::DayFirst);
    let order = if day_first {
        DateOrder::DayFirst
    } else {
        DateOrder::MonthFirst
    };
    let times: Vec<Option<i64>> = cells.iter().map(|c| time::parse(c, order)).collect();
    if enough(times.iter().flatten().count()) {
        report([name, what], "a date", &cells, &times, problems);
        let settled = cells.iter().any(|c| time::order_of(c).is_some());
        let unclear = cells.iter().find(|c| time::is_ambiguous(c));
        if let Some(example) = unclear.filter(|_| !settled) {
            problems.add(|| {
                format!("{name}: {example:?} could be day or month first; read as month first")
            });
        }
        return Values::Time(times);
    }
    Values::Text(cells)
}

/// Report the values that didn't fit the rest of their column.
fn report<T>(
    [name, what]: [&str; 2],
    wanted: &str,
    cells: &[String],
    values: &[Option<T>],
    problems: &mut Problems,
) {
    for (row, (cell, value)) in (1..).zip(cells.iter().zip(values)) {
        if value.is_none() && !cell.is_empty() {
            problems.add(|| format!("{what} {row}: {name} {cell:?} isn't {wanted}"));
        }
    }
}

/// A unique name for each row, and the column they're from if that's all it was
/// good for.
fn names(headings: &[String], cells: &[Vec<String>]) -> (Vec<String>, Option<usize>) {
    let short = |column: &[String]| {
        let length: usize = column.iter().map(|c| c.len()).sum();
        length <= column.len() * MAX_NAME / 2
    };
    let is_unique = |column: &[String]| {
        let mut seen = HashSet::new();
        column
            .iter()
            .all(|c| !c.is_empty() && c.chars().count() <= MAX_NAME && seen.insert(c.as_str()))
    };
    let called = |wanted: &str| headings.iter().position(|h| h.eq_ignore_ascii_case(wanted));
    let named = NAMES.iter().find_map(|wanted| called(wanted));

    // Otherwise, words that vary a lot say the most: a city, rather than a country.
    let guess = || {
        let good = |column: &Vec<String>| {
            let mut words = column.iter().filter(|c| !c.is_empty()).take(100).peekable();
            let is_words = words.peek().is_some() && words.all(|c| !is_figure(c));
            is_words && short(column) && Values::Text(column.clone()).summary().kind == Kind::Text
        };
        cells.iter().position(good)
    };
    let from = named.or_else(|| {
        cells
            .iter()
            .position(|c| is_unique(c) && !c.iter().any(|c| is_figure(c)))
    });
    let Some(from) = from.or_else(guess) else {
        return (
            (1..=cells[0].len()).map(|n| format!("row {n}")).collect(),
            None,
        );
    };
    let column = &cells[from];
    if is_unique(column) {
        return (column.clone(), Some(from));
    }
    // The row's number makes it unique, and easy to find in the file.
    let numbered = (1..).zip(column).map(|(row, cell)| {
        if cell.is_empty() {
            return format!("row {row}");
        }
        let short: String = cell.chars().take(MAX_NAME).collect();
        format!("{short} #{row}")
    });
    (numbered.collect(), None)
}

/// Whether this is a number, a code or a date, which make poor names.
fn is_figure(cell: &str) -> bool {
    let is_date = |order| time::parse(cell, order).is_some();
    cell.bytes().all(|b| b.is_ascii_digit())
        || number(cell).is_some()
        || is_date(DateOrder::MonthFirst)
        || is_date(DateOrder::DayFirst)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIGHTINGS: &str = "\
when,city,zip,shape,seconds,note,lat\n\
10/31/1999 20:30,Leeds,02134,disc,30,\"big, red\",53.8\n\
1/2/2000 24:00,Leeds,10001,NA,1e3,,x\n\
,Hull,00501,disc,-.5,seen twice,53.7\n";

    fn column<'a>(network: &'a Network, name: &str) -> &'a Values {
        let found = network.columns.iter().find(|c| c.name == name);
        &found.unwrap_or_else(|| panic!("no column {name}")).values
    }

    #[test]
    fn recognises_each_kind_of_column() {
        let network = read(SIGHTINGS.as_bytes(), b',').unwrap().network;
        assert_eq!(network.graph.node_count(), 3);
        let when = column(&network, "when");
        assert!(matches!(when, Values::Time(_)));
        assert_eq!(
            [0, 1, 2].map(|n| when.show(n)),
            ["1999-10-31 20:30", "2000-01-03", ""]
        );
        let seconds = Values::Number(vec![Some(30.0), Some(1000.0), Some(-0.5)]);
        assert_eq!(column(&network, "seconds"), &seconds);
        assert_eq!(
            column(&network, "zip").show(0),
            "02134",
            "codes stay as written"
        );
        assert_eq!(column(&network, "shape").show(1), "", "NA is unknown");
        assert_eq!(column(&network, "note").show(0), "big, red");
        // One bad value in three is too many to call the column numbers.
        assert!(matches!(column(&network, "lat"), Values::Text(_)));
    }

    #[test]
    fn a_few_bad_values_are_reported() {
        let mut text = "size,day\n".to_string();
        (0..99).for_each(|i| text += &format!("{i},2020-01-05\n"));
        text += "large,2020-02-31\n1,2020-01-05,extra\n1\n";
        let Import {
            network, problems, ..
        } = read(text.as_bytes(), b',').unwrap();
        assert!(matches!(column(&network, "size"), Values::Number(v) if v[99].is_none()));
        assert!(matches!(column(&network, "day"), Values::Time(v) if v[99].is_none()));
        assert_eq!(problems.count, 4, "{problems:?}");
        assert_eq!(problems.messages[0], "line 102: 3 values instead of 2");
        assert_eq!(
            problems.messages[2],
            "row 100: size \"large\" isn't a number"
        );
    }

    #[test]
    fn dates_settle_their_own_order() {
        let first = |text: &str| {
            let import = read(text.as_bytes(), b',').unwrap();
            (
                import.network.columns[0].values.show(0),
                import.problems.count,
            )
        };
        assert_eq!(
            first("d,n\n3/4/2020,1\n25/4/2020,1\n"),
            ("2020-04-03".into(), 0)
        );
        assert_eq!(
            first("d,n\n3/4/2020,1\n4/25/2020,1\n"),
            ("2020-03-04".into(), 0)
        );
        // Nothing to go by, so it says so.
        assert_eq!(
            first("d,n\n3/4/2020,1\n5/6/2020,1\n"),
            ("2020-03-04".into(), 1)
        );
    }

    #[test]
    fn rows_get_useful_unique_names() {
        let names = |text: &str| read(text.as_bytes(), b',').unwrap().network.names;
        assert_eq!(names("age,name\n5,ann\n6,bo\n"), ["ann", "bo"]);
        assert_eq!(
            names("age,name\n5,ann\n6,ann\n7,\n"),
            ["ann #1", "ann #2", "row 3"]
        );
        assert_eq!(names("a,b\n1,2\n1,2\n"), ["row 1", "row 2"]);
        assert_eq!(names("day,town\n2020-01-01,x\n2020-01-02,y\n"), ["x", "y"]);
        let network = read(b"age,name\n5,ann\n6,bo\n", b',').unwrap().network;
        assert_eq!(
            network.columns.len(),
            1,
            "names aren't repeated as a column"
        );
    }

    #[test]
    fn odd_files_work_or_explain_themselves() {
        let network = read(b"a,,a\nx,y,z\n", b',').unwrap().network;
        let mut headings: Vec<_> = network.columns.iter().map(|c| c.name.as_str()).collect();
        headings.sort_unstable();
        assert_eq!(headings, ["a 2", "column 2"]);
        assert!(read(b"", b',').is_err());
        assert!(read(b"a,b\n", b',').is_err());
        let import = read(b"a,b\n\xff,1\n", b',').unwrap();
        assert_eq!(import.problems.count, 1);
    }
}
