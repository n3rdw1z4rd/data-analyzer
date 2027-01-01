# Contributing

## Before you push

```bash
cargo fmt --all
```

```bash
cargo clippy --workspace --all-targets
```

```bash
cargo test --workspace
```

Renderer tests need a GPU and skip themselves without one. Set `DA_REQUIRE_GPU=1` to
make that a failure instead.

## Style

- **rustfmt** decides the layout, using Rust's standard style. VS Code formats on
  save with the settings in the repository.
- **Every public item has a comment** saying what it is for. The compiler warns if
  one is missing, and CI refuses it. These comments become the API reference.
- Comments give the reason, or what isn't obvious. They don't repeat the code.
- Patterns that surprise people new to Rust get a short `// Rust:` note.

## Docs

The guide is Markdown in `docs/src`, with a page for each thing that people want to do. What changes for them also goes into the
[release notes](release-notes.md). To build the whole site, install
[mdBook](https://rust-lang.github.io/mdBook/), then:

```bash
docs/build.sh
```

To write with a live preview of the guide alone:

```bash
mdbook serve docs --open
```

## What CI does

| When | What |
|---|---|
| Every push | Format, lint and test on Linux |
| Every push | Build the app for Linux, attached to the run for 14 days |
| Every push | Build the docs, to catch broken ones |
| Push to `main` | Publish the docs |
| Started by hand | The same as a push, with macOS and Windows too if checked |

To start it by hand, open the
[CI workflow](https://github.com/n3rdw1z4rd/mulapin/actions/workflows/ci.yml)
and choose **Run workflow**.
