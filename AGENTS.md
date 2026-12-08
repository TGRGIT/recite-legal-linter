# Working on recite

One repository, one workspace, seven crates. `docs/ARCHITECTURE.md` says how they fit
together and why, and `docs/ENGINEERING.md` says which tool holds each rule and which
rules nothing holds yet; this file is the short version, plus the two mistakes this
project has actually made.

```
crates/recite-core      the linter. No clock, no filesystem, no sockets, no threads.
crates/recite-connect   Google Drive and Microsoft 365: the protocol, not the socket.
                        Compiled into the browser, so under the same rule as the core.
crates/recite-cli       the terminal adapter. All four of those, on purpose.
crates/recite-wasm      the browser adapter.
crates/recite-pdf       a PDF reader, its own WebAssembly module.
crates/recite-reading   the JSON between the two browser modules.
crates/recite-testkit   fixtures, dev only.
web/                    the site and its Cloudflare Worker. See web/AGENTS.md.
fuzz/                   libFuzzer targets, a workspace of their own. See docs/FUZZING.md.
action.yml              recite as a GitHub Action: one step, tools/action.sh. A release is
                        .github/workflows/release.yml, from `main`. See docs/CI.md.
```

**The rule:** `recite-core` is compiled to `wasm32-unknown-unknown` and run inside a
visitor's tab, so the document being linted never leaves their machine. It therefore has
no clock, no filesystem, no sockets and no threads. The adapters have all of them and
nothing here restricts them.

Two things make that easy to break without noticing, and both have already happened.

## 1. A dependency that does not build for the browser

`ureq` was added as an unconditional dependency, and the wasm build stopped compiling —
not with a message about `ureq`, but three levels down:

```
error: the wasm*-unknown-unknown targets are not supported by default,
       you may need to enable the "js" feature.
  --> getrandom-0.2.17/src/lib.rs:346:9
```

(`ureq` → `rustls` → `getrandom`. Do not take that suggestion: it would ship JS bindings
for a cryptographic RNG to a page that never opens a connection.)

This is now structural rather than remembered. Neither `recite-core`'s nor
`recite-connect`'s dependency list has an HTTP client, an argument parser or a thread pool
in it, and `tools/check-boundary.sh` fails if one appears in either. **Before adding a dependency to the core, check it builds for
wasm.** Anything that opens sockets, verifies TLS, reads the clock, spawns threads or
touches the filesystem probably does not — and it probably belongs in an adapter anyway.

There used to be a `lookup` Cargo feature gating eleven `#[cfg]` attributes so that half
of the core's `lookup/` compiled for the browser. It is gone. What replaced it is two
ports — `lookup::CitationSource` and `lookup::Clock` — so the whole of the batching, the
throttle arithmetic and the response parsing compiles everywhere and only the socket is
the adapter's. A host with its own transport gets all of it rather than reimplementing it in
JavaScript, and a citation linter that reports a correct citation as wrong is worse than
one that says nothing.

## 2. A call that compiles and then panics in the browser

Worse than a build failure, because CI stays green and the page dies at runtime with
`unreachable executed` and no stack. On `wasm32-unknown-unknown` these all compile:

| Do not call, in the core | Instead |
|---|---|
| `Instant::now()`, `SystemTime::now()` | take the year as a `Host`, or time through the `lookup::Clock` port |
| `std::fs::*`, `Path::is_file`, `Path::is_dir` | take `&[u8]` or `&str` |
| `std::env::var` | the host reads it and passes the value in |
| `std::thread::sleep` | return the duration, or wait through `lookup::Clock` |

**A wasm compile check cannot catch these.** That is the entire problem, and it is why
`clippy.toml` exists: a `disallowed-methods` list, evaluated in CI's `checks` job, on the
host, across all targets. Note that `RUSTFLAGS: -D warnings` does not help on its own —
rustc does not evaluate `clippy::` tool lints, so `cargo test` and `cargo check` ignore
them entirely.

An adapter says it is one with `#![expect(clippy::disallowed_methods, reason = "…")]`,
the reason saying what it reaches for — once, at its crate root, in the case of
`recite-cli`, because an inner attribute there covers every module of the crate and one in
a module would do nothing. Inside `recite-cli`, the environment is read in one file,
`environment.rs`, once per run; the rest of the crate is handed values, and the boundary
script fails on a read anywhere else. `tools/check-boundary.sh` pins the set of files carrying that attribute, in any
spelling that suppresses the lint (`expect`, a list of several lints, or the `style` and
`all` groups that contain it), so adding one is a deliberate act rather than the path of
least resistance. The script also proves its own patterns against those spellings, so
they cannot be loosened without saying so.

The shapes worth copying when you add something:

* **`Host { current_year }`** is a value, not a `trait Clock`. `Instant` and `SystemTime`
  have no constructor but `now()`, so a trait returning one compiles for wasm32 and then
  cannot be implemented there. An `i32` cannot be called.
* **`throttle_wait(retry_after, body, now: SystemTime)`** takes the time rather than
  reading it.
* **`Linter` exposes `read`, `scan`, `check`, `assemble`** so that whoever has a clock
  can time them. It measures nothing itself.
* **`Config::parse_str` does not read files**, and there is no `Config::load`. Finding a
  file is `recite-cli`'s `fsio`.

## Checking it

```bash
rustup target add wasm32-unknown-unknown       # once

make test      # the whole workspace, release (the performance guards need release)
make coverage  # the suite instrumented, each crate against its coverage floor
make fmt       # rustfmt, with the style guide's nightly options, then stable
make check     # rustfmt, the docs' links, clippy, rustdoc, the browser target, the
               # boundary guard, and the fuzz targets compiling
make deny      # advisories, licences and the dependency graph (cargo install cargo-deny)
make vet       # every third-party crate audited or exempted
               # (cargo install cargo-vet --version 0.10.3 --locked)
make locks     # after changing a root crate's manifest: every Cargo.lock that locks
               # it brought up to it, nothing upgraded
make smoke     # build the linter for wasm and actually run it
make size      # build the browser modules and weigh them against their budgets
make imports   # build the browser modules and pin what they import from the page
make perf      # build the browser modules and time the linter in headless Chromium
make fuzz      # fuzz every input recite reads, a minute a target (nightly, cargo-fuzz)
```

`make check`'s browser-target clippy and boundary guard are the steps an agent will not
think to run and the ones that catch the failures above. They are fast; there is nothing
to link. Its last line compiles the fuzz targets, so an API change that breaks one is
found now rather than the next time somebody fuzzes.

`make smoke` is the slow one — it builds a second wasm module — and the only thing that
runs the compiled linter. Everything else tests it on the host, which is the one place
the failures above cannot happen. Worth it before a deploy, and CI runs it every time.

`make perf` is the only thing that *times* the compiled linter. The performance guards in
`crates/recite-core/tests/performance.rs` run on the host, and a regression that lives in
the wasm build — a dependency that is fine on x86 and slow without SIMD, a report that
grew and now costs more to serialise and parse than to compute — passes them. It needs
Playwright and a Chromium (`tools/wasm-perf.sh` says where it looks), and its budgets
live in `web/tools/perf.mjs`.

`make fuzz` is not run by CI and is not quick: it is a minute per target by default.
Each target in `fuzz/` checks a promise the code states — UTF-16 offsets that splice
where they say, a credential that goes only where the policy says — as well as that
nothing panics, so a change to one of those promises is a change to its target too.
`docs/FUZZING.md` says which target checks what.

CI runs all of this and more — the benchmarks against the base commit, `cargo deny`,
shellcheck — and a `gate` job that requires every one of them. `docs/CI.md` is the map.
Two things there are worth knowing before a push: every `cargo` invocation is `--locked`,
so a dependency change is a `Cargo.lock` change in the same diff — and a `supply-chain/`
change, because `cargo vet` fails on a crate or version that is neither audited nor
exempted; and a benchmark that gets more than a quarter slower than `main` fails the
`bench` job, so a change that is meant to cost that says so in the pull request. A change
that adds tests may also have to raise a floor in `tools/coverage-floors.toml`: the `test`
job fails a crate well above its floor as well as one below it.

**There are two lockfiles.** `fuzz/` is a workspace of its own, and its lockfile holds
the root's crates it reaches by path, each with its version and its dependency list. So
a change to one of those crates' manifests — a version bump, a dependency added, a
requirement moved in the root's `[workspace.dependencies]`, by hand or by Dependabot — is
a change to `fuzz/Cargo.lock` too; CI refuses it until it is in the diff. `make locks`
brings both lockfiles up to the manifests without upgrading anything else, and
`make vet` then says what needs an audit or an exemption. cargo's own advice when
`--locked` refuses, to drop the flag, is the wrong one here.

**Update the toolchain before you trust a clean clippy run.** CI uses
`dtolnay/rust-toolchain@stable`, which is whatever stable is on the day, and it runs with
`RUSTFLAGS: -D warnings` — so a lint added since your local toolchain was installed is a
green run locally and a red one in CI. This has happened twice.

## How it is written

The code follows the [Google Rust style guide](https://google.github.io/styleguide/rustguide.html),
and `docs/STYLE.md` says how: what the lints in `[workspace.lints]` and the pinned nightly
rustfmt hold, what review holds, and where an exception the guide offers is taken. The
ones a change most often trips over:

* **A `mod.rs` or crate root is a map** — `mod` declarations and re-exports. Code goes in
  a leaf module named after its primary item.
* **Types are imported and named bare; functions are called through their module**, as
  `normalise::abbreviation_key(..)`, never imported on their own. `clippy::absolute_paths`
  catches a path that is too long, not a function imported bare.
* **`make fmt` before a push.** It runs a dated nightly rustfmt for one-`use`-per-module,
  lower-case hex and macro matchers, then stable. `make check` checks both; install the
  nightly once with
  `rustup toolchain install nightly-2026-11-04 --profile minimal --component rustfmt`.

## What the goldens are for

`crates/recite-core/tests/data/golden/` holds the complete diagnostics — every message,
severity, span, line, column, snippet, suggestion and note — for every corpus text under
all four schemas, one file per schema and corpus (`golden/alwd/corpus.txt`, …). The other
corpus drivers compare only the *set of rule ids* that fired, which leaves everything
else free to change unnoticed.

If a change is meant to alter output, regenerate and **read the diff**:

```bash
RECITE_BLESS=1 cargo test -p recite-core --test golden
git diff crates/recite-core/tests/data/golden
```

If it is not meant to, a failure there is the answer.
