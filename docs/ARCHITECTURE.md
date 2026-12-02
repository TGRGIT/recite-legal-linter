# How recite is put together

recite is a linter for legal citations. It runs in two places — a terminal and a browser
tab — and the second one is what shapes everything here: the document being checked is a
brief, so it is linted inside the tab and never uploaded. That is a property of where the
code runs, not a promise in the copy, and keeping it true is what the structure below is
for.

## The shape

One core, which is the whole linter and none of the world it runs in. Three adapters,
which are the world, and three small crates that serve them — one of which,
`recite-connect`, is protocol of its own: how a document is read out of Google Drive or
Microsoft 365, shared by the terminal and the browser, with the socket left to each.

```
  ┌──────────────────┐   ┌──────────────────┐   ┌──────────────────┐
  │   recite-cli     │   │   recite-wasm    │   │   recite-pdf     │
  │   the terminal   │   │ the browser tab  │   │  a PDF reader    │
  └────────┬─────────┘   └───┬──────────┬───┘   └────────┬─────────┘
           │                 │          │                │
           │                 │          └ recite-reading ┘
           │                 │            the JSON between them
           ▼                 ▼
  ┌────────────────────────────────────────────┐
  │                recite-core                 │
  │   source · parse · rules · data            │
  │   catalog · config · lint · apply · report │
  │   table_of_authorities · authority         │
  │   lookup — the protocol, not the socket    │
  └────────────────────────────────────────────┘
```

The arrows point inwards and only inwards, and `tools/check-boundary.sh` reads
`cargo metadata` to hold them there: nothing in the workspace may depend on an adapter.
No adapter depends on another: the two browser modules are loaded separately by the page
precisely so that a visitor checking a `.docx` never fetches the PDF reader, and all they
share is the shape of the JSON that passes between them.

| Crate | What it is | May name |
|---|---|---|
| `recite-core` | every rule, table, reader, renderer and the CourtListener protocol | `regex`, `serde`, `toml`, `quick-xml`, `zip`, `thiserror` |
| `recite-cli` | the terminal: files, the clock, threads, sockets | `clap`, `rayon`, `ureq`, all of `std` |
| `recite-wasm` | the browser: `wasm-bindgen` glue and the page's wire format | `wasm-bindgen`, `serde_json` |
| `recite-pdf` | a PDF reader, shipped as its own module so a `.docx` visitor never fetches it | `lopdf`, `wasm-bindgen` |
| `recite-reading` | the JSON a reader hands the linter; the only thing the two browser modules share | `serde` |
| `recite-connect` | Google Drive and Microsoft Graph: which link is which document, the requests to make, what the answers mean, one `Entry` shape for three stores, where a token may go. No socket. | `serde`, `serde_json`, `recite-core` |
| `recite-testkit` | fixtures: a `.docx` writer, scratch directories, synthetic documents | dev only |

## The one rule

**`recite-core` may not read a clock, open a file, open a socket or start a thread.**

The reason it needs enforcing rather than remembering is specific and nasty. On
`wasm32-unknown-unknown`, `Instant::now()`, `SystemTime::now()`, `std::fs::*`,
`std::env::var` and `std::thread::sleep` all **compile**. They panic when called, with
`unreachable executed` and no stack. So `cargo check --target wasm32-unknown-unknown` is
green, CI is green, and the page is dead. A compile check cannot catch a call that
compiles.

Three mechanisms, in the order they fire:

1. **The dependency list.** `recite-core/Cargo.toml` has no HTTP client, no argument
   parser and no thread pool in it. `ureq` was once added unconditionally and the browser
   build stopped compiling three levels down, inside `getrandom`, with nothing in the
   error naming `ureq`. It cannot happen from here.
2. **`clippy.toml`.** A `disallowed-methods` list covering the calls above, plus
   `Path::is_dir`, `Path::is_file` and `Path::exists` — which are `std::path`, not
   `std::fs`, so the project's own grep never saw them and no dependency list can keep
   them out. This fires in CI's `checks` job, on the host, across all targets. Note that
   `RUSTFLAGS: -D warnings` does **not** help on its own: rustc does not evaluate
   `clippy::` tool lints, so `cargo test` and `cargo check` ignore them entirely.
3. **`tools/check-boundary.sh`.** An
   `#![expect(clippy::disallowed_methods, reason = …)]` is the obvious way round
   mechanism 2, and it is correct in an adapter. So the set of files carrying one — in any spelling that suppresses the lint: `expect`, a list of several
   lints, or the `style` and `all` groups that contain it — is pinned, and a new one
   fails the build until somebody says why. The script also reads the dependency graph
   and fails if anything depends on an adapter, and proves its own patterns — the
   spellings above, and a graph with every edge it must and must not report — on every
   run.

## What crosses the boundary

The linter is given what it cannot work out. Every one of these has been a real second
implementation; a seam with one implementor is not a port, it is indirection.

| It needs | It is given | Why this shape |
|---|---|---|
| the current year | `Host`, a value | `Instant`/`SystemTime` have no constructor but `now()`, so a *trait* returning one compiles for wasm32 and then cannot be implemented there. An `i32` cannot be called. |
| bytes to lint | `&[u8]` | The host opens the file, or the browser reads a `File`. |
| configuration | `&str` of TOML | `Config::parse_str`. Turning text into policy is the part worth testing; finding the file is not. |
| somewhere to ask about citations | `lookup::CitationSource` | Two implementations, genuinely unalike: the terminal posts to CourtListener with the credential; the browser cannot (no key in the page, and its CSP forbids the origin) so it posts to a Worker that holds the key and relays the body back. |
| time, while retrying | `lookup::Clock` | `now()` and `wait()`. A test fake records the waits instead of performing them, which is why the throttle tests take microseconds. |
| somewhere to write | `&mut dyn Write` | Already a port at six call sites in `report`. Not reinvented as a trait. |
| a document from Drive or SharePoint | `recite_connect::Open`, `List`, `Walk`: a `Step` out (send this, wait this long then send this, done, refused), an `Answer` in | Not a port like `CitationSource`, because a port is a synchronous call and the page's `fetch` is not. The machine holds the sequence — metadata, a fresh download URL, the bytes; every page of a listing; a folder's subfolders — and every limit on it, so the command line (`ureq`, `thread::sleep`) and the page (`fetch`, `setTimeout`) each supply a socket and a timer and decide nothing. The machine is plain data, so the page holds it between calls into a module that keeps no state. |
| where a document came from | `Provenance`, strings on the report | The core learns that a document has an origin, not what Google is. |
| how long a phase took | `Timings`, passed in | `Linter` exposes `read`, `scan`, `check`, `assemble`; whoever has a clock drives them and measures. |

**Policy stays inside.** Where an API key may be sent is decided by
`lookup::credential_may_go_to` and `lookup::choose_endpoint`, in the core, and tested
there without a socket — even though only an adapter is in a position to disobey. A rule
about a credential should be the same rule in every host.

The same holds for `recite-connect`. Whether a token may go on a URL is
`token_may_go_to`; which API host a run uses, and which hosts a `recite.toml` may name, is
`choose_hosts`; whether a backend is switched on is `switched_on`; what a refusal says is
`Refusal`'s `Display`. Each is decided once there and obeyed by both hosts. The core's
configuration only checks that `[connect]` is well formed — it knows the section exists,
not which clouds Microsoft runs.

## Where things live

```
crates/recite-core/src/
  lib.rs        the map: what is inside, what is at the boundary
  host.rs       Host — the year, as a value
  source/       the document model, and the readers for .docx, Markdown, plain text
    document.rs   Document: a file, read into blocks, and how to locate a byte in it
    block.rs      Block: the paragraph, footnote or cell every rule reads
    style.rs      character formatting, and whether a range is emphasised
    segment.rs    how a block's normalised text maps back onto the file
    utf8.rs       byte offsets snapped to character boundaries
  parse/        finding citations
    model.rs      the parsed citation
    patterns.rs   the compiled regexes, one set per citation system
    signals.rs    sentence and clause boundaries, and the introductory signal
    pincite.rs    reading a pinpoint into its parts
    names.rs      the case name, read leftwards from the volume
    lookahead.rs  windows and whitespace ahead of a position, by character
    scanner/      the scanner: scanner.rs finds and ranks the hits, then case.rs,
                  short.rs, statute.rs and secondary.rs build each kind of citation,
                  and paren.rs reads a balanced parenthetical
    group.rs      string-citation grouping
  rules/        twelve modules, one per family; each emits Findings and does no IO.
                mod.rs runs them; finding.rs, rule_context.rs, parallel_chains.rs
                and surroundings.rs are what they share
  data/         the reporter, court and case-word tables (445 KB, embedded)
    tables.rs     Tables: what is embedded, how it is extended, and the lookups
    schema.rs     what the TOML deserialises into
    normalise.rs  comparison keys and tolerant patterns
    courts.rs     court resolution
  catalog.rs    the rule catalog: ids, severities, manual rule numbers, four schemas
  config/       parsing a recite.toml into policy: config.rs is the resolved Config,
                file.rs the format and its defaults, validate.rs what is refused
  lint.rs       Linter: read, scan, check, assemble — the four phases
  lookup/       CourtListener: cite_key.rs, cluster.rs and verdict.rs the question and
                its answers, batch.rs the request and how to read what comes back,
                throttle.rs the 429 arithmetic, endpoint.rs where a credential may go,
                session.rs the run over the two ports, name_matcher.rs whether the
                name a writer gave is the one the database records
  report.rs     the renderers (human, JSON, GitHub annotations)
  apply.rs      turning suggestions into edits, and edits into a rewritten document
  table_of_authorities.rs  the table of authorities
  authority.rs  the judicial hierarchy

crates/recite-connect/src/
  lib.rs        the map: three sources, two APIs
  source.rs     Source: Google Drive, OneDrive, SharePoint
  backend.rs    Backend: the two APIs that answer for them
  hosts.rs      Hosts: which API hosts a run uses, and whether a backend is switched
                on — the environment's override, a config's choice among the
                providers' own clouds, the default
  locator.rs    which link names which document
  entry.rs      Entry, Kind, Place: one shape for what any source holds
  request.rs    Request, Answer, and where a token may go
  google.rs     Drive v3: metadata, export or download, search, listings
  microsoft.rs  Graph: sharing links, items, search, sites, libraries, children
  plan.rs       the single steps: each request, what each answer means, Refusal
  machine.rs    Open, List, Walk: the sequences, as machines a host drives — request
                out, answer in — with the page, depth, document and size limits and
                the throttle budget kept once, for both hosts

crates/recite-cli/src/
  main.rs       main, and the attribute that makes the crate the terminal adapter
  run.rs        the run: lint every input, verify, write, exit
  inputs.rs     every input, gathered before anything is written, then read on the
                thread pool and handed over in order
  linted.rs     a report with the linter that produced it, as the run and the
                lookup share it
  args.rs       the command line, and the configuration it asks for
  clock.rs      the year. Read once per run, so a run begun at 23:59:59 on
                31 December scores every file under the same year
  environment.rs  every environment variable recite's own code reads, once per
                run: the CourtListener key and URL, the two cloud tokens and API
                hosts, NO_COLOR. Nothing else in the crate reads one; ureq reads the
                proxy variables and rayon RAYON_NUM_THREADS for themselves
  fsio.rs       files, config discovery, and the phase timings
  courtlistener.rs  the ureq CitationSource and the real Clock
  cloud.rs      links as inputs: the two bearer tokens from the environment, the ureq
                agent, and a loop that drives recite-connect's machines — sending
                what they ask, sleeping what they ask, stamping the fetch time
  catalog_ui.rs --list-rules and --explain: the catalog, for a reader

web/            the site: a Cloudflare Worker, the page, and the Worker's tests
docs/           this
tools/          the boundary guard, the size guard, the table importer, the fuzzer
fuzz/           a libFuzzer target for every input recite reads; see FUZZING.md
```

## Speed, and where it went

The linter's speed is part of its point: a brief should lint between one keystroke and the
next. Two things dominate, and both are fixed costs rather than per-byte ones.

- **Compiling the patterns** — `regex` building an alternation over every reporter
  abbreviation — costs 22–33 ms, and was paid on **every** `Linter::new`. Nothing cached
  it, and both hosts had grown a cache of their own to avoid paying it.
  `Config::build_engine` now returns the tables and the patterns together, both keyed by
  citation system, so a configuration using the shipped tables reuses both. The
  `startup/linter_construction` benchmark: **19.0 ms → 14.0 µs**.
- **Parsing the tables** — 445 KB of embedded TOML — costs about 14 ms, once per process.

Per-byte throughput is unchanged, within ±1.5% on every benchmark but two
microsecond-scale pathological cases. That is the result worth having: the fixed cost is
gone and nothing was traded for it.

The browser module is **869,921 bytes gzipped, down from 928,613** — a 6.3% saving, all
of it from trimming `regex`'s `\p{...}` class tables, which no pattern in this workspace
names. The goldens are byte-identical across all four schemas either way, which is the
evidence that `unicode-case` and `unicode-perl` were the two features that mattered.

`tests/performance.rs` guards both, and guards them *honestly*: the warm path has its own
budget, and the cold path is measured through `Tables::with_extra` and `Patterns::new`
directly, because by the time any test runs the process-wide caches are warm and going
through `Linter::new` would time the real cost zero times. That is what it used to do.

`tools/wasm-size.sh` does the same job for the browser: what the module weighs is a
user-visible property, it is the one most easily lost to a single convenient dependency,
so it is printed and bounded on every pull request.

## Considered and not done

- **A `Box<dyn Rule>` registry.** `run_all` calls twelve `fn(&RuleContext)` by name and
  the set is closed by the embedded catalog. A vtable per rule breaks `RuleContext<'run>`'s
  borrow — whose `RefCell` sink exists because cloning the citation list into every rule
  was *measured* to cost more than the scan. If introspection is ever wanted,
  `&[(&'static str, fn(&RuleContext))]` costs nothing.
- **A `DocumentReader` trait over the three readers.** All three return the same
  `Document` and dispatch is a three-variant enum. What a foreign reader actually needed
  was not a trait but a checked constructor, which is `Block::from_foreign_spans`.
- **`CitationSource`-style ports for Drive and Graph.** A port is a call that returns
  its answer, which the page cannot make: its transport is `fetch`, and a wasm module
  cannot block on a promise. Two ports would have meant two implementations of the
  sequence — which is what the first version of this crate had, with the folder walk and
  its caps in `recite-cli` and the paging in `picker.js`. The machines are the shape that
  both hosts can drive.
- **`async` anything.** It would infect the core with `Future`s and split `Send`/`!Send`
  between the rayon command line and the single-threaded browser.
- **`#![no_std]` on the core.** It would catch the whole class, and costs roughly 15,000
  lines of churn and a different regex engine underneath the performance guards.
- **Publishing the browser's wire format from the core.** The UTF-16 projection in
  `recite-wasm` is that host's coordinate system, not the domain's. Moving it inwards
  would blur the line rather than sharpen it. What *was* shared is `recite-reading`,
  because that one has two parties.

## Checking it

```bash
make test      # the whole workspace, release (the performance guards need it)
make check     # rustfmt, the docs' links, clippy, rustdoc, the browser target, the
               # boundary guard, and the fuzz targets compiling
make deny      # advisories, licences, and the boundary as the dependency graph sees it
make smoke     # build the linter for wasm and actually run it
make size      # build the browser modules and weigh them
make imports   # build the browser modules and pin what they import from the page
make perf      # build the browser modules and time the linter in headless Chromium
make fuzz      # fuzz every input recite reads, a minute a target (see FUZZING.md)
```

`make check` is the one worth running before anything else: its browser-target clippy
and boundary guard are the steps that catch the failures this project has actually had.

`make smoke` is the only thing anywhere that runs the compiled module. Everything else
tests the linter on the host, which cannot catch the failure this whole structure is
shaped around — a call that compiles for `wasm32-unknown-unknown` and panics when made.
The deny-list and the boundary guard are lists of known-bad calls, and a list is only as
good as its last update; this is what would notice a new one.

`make imports` is the other check that needs no such list. A module can reach nothing it
does not import, so `tools/wasm-imports.sh` reads each shipped module's import section
and compares it with what the page is meant to give it: the panic hook's console, and
for the PDF reader the random bytes lopdf's encryption support needs to compile. A clock
or a `fetch` arriving through `wasm-bindgen` from any crate is a new import there.

CI runs every one of these, plus the benchmarks against the base commit, and a `gate`
job that requires all of them; `docs/CI.md` is the map.
