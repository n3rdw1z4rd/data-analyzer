//! Saves a network with its layout and view to one SQLite file.
//!
//! The format is plain tables, so other SQLite tools can read it too.

use std::collections::BTreeMap;
use std::path::Path;

use da_core::history::{ColumnHistory, LinkSpan, NodeSpan, Span, Value, ValueSpan, Version};
use da_core::repository::{Commit, Repository};
use da_core::{Column, Graph, History, Network, Values, Words};
use rusqlite::{Connection, OpenFlags, params};

/// Marks the file as ours: "DANT" in ASCII.
const APPLICATION: i32 = 0x4441_4e54;
/// Goes up when the tables change, so older apps don't misread newer files.
const FORMAT: i32 = 1;
/// The same for projects with several versions. The rest stay readable for apps
/// that don't know about those.
const FORMAT_WITH_VERSIONS: i32 = 2;
/// The same for repositories.
const FORMAT_WITH_REPOSITORY: i32 = 3;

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

/// Added for projects with several versions. "First" and "last" are the versions
/// that something lasted, both included.
const VERSION_TABLES: &str = "
    CREATE TABLE versions (id INTEGER PRIMARY KEY, name TEXT NOT NULL, time INTEGER);
    CREATE TABLE node_versions (
        node INTEGER NOT NULL, first INTEGER NOT NULL, last INTEGER NOT NULL
    );
    CREATE TABLE link_versions (
        source INTEGER NOT NULL, target INTEGER NOT NULL, strength REAL NOT NULL,
        first INTEGER NOT NULL, last INTEGER NOT NULL
    );
    CREATE TABLE column_versions (id INTEGER PRIMARY KEY, name TEXT NOT NULL, kind TEXT NOT NULL);
    CREATE TABLE detail_versions (
        column INTEGER NOT NULL, node INTEGER NOT NULL, value NOT NULL,
        first INTEGER NOT NULL, last INTEGER NOT NULL
    );
";

/// Added for repositories. The links are of kind "imports" or "together".
const REPOSITORY_TABLES: &str = "
    CREATE TABLE repository (system TEXT NOT NULL);
    CREATE TABLE commits (id INTEGER PRIMARY KEY, time INTEGER NOT NULL, subject TEXT NOT NULL);
    CREATE TABLE commit_files (commit_id INTEGER NOT NULL, node INTEGER NOT NULL);
    CREATE TABLE file_links (
        kind TEXT NOT NULL, source INTEGER NOT NULL, target INTEGER NOT NULL,
        strength REAL NOT NULL, first INTEGER NOT NULL, last INTEGER NOT NULL
    );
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
    /// All its versions, if there are several. The network is one of those.
    pub history: Option<History>,
    /// Its commits and other links, if the nodes are a repository's files. It needs
    /// a history as well.
    pub repository: Option<Repository>,
}

/// Save to `path`, replacing what's there only once everything is written.
pub fn save(
    path: &Path,
    network: &Network,
    positions: &[[f32; 4]],
    view: &BTreeMap<String, String>,
    history: Option<&History>,
    repository: Option<&Repository>,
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
    let result = write(unfinished, network, positions, view, history, repository)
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
    history: Option<&History>,
    repository: Option<&Repository>,
) -> rusqlite::Result<()> {
    let mut db = Connection::open(path)?;
    db.pragma_update(None, "application_id", APPLICATION)?;
    let format = match (history, repository) {
        (Some(_), Some(_)) => FORMAT_WITH_REPOSITORY,
        (Some(_), None) => FORMAT_WITH_VERSIONS,
        (None, _) => FORMAT,
    };
    db.pragma_update(None, "user_version", format)?;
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
    if let Some(history) = history {
        write_history(&all, history)?;
        if let Some(repository) = repository {
            write_repository(&all, repository)?;
        }
    }
    all.commit()?;
    db.close().map_err(|(_, e)| e)
}

/// Nodes keep the numbers they have in the network, so their names aren't repeated.
fn write_history(db: &Connection, history: &History) -> rusqlite::Result<()> {
    db.execute_batch(VERSION_TABLES)?;
    let mut add = db.prepare("INSERT INTO versions VALUES (?, ?, ?)")?;
    for (id, version) in history.versions.iter().enumerate() {
        add.execute(params![id as i64, version.name, version.time])?;
    }
    let mut add = db.prepare("INSERT INTO node_versions VALUES (?, ?, ?)")?;
    for NodeSpan { node, span } in &history.nodes {
        add.execute(params![node, span.first, span.last])?;
    }
    let mut add = db.prepare("INSERT INTO link_versions VALUES (?, ?, ?, ?, ?)")?;
    for l in &history.links {
        let [source, target] = l.ends;
        add.execute(params![
            source,
            target,
            l.strength,
            l.span.first,
            l.span.last
        ])?;
    }
    let mut add_column = db.prepare("INSERT INTO column_versions VALUES (?, ?, ?)")?;
    let mut add = db.prepare("INSERT INTO detail_versions VALUES (?, ?, ?, ?, ?)")?;
    for (id, column) in history.columns.iter().enumerate() {
        let id = id as i64;
        let kind = match column.values.first().map(|v| &v.value) {
            Some(Value::Number(_)) => "number",
            Some(Value::Time(_)) => "time",
            Some(Value::Text(_)) | None => "text",
        };
        add_column.execute(params![id, column.name, kind])?;
        for ValueSpan { node, value, span } in &column.values {
            let (first, last) = (span.first, span.last);
            match value {
                Value::Number(v) => add.execute(params![id, node, v, first, last])?,
                Value::Time(v) => add.execute(params![id, node, v, first, last])?,
                Value::Text(v) => add.execute(params![id, node, v, first, last])?,
            };
        }
    }
    Ok(())
}

fn write_repository(db: &Connection, repository: &Repository) -> rusqlite::Result<()> {
    db.execute_batch(REPOSITORY_TABLES)?;
    db.execute("INSERT INTO repository VALUES (?)", [&repository.system])?;
    let mut add = db.prepare("INSERT INTO commits VALUES (?, ?, ?)")?;
    let mut add_file = db.prepare("INSERT INTO commit_files VALUES (?, ?)")?;
    for (id, commit) in repository.commits.iter().enumerate() {
        add.execute(params![id as i64, commit.time, commit.subject])?;
        for node in &commit.nodes {
            add_file.execute(params![id as i64, node])?;
        }
    }
    let mut add = db.prepare("INSERT INTO file_links VALUES (?, ?, ?, ?, ?, ?)")?;
    for (kind, links) in [
        ("imports", &repository.imports),
        ("together", &repository.together),
    ] {
        for l in links {
            let ([source, target], span) = (l.ends, l.span);
            add.execute(params![
                kind, source, target, l.strength, span.first, span.last
            ])?;
        }
    }
    Ok(())
}

/// The reverse of [`write_repository`].
fn read_repository(db: &Connection) -> rusqlite::Result<Repository> {
    let mut commits: Vec<Commit> = Vec::new();
    let mut query = db.prepare("SELECT time, subject FROM commits ORDER BY id")?;
    let all = query.query_map([], |row| {
        Ok(Commit {
            time: row.get(0)?,
            subject: row.get(1)?,
            nodes: Vec::new(),
        })
    })?;
    for commit in all {
        commits.push(commit?);
    }
    let mut query = db.prepare("SELECT commit_id, node FROM commit_files ORDER BY rowid")?;
    let mut rows = query.query([])?;
    while let Some(row) = rows.next()? {
        // One that isn't there is left out.
        if let Some(commit) = commits.get_mut(row.get::<_, u32>(0)? as usize) {
            commit.nodes.push(row.get(1)?);
        }
    }
    let links = |kind: &str| -> rusqlite::Result<Vec<LinkSpan>> {
        let mut query = db.prepare(
            "SELECT source, target, strength, first, last FROM file_links WHERE kind = ? \
             ORDER BY rowid",
        )?;
        query.query_map([kind], link_span)?.collect()
    };
    Ok(Repository {
        system: db.query_row("SELECT system FROM repository", [], |row| row.get(0))?,
        imports: links("imports")?,
        together: links("together")?,
        commits,
    })
}

/// A link and how long it lasted, from five columns.
fn link_span(row: &rusqlite::Row) -> rusqlite::Result<LinkSpan> {
    Ok(LinkSpan {
        ends: [row.get(0)?, row.get(1)?],
        strength: row.get(2)?,
        span: Span {
            first: row.get(3)?,
            last: row.get(4)?,
        },
    })
}

/// Read only the settings of a project, which is fast for one of any size.
///
/// # Errors
/// If it can't be read, or isn't a project.
pub fn settings(path: &Path) -> Result<BTreeMap<String, String>, String> {
    let (db, _) = connect(path)?;
    read_view(&db).map_err(unreadable)
}

fn unreadable(e: rusqlite::Error) -> String {
    format!("this isn't a readable project: {e}")
}

/// Open the database of a project, and see which format it has.
fn connect(path: &Path) -> Result<(Connection, i32), String> {
    // Without this, SQLite would say only that it can't open the file.
    std::fs::metadata(path).map_err(|e| e.to_string())?;
    let db =
        Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY).map_err(unreadable)?;
    let number = |name| db.pragma_query_value(None, name, |row| row.get::<_, i32>(0));
    if number("application_id").map_err(unreadable)? != APPLICATION {
        return Err("this isn't a data-analyzer project".into());
    }
    let format = number("user_version").map_err(unreadable)?;
    if !(FORMAT..=FORMAT_WITH_REPOSITORY).contains(&format) {
        return Err(format!(
            "this project uses format {format}; this version of the app reads up to \
             {FORMAT_WITH_REPOSITORY}"
        ));
    }
    Ok((db, format))
}

fn read_view(db: &Connection) -> rusqlite::Result<BTreeMap<String, String>> {
    let mut query = db.prepare("SELECT name, value FROM view")?;
    let rows = query.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?;
    rows.collect()
}

/// Open a saved project.
pub fn open(path: &Path) -> Result<Project, String> {
    let (db, format) = connect(path)?;
    let mut project = read(&db).map_err(unreadable)??;
    if format >= FORMAT_WITH_VERSIONS {
        let names = project.network.names.clone();
        let history = read_history(&db, names).map_err(unreadable)??;
        if format == FORMAT_WITH_REPOSITORY {
            let repository = read_repository(&db).map_err(unreadable)?;
            repository.check(&history)?;
            project.repository = Some(repository);
        }
        project.history = Some(history);
    }
    Ok(project)
}

/// The reverse of [`write_history`]. Layers of error are as for [`read`].
fn read_history(db: &Connection, names: Vec<String>) -> rusqlite::Result<Result<History, String>> {
    let mut history = History {
        names,
        ..History::default()
    };
    let mut query = db.prepare("SELECT name, time FROM versions ORDER BY id")?;
    let versions = query.query_map([], |row| {
        Ok(Version {
            name: row.get(0)?,
            time: row.get(1)?,
        })
    })?;
    history.versions = versions.collect::<rusqlite::Result<_>>()?;
    let mut query = db.prepare("SELECT node, first, last FROM node_versions ORDER BY rowid")?;
    let nodes = query.query_map([], |row| {
        Ok(NodeSpan {
            node: row.get(0)?,
            span: Span {
                first: row.get(1)?,
                last: row.get(2)?,
            },
        })
    })?;
    history.nodes = nodes.collect::<rusqlite::Result<_>>()?;
    let mut query = db.prepare(
        "SELECT source, target, strength, first, last FROM link_versions ORDER BY rowid",
    )?;
    let links = query.query_map([], link_span)?;
    history.links = links.collect::<rusqlite::Result<_>>()?;
    let mut query = db.prepare("SELECT id, name, kind FROM column_versions ORDER BY id")?;
    let mut details = db.prepare(
        "SELECT node, value, first, last FROM detail_versions WHERE column = ? ORDER BY rowid",
    )?;
    let mut rows = query.query([])?;
    while let Some(row) = rows.next()? {
        let (id, kind): (i64, String) = (row.get(0)?, row.get(2)?);
        if !["number", "time", "text"].contains(&kind.as_str()) {
            return Ok(Err(format!("a column has the unknown type {kind:?}")));
        }
        let values = details.query_map([id], |row| {
            Ok(ValueSpan {
                node: row.get(0)?,
                value: match kind.as_str() {
                    "number" => Value::Number(row.get(1)?),
                    "time" => Value::Time(row.get(1)?),
                    _ => Value::Text(row.get(1)?),
                },
                span: Span {
                    first: row.get(2)?,
                    last: row.get(3)?,
                },
            })
        })?;
        history.columns.push(ColumnHistory {
            name: row.get(1)?,
            values: values.collect::<rusqlite::Result<_>>()?,
        });
    }
    Ok(history.check().map(|()| history))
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
        // Text is read first, and made compact when it's complete.
        let mut texts = Vec::new();
        let mut values = match row.get::<_, String>(2)?.as_str() {
            "number" => Values::Number(vec![None; names.len()]),
            "time" => Values::Time(vec![None; names.len()]),
            "text" => {
                texts = vec![String::new(); names.len()];
                Values::Text(Words::default())
            }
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
                Values::Text(_) => texts[node as usize] = detail.get(1)?,
            }
        }
        if let Values::Text(all) = &mut values {
            *all = texts.into();
        }
        let name = row.get(1)?;
        columns.push(Column { name, values });
    }

    let view = read_view(db)?;

    let network = Graph::new(node_count, links)
        .map_err(|e| e.to_string())
        .and_then(|graph| Network::new(graph, names, strength, columns));
    Ok(network.map(|network| Project {
        network,
        positions,
        view,
        history: None,
        repository: None,
    }))
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;

    /// A path in a folder of its own, removed afterward.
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
                column("kind", Values::Text(vec!["x", "", "y"].into())),
            ],
        )
        .unwrap();
        Project {
            network,
            positions: vec![[0.1, 0.2, 0.3, 0.4], [0.0; 4], [1e-20, -5.0, 1e10, 0.0]],
            view: BTreeMap::from([("selected".into(), "2".into())]),
            history: None,
            repository: None,
        }
    }

    fn save_all(path: &Path, p: &Project) -> Result<(), String> {
        let (history, repository) = (p.history.as_ref(), p.repository.as_ref());
        save(path, &p.network, &p.positions, &p.view, history, repository)
    }

    fn save_example(path: &Path) -> Project {
        let p = example();
        save_all(path, &p).unwrap();
        p
    }

    #[test]
    fn opens_exactly_what_was_saved() {
        let folder = Temporary::new("round-trip");
        let saved = save_example(&folder.file());
        assert_eq!(open(&folder.file()).unwrap(), saved);
    }

    #[test]
    fn versions_come_back_too() {
        let folder = Temporary::new("versions");
        let mut p = example();
        let mut recorder = da_core::history::Recorder::default();
        let version = |name: &str, time| Version {
            name: name.into(),
            time,
        };
        recorder.add(version("one", None), &p.network);
        // The first node loses its details, and all links.
        let mut other = p.network.clone();
        other.graph = Graph::new(3, vec![]).unwrap();
        other.strength.clear();
        other.columns[0].values = Values::Number(vec![None, Some(1e-9), Some(-3.0)]);
        recorder.add(version("two", Some(-7)), &other);
        p.history = Some(recorder.finish());
        save_all(&folder.file(), &p).unwrap();
        assert_eq!(open(&folder.file()).unwrap(), p);

        // And as a repository.
        let link = |ends, first| LinkSpan {
            ends,
            strength: 2.5,
            span: Span { first, last: 1 },
        };
        let commit = |time, nodes| Commit {
            time,
            subject: "It's \"quoted\"".into(),
            nodes,
        };
        p.repository = Some(Repository {
            system: "Git".into(),
            imports: vec![link([0, 1], 0), link([1, 2], 1)],
            together: vec![link([0, 2], 1)],
            commits: vec![commit(-3, vec![2, 0]), commit(9, vec![1])],
        });
        save_all(&folder.file(), &p).unwrap();
        assert_eq!(open(&folder.file()).unwrap(), p);
        let db = Connection::open(folder.file()).unwrap();
        db.execute("UPDATE commit_files SET node = 7", []).unwrap();
        db.close().unwrap();
        assert!(open(&folder.file()).unwrap_err().contains("doesn't exist"));

        save_all(&folder.file(), &p).unwrap();
        let db = Connection::open(folder.file()).unwrap();
        db.execute("UPDATE node_versions SET last = 9", []).unwrap();
        db.close().unwrap();
        assert!(open(&folder.file()).unwrap_err().contains("doesn't exist"));
    }

    #[test]
    fn saving_again_replaces_the_file() {
        let folder = Temporary::new("again");
        save_example(&folder.file());
        let mut p = example();
        p.view.clear();
        save_all(&folder.file(), &p).unwrap();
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
        assert!(save_all(&folder.file(), &p).is_err());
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
