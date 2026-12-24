# Getting started

## Run it

Install Rust with [rustup](https://rustup.rs), clone the repository, then:

```bash
cargo run --release -p data-analyzer
```

The first build takes a few minutes. The right version of Rust installs itself.

Builds for Linux, macOS and Windows are also attached to each run of the
[CI workflow](https://github.com/n3rdw1z4rd/data-analyzer/actions/workflows/ci.yml).
Downloading them needs a GitHub account. They aren't signed, so macOS and Windows
will warn about them.

## Move around

| Do this | To |
|---|---|
| Drag | Orbit |
| Right-drag, or Shift-drag | Pan |
| Scroll or pinch | Zoom |
| Click a node | Select it and highlight its links |
| `F` | Fit the whole network in view |
| `Esc` | Clear the selection |

A selected node and its links show through whatever is in front of them.

## Read the picture

- **Colour** is the community. The eight largest get a colour each; the rest are grey.
- **Size** grows with a node's number of links.
- **% of links** keeps the strongest. Lower it when the middle turns to haze.

## Options

```bash
cargo run --release -p data-analyzer -- --nodes 20000 --links 60000 --seed 7
```

`--help` lists them all.
