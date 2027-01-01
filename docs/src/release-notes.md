# Release notes

## 0.1.0

The first release of mul.apin, a desktop app for investigating data in 3D. Open a table, a database, a network or a folder of
source code, and find out how things are connected.

### Install it

| System | File | Works on |
|---|---|---|
| Mac | `.dmg` | Apple silicon (M1 or later) with macOS 11 or later |
| Windows | `.exe` | 64-bit Windows 10 or later |
| Linux | `.deb` | Ubuntu 24.04, Debian 13, or later |

The packages aren't signed. On a Mac, open the app once, then go to **System Settings > Privacy & Security** and press **Open Anyway**.
Windows may warn that it doesn't know who made the app: choose **More info**, then **Run anyway**.

### What's in it

- **Open nearly anything:** CSV, Excel, LibreOffice, SQLite, GraphML, GEXF, JSON networks, folders and
  repositories.
- **A node graph** that decides everything you see. Filter, combine, color and arrange nodes with tools, switch any of them
  off, and undo. Save a graph by itself to use it with other data.
- **Links from your own data:** connect rows with the same value, times or places close together, or an id that points to
  another row.
- **Patterns:** communities, key nodes, odd ones out, and layers of dependencies with their circles. The app says
  why something is odd, and how sure it is of a group.
- **Arrangements:** by links, along any three columns, on a globe, by folder, by orbit or at random.
- **Time:** play through a column of dates, or replay how a network changed and compare any two versions.
- **Codebases:** files, folders and imports in over 25 languages, with the history from Git, Mercurial, Subversion or CVS.
- **Evidence:** pin nodes, links and folders with notes, and save everything in one project file.
- **Flying** through the network with mouse and keys.
- **Examples:** 6,000 years of global trade, with a timeline to play, and the solar system with about 3,900 bodies. There's also made-up sample data of any size up to a million rows.

### What isn't in it yet

- 4D and quantum analytics, which are still planned
- Several files or tables open at once. It's one at a time, apart from versions of the same network.
- SQL, joining and grouping tables, statistics and charts
- Parquet, SAS, SPSS and Stata files
- Live data, scripts and plugins
- A package for Macs with Intel processors

The [plan](https://n3rdw1z4rd.github.io/mulapin/plan.html) has what comes next.

### Known problems

- **If the app crashes, changes since the last start are lost** unless you saved. The session is only
  written when the app closes, so save now and then.
- **In a network with versions**, the tools **Table**, **Link by Similarity** and **Link by ID or Name** don't work, and neither does
  playing through a column of dates.
- **Details of links** in files from other programs aren't read, apart from their strength.
- **A tool's links go together.** You can change what a tool links, but not remove a single link.
- **Files over 2 GB** can't be opened, except for SQLite databases.
- **Windows has been tried the least.** Please [report what doesn't work](https://github.com/n3rdw1z4rd/mulapin/issues), on any system.

If you share a project, remember that it contains your data and notes, and for
repositories the names of authors.
