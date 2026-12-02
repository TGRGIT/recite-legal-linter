#!/usr/bin/env bash
# Fuzz recite: build the targets in fuzz/, seed their corpora, and run each in turn.
#
#   tools/fuzz.sh                 every target, FUZZ_TIME seconds each
#   tools/fuzz.sh lint_plain pdf  just those
#   tools/fuzz.sh list            the targets, and what each one reads
#   tools/fuzz.sh build           build them, run nothing
#   tools/fuzz.sh seed            rewrite the seed corpora, run nothing
#   tools/fuzz.sh cmin [TARGET…]  minimise the corpora libFuzzer has grown
#   tools/fuzz.sh repro TARGET FILE   run one input, as a crash report's reproduction
#   tools/fuzz.sh tmin TARGET FILE    shrink a crashing input to the least that still crashes
#
# FUZZ_TIME        seconds per target, counting the corpus replay (default 60)
# FUZZ_TIMEOUT     seconds one input may take before it counts as a hang (default 10)
# FUZZ_SANITIZER   none (default) or address; see docs/FUZZING.md for why none
# FUZZ_TOOLCHAIN   the nightly to build with (default nightly)
# FUZZ_ARGS        anything else for libFuzzer, e.g. "-jobs=4 -workers=4" or "-max_len=65536"
#
# A crash does not stop the run: every target gets its turn, the summary at the end says
# which failed and where the reproducing input is, and the exit status is non-zero if any
# did. Reproduce one with `tools/fuzz.sh repro TARGET fuzz/artifacts/TARGET/crash-…`.
set -euo pipefail
cd "$(dirname "$0")/.."

FUZZ_TIME=${FUZZ_TIME:-60}
FUZZ_TIMEOUT=${FUZZ_TIMEOUT:-10}
FUZZ_SANITIZER=${FUZZ_SANITIZER:-none}
FUZZ_TOOLCHAIN=${FUZZ_TOOLCHAIN:-nightly}
FUZZ_ARGS=${FUZZ_ARGS:-}

# Every target, and the dictionaries it reads. The order is the order they run in:
# the linter first, because that is where most of the code is.
TARGETS=(
  "lint_plain:citation"
  "lint_markdown:citation"
  "lint_configured:citation"
  "config:config"
  "docx:docx citation"
  "docx_parts:docx citation"
  "apply:citation"
  "pdf:pdf citation"
  "reading:citation"
  "wasm_lint:citation"
  "lookup_answer:json"
  "lookup_session:json citation"
  "case_names:citation"
  "url_policy:url"
  "connect_link:url"
  "connect_answers:json"
  "connect_machine:json url"
)

names() { for t in "${TARGETS[@]}"; do echo "${t%%:*}"; done; }

# The targets named, or all of them. One per line, for a `while read` loop: macOS ships
# bash 3.2, which has no `mapfile`.
named_or_all() { if [ $# -gt 0 ]; then printf '%s\n' "$@"; else names; fi; }

dicts_of() {
  local t
  for t in "${TARGETS[@]}"; do
    if [ "${t%%:*}" = "$1" ]; then echo "${t#*:}"; return; fi
  done
}

# What a target reads, from the first line of its own doc comment.
describe() { sed -n '1s|^//! *||p' "fuzz/fuzz_targets/$1.rs"; }

need() {
  if ! cargo "+$FUZZ_TOOLCHAIN" --version >/dev/null 2>&1; then
    echo "fuzzing needs a nightly toolchain: rustup toolchain install $FUZZ_TOOLCHAIN" >&2
    exit 2
  fi
  if ! cargo fuzz --version >/dev/null 2>&1; then
    echo "fuzzing needs cargo-fuzz: cargo install cargo-fuzz" >&2
    exit 2
  fi
}

check_names() {
  local t
  for t in "$@"; do
    if [ -z "$(dicts_of "$t")" ]; then
      echo "no fuzz target called $t; tools/fuzz.sh list says which there are" >&2
      exit 2
    fi
  done
}

fuzz() {
  cargo "+$FUZZ_TOOLCHAIN" fuzz "$@"
}

# recite-wasm and recite-pdf are cdylibs as well as rlibs, for wasm-pack, and cargo links a
# dependency's cdylib too. Instrumented for coverage, that library calls libFuzzer's
# `__sanitizer_cov_*` hooks, which only a fuzz target's own binary defines, and Apple's
# linker refuses a library with undefined symbols where GNU ld lets them be. Nothing ever
# loads it, so leaving them to resolve at load time costs nothing — but it is why a bare
# `cargo fuzz build` fails on a Mac where this script does not.
if [ "$(uname -s)" = Darwin ]; then
  export RUSTFLAGS="${RUSTFLAGS:-} -Clink-arg=-undefined -Clink-arg=dynamic_lookup"
fi

# Debug assertions and overflow checks on: the test suite runs with them, so an overflow
# a document can cause is a failure there and should be one here.
build_flags=(--sanitizer "$FUZZ_SANITIZER" --debug-assertions)

# One target, or every one: `cargo fuzz build` takes at most one name.
build() {
  need
  echo "building the fuzz targets (sanitizer: $FUZZ_SANITIZER)…"
  if [ $# -eq 1 ]; then
    fuzz build "${build_flags[@]}" "$1"
  else
    fuzz build "${build_flags[@]}"
  fi
}

# Where `cargo fuzz build` put the binaries. They are run from here rather than through
# `cargo fuzz run`, which builds first: recite-wasm's build script re-runs on every build
# by design (so the commit it stamps into the page is never stale), and that recompiles
# the module and relinks the target — half a minute, per target, per run.
bin() {
  echo "fuzz/target/$(rustc "+$FUZZ_TOOLCHAIN" -vV | sed -n 's/^host: //p')/release/$1"
}

seed() {
  python3 tools/fuzz-seed.py "$@"
}

# One target's libFuzzer dictionary: its dictionaries, concatenated.
dictionary() {
  local out="fuzz/target/dicts/$1.dict" d
  mkdir -p fuzz/target/dicts
  : >"$out"
  for d in $(dicts_of "$1"); do cat "fuzz/dict/$d.dict" >>"$out"; done
  echo "$out"
}

run() {
  local t
  local -a targets=()
  while IFS= read -r t; do targets+=("$t"); done < <(named_or_all "$@")
  check_names "${targets[@]}"
  build "${targets[@]}"
  seed "${targets[@]}"
  mkdir -p fuzz/logs

  trap 'echo; echo "interrupted" >&2; exit 130' INT
  local failed=0 log status execs cov artifact
  local -a summary=()
  for t in "${targets[@]}"; do
    log="fuzz/logs/$t.log"
    echo
    echo "── $t, ${FUZZ_TIME}s ── $(describe "$t")"
    mkdir -p "fuzz/artifacts/$t" "fuzz/corpus/$t"
    # shellcheck disable=SC2086 # FUZZ_ARGS is a list of flags, split on purpose
    if "$(bin "$t")" -artifact_prefix="fuzz/artifacts/$t/" \
        -max_total_time="$FUZZ_TIME" -timeout="$FUZZ_TIMEOUT" -rss_limit_mb=2048 \
        -dict="$(dictionary "$t")" -print_final_stats=1 $FUZZ_ARGS \
        "fuzz/corpus/$t" >"$log" 2>&1; then
      status=ok
    else
      status=FAILED
      failed=1
    fi
    execs=$(sed -n 's/^stat::number_of_executed_units: *//p' "$log" | tail -1)
    cov=$(grep -oE 'cov: [0-9]+ ft: [0-9]+ corp: [0-9]+' "$log" | tail -1 || true)
    artifact=$(sed -n 's/.*Test unit written to \(.*\)$/\1/p' "$log" | tail -1)
    echo "   $status — ${execs:-0} runs, ${cov:-no coverage reported}"
    if [ "$status" != ok ]; then
      grep -m1 -A1 "panicked at" "$log" | sed 's/^/   /' ||
        grep -m1 -E "ERROR: libFuzzer|timeout after|out-of-memory" "$log" | sed 's/^/   /' || true
      echo "   reproduce: tools/fuzz.sh repro $t ${artifact:-<artifact>}"
      echo "   full log:  $log"
    fi
    summary+=("$(printf '%-16s %-7s %10s runs  %s' "$t" "$status" "${execs:-0}" "${artifact:-}")")
  done
  trap - INT

  echo
  echo "── summary ──"
  printf '%s\n' "${summary[@]}"
  return "$failed"
}

cmin() {
  local t
  local -a targets=()
  while IFS= read -r t; do targets+=("$t"); done < <(named_or_all "$@")
  check_names "${targets[@]}"
  build "${targets[@]}"
  # What `cargo fuzz cmin` does, against the binary already built: merge the corpus
  # into an empty directory, keeping only inputs that add coverage, then swap it in.
  for t in "${targets[@]}"; do
    echo "── minimising $t: $(find "fuzz/corpus/$t" -type f | wc -l | tr -d ' ') inputs"
    rm -rf "fuzz/corpus/$t.cmin"
    mkdir -p "fuzz/corpus/$t.cmin"
    "$(bin "$t")" -merge=1 -timeout="$FUZZ_TIMEOUT" -rss_limit_mb=2048 \
      "fuzz/corpus/$t.cmin" "fuzz/corpus/$t" >"fuzz/logs/$t.cmin.log" 2>&1
    rm -rf "fuzz/corpus/$t"
    mv "fuzz/corpus/$t.cmin" "fuzz/corpus/$t"
    echo "   kept $(find "fuzz/corpus/$t" -type f | wc -l | tr -d ' ')"
  done
}

case "${1:-}" in
  list)
    for t in $(names); do printf '%-16s %s\n' "$t" "$(describe "$t")"; done
    ;;
  build) shift; check_names "$@"; build "$@" ;;
  seed) shift; seed "$@" ;;
  cmin) shift; cmin "$@" ;;
  repro)
    [ $# -eq 3 ] || { echo "usage: tools/fuzz.sh repro TARGET FILE" >&2; exit 2; }
    check_names "$2"
    build "$2"
    RUST_BACKTRACE=1 "$(bin "$2")" "$3"
    ;;
  tmin)
    [ $# -eq 3 ] || { echo "usage: tools/fuzz.sh tmin TARGET FILE" >&2; exit 2; }
    check_names "$2"
    build "$2"
    "$(bin "$2")" -minimize_crash=1 -runs=100000 -timeout="$FUZZ_TIMEOUT" \
      -exact_artifact_path="$3.min" "$3"
    echo "minimised: $3.min"
    ;;
  run) shift; run "$@" ;;
  *) run "$@" ;;
esac
