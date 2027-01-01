# Packages

## Open a package you downloaded

Packages aren't signed by a registered developer, which takes paid accounts. So systems are careful with downloaded ones.

**On a Mac,** open the disk image and drag the app to Applications. Then:

1. Open the app once. The Mac says that it wasn't opened. Press **Done**.
2. Open **System Settings > Privacy & Security** and scroll down to **Security**.
3. Press **Open Anyway** next to the message about mul.apin, and confirm.

That's needed once for each version you download.

**On Windows,** a blue window may say that it protected your PC. Choose **More info**, then **Run anyway**.

**On Linux,** install the package from a terminal, in the folder that has it:

```bash
sudo apt install ./mulapin_*.deb
```

## Make one yourself

To have your own build in Applications, with its own icon, make a package. Install the tool for that once:

```bash
cargo install cargo-packager --version 0.11.8 --locked
```

A package is for the system it's made on. All of them end up in `target/packages`.

### Mac

```bash
cargo packager --release -p mulapin --formats app
```

That builds the app and makes `mul.apin.app`. Copy it to Applications:

```bash
cp -R "target/packages/mul.apin.app" /Applications/
```

To give it to someone else, make a disk image of it:

```bash
apps/mulapin/mac-image.sh
```

That makes `target/packages/mulapin-mac.dmg`. Open it, and drag the app to Applications.

A package you made yourself opens like any app.

### Windows

```bash
cargo packager --release -p mulapin --formats nsis
```

That makes an installer. The installed app has no console, so it can't print its `--help`.

### Linux

```bash
cargo packager --release -p mulapin --formats deb
```

That's for Debian and Ubuntu. Use `appimage` for a file that runs on most others.

### From GitHub

Open [Package app](https://github.com/n3rdw1z4rd/mulapin/actions/workflows/package.yml), in the list
of workflows on the Actions tab, and choose **Run workflow**. It makes the Linux package, and the ones for macOS
and Windows if you check them. They're under **Artifacts** at the bottom of the finished run, for 14 days.

## The icon

`apps/mulapin/icons` has two drawings: `icon.svg`, and `small.svg` with fewer parts for
small sizes. After changing one, `make.py` in the same folder makes all the files that
systems need from them.

The name, version and description in packages come from `apps/mulapin/Cargo.toml`.
