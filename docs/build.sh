#!/usr/bin/env bash
# Builds the docs site into target/site: the guide (mdBook) and, under api/, the
# reference made from the comments in the code (rustdoc).
set -euo pipefail
cd "$(dirname "$0")/.."

# Broken links between items are errors, not surprises for readers.
RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --locked

# mdBook empties its output folder, so the reference goes in afterwards.
mdbook build docs
cp -R target/doc target/site/api

echo "Open target/site/index.html"
