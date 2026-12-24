//! Saves a network with its layout and view to one SQLite file.
//!
//! The format is plain tables, so other SQLite tools can read it too.

use std::collections::BTreeMap;
use std::path::Path;

use da_core::{Column, Graph, Network, Values};
use rusqlite::{Connection, OpenFlags, params};

/// Marks the file as ours: "DANT" in ASCII.
const APPLICATION: i32 = 0x4441_4e54;
/// Goes up when the tables change, so older apps don't misread newer files.
const FORMAT: i32 = 1;

const TABLES: &str = "
    CREATE TABLE nodes (
        id INTEGER PRIMARY KEY, name TEXT NOT NULL UNIQUE,
        x REAL NOT NULL, y REAL NOT NULL, z REAL NOT NULL, w REAL NOT NULL
    );
    CREATE TABLE links (
        id INTEGER PRIMARY KEY, source INTEGER NOT NULL, target INTEGER NOT NULL,
        strength REAL NOT NULL
    );
    CREATE TABLE columns (id INTEGER PRIMARY KEY, name TEXT NOT NULL, kind TEXT NOT NULL);
    CREATE TABLE details (
        column INTEGER NOT NULL, node INTEGER NOT NULL, value,
        PRIMARY KEY (column, node)
    ) WITHOUT ROWID;
    CREATE TABLE view (name TEXT PRIMARY KEY, value TEXT NOT NULL);
";

/// Everything that's saved.
#[derive(Clone, Debug, PartialEq)]
pub struct Project {
    /// The network.
    pub network: Network,
    /// Where each node is.
    pub positions: Vec<[f32; 4]>,
    /// How it was being looked at. The app decides what goes in here.
    pub view: BTreeMap<String, String>,
}

/// Save to `path`, replacing what's there only once everything is written.
pub fn save(
    path: &Path,
    network: &Network,
    positions: &[[f32; 4]],
    view: &BTreeMap<String, String>,
) -> Result<(), String> {
    if positions.len() != network.names.len() {
        return Err("every node needs a position".into());
    }
    // Written beside the old file first: if anything fails, that one is intact.
    let mut unfinished = path.as_os_str().to_owned();
    unfinished.push(".saving");
    let unfinished = Path::new(&unfinished);
    // Left over from a save that was cut short.
    let _ = std::fs::remove_file(unfinished);
    let result = write(unfinished, network, positions, view)
        .map_err(|e| e.to_string())
        .and_then(|()| std::fs::rename(unfinished, path).map_err(|e| e.to_string()));
    if result.is_err() {
        let _ = std::fs::remove_file(unfinished);
    }
    result
}

fn write(
    path: &Path,
    network: &Network,
    positions: &[[f32; 4]],
    view: &BTreeMap<String, String>,
) -> rusqlite::Result<()> {
    let mut db = Connection::open(path)?;
    db.pragma_update(None, "application_id", APPLICATION)?;
    db.pragma_update(None, "user_version", FORMAT)?;
    // One transaction: much faster than one per row.
    let all = db.transaction()?;
    all.execute_batch(TABLES)?;
    {
        let mut add = all.prepare("INSERT INTO nodes VALUES (?, ?, ?, ?, ?, ?)")?;
        for (id, (name, [x, y, z, w])) in network.names.iter().zip(positions).enumerate() {
            add.execute(params![id as i64, name, x, y, z, w])?;
        }
        let mut add = all.prepare("INSERT INTO links VALUES (?, ?, ?, ?)")?;
        let links = network.graph.links().iter().zip(&network.strength);
        for (id, ([source, target], strength)) in links.enumerate() {
            add.execute(params![id as i64, source, target, strength])?;
        }
        let mut add_column = all.prepare("INSERT INTO columns VALUES (?, ?, ?)")?;
        let mut add = all.prepare("INSERT INTO details VALUES (?, ?, ?)")?;
        for (id, column) in network.columns.iter().enumerate() {
            let id = id as i64;
            // Unknown values have no row.
            match &column.values {
                Values::Number(values) => {
                    add_column.execute(params![id, column.name, "number"])?;
                    for (node, value) in values.iter().enumerate() {
                        if let Some(v) = value {
                            add.execute(params![id, node as i64, v])?;
                        }
                    }
                }
                Values::Time(values) => {
                    add_column.execute(params![id, column.name, "time"])?;
                    for (node, value) in values.iter().enumerate() {
                        if let Some(v) = value {
                            add.execute(params![id, node as i64, v])?;
                        }
                    }
                }
                Values::Text(values) => {
                    add_column.execute(params![id, column.name, "text"])?;
                    for (node, value) in values.iter().enumerate() {
                        if !value.is_empty() {
                            add.execute(params![id, node as i64, value])?;
                        }
                    }
                }
            }
        }
        let mut add = all.prepare("INSERT INTO view VALUES (?, ?)")?;
        for (name, value) in view {
            add.execute(params![name, value])?;
        }
    }
    all.commit()?;
    db.close().map_err(|(_, e)| e)
}

/// Open a saved project.
pub fn open(path: &Path) -> Result<Project, String> {
    // Without this, SQLite would say only that it can't open the file.
    std::fs::metadata(path).map_err(|e| e.to_string())?;
    let unreadable = |e: rusqlite::Error| format!("this isn't a readable project: {e}");
    let db =
        Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY).map_err(unreadable)?;
    let number = |name| db.pragma_query_value(None, name, |row| row.get::<_, i32>(0));
    if number("application_id").map_err(unreadable)? != APPLICATION {
        return Err("this isn't a data-analyzer project".into());
    }
    let format = number("user_version").map_err(unreadable)?;
    if format != FORMAT {
        return Err(format!(
            "this project uses format {format}; this version of the app reads {FORMAT}"
        ));
    }
    read(&db).map_err(unreadable)?
}

/// Rust: two layers of error. The outer is SQLite failing, the inner is data that
/// can be read but makes no sense.
fn read(db: &Connection) -> rusqlite::Result<Result<Project, String>> {
    let (mut names, mut positions) = (Vec::new(), Vec::new());
    let mut query = db.prepare("SELECT id, name, x, y, z, w FROM nodes ORDER BY id")?;
    let mut rows = query.query([])?;
    while let Some(row) = rows.next()? {
        if row.get::<_, i64>(0)? != names.len() as i64 {
            return Ok(Err("a node is missing".into()));
        }
        names.push(row.get::<_, String>(1)?);
        let place = [row.get(2)?, row.get(3)?, row.get(4)?, row.get(5)?];
        if place.iter().any(|v: &f32| !v.is_finite()) {
            return Ok(Err("a node has no proper position".into()));
        }
        positions.push(place);
    }
    let Ok(node_count) = u32::try_from(names.len()) else {
        return Ok(Err("there are too many nodes".into()));
    };

    let (mut links, mut strength) = (Vec::new(), Vec::new());
    let mut query = db.prepare("SELECT source, target, strength FROM links ORDER BY id")?;
    let mut rows = query.query([])?;
    while let Some(row) = rows.next()? {
        links.push([row.get::<_, u32>(0)?, row.get::<_, u32>(1)?]);
        strength.push(row.get::<_, f32>(2)?);
    }

    let mut columns = Vec::new();
    let mut query = db.prepare("SELECT id, name, kind FROM columns ORDER BY id")?;
    let mut details = db.prepare("SELECT node, value FROM details WHERE column = ?")?;
    let mut rows = query.query([])?;
    while let Some(row) = rows.next()? {
        let id: i64 = row.get(0)?;
        let mut values = match row.get::<_, String>(2)?.as_str() {
            "number" => Values::Number(vec![None; names.len()]),
            "time" => Values::Time(vec![None; names.len()]),
            "text" => Values::Text(vec![String::new(); names.len()]),
            other => return Ok(Err(format!("a column has the unknown type {other:?}"))),
        };
        let mut found = details.query([id])?;
        while let Some(detail) = found.next()? {
            let node: u32 = detail.get(0)?;
            if node >= node_count {
                return Ok(Err("a detail belongs to a node that doesn't exist".into()));
            }
            match &mut values {
                Values::Number(v) => v[node as usize] = Some(detail.get(1)?),
                Values::Time(v) => v[node as usize] = Some(detail.get(1)?),
                Values::Text(v) => v[node as usize] = detail.get(1)?,
            }
        }
        let name = row.get(1)?;
        columns.push(Column { name, values });
    }

    let mut view = BTreeMap::new();
    let mut query = db.prepare("SELECT name, value FROM view")?;
    let mut rows = query.query([])?;
    while let Some(row) = rows.next()? {
        view.insert(row.get(0)?, row.get(1)?);
    }

    let network = Graph::new(node_count, links)
        .map_err(|e| e.to_string())
        .and_then(|graph| Network::new(graph, names, strength, columns));
    Ok(network.map(|network| Project {
        network,
        positions,
        view,
    }))
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;

    /// A path in a folder of its own, removed afterwards.
    struct Temporary(PathBuf);

    impl Temporary {
        fn new(name: &str) -> Self {
            let folder = std::env::temp_dir().join(format!("da-io-{}-{name}", std::process::id()));
            std::fs::create_dir_all(&folder).unwrap();
            Self(folder)
        }

        fn file(&self) -> PathBuf {
            self.0.join("test.network")
        }
    }

    impl Drop for Temporary {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn example() -> Project {
        let column = |name: &str, values| Column {
            name: name.into(),
            values,
        };
        let network = Network::new(
            Graph::new(3, vec![[0, 1], [2, 0]]).unwrap(),
            ["a", "b 'quoted'", "ünïcode"].map(String::from).to_vec(),
            vec![0.1, 2.0],
            vec![
                column("age", Values::Number(vec![Some(0.1), None, Some(-3.0)])),
                column("seen", Values::Time(vec![None, Some(-5), Some(i64::MAX)])),
                column(
                    "kind",
                    Values::Text(vec!["x".into(), String::new(), "y".into()]),
                ),
            ],
        )
        .unwrap();
        Project {
            network,
            positions: vec![[0.1, 0.2, 0.3, 0.4], [0.0; 4], [1e-20, -5.0, 1e10, 0.0]],
            view: BTreeMap::from([("selected".into(), "2".into())]),
        }
    }

    fn save_example(path: &Path) -> Project {
        let p = example();
        save(path, &p.network, &p.positions, &p.view).unwrap();
        p
    }

    #[test]
    fn opens_exactly_what_was_saved() {
        let folder = Temporary::new("round-trip");
        let saved = save_example(&folder.file());
        assert_eq!(open(&folder.file()).unwrap(), saved);
    }

    #[test]
    fn saving_again_replaces_the_file() {
        let folder = Temporary::new("again");
        save_example(&folder.file());
        let mut p = example();
        p.view.clear();
        save(&folder.file(), &p.network, &p.positions, &p.view).unwrap();
        assert_eq!(open(&folder.file()).unwrap(), p);
        assert_eq!(
            std::fs::read_dir(&folder.0).unwrap().count(),
            1,
            "nothing left over"
        );
    }

    #[test]
    fn a_failed_save_keeps_the_old_file() {
        let folder = Temporary::new("failed");
        let saved = save_example(&folder.file());
        let mut p = example();
        p.network.names[1] = p.network.names[0].clone();
        assert!(save(&folder.file(), &p.network, &p.positions, &p.view).is_err());
        assert_eq!(open(&folder.file()).unwrap(), saved);
        assert_eq!(
            std::fs::read_dir(&folder.0).unwrap().count(),
            1,
            "nothing left over"
        );
    }

    #[test]
    fn refuses_other_files() {
        let folder = Temporary::new("other");
        assert!(open(&folder.file()).is_err(), "missing");
        std::fs::write(folder.file(), "hello, this is text").unwrap();
        assert!(open(&folder.file()).is_err(), "text");
        std::fs::remove_file(folder.file()).unwrap();
        let db = Connection::open(folder.file()).unwrap();
        db.execute_batch("CREATE TABLE x (y)").unwrap();
        drop(db);
        let error = open(&folder.file()).unwrap_err();
        assert!(error.contains("isn't a data-analyzer project"), "{error}");
    }

    #[test]
    fn refuses_damaged_projects() {
        let damage = [
            "DELETE FROM nodes WHERE id = 1",
            "UPDATE links SET target = 99",
            "UPDATE links SET source = -1",
            "UPDATE links SET strength = -1",
            "UPDATE nodes SET x = 9e999",
            "UPDATE details SET node = 50 WHERE node = 2 AND column = 0",
            "UPDATE columns SET kind = 'other'",
            "DROP TABLE links",
            "PRAGMA user_version = 2",
        ];
        let folder = Temporary::new("damaged");
        for sql in damage {
            save_example(&folder.file());
            let db = Connection::open(folder.file()).unwrap();
            db.execute_batch(sql).unwrap();
            drop(db);
            assert!(open(&folder.file()).is_err(), "{sql}");
        }
    }
}
