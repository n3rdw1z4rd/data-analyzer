# data-analyzer

[![CI](https://github.com/n3rdw1z4rd/data-analyzer/actions/workflows/ci.yml/badge.svg)](https://github.com/n3rdw1z4rd/data-analyzer/actions/workflows/ci.yml)

Two desktop apps for investigating large networks in 3D, built on the same window and
analyses.

**data-analyzer** is for data: tables of links, or of anything else.

```bash
cargo run --release -p data-analyzer -- Cargo.lock
```

**repo-analyzer** is for codebases: their files, imports and history.

```bash
cargo run --release -p repo-analyzer -- .
```

- [Getting started](docs/src/getting-started.md)
- [Look into a codebase](docs/src/codebases.md)
- [Contributing](docs/src/contributing.md): style, tests, docs and CI
- [Plan](docs/src/plan.md)

The same pages, with the API reference, are published at
<https://n3rdw1z4rd.github.io/data-analyzer/>.
