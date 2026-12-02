#!/usr/bin/env bash
# The hexagon's boundary, checked.
#
# Five checks, then the proof of the patterns behind them:
#
#   1. the files allowed to opt out of clippy.toml's deny-list, and the files allowed an
#      inner #![allow(...)], each pinned;
#   2. the calls the browser crates may not make;
#   3. the command line reads its environment in one file;
#   4. the dependencies the browser crates may not have;
#   5. nothing depends on an adapter;
#   6. every pattern above, against the spellings it must and must not catch, and two of
#      the checks against a tree that breaks both.
#
# clippy.toml denies the std calls that compile for wasm32-unknown-unknown and then panic
# in a browser tab. An `#![expect(clippy::disallowed_methods, reason = "…")]` switches
# that off for a file, which is correct for an adapter and a quiet disaster anywhere
# else — and adding one is much easier than arguing with a lint.
#
# So the set of files carrying it is pinned here. A new one fails this check, and the fix
# is either to stop reaching for the world or to add the file below with a reason.
#
# A check that finds something says what and records the failure, and the script goes on
# to the next, so one run names every rule that is broken and exits non-zero at the end.
# Nothing a check expects to fail may end the run through `set -e`; section 6 holds that
# with two rules broken in two sections.
#
# Run by `make check` and by CI.
set -euo pipefail
cd "$(dirname "$0")/.."

status=0

# The crates that are compiled for the browser and run in a visitor's tab: the core, the
# adapter that wraps it for the page, and the PDF reader, which is a second shipped module
# rather than a build-time helper. recite-reading is pure serde but there is no reason to
# exempt it, and recite-connect is protocol shared with the terminal, compiled into the
# browser module and therefore under the same rule.
BROWSER_CRATES=(
  crates/recite-core/src
  crates/recite-wasm/src
  crates/recite-pdf/src
  crates/recite-reading/src
  crates/recite-connect/src
)

# ---------------------------------------------------------------------------
# 1. Who may cross the boundary
# ---------------------------------------------------------------------------

# Adapters, build scripts and test harnesses. Everything here reaches the world on
# purpose, and each file says why at the top.
#
# recite-cli appears once. An inner attribute at a crate root covers every module below
# it, so main.rs's allowance already reaches run.rs, inputs.rs, linted.rs, clock.rs,
# environment.rs, fsio.rs, courtlistener.rs and cloud.rs, and an attribute in any of
# those would do nothing. The whole crate is the terminal adapter, which is what the rule
# intends; but it does mean a new module of recite-cli is exempt without appearing here,
# and that is worth knowing when reading this list. Section 3 narrows one part of it: the
# environment is read in environment.rs and nowhere else.
allowed=$(cat <<'EOF'
crates/recite-cli/src/main.rs
crates/recite-cli/tests/cli.rs
crates/recite-cli/tests/cloud.rs
crates/recite-core/tests/golden.rs
crates/recite-core/tests/performance.rs
crates/recite-testkit/src/lib.rs
crates/recite-wasm/build.rs
crates/recite-pdf/examples/read-pdf.rs
EOF
)

# `allow` and `expect` both suppress a lint; `clippy::style` is the group the lint belongs
# to and `clippy::all` contains that group, so naming either suppresses it without ever
# spelling it. And an attribute may list several lints, on one line or — as rustfmt lays
# out a long list — one per line. The first alternative matches any of the three anywhere
# inside a single-line `allow(...)`; the second matches a lint on a line of its own. (This
# used to require the lint to be the attribute's only item, and
# `#![allow(clippy::disallowed_methods, clippy::too_many_lines)]` walked straight past.)
# The terminator stops `clippy::all` from claiming `clippy::allow_attributes`.
lints='clippy::(disallowed_methods|style|all)([^a-z_]|$)'
suppressors="(allow|expect)\\([^)]*${lints}|^\\s*${lints}"

# The lines EXPECTED and FOUND do not share, each said as gone or new. diff exits 1 when
# there are any, which is whenever this is called, and under `pipefail` that ended the
# script right here once, before the explanation and every later section: hence the
# `|| true`. Each pin below is a function, so that section 6 can run it in a tree of its
# own.
pin_diff() { # EXPECTED FOUND
  { diff <(echo "$1") <(echo "$2") || true; } \
    | sed -n 's/^< \(.\)/  no longer there: \1/p; s/^> \(.\)/  NEW:            \1/p'
}

# Fails unless the files under crates/ carrying a suppressor are exactly ALLOWED.
pin_opt_outs() { # ALLOWED
  local found expected
  # `|| true`, here and below: with `pipefail`, a grep that matched nothing would
  # otherwise end the script through `set -e`, silently, where the diff is the message.
  found=$(grep -rlE "$suppressors" crates --include='*.rs' | sort || true)
  expected=$(echo "$1" | sort)
  if [ "$found" != "$expected" ]; then
    echo "the set of files allowed to reach the world has changed:" >&2
    pin_diff "$expected" "$found" >&2
    echo >&2
    echo "  A new one is a file that gave up on the boundary. If that is right, add it to" >&2
    echo "  tools/check-boundary.sh with a reason; if not, take the world as a parameter." >&2
    status=1
  fi
}
pin_opt_outs "$allowed"

# Every other exemption is `#[expect(lint, reason = "…")]`, which fails once the lint no
# longer fires; clippy's allow_attributes and allow_attributes_without_reason hold that
# for an outer attribute. allow_attributes skips inner ones, `#![allow(…)]`, in any
# module, so the files that may carry one are pinned here. An inner allow is right only
# where expect cannot serve: a lint that fires in some compilations of a file and not
# others. tests/common/mod.rs is the one: each test binary that includes it uses a
# different subset of its helpers.
inner_allowed='crates/recite-core/tests/common/mod.rs'
inner_allow='^\s*#!\[allow\('

# The source tree the pin walks: the workspace's crates. A function, so that the proof
# in section 6 can ask it in a tree of its own.
source_trees() {
  SOURCE_TREES=(crates)
  return 0
}
# The files under those trees carrying an inner #![allow(...)], sorted, one per line.
inner_allows() {
  source_trees
  grep -rlE "$inner_allow" "${SOURCE_TREES[@]}" --include='*.rs' | sort || true
}

# Fails unless the files carrying an inner #![allow(...)] are exactly ALLOWED.
pin_inner_allows() { # ALLOWED
  local found expected
  found=$(inner_allows)
  expected=$(echo "$1" | sort)
  if [ "$found" != "$expected" ]; then
    echo "the set of files with an inner #![allow(...)] has changed:" >&2
    pin_diff "$expected" "$found" >&2
    echo >&2
    echo "  Write #![expect(lint, reason = \"…\")] instead, which fails once it is stale." >&2
    echo "  If the lint fires in only some compilations of the file, list it here, with why." >&2
    status=1
  fi
}
pin_inner_allows "$inner_allowed"

# ---------------------------------------------------------------------------
# 2. The browser crates may not cross it at all
# ---------------------------------------------------------------------------

# Belt and braces: clippy would catch these, but only if somebody runs clippy, and this is
# a grep that runs in a second and needs no toolchain.
#
# Every call is listed in both its bare and its fully-qualified spelling, because a
# leading `[^a-zA-Z_:]` guard — the obvious way to stop `my_env::var` matching — also
# rejects the `::` in `std::time::SystemTime::now`, which is the spelling somebody reaches
# for precisely when they have not imported the type.
#
# The last line is `std::path`, not `std::fs`: `Path::is_file` and its siblings stat the
# filesystem, and are the calls clippy.toml singles out as the ones a `std::fs` grep never
# sees. They are method calls, so they are matched by their spelling at the call site.
hazard='(std::)?(time::)?(SystemTime|Instant)::now|\.elapsed\(\)'
hazard="$hazard"'|std::fs::|std::env::var|std::env::current_dir|std::env::current_exe|std::env::args'
hazard="$hazard"'|(std::)?thread::(sleep|spawn)'
hazard="$hazard"'|\.(is_file|is_dir|exists|metadata)\(\)'

# The calls are collected and then judged, rather than the pipeline's status being asked:
# under `pipefail` a grep that cannot read one directory exits 2 whatever it found in the
# others, and the calls it printed went unrecorded. A directory listed and gone is a
# failure of its own.
for crate in "${BROWSER_CRATES[@]}"; do
  if [ ! -d "$crate" ]; then
    echo "$crate is listed as a browser crate in tools/check-boundary.sh and is not there" >&2
    status=1
  fi
done
calls=$(grep -rnE --include='*.rs' "$hazard" "${BROWSER_CRATES[@]}" \
          | grep -vE ':[0-9]+:\s*(//|///|//!)' || true)
if [ -n "$calls" ]; then
  echo "$calls"
  echo >&2
  echo "a crate that runs in the browser reached for the world above." >&2
  echo "See docs/ARCHITECTURE.md. (A comment is exempt; a call is not.)" >&2
  status=1
fi

# ---------------------------------------------------------------------------
# 3. The command line reads its environment in one place
# ---------------------------------------------------------------------------

# The command line may read the environment, and reads it in one file, as it reads the
# clock in one: crates/recite-cli/src/environment.rs, once, at the start of a run. The
# rest of the crate is handed values. The crate-wide allowance in main.rs means clippy
# cannot say this, so this does.
#
# A read through the module, `env::var(..)`, and the two ways round it: importing the
# function bare, which docs/STYLE.md forbids anyway, and renaming the module.
env_fns='(var|var_os|vars|vars_os)\b'
env_reads="(std::)?env::$env_fns"
env_reads="$env_reads|use std::env::\\{[^}]*\\b$env_fns"
env_reads="$env_reads|use std::env( as |::$env_fns)"

# Of grep's `file:line:text` output on stdin, the lines that are reads outside HOME: the
# home's own lines and comments are dropped. The dot in the home's name is a dot.
outside_home() {
  grep -v "^${1//./\\.}:" | grep -vE ':[0-9]+:\s*(//|///|//!)'
}
# Fails on a read of the environment anywhere under the TREES but in HOME. The reads are
# collected and then judged, as section 2's calls are.
check_env_home() { # HOME TREE...
  local home=$1 reads
  shift
  reads=$(grep -rnE --include='*.rs' "$env_reads" "$@" | outside_home "$home" || true)
  if [ -n "$reads" ]; then
    echo "$reads"
    echo >&2
    echo "the environment was read outside ${home}. Add the variable to" >&2
    echo "Environment there and take the value from it." >&2
    status=1
  fi
}
# The command line's home. A second crate that needs the environment gets a home of
# its own, listed here. A function, so that section 6 can run it in a tree of its own.
env_homes() {
  check_env_home crates/recite-cli/src/environment.rs crates/recite-cli/src
}
env_homes

# ---------------------------------------------------------------------------
# 4. The browser's dependency lists stay short
# ---------------------------------------------------------------------------

# The linter and the protocol crate are both compiled into the page, so neither may
# pull in a socket, a runtime, a thread pool or an argument parser — each of which
# either fails the wasm build three crates down or compiles and dies in the tab.
#
# Matches every spelling cargo accepts for a dependency key: `clap = "4"`,
# `clap.workspace = true`, `clap={...}`, and the quoted form.
for manifest in crates/recite-core/Cargo.toml crates/recite-connect/Cargo.toml; do
  for forbidden in clap rayon ureq reqwest hyper tokio async-std anyhow; do
    if grep -qE "^\\s*[\"']?${forbidden}[\"']?\\s*[.=]" "$manifest"; then
      echo "${manifest%/Cargo.toml} depends on ${forbidden}, which belongs in an adapter." >&2
      status=1
    fi
  done
done

# ---------------------------------------------------------------------------
# 5. Nothing depends on an adapter
# ---------------------------------------------------------------------------

# The arrows in docs/ARCHITECTURE.md point inwards and only inwards. An adapter depends
# on the core, the protocol crate or the interchange crate, and nothing depends on an
# adapter — not another adapter, and not a crate further in. Cargo's refusal of cycles
# covers some of that and not all: recite-core depending on recite-pdf is not a cycle.
#
# Every kind of dependency counts, dev and build included. A test of one adapter that
# links another is the start of a seam nobody drew.
ADAPTERS='["recite-cli","recite-wasm","recite-pdf"]'

# Reads `cargo metadata` and prints one `FROM -> ADAPTER` line per offending edge.
adapter_edges() {
  jq -r --argjson adapters "$ADAPTERS" '
    .packages[]
    | .name as $from
    | .dependencies[]
    | select(.name as $to | $adapters | index($to))
    | "\($from) -> \(.name)\(if .kind then " (\(.kind))" else "" end)"'
}

# Reads the graph of the workspace the remaining arguments name to `cargo metadata` —
# none for the root — and fails on every edge to an adapter in it.
check_graph() { # LABEL [--manifest-path FILE]
  local label=$1 metadata edges
  shift
  if ! metadata=$(cargo metadata --format-version 1 --no-deps --offline "$@" 2>/dev/null); then
    echo "cargo metadata failed for ${label}; run it by hand to see why" >&2
    status=1
    return 0
  fi
  edges=$(adapter_edges <<<"$metadata")
  if [ -n "$edges" ]; then
    echo "a crate depends on an adapter, in ${label}:" >&2
    while IFS= read -r edge; do echo "  $edge"; done <<<"$edges" >&2
    echo >&2
    echo "  Adapters are the outside of the hexagon. What two of them share belongs in" >&2
    echo "  the core, recite-connect or recite-reading. See docs/ARCHITECTURE.md." >&2
    status=1
  fi
}

if ! command -v jq >/dev/null; then
  echo "jq is not installed; it is needed to read the dependency graph" >&2
  status=1
else
  check_graph "the workspace"
fi

# ---------------------------------------------------------------------------
# 6. The patterns above, proved against what they must catch
# ---------------------------------------------------------------------------

# A grep is only a guard if it matches what it claims to. Each line below is a spelling
# that slipped past once, or would have, and this fails if any stops matching — so the
# patterns cannot be loosened by accident, and a new spelling is added here first.
must_suppress=(
  '#![allow(clippy::disallowed_methods)]'
  '#![expect(clippy::disallowed_methods)]'
  '#[allow(clippy::disallowed_methods)]'
  '#![allow(clippy::all)]'
  '#![allow(clippy::style)]'
  '#![allow(clippy::disallowed_methods, clippy::too_many_lines)]'
  '#![allow(clippy::too_many_lines, clippy::disallowed_methods)]'
  '    clippy::disallowed_methods,'
  '#![expect(clippy::disallowed_methods, reason = "a build script")]'
)
for line in "${must_suppress[@]}"; do
  grep -qE "$suppressors" <<<"$line" || {
    echo "the suppressor pattern no longer matches: $line" >&2; status=1
  }
done
# And a lint that merely starts with the same letters is not the group.
if grep -qE "$suppressors" <<<'#![allow(clippy::allow_attributes)]'; then
  echo "the suppressor pattern claims clippy::allow_attributes" >&2; status=1
fi

must_hazard=(
  'let t = Instant::now();'
  'let t = std::time::Instant::now();'
  'SystemTime::now()'
  'start.elapsed()'
  'std::fs::read(path)'
  'std::env::var("HOME")'
  'std::env::current_exe()'
  'thread::sleep(d)'
  'std::thread::spawn(f)'
  'path.is_file()'
  'path.is_dir()'
  'path.exists()'
  'path.metadata()'
)
for line in "${must_hazard[@]}"; do
  grep -qE "$hazard" <<<"$line" || {
    echo "the hazard pattern no longer matches: $line" >&2; status=1
  }
done
must_env=(
  'env::var(lookup::API_KEY_ENV)'
  'std::env::var_os("NO_COLOR")'
  'for (k, v) in env::vars() {'
  'env::vars_os()'
  'use std::env::{self, var_os};'
  'use std::env::var;'
  'use std::env as e;'
)
for line in "${must_env[@]}"; do
  grep -qE "$env_reads" <<<"$line" || {
    echo "the environment pattern no longer matches: $line" >&2; status=1
  }
done
# `env!` is a compile-time macro and `env::args` the command line; neither is a read of
# the environment this rule is about.
for line in 'env!("CARGO_PKG_VERSION")' 'env::args()' 'env::var_name_is_not_a_call' \
    'use std::env;' 'use std::{env, fmt};' 'use std::env::{self, args};'; do
  if grep -qE "$env_reads" <<<"$line"; then
    echo "the environment pattern claims: $line" >&2; status=1
  fi
done
# A comment is exempt, and must stay so: the same filter section 2 applies.
if printf 'x.rs:1:    // Instant::now() would panic here\n' \
     | grep -E "$hazard" | grep -qvE ':[0-9]+:\s*(//|///|//!)'; then
  echo "a comment naming a hazard is being counted as a call" >&2; status=1
fi
# The one-home filter: the home's own reads and its comments are dropped, a read in any
# other file is kept, and the dot in the home's name matches a dot and nothing else.
sample=$'crates/recite-cli/src/environment.rs:9:    env::var_os(name)'
sample+=$'\ncrates/recite-cli/src/environment_rs:9:    env::var("A")'
sample+=$'\ncrates/recite-cli/src/run.rs:3:    // env::var("B") belongs in environment.rs'
sample+=$'\ncrates/recite-cli/src/run.rs:4:    env::var("C")'
want=$'crates/recite-cli/src/environment_rs:9:    env::var("A")'
want+=$'\ncrates/recite-cli/src/run.rs:4:    env::var("C")'
if [ "$(outside_home crates/recite-cli/src/environment.rs <<<"$sample")" != "$want" ]; then
  echo "the one-home filter no longer keeps exactly the reads it must:" >&2
  outside_home crates/recite-cli/src/environment.rs <<<"$sample" | sed 's/^/  /' >&2
  status=1
fi

# The adapter filter, against a graph with every edge it must and must not report, in
# the shape `cargo metadata` gives them: an adapter on an adapter; a dev-dependency; a
# build-dependency; one renamed with `package =`, where the package is in `name` and the
# alias in `rename`; one that is optional and only for one target; a core crate on an
# adapter; and the ordinary inward edges that are the whole point.
fixture='{"packages":[
  {"name":"recite-wasm","dependencies":[{"name":"recite-core","kind":null},{"name":"recite-cli","kind":null}]},
  {"name":"recite-cli","dependencies":[{"name":"recite-core","kind":null},{"name":"recite-pdf","kind":"dev"}]},
  {"name":"recite-core","dependencies":[{"name":"regex","kind":null},{"name":"recite-pdf","kind":null}]},
  {"name":"recite-pdf","dependencies":[{"name":"recite-reading","kind":null}]},
  {"name":"recite-reading","dependencies":[
    {"name":"recite-cli","kind":"build","target":null},
    {"name":"recite-wasm","rename":"page","kind":null,"target":null},
    {"name":"recite-pdf","kind":null,"optional":true,"target":"cfg(unix)"}]},
  {"name":"some-host","dependencies":[{"name":"recite-core","kind":null},{"name":"recite-cli","kind":null}]}
]}'
want=$'recite-wasm -> recite-cli\nrecite-cli -> recite-pdf (dev)\nrecite-core -> recite-pdf'
want+=$'\nrecite-reading -> recite-cli (build)\nrecite-reading -> recite-wasm'
want+=$'\nrecite-reading -> recite-pdf\nsome-host -> recite-cli'
if command -v jq >/dev/null && [ "$(adapter_edges <<<"$fixture")" != "$want" ]; then
  echo "the adapter filter no longer reports exactly the edges it must:" >&2
  adapter_edges <<<"$fixture" | sed 's/^/  /' >&2
  status=1
fi

# The inner-allow pin, against what it must and must not count.
for line in '#![allow(dead_code, reason = "x")]' '    #![allow(clippy::x, reason = "y")]'; do
  grep -qE "$inner_allow" <<<"$line" || {
    echo "the inner-allow pattern no longer matches: $line" >&2; status=1
  }
done
for line in '#![expect(dead_code, reason = "x")]' '#[allow(dead_code)]' '// #![allow(x)] here'; do
  if grep -qE "$inner_allow" <<<"$line"; then
    echo "the inner-allow pattern claims: $line" >&2; status=1
  fi
done
# And the pin walks the crates, Rust files only: in a tree of its own, with one planted
# and a text file beside it that must not count.
proof=$(mktemp -d)
mkdir -p "$proof/crates/a/src"
printf '#![allow(dead_code)]\n' | tee "$proof/crates/a/src/lib.rs" \
  "$proof/crates/a/src/notes.txt" >/dev/null
if [ "$(cd "$proof" && inner_allows 2>&1)" != 'crates/a/src/lib.rs' ]; then
  echo "the inner-allow pin no longer walks the crates, Rust files only:" >&2
  (cd "$proof" && inner_allows 2>&1) | sed 's/^/  /' >&2
  status=1
fi
rm -r "$proof"

# And one broken rule does not hide the next. In a tree with an opt-out nobody listed
# (section 1) and an environment read outside its home (section 3), the sections run as
# they run above, in a subshell with `set -euo pipefail` in force: both are reported, the
# first with its explanation, and the run fails. The pin's diff once ended the script
# before either of those.
proof=$(mktemp -d)
mkdir -p "$proof/crates/a/src" "$proof/crates/recite-cli/src"
printf '#![expect(clippy::disallowed_methods, reason = "x")]\n' >"$proof/crates/a/src/lib.rs"
printf 'fn f() -> bool { std::env::var("X").is_ok() }\n' >"$proof/crates/recite-cli/src/run.rs"
# The subshell starts from a clean status, so that its exit is the sections' alone.
real_status=$status
status=0
set +e
(
  set -e
  cd "$proof"
  pin_opt_outs ''
  pin_inner_allows ''
  env_homes
  exit "$status"
) >"$proof/log" 2>&1
code=$?
set -e
status=$real_status
missing=''
grep -q '^  NEW: *crates/a/src/lib\.rs$' "$proof/log" || missing+=' the opt-out'
grep -q 'A new one is a file that gave up on the boundary' "$proof/log" || missing+=' its explanation'
grep -q 'read outside crates/recite-cli/src/environment\.rs' "$proof/log" || missing+=' the read'
if [ "$code" -ne 1 ] || [ -n "$missing" ]; then
  echo "a broken rule in one section no longer leaves the next to report its own (exit $code; missing:${missing:- nothing}):" >&2
  sed 's/^/  /' "$proof/log" >&2
  status=1
fi
rm -r "$proof"

[ "$status" -eq 0 ] && echo "boundary: ok"
exit "$status"
