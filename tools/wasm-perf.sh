#!/usr/bin/env bash
# Measure the linter where it ships: in a browser.
#
# `crates/recite-core/tests/performance.rs` and `cargo bench` measure recite on the host,
# and the host is the one place the page's numbers cannot come from: the same Rust on
# wasm32 runs behind a different compiler backend and allocator, without SIMD, and every
# report crosses into JavaScript as a JSON string that is parsed again. A module that
# got twice as slow in the tab would pass every other check in this repository.
#
# This drives headless Chromium, through Playwright, against web/public served locally:
# the module directly, from a Worker, for the shapes the host suite guards — and the
# page itself, pressing "Lint a sample brief" and reading the figure the tallies show.
# web/tools/perf.mjs is the driver and holds the budgets; web/tools/perf-worker.js is
# what runs in the browser.
#
# Playwright is not a dependency of the site, and a browser download does not belong in
# `npm ci`, so it is looked for rather than installed: in web/node_modules, then in the
# global npm tree.  `npm install -g playwright && npx playwright install chromium` is the
# one-time setup, and PLAYWRIGHT_BROWSERS_PATH is honoured as Playwright honours it.
set -euo pipefail
cd "$(dirname "$0")/.."

command -v node >/dev/null || { echo "node is not installed" >&2; exit 1; }
ls web/public/pkg/recite_bg.*.wasm >/dev/null 2>&1 || {
  echo "web/public/pkg holds no linter module; run ./web/build.sh (or \`make perf\`, which does)" >&2
  exit 2
}

if ! (cd web && node -e "require.resolve('playwright')" >/dev/null 2>&1); then
  global_root="$(npm root -g)"
  export NODE_PATH="${NODE_PATH:+$NODE_PATH:}${global_root}"
fi

exec node web/tools/perf.mjs "$@"
