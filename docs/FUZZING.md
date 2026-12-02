# Fuzzing recite

Everything recite reads, somebody else wrote: a brief, a `recite.toml` that came with a
repository, CourtListener's answer, Drive's and Graph's answers, a link pasted into the
picker, a PDF, the JSON one browser module hands the other. `fuzz/` has a libFuzzer
target for each, built with [cargo-fuzz], and `make fuzz` runs them all.

[cargo-fuzz]: https://github.com/rust-fuzz/cargo-fuzz

## Running it

```bash
rustup toolchain install nightly     # once
cargo install cargo-fuzz             # once

make fuzz                            # every target, a minute each
make fuzz FUZZ_TIME=600 FUZZ_TARGETS="pdf docx"
make fuzz-list                       # the targets, and what each one reads
```

`make fuzz` builds every target once, rewrites the seed corpora, and runs each target in
turn for `FUZZ_TIME` seconds (default 60, counting the time it spends replaying its
corpus). A crash does not stop the run: every target gets its turn, and the summary at the
end says which failed and where the input that reproduces it was written. The exit status
is non-zero if any did.

`tools/fuzz.sh` is what the make targets call, and has the rest:

```bash
tools/fuzz.sh repro TARGET fuzz/artifacts/TARGET/crash-…   # run one input, with a backtrace
tools/fuzz.sh tmin  TARGET fuzz/artifacts/TARGET/crash-…   # shrink it; writes crash-….min
tools/fuzz.sh cmin  [TARGET…]                              # shrink a corpus a long run grew
```

| Variable | Default | |
|---|---|---|
| `FUZZ_TIME` | `60` | seconds per target |
| `FUZZ_TARGETS` | all | which targets, space-separated (make only; the script takes them as arguments) |
| `FUZZ_TIMEOUT` | `10` | seconds one input may take before it counts as a hang |
| `FUZZ_SANITIZER` | `none` | or `address`; see below |
| `FUZZ_ARGS` | | anything else for libFuzzer: `-jobs=4 -workers=4`, `-max_len=65536` |

Each run's output is in `fuzz/logs/TARGET.log`. The corpora libFuzzer grows are kept in
`fuzz/corpus/` between runs, so a second run starts where the first stopped; that, the
artifacts and the logs are all ignored by git.

## The targets

Every target fails on a panic, a hang past `FUZZ_TIMEOUT` and an allocation past 2 GB.
What makes them worth running is what else each one checks — the promises the code makes
in its own comments and tests, asked of anything the fuzzer can construct.

| Target | Reads | Checks, beyond not panicking |
|---|---|---|
| `lint_plain` | bytes, as a `.txt` | every span a slice of its block on character boundaries, covering its snippet; diagnostics in order; the same answer twice; every report format renders, and the JSON ones parse; the fixes apply |
| `lint_markdown` | bytes, as a `.md` | the above, and a rewrite with no edits gives back the file byte for byte |
| `lint_configured` | a byte choosing schema, document type, forum and reader, then text | the above under McGill, the Bluebook, the Indigo Book, court and academic documents and the authority analysis |
| `config` | a `recite.toml` | a file that parses builds a linter — extra reporters and courts compiled into the patterns — and lints with it |
| `docx` | bytes, as a `.docx` | the archive layer: damaged, truncated or lying zips, with every optional part switched on |
| `docx_parts` | a byte choosing a part, then that part's XML | the XML reader, inside an archive that is otherwise sound |
| `apply` | a document, then edits in the page's UTF-16 coordinates | `rewrite` refuses rather than panics; splicing the ranges `effective` reports is exactly `apply_to_block` |
| `pdf` | bytes, as a PDF | `recite-pdf`'s reader, then its reading through the page's `lint_document`, held to the wire format below |
| `reading` | blocks with claimed style spans | the spans that survive `Block::from_foreign_spans` are sorted, disjoint and on boundaries; the report holds to the wire format |
| `wasm_lint` | bytes, through the page's `lint` | the wire format: every offset in UTF-16 units, inside its block, splitting no surrogate pair, covering its snippet; a correction's edits splice into exactly its `corrected`; "accept all" can be written back |
| `lookup_answer` | one CourtListener answer | no control character survives from the server; a cluster URL is CourtListener's as a browser reads it; a throttle waits 1 s – 1 h; one verdict per key sent |
| `lookup_session` | a document, then the answers a fake server gives | the waits stay in the budget; verdicts only for keys asked; the merged report keeps every lint invariant |
| `case_names` | two case names | a name agrees with itself; agreement does not depend on argument order |
| `url_policy` | a URL | where `credential_may_go_to` or `token_may_go_to` say a credential may go, a WHATWG parser and `http`'s both find a host the policy meant |
| `connect_link` | a pasted link or a query | every request recite builds from it that carries the token is one the token may go to |
| `connect_answers` | a header, then Drive or Graph answers | entries survive JSON; listings sort folders first; Drive's next page stays on the API host; merging keeps every result |
| `connect_machine` | a header, then the answers to what a machine asks | a machine and its step survive JSON; waits within budget and never under a second; a download carries the token only to the API; a document is never one cut off at the size limit; a walk holds only what this host reads |

The protocol targets — `lookup_*`, `connect_answers`, `connect_machine`, `apply`,
`reading` — read text rather than `arbitrary`'s binary encoding: a header line, then each
answer as `STATUS [retry=VALUE] [bytes=N] [over]` and a body, separated by a line of five
`=`. Each target's doc comment gives its header. It means the seeds can be written from
recorded JSON, the dictionaries' tokens land where they mean something, and a crash
artifact can be read in a text editor.

The wasm targets (`pdf`, `reading`, `wasm_lint`) call `recite-wasm`'s entry points on the
host. Off `wasm32` every `JsError` is a call into JavaScript that panics, so those targets
call only what cannot fail for a well-formed input — and a panic reading *function not
implemented on non-wasm32 targets* means an entry point returned an `Err` that the page
would have shown the writer.

## The corpus and the dictionaries

`tools/fuzz-seed.py` writes each target's seeds into `fuzz/corpus/TARGET/seed-*`, from the
1,200-odd texts in `crates/recite-core/tests/data` and from hand-built archives, PDFs, and
CourtListener, Drive and Graph answers in the shapes those services send. It rewrites the
seeds every run and leaves libFuzzer's own finds alone. A target with new input shapes
wants seeds for them there.

`fuzz/dict/` holds the dictionaries — citation tokens, WordprocessingML, PDF syntax, the
JSON keys the three services use, URL punctuation and hosts, and `recite.toml`'s keys — and
`tools/fuzz.sh` says which targets read which.

## When something fails

1. `tools/fuzz.sh repro TARGET ARTIFACT` runs the input alone, with a backtrace.
2. `tools/fuzz.sh tmin TARGET ARTIFACT` shrinks it; most shrink to a line or two.
3. Fix it, and turn the minimised input into a test in the crate it was in — a corpus
   entry, a unit test, or a case in `tests/property.rs` — so that it stays fixed without
   a fuzzer.

A failed assertion in a target is as much a finding as a panic in the product: each one is
a stated promise that did not hold. If it turns out the promise was the target's mistake
rather than the code's, the target is what changes, and its doc comment should say why.

## Choices worth knowing about

- **Its own workspace.** `fuzz/` is not a member of the one above. It needs nightly and
  instrumentation flags nothing else may be built with, and its oracles — the `url` and
  `http` crates — must not be reachable from anything that ships. `cargo deny` and
  `tools/check-boundary.sh` do not look in here, and `fuzz/clippy.toml` empties the
  clock-and-filesystem deny-list, because nothing here runs in a browser and the
  `fuzz_target!` macro itself opens a file.
- **No sanitizer by default.** recite has no `unsafe`, so AddressSanitizer would be
  watching only its dependencies' — which are fuzzed upstream — at about half the speed.
  `FUZZ_SANITIZER=address` turns it on.
- **Debug assertions on.** The test suite runs with overflow checks, so an overflow a
  document can cause is a failure there, and is one here.
- **The binaries are run directly**, not through `cargo fuzz run`. `recite-wasm`'s build
  script re-runs on every build so that the commit it stamps into the page is never stale,
  and through `cargo fuzz run` that is half a minute of recompiling before every target.
  `tools/fuzz.sh` builds once and runs what it built.
- **On a Mac, a link flag.** `recite-wasm` and `recite-pdf` are cdylibs as well as rlibs,
  for wasm-pack, and cargo links a dependency's cdylib too; instrumented, it refers to
  libFuzzer's hooks, which only a target binary defines, and Apple's linker refuses that.
  `tools/fuzz.sh` passes `-undefined dynamic_lookup`, which is why a bare `cargo fuzz build`
  fails on macOS and the script does not.
- **Compiled in CI, not run there.** A fuzzer finds things by running for a long time,
  which is the one thing a billed runner should not do on every pull request. What CI does
  instead is cheap: the `checks` job, and `make check`, run
  `cargo check --manifest-path fuzz/Cargo.toml --bins --locked`, on stable, so an API
  change that breaks a target fails the pull request that made it. `--locked` holds
  `fuzz/Cargo.lock` to the workspace's standard. Every crate the two lock files share is
  at the version the workspace's `Cargo.lock` tests, so the fuzzer builds what ships;
  nothing checks that they stay together, so when the workspace's dependencies move, move
  this file to the same versions (`cargo update --manifest-path fuzz/Cargo.toml
  -p CRATE@OLD --precise NEW`). Compiling the targets takes seconds with CI's cache and
  under a minute cold, most of it libFuzzer's C++.
