# How recite is engineered

The principle is that a rule is held by a tool, not by a reviewer remembering it. A
reviewer's time goes on whether a change is *right* — whether a rule reads the manual
correctly, whether a finding's message is true — and on nothing that a compiler, a lint,
a script or a test could have said first.

So every rule in this file says who holds it, in one of three ways:

* **Held by** a named tool. The build fails without it. This is most of the file.
* **Review** — no tool can hold it, so it is written down, in `docs/STYLE.md` for the
  most part, and applied by whoever reads the change.
* **Not yet** — a rule this project means to hold and does not, with the mechanism that
  would hold it. The point of writing these down is that the list stays short and
  visible, and that a reviewer knows which checks they are still doing by hand.

`AGENTS.md` is the short version of this file, for someone about to make a change.
`docs/ARCHITECTURE.md` says why the structure is what it is, `docs/STYLE.md` how the
code is written, `docs/CI.md` what gates `main`, and `docs/FUZZING.md` what each fuzz
target checks. This file is the map of the enforcement, and of its gaps.

## 1. Layout: hexagonal, and machine-checked

One Cargo workspace, seven crates, four kinds:

| Kind | Crate | What it may reach |
|---|---|---|
| The core | `recite-core` | No clock, no filesystem, no socket, no thread. Every rule, table, reader and renderer, and the CourtListener protocol without the socket. |
| Protocol | `recite-connect` | The same rule as the core, because it is compiled into the browser module. Drive and Graph as requests out and answers in. |
| Adapters | `recite-cli`, `recite-wasm`, `recite-pdf` | The world: a terminal with all of `std`, a browser tab, a PDF reader. Each depends on the core (or, for the PDF reader, only on the interchange crate) and never on another adapter. |
| Interchange, fixtures | `recite-reading`, `recite-testkit` | `serde` only; dev only. |

The core declares **ports** for everything it needs from outside, and each port has two
real implementations, because a seam with one implementor is indirection rather than a
port: `Host` for the year, `lookup::CitationSource` and `lookup::Clock` for the lookup,
`&mut dyn Write` for the report, and the `recite_connect` machines for a document in a
cloud store. `docs/ARCHITECTURE.md` has the full table and why each has the shape it has.

The **composition root** is each adapter's crate root. `recite-cli`'s `main.rs` maps a
run's outcome to an exit code and nothing else; `recite-wasm`'s `lib.rs` is the list of
entry points and a panic hook. A `mod.rs` or crate root is a map of `mod` declarations
and re-exports, and code goes in a leaf module named after its primary item.

**Held by**, in the order they fire:

1. **The dependency lists.** `tools/check-boundary.sh` greps the core's and the
   protocol crate's manifests for an HTTP client, a runtime, a thread pool, an argument
   parser and `anyhow`, in every spelling cargo accepts for a dependency key.
2. **The dependency graph.** `deny.toml`'s `bans` say `clap`, `rayon` and `ureq` may be
   reached from `recite-cli` and nowhere else, and that `reqwest`, `tokio`, `hyper`,
   `openssl` and the rest may not appear at all. This is the manifest rule checked
   against what cargo actually resolved, so a crate that arrives transitively is caught.
3. **The source.** `clippy.toml` denies by name every `std` call that compiles for
   `wasm32-unknown-unknown` and panics when made — the clock, the filesystem,
   `std::env`, `thread::sleep`, and the `std::path` methods that stat a file and that a
   `std::fs` grep never sees. Evaluated in CI's `checks` job across all targets, because
   rustc does not evaluate `clippy::` lints and `-D warnings` alone does nothing for
   them.
4. **The opt-outs.** `tools/check-boundary.sh` pins the set of files allowed to carry
   `#![expect(clippy::disallowed_methods, reason = "…")]` in any spelling that
   suppresses the lint, and fails on a new one until it is listed. The script proves its
   own patterns against the spellings that have slipped past before, on every run.
5. **The direction of the arrows.** The same script reads `cargo metadata` and fails if
   any workspace crate — another adapter, or a crate further in — depends on
   `recite-cli`, `recite-wasm` or `recite-pdf`: a dev or build dependency, a renamed one,
   an optional one or one for a single target counts as much as any other. Cargo's
   refusal of cycles covers some of this and not all: the core depending on the PDF
   reader is not a cycle. The script proves the filter against a graph holding every one
   of those edges, and the inward edges it must not report.
6. **The browser target.** Clippy for `wasm32-unknown-unknown` over every crate the
   page loads, in `make check` and in CI's `browser` job.
7. **The compiled module.** `tools/wasm-smoke.sh` runs it, and `tools/wasm-imports.sh`
   pins its import section in both directions. A module can reach nothing it does not
   import, so a clock or a `fetch` arriving through `wasm-bindgen` from any crate is a
   new import there, whatever it was called. This is the one level that needs no list of
   bad calls.

**Review:** the map rule for `mod.rs` and crate roots, and the composition root doing
nothing but compose. `docs/STYLE.md` lists the three places tie-together code is
allowed.


## 2. The compiler holds the important rules

Where a rule can be made a type, it is, because a type error costs a reviewer nothing.

* **The year is a value.** `Host { current_year }` is an `i32`, not a `trait Clock`.
  `Instant` and `SystemTime` have no constructor but `now()`, so a trait returning one
  compiles for wasm32 and then cannot be implemented there. An `i32` cannot be called.
* **The phases are types.** `Linter::read` gives a `Document`, `scan` takes one and
  gives a `ParsedDocument`, `check` takes both and gives the diagnostics, `assemble`
  takes the lot. The order cannot be got wrong, and whoever has a clock times each
  phase from outside, because the linter measures nothing itself.
* **Policy lives inside and is obeyed outside.** Where a credential may be sent is
  `lookup::credential_may_go_to` and `lookup::choose_endpoint` in the core; where a
  bearer may go is `recite_connect::token_may_go_to`; which API hosts a run uses is
  `choose_hosts`. Each is decided once, tested without a socket, and asked by both hosts
  before every request — the page's `connect.js` asks the module before attaching a
  bearer rather than deciding in JavaScript. The `url_policy` and `connect_link` fuzz
  targets hold the answer against a WHATWG URL parser and `http`'s, so a host the policy
  says yes to is the host a browser and `ureq` would actually send to.
* **A sequence is data.** Opening, listing and walking a cloud store are
  `recite_connect::Open`, `List` and `Walk`: a `Step` out (send this, wait this long,
  done, refused), an `Answer` in. The page limit, the depth cap, the size check, the
  throttle budget and the wording of a refusal are all Rust's. The command line supplies
  `ureq` and `thread::sleep`; the page supplies `fetch` and `setTimeout`; neither
  decides anything, and the machine is plain `serde` so the page can hold it between
  calls into a module that keeps no state.
* **A byte offset cannot reach the page through an offset field.** Rust hands out byte
  offsets and the page is indexed in UTF-16 code units. Every offset field on
  `recite-wasm`'s wire is an `offsets::Utf16`, which only `offsets::utf16_offsets`
  constructs, so giving one a byte offset is a type error — two fields once escaped the
  conversion, and the failure was selective, correct on ASCII and wrong after the first
  section symbol. Doctests on `Utf16` hold the type itself: each differs from a passing
  example only in making one from a number, or reading one from JSON, and fails to
  compile, so a `From<usize>` or a `Deserialize` added later fails the suite. What rustc
  cannot hold is a *new* offset field declared `usize`, since block and citation indices
  are `usize` too: `web/AGENTS.md` makes that a review rule, and
  `crates/recite-wasm/tests/offsets.rs` is the backstop.
* **The wire between the two browser modules is one type.** `recite-reading` is what
  the PDF reader writes and the linter reads, and both compile against it. A change to
  the shape is a compile error on whichever side did not follow, rather than a failure
  in a visitor's tab.
* **One error type, explicit conversions, a disclosure boundary.** `ReciteError` is one
  `thiserror` enum, with the variants a host produces (a path it could not read, a file
  over the size limit) and the variants the core produces (a `.docx` that is not one)
  told apart by name. `anyhow` is banned from the browser crates. The browser's `js()`
  turns an error into a `JsError` carrying its message and nothing else, so nothing a
  host put in an error reaches the page by accident.
* **`unsafe_code = "forbid"`.** There is none, and `forbid` cannot be `allow`ed back
  on in a module.
* **The rule ids are one table.** `rule_ids!` declares each id and the list of all of
  them from one source, so the catalog, `--list-rules` and the rules' own `ids::`
  constants cannot drift.

**Held by:** rustc, for all of the above; the `compile_fail` doctests on `Utf16`;
`tools/check-boundary.sh` for the `anyhow` ban; the fuzz targets named, for the policy
functions' agreement with real parsers.

## 3. Style and lints

* **Stable, pinned by a floor.** `rust-version = "1.85"` in `Cargo.toml`, and CI runs
  `cargo +1.85 check` so the promise stays true (`recite-pdf` is excluded and says why
  in its manifest). Nightly is a tool — the three rustfmt options the style guide asks
  for, and the fuzzing engine — and never builds anything that ships; the fuzz workspace
  is not a member of this one for that reason. The rustfmt nightly is dated and pinned in
  two places that move together.
* **The Google Rust style guide**, through rustfmt and `[workspace.lints]`, with
  `-D warnings` in CI so every lint is an error there. `docs/STYLE.md` says which rule
  each lint holds, which rules review holds, and where one of the guide's own
  exceptions is taken and why.
* **No `unwrap` in shipped code** (`clippy::unwrap_used`); `expect` with a reason, or a
  `let … else`. A test may `unwrap`: a panic there is the assertion.
* **An exemption says why and expires.** `clippy::allow_attributes` and
  `clippy::allow_attributes_without_reason` make every exemption
  `#[expect(lint, reason = "…")]`, which fails once the lint no longer fires; the first
  run of them found an exemption on `CiteKind` that had not been needed for some time.
  `allow_attributes` does not look at an inner `#![allow(…)]` in any module, so
  `tools/check-boundary.sh` pins the files that may carry one. That form is for the one
  case `expect` cannot serve, a lint that fires in some compilations of a file and not
  others, and the test helpers shared between test binaries are the only one.
* **Every impure operation has one home**, and the home is the adapter:

  | Operation | Home |
  |---|---|
  | the clock | `crates/recite-cli/src/clock.rs`, read once per run so a run begun at 23:59 scores every file under one year; the page passes the year in |
  | the environment | `crates/recite-cli/src/environment.rs`, read once per run into one value the rest of the crate is handed; the page has no environment, and the Worker's secrets are its bindings |
  | files and config discovery | `crates/recite-cli/src/fsio.rs` |
  | threads | `crates/recite-cli/src/inputs.rs`, the rayon pool over files |
  | sockets | `crates/recite-cli/src/courtlistener.rs` and `cloud.rs`; in the browser, the page's `fetch`, never the module |
  | randomness | nowhere in Rust that ships. The import allow-list proves it: the linter module imports an error and a console, and the PDF module one `getRandomValues` that `lopdf` needs to compile and never calls |
  | the CourtListener key, the OAuth secrets | the Worker, `web/src/`; never the page, because anything the page holds a visitor holds |

**Held by:** rustfmt (two passes), clippy, rustdoc with `-D warnings`, the MSRV job,
`clippy.toml`'s deny-list, `tools/check-boundary.sh` — which also fails on an
environment read anywhere in `recite-cli` but `environment.rs`, the one home clippy
cannot police inside an adapter — and `tools/wasm-imports.sh` for the randomness
claim.

**Review:** the module, import, naming, lifetime and iterator rules in `docs/STYLE.md`.

## 4. The project's own checks

The usual home for a project's own rules is an `xtask` crate that parses the source.
This project's are shell, Python and tests that read source, and that is a choice: each
runs in seconds, needs no toolchain, is `shellcheck`ed in CI, and — the part that
matters — proves its own patterns. The day a rule needs to parse Rust rather than grep
it is the day an `xtask` earns its place; none has yet.

| Check | What it holds | Proves itself |
|---|---|---|
| `tools/check-boundary.sh` | the files that may opt out of `clippy.toml`, and the files allowed an inner `#![allow]`; no hazard call in a browser crate; the command line's environment read in one file; no forbidden dependency in two manifests; nothing depending on an adapter | yes: every pattern against spellings it must and must not match, the adapter filter against a graph of every kind of edge, the walk over the crates against planted files, and a tree that breaks two rules in two sections, both reported |
| `deny.toml` | the boundary as the resolved graph sees it; advisories; licences; crates.io only | — |
| `tools/wasm-imports.sh` | each shipped module's import section, pinned in both directions | a stale entry fails as a new one does |
| `tools/wasm-size.sh` | each module under its gzipped budget | — |
| `tools/wasm-smoke.sh` | the compiled linter answers; the only run of the module anywhere | — |
| `tools/wasm-perf.sh`, `web/tools/perf.mjs` | the module's timings in headless Chromium, with the ratio guards the host suite has | — |
| `tools/bench-compare.py` | no benchmark more than a quarter slower than the base, by median and by non-overlapping confidence intervals | — |
| `crates/recite-wasm/tests/contract.rs` | every JSON key the page reads, in the spelling it reads it | — |
| `web/src/lookup.test.js` | the relay's batch size equals the module's, by reading `lookup.rs` | — |
| `web/src/connect.test.js` | the content security policy, byte for byte, with nothing configured | — |
| `crates/recite-cli/tests/cli.rs` | the rule counts the README quotes, against `--list-rules` | — |
| `tools/check-links.py` | every link between the repository's documents resolves, by path and by GitHub's heading anchor; nothing is fetched | yes: documents with every kind of link it must accept and refuse |
| the `checks` job | the generated reporter and court tables are what the importer produces from the pinned upstream versions | — |
| `.github/workflows/release.yml` | a release is a commit of `main` that CI passed, named for the version in `Cargo.toml`, and `CHANGELOG.md` and the README's quick start name it; each binary is run before it is published | — |
| `.github/workflows/action-test.yml` | the Action builds a checkout, and downloads, checks and unpacks a release, to recite's own exit status, on Linux, macOS and Windows runners | — |

**Held by:** CI's `checks` and `browser` jobs; `make check`, `make imports`,
`make size`, `make smoke`, `make perf`, `make bench-compare` locally. The last two rows
are workflows of their own, which run after CI passes on `main` and on a change to the
Action (`docs/CI.md`).

**Not yet:**

* *Every reader of untrusted input has a fuzz target.* `docs/FUZZING.md` lists
  seventeen targets against everything recite reads that it did not write, and nothing
  checks the list against the readers. The targets do compile in CI — the `checks` job
  runs `cargo check` over `fuzz/` — so a target cannot rot; a reader without one is the
  half still held by review.

## 5. Testing

The tiers, from the one a change most often touches outward:

* **The contracts.** `tests/data/corpus.toml` states, for each of its texts, the exact
  set of rules that must fire; half of them are correct citations that must stay silent,
  so a rule that grows a false positive fails the build.
  `rule_examples.toml` is an original example, built from public sources, for each rule
  recite checks, with the verdict the manual's rule gives it, pinned in both directions —
  a gap that closes silently is a gap nobody updates the note for. `indigo.toml` and
  `mcgill.toml` do the same for those manuals, and `tests/schemas.rs` proves the manuals
  do not contaminate one another.
* **The goldens.** The contracts compare rule ids and nothing else. `tests/golden.rs`
  records the complete diagnostics — message, severity, span, line, column, snippet,
  suggestion, note — for every corpus text under all four schemas, in files a reader
  can diff. A change meant to alter output regenerates them and reads the diff; one
  that is not meant to has its answer in the failure.
* **Properties.** `tests/property.rs` holds invariants for any input, generated from
  fragments of real citations so the scanner is exercised rather than refusing noise;
  its regressions file is checked in.
* **Fakes at the seam, never a mock in the middle.** The lookup's `Clock` fake records
  the waits instead of performing them, which is why the throttle tests take
  microseconds. `crates/recite-cli/tests/cloud.rs` stands in for Drive and Graph on a
  loopback port and asserts what crosses the wire and what does not: the bearer to the
  API host and never the download host, no redirect followed with it, a token never read
  from a config file. The interface's tests run under `node --test` against a DOM stub
  small enough to read, and the Worker's against nothing but the Workers globals Node
  already has.
* **The browser module, on the host.** `recite-wasm` is an `rlib` as well as a
  `cdylib` so that `tests/contract.rs` and `tests/offsets.rs` call its entry points as
  ordinary functions; `tools/wasm-smoke.sh` is the one thing that runs the compiled
  module.
* **Performance, twice.** `tests/performance.rs` guards the host in release: ratio
  guards that hold on any machine (eight times the input, less than eight-ish times the
  time — the regression test for a real quadratic bug) and absolute budgets widened by
  `RECITE_TIMING_SLACK` on a hosted runner. `tools/wasm-perf.sh` guards the same things
  where the code ships, because a regression that lives only in the wasm build passes
  the host. And the `bench` job measures the change against its base commit.
* **Fuzzing.** Seventeen libFuzzer targets, one per thing recite reads that somebody
  else wrote, and each asserts a promise the code states rather than only that it did
  not panic: spans on character boundaries covering their snippet; a rewrite with no
  edits returns the file byte for byte; a credential goes only where the policy says; a
  wait stays in budget. A crash is minimised and becomes a test in the crate it was
  found in, so it stays fixed without a fuzzer.

**Held by:** CI's `test` job — the suite in debug, instrumented, then the doctests, then
the performance guards in release; the `browser` and `bench` jobs; `make fuzz` by hand,
with the `checks` job compiling every target so that none can rot between runs.

**Coverage, with a floor that only rises.** The `test` job runs the suite under
`cargo-llvm-cov`, and `tools/coverage.py` holds each crate's `src/` to a whole-number
floor in `tools/coverage-floors.toml`. Below the floor fails; a point and a half above it
fails too, until the floor is raised in the same diff, so coverage a change adds is kept.
The command line's end-to-end tests run the instrumented binary as a subprocess, and that
counts. The floors as they were set, on 2026-11-04, at the measurement less half a point
or at 100 for a crate that measured 100; `tools/coverage-floors.toml` has today's:

| Crate | Lines covered | Floor |
|---|---|---|
| `recite-core` | 96.0% | 95% |
| `recite-connect` | 93.7% | 93% |
| `recite-cli` | 90.9% | 90% |
| `recite-wasm` | 86.2% | 85% |
| `recite-pdf` | 82.7% | 82% |
| `recite-reading` | 100% | 100% |
| `recite-testkit` | 93.4% | 92% |

Whether a floor should reach 100% is a later question; a number that can only rise is
the mechanism.

**Not yet**, in the order they are worth doing:

1. *Mutation testing.* Not run. `cargo-mutants` over the core's `rules/` and `parse/`
   is where it would pay: a rule whose test runs it without checking the message is
   exactly what the goldens were written to catch, and mutants would say which rules the
   goldens do not reach. Diff-scoped on a pull request is probably too slow for this
   suite — nineteen test binaries and a release build of the guards — so a scheduled
   full run with the threshold written down is the realistic shape.
2. *The fuzz corpus replays under `cargo test`.* A fuzz target written as an ordinary
   test replays its saved corpus on stable and counts toward coverage. Here the corpus
   is libFuzzer's and git-ignored; the minimised crash artifacts become tests
   by policy, which is the half that matters, and the compile check above is the other.

## 6. What gates `main`

One workflow, a handful of jobs and a `gate` that requires all of them; `gate` is the only
status check `main` requires, and it treats a skipped or cancelled job as a failure, so a
job that stops running is noticed rather than quietly passed. `docs/CI.md` says what each
job runs, what it has caught, and how the branch protection is set up.

The budgets, each a decision made in a diff:

| Budget | Where | Value |
|---|---|---|
| the linter module, gzipped | `tools/wasm-size.sh` | 1120 KB, with the history of every raise beside it |
| the PDF module, gzipped | `tools/wasm-size.sh` | 600 KB |
| a benchmark against the base | `.github/workflows/ci.yml` | 25% slower, and the confidence intervals apart |
| the absolute timing guards | `RECITE_TIMING_SLACK` | ×6 on a hosted runner; the ratio guards take none |
| the oldest toolchain | `Cargo.toml` | 1.85 |

Every `cargo` invocation carries `--locked`: `Cargo.lock` is what CI tested, and a change
that would alter it is part of the diff.
That is two lockfiles, since `fuzz/` locks the root's
crates it reaches by path: a change to one of those manifests moves both, `make locks`
moves them and nothing else, and CI names it where one is behind.
Dependabot opens one grouped pull request a
month per ecosystem, each a full pipeline run, with the holds it needs (an MSRV a crate
has outgrown, a PDF dependency that brought a dictionary the budget could not carry)
written beside their exit conditions.

## 7. Security engineering

The property everything else serves: **the document never leaves the tab.** It is held
in more places than one, because a claim that the page does not phone home survives only
if it is enforced redundantly:

1. **Build.** `recite-core` has no HTTP client in its dependency list, and `deny.toml`
   would fail the graph if one arrived transitively. There is no code path in the
   shipped module that can open a connection.
2. **Module.** The import allow-list: an error, a console, and for the PDF reader one
   random source that is never called. No `fetch`, no `Date`, no `localStorage`.
3. **Page.** `connect-src 'self'` and `script-src 'self'` in the Worker's content
   security policy, asserted as a string by `web/src/connect.test.js` so that nothing is
   added to it without a test changing. A cloud provider's API host joins `connect-src`
   only where a deployment has switched that provider on and bound its OAuth client, and
   nothing else in the policy moves.
4. **Deploy.** Without a CourtListener key the relay answers 404 and the page renders no
   control — absent, not disabled. A fork or a preview behaves as the site did before
   verification existed.
5. **Consent and disclosure.** Verification is off by default, never a side effect, and
   given twice; the dialog shows the literal request `lookup_plan` builds, not a
   description of one.

Credentials follow the same shape. The key and the OAuth secrets live in the Worker
and nowhere the page can read. Whether a credential may travel with a request is decided
in Rust, once, and fuzzed against two independent URL parsers. The relay accepts one
shape of body — `volume reporter page`, validated against a maximum taken from the
reporter table — and `web/AGENTS.md` is exact about what that buys and what it does not:
it keeps a document's prose from being relayed with the site's key attached, and it is
not proof against a modified client. A refresh token is stored only when the reader
chooses, under a key the deployment can withhold, and removed on sign-out, on a dead
grant and at boot where the choice is withheld.

Limits are checked before the work, not after: a file over `max_file_size` is refused on
its metadata before a byte is read; a `.docx` declaring more than
`max_uncompressed_bytes` is refused before inflation; a cloud download stops at the size
limit and the machine says so; a listing has a page cap and a walk a depth cap; the
relay's batch size is one number in two languages and a test holds them together. The
fuzz targets run with a 2 GB allocation cap and a timeout, so an input that makes recite
allocate or spin is a finding.

Cryptography is not written here. TLS is `rustls` with the platform verifier, through
`ureq`, in the command line only; the browser's is the browser's. `unsafe` is forbidden,
which is also why the fuzzer runs without a sanitizer by default — it would be watching
only dependencies that are fuzzed upstream, at half the speed.

**Supply chain.** `cargo deny` on every pull request: RustSec advisories with each
`ignore` saying why and what would let it go; a permissive-only licence allow-list;
crates.io as the only source, because the linter and the site were once joined by a git
revision that drifted eighteen commits without going red. `cargo vet` on every pull
request too: each third-party crate in `Cargo.lock` is audited or exempted by name and
version, so a new crate or a new version is a decision in the diff rather than a line in
a lock file. The audit sets Mozilla, Google, the Bytecode Alliance, Embark, ISRG and Zcash
publish are imported and pinned. When they were first imported, on 2026-11-04, they
covered 57 crates, and the 155 exemptions left, covering 150 crates — 137 that ship and
13 used only in development, five of them at two versions — were the reading still to
do; `cargo vet` prints today's figures. Most of the weight is in `windows-sys` and the
other platform bindings, and `cargo vet suggest` orders it by size. The `cargo-deny`,
`cargo-vet` and `cargo-llvm-cov` binaries are pinned by version and checksum rather than
fetched through an action; `wasm-pack`, Playwright and the nightly are pinned; the
workflows run with `permissions: contents: read`, but for the one job that creates a
release; `actionlint` reads the workflows and `shellcheck` every script they run.

**Held by:** `deny.toml`, `supply-chain/` and `cargo vet`, `tools/wasm-imports.sh`, the
Worker's tests, the `url_policy`, `connect_link` and `connect_machine` fuzz targets,
`crates/recite-cli/tests/cloud.rs`, and the workflow's own pins.

## 8. Day to day

```bash
make fmt       # before a push: rustfmt, both passes
make check     # before anything else: rustfmt, the docs' links, clippy, rustdoc, the
               # browser target, the boundary guard, the fuzz targets compiling — the
               # browser target and the boundary guard are the ones an agent forgets
make test      # the whole workspace, release (the performance guards need it)
make coverage  # the suite instrumented, each crate against its floor (cargo-llvm-cov)
make deny      # advisories, licences, the dependency graph (cargo install cargo-deny)
make vet       # every third-party crate audited or exempted (cargo-vet 0.10.3)
make smoke     # before a deploy: build the linter for wasm and run it
make size      # after adding a dependency: what the modules weigh
make imports   # after adding a dependency: what the modules can reach
make perf      # after touching the hot path: the linter timed in Chromium
make fuzz      # after touching a reader: a minute a target (nightly, cargo-fuzz)
make locks     # after changing a root crate's manifest: every lockfile that locks it brought up
```

The `make` targets run what CI runs: `make check`, `make deny` and `make vet` most of the
`checks` job, `make coverage` the `test` job, and `make smoke`, `make imports`,
`make size` and `make perf` the `browser` job. Three habits keep a green local run green
in CI:

* **Update the toolchain before trusting a clean clippy run.** CI uses whatever stable is
  on the day, with `-D warnings`, so a lint added since the local toolchain was installed
  is green locally and red in CI. This has happened twice.
* **A change says what it means.** Meant to alter output: regenerate the goldens
  (`RECITE_BLESS=1 cargo test -p recite-core --test golden`) and read the diff. Meant to
  cost speed: say so in the pull request, because the `bench` job will ask. Meant to add
  a dependency: `Cargo.lock` and `supply-chain/` are in the diff (and, for a crate
  `fuzz/` reaches, its lockfile, which `make locks` brings up), the wasm build passes,
  the size and import checks pass, and `cargo deny` is happy with its licence. Meant to
  add tests: the coverage floor they raise moves in the same diff.
* **A new rule's severity is drawn narrowly.** An error is a citation that cannot be
  correct as written; a warning is a convention or a heuristic that can misfire. The
  README states the distinction and the corpus holds it: half of it must stay silent.

**Decisions** are recorded where they bind, not in a folder of their own. The head of
`clippy.toml` says what happened and why the file exists; `deny.toml` says why each
check is there; `ci.yml` says why its jobs are split as they are and not one per check; each `Cargo.toml` says
why its crate is a crate; `docs/ARCHITECTURE.md` keeps a *Considered and not done*
section for the designs that were weighed and refused, with the measurement that refused
them. A reversal edits the entry rather than deleting it. The reader who wants to change
a rule is already in the file that holds it, and that is where the reasoning should be.

**Counts written down by hand** are unguarded where they claim to be current: the sample
brief's finding count in `web/README.md` and `web/DEPLOY.md`, which `web/AGENTS.md` says
to re-measure. The root README's counts are guarded by a test. The figures in §5 and §7
are dated, as what coverage and `cargo vet` measured when they were introduced, and the
floors file and `cargo vet` give today's.

`AGENTS.md` and `web/AGENTS.md` carry the rules a coding agent needs before touching
either side, and they are deliberately shorter than this file.

## 9. The ledger

What a reviewer no longer has to check, because a tool does:

| Rule | Here | Held by |
|---|---|---|
| Layering: a dependency points the wrong way | the core and the protocol crate reach nothing; adapters reach the core; nothing reaches an adapter | manifests and the workspace graph (`check-boundary.sh`), the resolved graph (`deny.toml`), source (`clippy.toml`), module (`wasm-imports.sh`) |
| Every port has an adapter and a contract suite | each port has two real implementations and a fake at the seam | rustc; `cloud.rs`, the `Clock` fake, `contract.rs` |
| The composition root makes no decisions | `main.rs` maps an outcome to an exit code; `lib.rs` lists entry points | review (`docs/STYLE.md`) |
| IDs are parsed, not validated | rule ids from one table; the year a value; a sequence as data; one wire type between modules; a UTF-16 offset its own type | rustc, and `compile_fail` doctests |
| Sensitive data exposed only where allowed | the document never leaves the tab; a credential goes where Rust says | CSP test, import allow-list, policy fuzz targets |
| Every fuzz target builds | seventeen targets, each asserting a promise, compiled on every pull request | the `checks` job; `make fuzz` runs them by hand |
| No `unwrap`, no panic in shipped code | `unwrap_used`; `expect` with a reason | clippy |
| An exemption needs a reason and fails when stale | `#[expect(lint, reason = "…")]` everywhere but one shared test module | `allow_attributes`, `allow_attributes_without_reason`; `check-boundary.sh` pins the inner allows |
| Coverage is measured and cannot fall | a line-coverage floor per crate that may only rise | `cargo-llvm-cov` and `tools/coverage.py` in the `test` job |
| Every impure operation has one home | clock, environment, files, threads, sockets each in one adapter file | `clippy.toml`, `check-boundary.sh` |
| Pinned stable; nightly as a tool only | MSRV 1.85 checked; a dated rustfmt nightly; the fuzz workspace apart | the `checks` job |
| Benchmarks that gate | 25% against the base, intervals apart | the `bench` job |
| Supply chain | advisories, licences, bans, sources, audits or exemptions per version, `--locked`, pinned binaries | `cargo deny`, `cargo vet`, the workflow |
| The rules for coding agents | `AGENTS.md`, `web/AGENTS.md` | — |

What this project means to hold and does not, with the mechanism and its cost:

| Rule | Mechanism | Cost |
|---|---|---|
| mutation testing | `cargo-mutants` on a schedule, over `rules/` and `parse/` | a scheduled job and hours of runner time |
| every reader of untrusted input has a fuzz target | a list of the readers, checked against `fuzz/Cargo.toml`'s targets (§4) | naming the readers first |
| the fuzz corpus replays under `cargo test` | the targets as ordinary tests over a checked-in corpus (§5) | a harness, and a corpus small enough to keep |


A rule that moves from the second table to the first edits this file in the same diff,
and closes its issue where it has one.
