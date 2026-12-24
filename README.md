# data-analyzer

A desktop app for investigating large networks in 3D. Early days: it draws
generated networks and lets you explore them. The [plan](docs/plan.md) says where
it's going.

## Run it

```bash
cargo run --release -p data-analyzer
```

The first build takes a few minutes. Rust installs the pinned toolchain by itself
if you have [rustup](https://rustup.rs).

- **Drag** to orbit, **right-drag** or **Shift-drag** to pan, **scroll** to zoom
- **Click** a node to see its links, **Esc** to clear, **F** to fit

## Measure drawing speed

```bash
cargo run --release -p data-analyzer -- --bench
```

It orbits for about 40 seconds, prints a table and quits. Keep the window in front.
The other options are listed by `--help`.

## Test

```bash
cargo test --workspace
```

Renderer tests need a GPU and skip themselves without one. Set `DA_REQUIRE_GPU=1`
to make that a failure instead.
