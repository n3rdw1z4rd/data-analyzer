# mul.apin

[![CI](https://github.com/n3rdw1z4rd/mulapin/actions/workflows/ci.yml/badge.svg)](https://github.com/n3rdw1z4rd/mulapin/actions/workflows/ci.yml)

**[Documentation](https://n3rdw1z4rd.github.io/mulapin/)** ·
**[Getting started](https://n3rdw1z4rd.github.io/mulapin/getting-started.html)** ·
**[API reference](https://n3rdw1z4rd.github.io/mulapin/api-reference.html)** ·
**[Plan](https://n3rdw1z4rd.github.io/mulapin/plan.html)**

A desktop app for investigating data in 3D: see how things are connected, find what isn't obvious, and
keep the evidence.

![The solar system in 3D: the Sun, planets with their moons, and belts of asteroids in the colors of their groups, above the node graph that links, arranges and colors them](docs/src/images/solar-system.webp)

Open a table, a database, a folder of source code or a network from another program. Every row,
file or package becomes a **node** in space. Then build up what you want to know with tools in a **node graph**,
with wires between them:

- **Tools decide what you see.** They link nodes that have something in common, filter them, arrange them, color
  them, and look for communities or odd ones out. If there's a link in the picture, a tool made it.
- **Your data stays as it is.** The table shows your own columns first, and marks those that a tool worked out.
- **You can go back to it.** Results are the same each time, and a project saves the
  tools together with the data, your pins and your notes. A node graph can also be saved by itself, to use it with
  other data.

The name is from [MUL.APIN](https://en.wikipedia.org/wiki/MUL.APIN), a Babylonian catalog of stars and constellations from
about 3,000 years ago: people looked at scattered points, and saw how they belong together. Where dots don't work, as in
commands, it's `mulapin`.

It runs on Linux, macOS and Windows, on your own computer. It's written in Rust, and draws with the graphics card. It's meant for up to
about 100,000 nodes and 500,000 links, and opens larger tables. It's still early: the
[release notes](https://n3rdw1z4rd.github.io/mulapin/release-notes.html) say what's in it and what isn't.

## Install it

Get your system's file from [Releases](https://github.com/n3rdw1z4rd/mulapin/releases): `.dmg` for Macs with Apple silicon, `.exe`
for Windows, `.deb` for Ubuntu 24.04, Debian 13 and later. They aren't signed, so your system may refuse or warn:
[here's how to open them anyway](https://n3rdw1z4rd.github.io/mulapin/packages.html#open-a-package-you-downloaded). If there's none for your
system, build it yourself.

Then [take a first look](https://n3rdw1z4rd.github.io/mulapin/getting-started.html#a-first-look).

## Build it yourself

All three systems need [Git](https://git-scm.com) and [Rust](https://rustup.rs). The right version of Rust installs itself
on the first build, which takes a few minutes.

### Linux

For Debian and Ubuntu:

```bash
sudo apt-get install -y git curl build-essential mesa-vulkan-drivers libvulkan1
```

```bash
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
```

### macOS

```bash
xcode-select --install
```

```bash
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
```

### Windows

In PowerShell:

```powershell
winget install Git.Git Rustlang.Rustup
```

Rust also needs the C++ Build Tools from Visual Studio. [Its guide](https://rust-lang.github.io/rustup/installation/windows-msvc.html)
says how to install them.

### Then, on all of them

Open a new terminal, so that it finds Rust:

```bash
git clone https://github.com/n3rdw1z4rd/mulapin.git
```

```bash
cd mulapin
```

```bash
cargo run --release -p mulapin
```

That opens with made-up rows to try things on. **File > Examples** has two networks to explore: 6,000
years of [global trade](examples/global-trade/README.md), and the solar system, with
data from NASA/JPL by way of [Wakusei Planets](examples/solar-system/README.md). To open something of your own, add ` -- ` and
its name to the command, or drop it on the window.

### Make a package

A package has its own icon and opens like any other app. Install the tool for it once:

```bash
cargo install cargo-packager --version 0.11.8 --locked
```

Then run the one for your system. It ends up in `target/packages`.

| System | Command | What it makes |
|---|---|---|
| Linux | `cargo packager --release -p mulapin --formats deb` | A package for Debian and Ubuntu. `appimage` runs on most others. |
| macOS | `cargo packager --release -p mulapin --formats app` | An app to copy to Applications |
| Windows | `cargo packager --release -p mulapin --formats nsis` | An installer |

[Packages](docs/src/packages.md) has the details, and how to have GitHub make them.

## What it's for

### Open nearly anything

CSV, Excel, LibreOffice and SQLite, networks as GraphML, GEXF or JSON, and folders of files.

- Explore an export from a database or a spreadsheet that's too large to scroll through.
- Go on with a network from Gephi, NetworkX or Cytoscape.

### Find connections that aren't in the data

Tools link rows with the same value, times or coordinates close together, or an id that points to another row.

- See which orders, reports or accounts share an address, a day or a place.
- Turn tables without any links into a network you can search for groups.

### Find communities, key nodes and odd ones out

- Find groups that belong together, and the few nodes that connect them.
- See what would be cut off if one node were gone.
- Spot connections between groups that otherwise have nothing to do with each other.

### See what depends on what

- Put packages, files or tasks in layers, and find circles among them.
- Before changing something, see everything that needs it.

### Filter, color and arrange with a node graph

Keep, combine or fade nodes by any detail. An **Appearance** tool after a filter gives those nodes
their own color and size.

- Compare two parts of the data by coloring each its own way.
- Put any three columns along x, y and z, or show places on a globe or map.

### Go through time

- Play a column of dates, to see bursts and gaps.
- Replay how a network changed, and compare any two versions.

### Look into a codebase

Files are nodes, folders contain them, and imports are links. It reads the history of Git, Mercurial, Subversion and CVS.

- Get to know a project you've just inherited, or an old one that you want to modernize.
- Find files that always change together although neither imports the other.
- Search inside all files, and see where the matches are.

### Keep the evidence

- Pin nodes, links and folders, each with a note on why.
- Save it all as one project file to open again later.

## Learn more

| | On the website | In this repository |
|---|---|---|
| How to use it | [Guide](https://n3rdw1z4rd.github.io/mulapin/) | [docs/src](docs/src/introduction.md) |
| What's in this version | [Release notes](https://n3rdw1z4rd.github.io/mulapin/release-notes.html) | [release-notes.md](docs/src/release-notes.md) |
| The code, crate by crate | [API reference](https://n3rdw1z4rd.github.io/mulapin/api-reference.html) | [crates](crates) |
| Style, tests, docs and CI | [Contributing](https://n3rdw1z4rd.github.io/mulapin/contributing.html) | [contributing.md](docs/src/contributing.md) |
| What's next, such as 4D | [Plan](https://n3rdw1z4rd.github.io/mulapin/plan.html) | [plan.md](docs/src/plan.md) |

The license is [AGPL-3.0](LICENSE). The data of the examples has [its](examples/global-trade/README.md#license)
[own](examples/solar-system/README.md).
