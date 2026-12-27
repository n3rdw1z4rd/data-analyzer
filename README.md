# data-analyzer

[![CI](https://github.com/n3rdw1z4rd/data-analyzer/actions/workflows/ci.yml/badge.svg)](https://github.com/n3rdw1z4rd/data-analyzer/actions/workflows/ci.yml)

A desktop app for investigating large networks in 3D. Open a
repository, a table from CSV, Excel or SQLite, or a network from another program, explore it, search it and save your work.

```bash
cargo run --release -p data-analyzer -- Cargo.lock
```

Without a file, it opens the solar system. The data is from NASA/JPL, by way of
[Wakusei Planets](apps/data-analyzer/samples/README.md).

- [Getting started](docs/src/getting-started.md)
- [Packages](docs/src/packages.md): build an app for your Mac, Windows or Linux
- [Contributing](docs/src/contributing.md): style, tests, docs and CI
- [Plan](docs/src/plan.md)

The same pages, with the API reference, are published at
<https://n3rdw1z4rd.github.io/data-analyzer/>.
