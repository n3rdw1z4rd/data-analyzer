# Packages

`cargo run` is all you need to try the app. To have it in Applications, with its own icon, make a
package. Install the tool for that once:

```bash
cargo install cargo-packager --version 0.11.8 --locked
```

A package is for the system it's made on. All of them end up in `target/packages`.

## Mac

```bash
cargo packager --release -p data-analyzer --formats app
```

That builds the app and makes `Data Analyzer.app`. Copy it to Applications:

```bash
cp -R "target/packages/Data Analyzer.app" /Applications/
```

Use `--formats app,dmg` for a disk image as well.

A package you made yourself opens like any app. It isn't signed by a registered developer, so a Mac refuses
one that was downloaded, until you allow it under **System Settings > Privacy & Security**. Signing takes
a paid Apple developer account.

## Windows

```bash
cargo packager --release -p data-analyzer --formats nsis
```

That makes an installer. Windows may warn that it doesn't know who made it, since that isn't signed
either. The installed app has no console, so it can't print its `--help`.

## Linux

```bash
cargo packager --release -p data-analyzer --formats deb
```

That's for Debian and Ubuntu. Use `appimage` for a file that runs on most others.

## From GitHub

Open [Package app](https://github.com/n3rdw1z4rd/data-analyzer/actions/workflows/package.yml), in the list
of workflows on the Actions tab, and choose **Run workflow**. It makes the Linux package, and the ones for macOS
and Windows if you check them. They're under **Artifacts** at the bottom of the finished run, for 14 days.

## The icon

`apps/data-analyzer/icons` has two drawings: `icon.svg`, and `small.svg` with fewer parts for
small sizes. After changing one, `make.py` in the same folder makes all the files that
systems need from them.

The name, version and description in packages come from `apps/data-analyzer/Cargo.toml`.
