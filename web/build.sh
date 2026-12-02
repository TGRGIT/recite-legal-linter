#!/usr/bin/env bash
# Build the WebAssembly modules into web/public/pkg/.
#
#   ./web/build.sh            release build
#   ./web/build.sh --dev      faster to compile, much slower to run
#
# Two modules, deliberately. The linter is what every visitor loads; the PDF reader is
# half a megabyte more, fetched by the page only when somebody actually drops a PDF on
# it. They share `recite-reading` and nothing else.
#
# The linter used to be pinned here by git revision, from another repository, and the pin
# drifted eighteen commits without anything noticing. It is `crates/recite-core` in this
# workspace now, so what ships is what is checked out, and `crates/recite-wasm/build.rs`
# stamps the commit into the binary for the About dialog.
set -euo pipefail
cd "$(dirname "$0")/.."

profile="--release"
[[ "${1:-}" == "--dev" ]] && profile="--dev"

command -v wasm-pack >/dev/null || {
  echo "wasm-pack is not installed: cargo install wasm-pack" >&2
  exit 1
}
rustup target list --installed 2>/dev/null | grep -qx wasm32-unknown-unknown || {
  echo "the wasm32-unknown-unknown target is missing: rustup target add wasm32-unknown-unknown" >&2
  exit 1
}

build() {                             # build <crate dir> <out dir> <name>
  local crate="$1" out="$2" name="$3"
  rm -f "$out/${name}_bg."*.wasm
  wasm-pack build "$crate" $profile --target web --out-dir "$PWD/$out" --out-name "$name"

  # Stamp the binary's own hash into its name. The Worker serves anything hashed with
  # `immutable`, which is the difference between a returning visitor revalidating a
  # couple of megabytes and not asking at all; the glue code names the file once, so
  # rewriting that one reference is enough.
  local hash
  hash="$(shasum -a 256 "$out/${name}_bg.wasm" | cut -c1-12)"
  mv "$out/${name}_bg.wasm" "$out/${name}_bg.$hash.wasm"
  perl -pi -e "s/'${name}_bg\.wasm'/'${name}_bg.$hash.wasm'/" "$out/$name.js"
  grep -q "${name}_bg.$hash.wasm" "$out/$name.js" || {
    echo "could not rewrite the wasm reference in $out/$name.js" >&2
    exit 1
  }

  # wasm-pack writes a .gitignore of its own inside the output directory; the repository
  # already ignores web/public/pkg, and leaving it there only confuses `git status`. The
  # rest of the npm scaffolding is excluded from the upload by web/public/.assetsignore.
  rm -f "$out/.gitignore"

  printf '\nbuilt %s — %s (%s gzipped)\n' \
    "$out/${name}_bg.$hash.wasm" \
    "$(du -h "$out/${name}_bg.$hash.wasm" | cut -f1)" \
    "$(gzip -9 -c "$out/${name}_bg.$hash.wasm" | wc -c | awk '{printf "%.0f KB", $1/1024}')"
}

build crates/recite-wasm web/public/pkg recite
build crates/recite-pdf web/public/pkg/pdf recite_pdf
