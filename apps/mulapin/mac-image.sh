#!/usr/bin/env bash
# Makes a disk image of the Mac app, for others to download:
#
#   cargo packager --release -p mulapin --formats app
#   apps/mulapin/mac-image.sh
#
# `cargo packager` can make one too, but only with the old HFS+ file system, which newer
# versions of macOS may refuse to open. This one uses APFS.
set -euo pipefail
cd "$(dirname "$0")/../../target/packages"

app=mul.apin.app
image=mulapin-mac.dmg
content=$(mktemp -d)
trap 'rm -rf "$content"' EXIT

# This doesn't say who made it, since that takes a paid Apple account. It only seals the
# app, or macOS could call a downloaded one damaged, with no way to allow it.
codesign --force --sign - "$app"
codesign --verify --strict "$app"

# What people see when they open the image: the app, and where to drag it.
cp -R "$app" "$content/"
ln -s /Applications "$content/Applications"
rm -f "$image"
hdiutil create -volname mul.apin -srcfolder "$content" -fs APFS -format UDZO "$image"
echo "Made target/packages/$image"
