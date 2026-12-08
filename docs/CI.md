# What gates `main`

One workflow, `.github/workflows/ci.yml`, runs on every pull request and every push to
`main`. It has a handful of jobs and one more called `gate`, which depends on all of them
and passes only when every one of them passed. `gate` is the required status check on
`main`, so a change lands only when the whole pipeline is green — not most of it, and not
the part that happened to run.

Four jobs rather than one per check, because a hosted runner costs a checkout, a
toolchain and a cache restore before it does anything, and is billed by the minute,
rounded up. The three that take minutes of CPU — the test suite, the browser build and
the benchmark pair — each get a runner and run in parallel; everything that takes
seconds runs back to back on one runner in `checks`.
Every runner is `ubuntu-latest` but the browser build's, which is `ubuntu-24.04` until its
pinned Playwright installs a Chromium on 26.04; there is no macOS, Windows or iOS build
in it, and nothing it checks needs one. The two workflows that do build for macOS and
Windows, the release and the Action's own test, gate nothing and are
[further down](#releases-and-the-action).

This file says what each job is for, what it has actually caught, and how to set the
protection up. `AGENTS.md` and `docs/ARCHITECTURE.md` say why the boundary the pipeline
defends exists in the first place.

## The jobs

| Job | What it runs | What it is for |
|---|---|---|
| `test` | `cargo llvm-cov --workspace` in debug, `tools/coverage.py check`, the doctests, then `cargo test --release --test performance` | The whole suite, in a debug build, instrumented: behaviour does not change with the optimiser, and a release run of the workspace spends most of its minutes linking nineteen test binaries with fat LTO. Each crate's line coverage is held to its floor in `tools/coverage-floors.toml`, which may rise and may not fall: below it fails, and so does well above it until the floor is raised in the same change, and the table is written to the job summary. The doctests run separately, because `cargo llvm-cov` does not run them on stable. Then the performance guards in `tests/performance.rs` alone, in release, which is the one binary that needs it. `RECITE_TIMING_SLACK=6` widens their absolute budgets for a hosted runner; the ratio guards, which catch the quadratic case, need no slack. |
| `checks` | rustfmt (stable, and a dated nightly for three options), the lockfiles against their manifests, clippy, rustdoc, `tools/check-boundary.sh`, `cargo +1.85 check`, a check of the fuzz targets, `cargo deny check` and `cargo vet`, shellcheck, actionlint, `tools/check-links.py`, `tools/flp_import.py`, `npm test` and `wrangler deploy --dry-run` for the Worker in `web/` | Everything that takes seconds, on one runner. Formatting, including the three rustfmt options the Google Rust style guide asks for that only nightly has (`docs/STYLE.md`); every lockfile matching the manifests it locks, with `make locks` named where one does not; every clippy lint at `-D warnings`, which is where the workspace's style lints and `clippy.toml`'s deny-list of clock, filesystem and thread calls are evaluated; every intra-doc link resolving; the boundary script, which pins the set of files allowed to switch that deny-list off and fails if anything depends on an adapter; the `rust-version = "1.85"` promise; every fuzz target compiling against today's API without being run; RustSec advisories, the licence allow-list, crates.io as the only source and the boundary as the resolved graph sees it, for `Cargo.lock`; every third-party crate in it audited or exempted by name and version; the shell scripts and this workflow; every link between the repository's documents, by path and by heading; the generated reporter and court tables against the pinned upstream versions; and the Worker's tests (the site's relay and interface) with a deployability check of its configuration. |
| `browser` | clippy for `wasm32-unknown-unknown`, `tools/wasm-smoke.sh --no-opt`, `web/build.sh`, `tools/wasm-imports.sh`, `tools/wasm-size.sh`, `tools/wasm-perf.sh` | The target that ships. The smoke test is the only step anywhere that runs the compiled module, and it skips wasm-opt because a panic is a panic either way; the import check pins what each module may ask the page for; the size check holds each module under its gzipped budget; and the timing in headless Chromium catches a regression that only the wasm build has. |
| `bench` | `cargo bench` twice, `tools/bench-compare.py` | The criterion suite on the base commit and on the change, on the same runner, compared. Twenty samples over two seconds per benchmark, not criterion's hundred: a hundred iterations of a ten-thousand-paragraph document is half a minute per benchmark, and the guard is for a change of tens of per cent. |
| `gate` | nothing | Fails if any job above failed, was cancelled or was skipped. |

Every `cargo` invocation carries `--locked`. `Cargo.lock` is what CI tested; a change that
would need to alter it is part of the change and belongs in the diff.

So does `supply-chain/`, which `cargo vet --locked --frozen` reads without touching the
network. Every third-party crate in
`Cargo.lock` is either audited — by Mozilla, Google, the Bytecode Alliance, Embark, ISRG
or Zcash, whose published audits are imported and pinned in `supply-chain/imports.lock`,
or by an audit recorded here with `cargo vet certify` — or exempted by name and version
in `supply-chain/config.toml`. An exemption is not an audit: it says nobody here has read
that code yet, and the list of them is the reading still to do. A new crate, or a new
version of one, fails the check until it is audited, covered by an import, or exempted.
`cargo vet` without the two flags fetches the imported sets' newest audits, which often
cover a version bump; `cargo vet regenerate exemptions` exempts what is left, and is a
decision the diff shows. `recite-core` and `recite-cli` carry an
`audit-as-crates-io = false` policy: they are publishable, and without one cargo vet would
ask crates.io whether a crate of the same name exists and fail every run once either was
published. They are this repository's own code, never audited as a dependency. Use the
pinned version locally too: `cargo install cargo-vet --version 0.10.3 --locked`.

There are two lockfiles: the root's and `fuzz/Cargo.lock`. The second holds the root's
crates it reaches by path, each with its version and its dependency list: the five
crates the fuzz targets link. A change to one of those manifests, or to a requirement in
the root's `[workspace.dependencies]` that one of them inherits, is therefore a change
to that lockfile too. `checks` holds both to their manifests before anything compiles,
naming `make locks` where one does not match; cargo's own advice there, to drop
`--locked`, is the wrong one. `make locks` brings the two up to the manifests and
upgrades nothing else.

## The three that need explaining

### The boundary, three times over

`recite-core` is compiled to WebAssembly and run inside a visitor's tab, so it may not
read a clock, open a file, open a socket or start a thread. The trouble is that on
`wasm32-unknown-unknown` every one of those calls *compiles* and then panics when made,
so a wasm build check is green and the page is dead. The pipeline defends the rule at
three levels, and each catches what the one before cannot:

1. **The source.** `clippy.toml` denies the calls by name, in the `checks` job, on the host,
   across every target. `tools/check-boundary.sh` pins the files allowed to opt out. Both
   are lists of known-bad spellings, and a list is only as good as its last update. The
   same script also reads `cargo metadata` and fails if any crate in the workspace
   depends on an adapter, which is a rule about the graph rather than a list of calls.
2. **The dependency graph.** `deny.toml` says `clap`, `rayon` and `ureq` may be depended
   on by `recite-cli` and nothing else, and that `reqwest`, `tokio` and the other clients
   a contributor reaches for by habit may not appear at all. This is the same rule the
   boundary script greps `recite-core/Cargo.toml` for, checked against what cargo
   actually resolved — so a crate that arrives transitively is caught too.
3. **The compiled module.** `tools/wasm-smoke.sh` runs it. `tools/wasm-imports.sh` reads
   its import section, which is the complete list of everything the module can reach in
   the page, and compares it with an allow-list: a clock, a random source or a `fetch`
   arriving through `wasm-bindgen`, from any crate, is a new import and a failure. This
   is the level that needs no list of bad calls, because the module cannot reach
   anything it does not import.

### Benchmarks that gate

Criterion's suite in `crates/recite-core/benches/lint.rs` runs twice in the `bench` job:
once on the commit the change is measured against (the merge-base on a pull request, the
previous tip on a push to `main`) and once on the change, one after the other, on the
same runner. `tools/bench-compare.py` reads both baselines back and fails on a
regression.

A hosted runner is noisy, so "regression" is deliberately strict in two directions at
once. A benchmark fails only if its median is more than 25% slower *and* the two 95%
confidence intervals no longer overlap. The first alone flags a loaded runner; the second
alone flags a real one-per-cent change nobody should have to explain. What the guard is
for — a phase getting several times slower — clears both. The threshold is
`RECITE_BENCH_THRESHOLD` in the workflow.

The comparison table is written to the job summary, and `target/criterion` is uploaded as
an artifact for fourteen days. A run with nothing to compare against (a manual dispatch,
or a force-push whose previous tip is gone) measures once and uploads.

To do the same by hand:

```bash
git checkout main
cargo bench -p recite-core --bench lint -- --save-baseline base --noplot
git checkout my-branch
make bench-compare
```

If a change is meant to cost what it costs, say so in the pull request. The guard is for
the ones that are not.

### The module's imports

`web/build.sh` produces two modules, the linter and the PDF reader, and
`tools/wasm-imports.sh` holds an allow-list for each. The names are wasm-bindgen's, with
the hash suffix it appends stripped, so the list reads as what the module does — `error`
to the console from the panic hook, `throw` for a `Result` that was an `Err` — rather
than as a hash. A new import fails the check, and so does an entry that nothing imports
any more, so the list stays what the module actually is.

## Setting up the protection

The pipeline only gates `main` if GitHub is told to require it. This is repository
configuration rather than a file, so it is done once, by hand, under **Settings →
Rules → Rulesets** (or the older **Branches → Branch protection rules**):

1. Target branch `main`.
2. **Require status checks to pass before merging**, with `gate` as the required check.
   Only `gate`: it already depends on every other job, and naming the others as well
   only means editing the rule when a job is added.
3. **Require branches to be up to date before merging**, so `bench` measures against the
   `main` that the change will actually land on.
4. **Do not allow bypassing the above settings**, or the gate is a suggestion.

Dependabot (`.github/dependabot.yml`) opens a grouped pull request a month each for
the crates, actions and the Worker's npm packages. Each goes through the whole pipeline,
so a dependency that stops building for the browser, or doubles the module, is caught on
the bump. Monthly rather than weekly because every one of those is a billed run, and a
major version arrives on its own regardless of the grouping; security updates are a
separate mechanism and are not delayed by the schedule. A crates bump fails `cargo vet`
until its new versions are audited or exempted, as above: run `cargo vet`, then
`cargo vet regenerate exemptions` for what the imports do not cover, and commit
`supply-chain/` to the Dependabot branch. A bump that moves a requirement in a manifest
rather than only `Cargo.lock` — a 0.x crate's minor version, say — moves
`fuzz/Cargo.lock` too: run `make locks` on the branch and commit it beside it.

## Releases, and the Action

Two more workflows, neither of which `gate` waits for: the first runs after it, and the
second only on a change to the Action.

**`.github/workflows/release.yml`** runs after `ci.yml` has passed on a push to `main`,
and nowhere else: releases come from `main` only, and nobody pushes a tag. Its first job
reads the version in `Cargo.toml` and asks whether that version has a release. Nearly
always it has, and the run ends there, a few seconds in. When it has not, which is
normally the commit that moved the version, the job refuses a version `CHANGELOG.md` has no section
for and a README whose quick start names another release, all before anything is built.
Then it
builds `recite` for five targets, each on a runner of that system: Linux on x86_64 and
aarch64, against musl and linked statically; macOS on Apple silicon and, cross-compiled
from the same runner, Intel; Windows on x86_64 with the C runtime linked in. Each binary
is run before it is packaged: it must print the version and lint the sample brief to
exit status 1. `tools/package.sh` makes the archive, with the licences and
`THIRD-PARTY-NOTICES.md` beside the binary, as `make install` puts them. The `release`
job, the only one with `contents: write`, creates the release with the archives and
`SHA256SUMS`, its notes taken from that version's section of the changelog, and with it
the tag `vX.Y.Z`, on the commit CI passed and the archives were built from.

What it follows is a run of CI, so what is released has been through the whole pipeline
as a commit of `main`, not only as a pull request. A tag `vX.Y.Z` that somebody pushed
by hand, with no release, is refused rather than adopted, since it need not be on that
commit.

Started by hand from the Actions tab, the same workflow is a rehearsal: everything above
but the last job, with the archives left as an artifact named `release`. Run it
before moving the version if the targets have not been built for a while. It can be
started on any branch, which is how a change to the workflow is tried before it merges.

To cut a release:

1. Move the version: `[workspace.package]` in `Cargo.toml` and the two
   `[workspace.dependencies]` entries that repeat it, then `make locks`; and the
   `uses: TGRGIT/recite-legal-linter@vX.Y.Z` lines in the README.
2. In `CHANGELOG.md`, turn `[Unreleased]` into `[X.Y.Z] - date`, start a new
   `[Unreleased]`, and move the two link definitions at the foot.
3. Merge that to `main` through a pull request, as anything else merges. That is the
   decision, and the last thing anybody does: when CI has passed on the merged commit,
   the release and its tag follow.

A release cannot be amended. If one is wrong, delete the release and the tag on GitHub
and fix `main`: the next commit of `main` to pass CI carries a version with no release,
and is released.

One rule here is GitHub's. The token a workflow is given cannot create a tag on a commit
whose `.github/workflows` differs from the default branch's. So if a change to a
workflow merges after the commit that moved the version and before its release is
published, that commit is not released from: the `version` job says so and stops, or,
if the change landed while the targets were building, the `release` job fails with a
403. Either way the newer commit carries the same unreleased version, and when CI passes
on it, its run makes the release, so the tag is on the newer commit. Running the
failed run again does not help; nothing needs doing but to wait for the newer one. To
keep the tag on the commit that moved the version, merge nothing else until the release
is out, which is about a quarter of an hour.

**`action.yml`**, at the root, makes the repository a GitHub Action: one step that runs
`tools/action.sh`, which fetches a release for the runner it is on, checks it against
`SHA256SUMS`, and runs `recite --format github`. The README's
[Continuous integration](../README.md#continuous-integration) section is its
documentation. Because it lives in this repository, `uses: …@vX.Y.Z` checks out the
repository at that tag, and the script reads the version to fetch from that checkout's
`Cargo.toml`: the Action at a tag runs the recite of that tag.

**`.github/workflows/action-test.yml`** runs the Action whenever `action.yml`,
`tools/action.sh`, `tools/package.sh` or the workflow itself changes, on Linux, macOS and
Windows runners. It builds the checkout through the Action's `version: source`, packages
that binary with `tools/package.sh` into a directory laid out as GitHub lays out a
release, and points the Action at it through `RECITE_RELEASES_URL`, so the download, the
checksum and the unpacking are run on every system before any real release depends on
them. It is a workflow of its own because a release build on three systems is minutes
that an ordinary pull request should not pay for; shellcheck over the two scripts is in
`checks`, on every change, with the rest.

## Adding a job

Add it to `gate`'s `needs`. A job that is not there does not gate anything, and `gate`
treats a skipped job as a failure precisely so that a job which stops running is noticed
rather than quietly passed.
A job earns a runner of its own by needing something `checks`
cannot give it — minutes of CPU, a browser, a database — and whatever it checks that
needs nothing of the kind still goes in `checks`, so that the one runner keeps doing
everything that takes seconds.
