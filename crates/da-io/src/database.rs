//! Reads a table or a view from an SQLite database. The file is never changed.

use std::collections::HashSet;
use std::io::Read;
use std::path::Path;

use rusqlite::config::DbConfig;
use rusqlite::types::ValueRef;
use rusqlite::{Connection, OpenFlags};

use crate::tables::{self, Picked, Tables, Writer};
use crate::{Problems, Rows};

/// Open a database that's in a file.
pub(crate) fn open(path: &Path) -> Result<Connection, String> {
    let flags = OpenFlags::SQLITE_OPEN_READ_ONLY;
    match undisturbed(path) {
        Some(uri) => Connection::open_with_flags(uri, flags | OpenFlags::SQLITE_OPEN_URI),
        None => Connection::open_with_flags(path, flags),
    }
    .map_err(explain)
}

/// Databases that write ahead (SQLite's "WAL") get two more files next to them, even just
/// for reading. While no other program has one open, this address does without those.
fn undisturbed(path: &Path) -> Option<String> {
    let mut start = [0; 20];
    std::fs::File::open(path)
        .ok()?
        .read_exact(&mut start)
        .ok()?;
    let mut log = path.as_os_str().to_owned();
    log.push("-wal");
    if start[18..] != [2, 2] || Path::new(&log).exists() {
        return None;
    }
    let path = std::path::absolute(path).ok()?;
    let mut uri = String::from("file:");
    if cfg!(windows) {
        uri.push('/');
    }
    for byte in path.to_str()?.bytes() {
        match byte {
            b'\\' if cfg!(windows) => uri.push('/'),
            b'/' | b':' | b'.' | b'-' | b'_' => uri.push(byte.into()),
            _ if byte.is_ascii_alphanumeric() => uri.push(byte.into()),
            _ => uri += &format!("%{byte:02X}"),
        }
    }
    Some(uri + "?immutable=1")
}

/// Open a database that was already read, such as an earlier version from Git.
pub(crate) fn open_bytes(bytes: &[u8]) -> Result<Connection, String> {
    let mut db = Connection::open_in_memory().map_err(explain)?;
    // Bytes 18 and 19 say how it's written. One that writes ahead can't be opened from
    // memory, but reads the same as one that doesn't.
    let (start, rest) = bytes.split_at(bytes.len().min(18));
    let (how, rest) = rest.split_at(rest.len().min(2));
    let how: &[u8] = if how == [2, 2] { &[1, 1] } else { how };
    db.deserialize_read_exact("main", start.chain(how).chain(rest), bytes.len(), true)
        .map_err(explain)?;
    Ok(db)
}

fn explain(e: rusqlite::Error) -> String {
    match e.sqlite_error_code() {
        Some(rusqlite::ErrorCode::NotADatabase) => {
            "it isn't an SQLite database, or it's encrypted".into()
        }
        _ => e.to_string(),
    }
}

/// A name the way SQL wants it.
fn quoted(name: &str) -> String {
    format!("\"{}\"", name.replace('"', "\"\""))
}

/// Read the table or view called `wanted`, or else the table with most rows.
pub(crate) fn read(db: &Connection, wanted: Option<&str>) -> Result<Picked, String> {
    pick(db, wanted).map_err(explain)?
}

/// Errors from SQLite are the outer layer, and tables that make no sense the inner.
fn pick(db: &Connection, wanted: Option<&str>) -> rusqlite::Result<Result<Picked, String>> {
    // A database can bring its own code, in views for example. This keeps that from doing
    // anything but read.
    db.set_db_config(DbConfig::SQLITE_DBCONFIG_DEFENSIVE, true)?;
    db.set_db_config(DbConfig::SQLITE_DBCONFIG_TRUSTED_SCHEMA, false)?;

    let mut query = db.prepare(
        "SELECT name, type, ncol FROM pragma_table_list
         WHERE schema = 'main' AND type IN ('table', 'view', 'virtual')
             AND name NOT LIKE 'sqlite\\_%' ESCAPE '\\'
         ORDER BY type = 'view', name COLLATE NOCASE, name",
    )?;
    let found = query.query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))?;
    let found: Vec<(String, String, u32)> = found.collect::<rusqlite::Result<_>>()?;
    let names: Vec<String> = found.iter().map(|(name, ..)| name.clone()).collect();

    let chosen = match wanted {
        Some(wanted) => match tables::find(&names, "table", wanted) {
            Ok(at) => at,
            Err(e) => return Ok(Err(e)),
        },
        None => {
            let promise = |(name, kind, columns): &(String, String, u32)| {
                // Counting a view means working it all out.
                let count = format!("SELECT count(*) FROM {}", quoted(name));
                let rows: u32 = match kind.as_str() {
                    "view" => 0,
                    // Some need an extension that isn't here.
                    _ => db.query_one(&count, [], |row| row.get(0)).unwrap_or(0),
                };
                tables::promise(*columns as usize, rows)
            };
            // Of equals, `max_by_key` takes the last, so go backwards to get the first.
            let all = (0..found.len()).rev();
            match all.max_by_key(|&at| promise(&found[at])) {
                Some(at) => at,
                None => return Ok(Err("there are no tables in this database".into())),
            }
        }
    };

    let name = quoted(&names[chosen]);
    let mut query = db.prepare(&format!("SELECT * FROM {name}"))?;
    let headings: Vec<String> = query.column_names().map(String::from).collect();
    let mut binary = vec![0_usize; headings.len()];
    let mut csv = Writer::new();
    let mut line: Vec<Vec<u8>> = headings.iter().map(|h| h.clone().into()).collect();
    if let Err(e) = csv.row(&line) {
        return Ok(Err(e));
    }
    let mut rows = query.query([])?;
    while let Some(row) = rows.next()? {
        for (at, cell) in line.iter_mut().enumerate() {
            *cell = match row.get_ref(at)? {
                ValueRef::Null => Vec::new(),
                ValueRef::Integer(n) => n.to_string().into(),
                ValueRef::Real(n) => n.to_string().into(),
                ValueRef::Text(text) => text.to_vec(),
                ValueRef::Blob(_) => {
                    binary[at] += 1;
                    Vec::new()
                }
            };
        }
        if let Err(e) = csv.row(&line) {
            return Ok(Err(e));
        }
    }

    let mut problems = Problems::default();
    for (heading, count) in headings.iter().zip(binary).filter(|(_, count)| *count > 0) {
        let values = if count == 1 { "value" } else { "values" };
        problems.add(|| format!("{heading}: {count} binary {values} left out"));
    }
    let rows = connects_tables(db, &name)?.then_some(Rows::Nodes);
    Ok(csv.finish().map(|csv| Picked {
        tables: Tables {
            what: "table",
            names,
            chosen,
        },
        csv,
        rows,
        problems,
    }))
}

/// Whether a table's columns refer to different tables. Then its rows aren't links
/// between things of one kind: song 1 and album 1 would become the same node.
fn connects_tables(db: &Connection, name: &str) -> rusqlite::Result<bool> {
    let mut query = db.prepare(&format!("PRAGMA foreign_key_list({name})"))?;
    let others = query.query_map([], |row| row.get::<_, String>("table"))?;
    let others: HashSet<String> = others.collect::<rusqlite::Result<_>>()?;
    Ok(others.len() > 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(picked: &Picked) -> &str {
        std::str::from_utf8(&picked.csv).unwrap()
    }

    fn songs() -> Connection {
        let db = Connection::open_in_memory().unwrap();
        db.execute_batch(
            "CREATE TABLE album (id INTEGER PRIMARY KEY, title TEXT, year INTEGER);
             CREATE TABLE \"odd \"\"name\" (id INTEGER PRIMARY KEY, size REAL, cover, note TEXT);
             CREATE TABLE goes_on (
                 song REFERENCES \"odd \"\"name\"(id), album REFERENCES album(id));
             CREATE VIEW old AS SELECT title, year FROM album WHERE year < 1990;
             INSERT INTO album VALUES (1, 'One', 1980), (2, 'Two, too', 2000);
             INSERT INTO \"odd \"\"name\" VALUES
                 (1, 2.5, x'00ff', NULL), (2, 3, NULL, 'a'), (3, 1e3, x'01', '');
             INSERT INTO goes_on VALUES (1, 1), (2, 1), (3, 2), (1, 2);",
        )
        .unwrap();
        db
    }

    #[test]
    fn reads_the_largest_table_that_isnt_just_connections() {
        let picked = read(&songs(), None).unwrap();
        assert_eq!(
            picked.tables.names,
            ["album", "goes_on", "odd \"name", "old"]
        );
        assert_eq!(picked.tables.chosen, 2);
        assert_eq!(
            text(&picked),
            "id,size,cover,note\n1,2.5,,\n2,3,,a\n3,1000,,\n"
        );
        assert_eq!(
            picked.problems.messages,
            ["cover: 2 binary values left out"]
        );
    }

    #[test]
    fn reads_the_one_thats_asked_for() {
        let db = songs();
        let picked = read(&db, Some("old")).unwrap();
        assert_eq!(text(&picked), "title,year\nOne,1980\n");
        let picked = read(&db, Some("goes_on")).unwrap();
        assert_eq!(picked.rows, Some(Rows::Nodes), "songs aren't albums");
        assert!(read(&db, Some("new")).is_err());
    }

    #[test]
    fn leaves_nothing_behind() {
        let folder = std::env::temp_dir().join(format!("da-db-{} 100%?", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let path = folder.join("é#1.db");
        let other = Connection::open(&path).unwrap();
        other.pragma_update(None, "journal_mode", "wal").unwrap();
        other
            .execute_batch("CREATE TABLE t (a, b, c); INSERT INTO t VALUES (1, 2, 3)")
            .unwrap();
        // Also what another program hasn't tidied up yet.
        let expected = "a,b,c\n1,2,3\n";
        assert_eq!(text(&read(&open(&path).unwrap(), None).unwrap()), expected);
        drop(other);
        assert_eq!(text(&read(&open(&path).unwrap(), None).unwrap()), expected);
        assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 1);
        // The same as it comes out of Git.
        let bytes = std::fs::read(&path).unwrap();
        assert_eq!(
            text(&read(&open_bytes(&bytes).unwrap(), None).unwrap()),
            expected
        );
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn explains_useless_files() {
        assert!(read(&Connection::open_in_memory().unwrap(), None).is_err());
        let error = open_bytes(&[b'x'; 2_000]).and_then(|db| read(&db, None).map(|_| ()));
        assert!(error.unwrap_err().contains("isn't an SQLite database"));
    }
}
