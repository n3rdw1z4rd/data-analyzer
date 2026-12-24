# Getting started

## Run it

Install Rust with [rustup](https://rustup.rs), clone the repository, then:

```bash
cargo run --release -p data-analyzer -- Cargo.lock
```

That opens the network of packages this app is built from. Without a file, it makes up
a sample. The first build takes a few minutes. The right version of Rust installs itself.

A Linux build, and sometimes macOS and Windows ones, is also attached to each run of the
[CI workflow](https://github.com/n3rdw1z4rd/data-analyzer/actions/workflows/ci.yml).
Downloading it needs a GitHub account.

## Open your own data

Use **Open…**, drop a file on the window, or give its name on the command line.

| File | What it becomes |
|---|---|
| `Cargo.lock` | A Rust project's packages. A link means "depends on". |
| `.csv`, `.tsv` | A table with one link per row |
| `.network` | A project you saved |

A table needs a first row naming its columns. `source` and `target` (or `from` and
`to`) hold the names of the two nodes; without those, the first two columns do. A
`weight` or `strength` column is optional:

```csv
source,target,weight
ann,bo,3
bo,cy,1.5
```

Rows that make no sense are left out and listed under the file's name.

New data is then laid out: linked nodes pull together, the rest push apart. You can
look around meanwhile, or stop it early. The same file always gets the same layout.

**Save** keeps the network, its layout and your view in one `.network` file. That's a
SQLite database, so other tools can read it too.

## Move around

| Do this | To |
|---|---|
| Drag | Orbit |
| Right-drag, or Shift-drag | Pan |
| Scroll or pinch | Zoom |
| Click a node, or a row in the table | Select it and highlight its links |
| Click a column's name | Sort by it; again to reverse |
| `F` | Fit the selected node and its connections, or the whole network, in view |
| `Esc` | Clear the selection |
| `Cmd+F` (Mac) or `Ctrl+F` | Search. `Enter` goes to the first result. |
| `Cmd+O` or `Ctrl+O` | Open |
| `Cmd+S` or `Ctrl+S` | Save |

The view turns and zooms around the selected node, or around the centre of the network
when nothing is selected. Panning moves it aside until you press `F` or select something
else.

Selecting a node also moves in or out to show its direct connections. For a node with
more than 20, that's the nearest nine in ten. Untick **Frame the selection** to keep the
same distance instead.

A search looks in names and details, and fades everything it doesn't find.

A selected node and its links show through whatever is in front of them.

## Read the picture

- **Colour** is the detail chosen under "colour by". Its eight commonest values get a
  colour each; the rest are grey.
- **Position** has no meaning of its own. Only being near or far does, roughly.
- **Size** grows with a node's number of links.
- **Names** are those of the busiest nodes, what a search found, or the selected node's
  neighbours.
- **% of links** keeps the strongest. Lower it when the middle turns to haze.

## Options

```bash
cargo run --release -p data-analyzer -- --nodes 20000 --links 60000 --seed 7
```

`--help` lists them all.
