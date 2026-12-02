#!/usr/bin/env bash
# What the browser modules import from the page, pinned.
#
# A WebAssembly module can reach nothing it does not import. Its import section is
# therefore the complete, machine-readable list of everything the module can do outside
# its own memory — which for these two modules should be: raise an error, print to the
# console, and (the PDF reader only) ask for random bytes that lopdf's encryption support
# needs in order to compile. Nothing else. A clock, a `fetch`, `localStorage` or a
# `Date` arriving through wasm-bindgen from any crate would be a new entry here, and this
# is the check that sees it whichever crate brought it and whatever it was called.
#
# The other guards are lists of known-bad calls (clippy.toml, tools/check-boundary.sh)
# and a run of the module (tools/wasm-smoke.sh). This one needs no list of bad calls: it
# pins the good ones.
#
# Names are wasm-bindgen's, with the hash it appends to each shim (`__wbg_error_757e94…`)
# stripped so that the list reads as what the module does and survives a wasm-bindgen
# release that rehashes everything. The glue module it imports from — `./recite_bg.js`,
# or `wbg` in older wasm-bindgen — is written as `glue`, so an import from any other
# namespace (`env`, `wasi_snapshot_preview1`) shows up as exactly that.
#
# Both directions are checked, as in check-boundary.sh: a new import fails, and so does
# an entry below that nothing imports any more, so the list stays what the module is.
#
# Run by `make imports` and by CI, after ./web/build.sh.
set -euo pipefail
cd "$(dirname "$0")/.."

command -v node >/dev/null || { echo "node is not installed" >&2; exit 1; }

status=0

# The linter. `console_error_panic_hook` is the whole of it: a panic constructs an
# Error, reads its stack and prints it to the console, so that a panic reads as a
# message rather than `unreachable executed`. `Error` and `object_drop_ref` are
# wasm-bindgen's own: throwing a JsError for a Result that was an Err, and releasing a
# JS value the module was handed.
expected_recite=$(cat <<'EOF'
glue.__wbg_Error
glue.__wbg_error
glue.__wbg_new
glue.__wbg_stack
glue.__wbindgen_object_drop_ref
EOF
)

# The PDF reader. The same five, plus one: `crypto.getRandomValues`, which is
# getrandom's browser backend. lopdf's encryption support needs it in order to compile,
# even though nothing here ever encrypts anything, and `wasm_js` in recite-pdf's
# manifest is what selects it. It is the only thing either module may ask the page for
# beyond an error and a console.
expected_recite_pdf=$(cat <<'EOF'
glue.__wbg_Error
glue.__wbg_error
glue.__wbg_getRandomValues
glue.__wbg_new
glue.__wbg_stack
glue.__wbindgen_object_drop_ref
EOF
)

# Print one normalised import per line for the module at $1, sorted.
imports_of() {
  node - "$1" <<'JS'
const fs = require('fs');
const bytes = fs.readFileSync(process.argv[2]);
const mod = new WebAssembly.Module(bytes);
const names = WebAssembly.Module.imports(mod).map(({ module, name }) => {
  const ns = /^(\.\/.*_bg\.js|wbg)$/.test(module) ? 'glue' : module;
  return `${ns}.${name.replace(/_[0-9a-f]{16}$/, '')}`;
});
console.log([...new Set(names)].sort().join('\n'));
JS
}

check() {                             # check <name> <dir> <expected>
  local name="$1" dir="$2" expected="$3" file="" candidate found
  for candidate in "$dir/${name}_bg."*.wasm; do
    [ -f "$candidate" ] && { file="$candidate"; break; }
  done
  if [ -z "$file" ]; then
    echo "$dir holds no ${name} module; run ./web/build.sh" >&2
    exit 2
  fi

  found=$(imports_of "$file")
  if [ "$found" != "$(echo "$expected" | sort)" ]; then
    echo "$name imports something other than what tools/wasm-imports.sh allows:" >&2
    diff <(echo "$expected" | sort) <(echo "$found") \
      | sed 's/^</  no longer imported: /; s/^>/  NEW:               /' >&2
    echo >&2
    echo "  A new import is something the module can now reach in the page. If the page is" >&2
    echo "  meant to give it that, add it above with a line saying why; if not, find the" >&2
    echo "  crate that asked for it (cargo tree -p recite-wasm --target wasm32-unknown-unknown)." >&2
    status=1
  else
    echo "$name: $(echo "$found" | wc -l | tr -d ' ') imports, as allowed"
  fi
}

check recite     web/public/pkg     "$expected_recite"
check recite_pdf web/public/pkg/pdf "$expected_recite_pdf"

[ "$status" -eq 0 ] && echo "imports: ok"
exit "$status"
