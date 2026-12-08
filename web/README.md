# recite-web

[recite](https://github.com/TGRGIT/recite-legal-linter), the legal citation linter, as a web
application: drop a `.docx` or a `.pdf` in and get every citation that departs from the
ALWD Guide to Legal Citation, the Bluebook, the Indigo Book or the McGill Guide,
explained, in place.

The document never leaves the tab. recite is compiled to WebAssembly and runs in the
browser — the `.docx` reader included, so footnotes arrive in reference order and the
typeface rules can still see the italics. PDFs are read by a second WebAssembly module
that reconstructs the paragraphs from where the glyphs sit on the page. The Cloudflare
Worker serves a static page and has no route that would accept a document.

```
./build.sh          # compile both WebAssembly modules into public/pkg/
cargo test          # the PDF reader's layout inference, which is where the risk is
npm install
npm run dev         # http://localhost:8787
npm run deploy      # build, then to your Cloudflare account — see DEPLOY.md
```

Live at **[recite.cooney.be](https://recite.cooney.be)**. Public deliberately: there is
nothing to gate, because there is nothing behind it.

## What it does

Upload a `.docx`, `.pdf`, `.md` or `.txt`, or paste text. You get:

* **The findings**, each with the rule it comes from, the sentence it appears in, a
  suggested correction where one can be derived mechanically, and — behind a disclosure —
  what the rule requires, its number in the manual, and worked examples on both sides.
* **The document**, laid out with every citation recite found marked, every finding
  highlighted where it occurs, and the italics it read out of the file preserved. Click a
  highlight to jump to its finding, or a finding to jump to its place in the document.
  `j` and `k` step through, `/` searches. A finding in a PDF is reported by page, which
  is the only address a reader of one actually has.
* **The settings** it was checked under, as a `recite.toml` you can copy into a repository
  so the command-line linter agrees with what you are looking at.
* **What CourtListener said**, on a deployment that has a key, and only once you have
  allowed the check under **Settings → Checking against CourtListener** — off until you
  say otherwise, behind a dialog that says what a check sends — and then pressed the
  button and approved the exact lines it will send. A verdict's *disagreements*
  become findings like any other — a citation to a case that does not exist, a year that
  differs from the record — and the panel behind the check button holds the rest: who
  each case is, when it was decided, where else it is reported, and the citation as the
  manual in force would write it, assembled from recite's own tables. Press the button
  again and the panel comes back; nothing is sent to reopen it. Offered under the
  American manuals only: CourtListener holds American case law, recite states no lookup
  rule under the McGill Guide, and the Canadian tables resolve none of the reporters it
  would name, so there the control is absent rather than useless. See **Verifying
  citations against CourtListener** in `DEPLOY.md`.

* **A document from Google Drive, OneDrive or SharePoint**, where the deployment has
  switched the provider on (`CONNECT_GOOGLE`, `CONNECT_MICROSOFT`; both off by default)
  and bound its OAuth client, through one picker: a single field that searches every
  connected source at once and merges the answers into one ranked list, or recognises a
  pasted link in any of those sites' shapes; the same browse view for all three sources,
  with each one's roots in a tree on the left; sign-in from inside the picker, with the
  choice to stay signed in on this device. `⌘K` opens it from anywhere. The document
  travels from the provider's API into the tab, and this site's server sees only the
  sign-in exchange. The report then carries where it came from — source, path, revision,
  when — under the summary and in the exports, with a Refresh that fetches the current
  revision. See `docs/CLOUD-SOURCES.md` for the design and `AGENTS.md` here for what
  must stay true.

Changing a setting re-lints in place. Every rule can be promoted, demoted or switched off
individually — every rule the manual in force states, that is. The catalog holds 85 and no
manual states them all: 82 under ALWD and the Bluebook, 73 under the Indigo Book, 43 under
the McGill Guide. The count in the panel is the manual's, not the catalog's, because the
total is a number none of them checks against.

Neither export carries the brief. The plain text is the report as the command line prints
it; the JSON keeps every finding's location, rule and suggestion, and gives each one the
stretch of text it was read in — the same context the findings list shows — while the
blocks keep their addresses and lose their text. A finding's own `snippet` is the matched
text by itself, `F.2d` or `Id.`, which is unreviewable away from a document the export
does not carry. A report you send somebody is not a copy of the document you checked.

## Layout

Everything below is relative to `web/`, except the three crates, which are in the
workspace at the repository root.

```
../crates/recite-wasm/  the boundary: bytes and a TOML config in, JSON out
../crates/recite-pdf/   the PDF reader — a separate module, loaded only when needed
../crates/recite-reading/  the JSON between those two
src/index.js            the Cloudflare Worker — static assets, plus the headers
src/lookup.js           the CourtListener relay
src/connect.js          the OAuth token broker for Google Drive and Microsoft 365
public/
  index.html            the shell
  assets/app.js         state, the flow of a document through the page, and the events
  assets/linter.js      the channel to the Worker below
  assets/lint-worker.js the linter, off the main thread
  assets/render.js      the document view and the findings list
  assets/selection.js   the current finding, and scrolling the page to it
  assets/authorities.js the table of authorities, with each Id. and supra under its source
  assets/walkthrough.js the card that walks through the corrections one citation at a time
  assets/verify.js      CourtListener: what is sent, consent, and what came back
  assets/verify-ui.js   the check button, the confirmation dialog and the run
  assets/lookups.js     the panel showing what CourtListener said
  assets/settings.js    the settings model, and the recite.toml it emits
  assets/settings-panel.js  the drawer that edits it
  assets/export.js      the report as text, JSON or a recite.toml
  assets/connect.js     who is signed in to Google Drive, OneDrive and SharePoint, the
                        tokens, and the one check before every bearer
  assets/picker.js      the picker: one search over every source, one browse view
  assets/oauth-callback.js  the far end of a sign-in, in the popup
  oauth/callback.html   the page that script runs on
  assets/chrome.js      the status line and the toast
  assets/dom.js         a small element helper, so nothing needs innerHTML
  pkg/                  wasm-pack output (generated; not in the repository)
  pkg/pdf/              the PDF reader's, likewise
tools/make-sample.py    writes public/samples/sample-brief.docx
```

### The WebAssembly boundary

`crates/recite-wasm` is the browser adapter: `wasm-bindgen` glue over
`crates/recite-core`, which is the linter and is in the same workspace. `build.rs` stamps
the commit into the binary, which is what the About dialog shows — the answer to "which
recite is this?" travels with the page. There is no pin to move, because there are no
longer two repositories to drift apart.

The crate's entry points are `lint` and `lint_document` — the same report either way, one
from bytes and one from a PDF the other module has already read — and their `_from`
variants, which take a provenance for a document the page fetched from a source; `rewrite`
for a file rebuilt from the writer's decisions; `lookup_plan` and `lookup_cites` for the
two halves of a CourtListener check; `connect` for one step of the Google Drive /
Microsoft 365 protocol (`crates/recite-connect`, which the command line drives too); and
`catalog` and `build_info` for what travels once at boot. Each drives the linter's own phases: `Linter::scan`, `Linter::check`,
`Linter::assemble`. It measures nothing, because this target has no clock —
`Instant::now()` compiles here and panics when called — so the host times the whole call
with `performance.now()` and the current year is passed in rather than read.

`crates/recite-wasm/tests/contract.rs` pins every JSON field name on this page's side of
that boundary, and runs on an ordinary host: nothing about a field name needs a browser,
and renaming one is otherwise a change that builds, loads, and renders something wrong.

Two things in that crate are worth knowing about:

* **Offsets are translated from UTF-8 byte indices to UTF-16 code units.** Rust hands out
  byte offsets into a block's text; a JavaScript string is indexed in UTF-16. `§` is two
  bytes and one unit, an em dash or a curly quotation mark three bytes and one. Passing
  byte offsets straight through would misplace every highlight after the first section
  symbol — which is to say, after the first statute. The conversion is one pass per block,
  not one per offset, because a single enormous paragraph carrying thousands of citations
  is a shape recite's own performance tests care about.
* **The compiled configuration is cached between calls.** Building the reporter
  alternation costs an order of magnitude more than scanning a short document. Most of
  that is now cached in the linter itself, keyed by citation system, so a settings change
  costs the TOML parse and nothing else; this crate still holds the last `Linter` so an
  unchanged settings panel costs nothing at all. The page also warms it against an empty
  document while the visitor is still choosing a file, so the first report shows the
  document's own cost rather than the regex engine's.

The rule catalog travels once, at boot. Findings carry only what depends on the
configuration; their title, summary, topic and examples are looked up by rule id against
the catalog the page already has.

What the catalog carries is per manual, because the manuals no longer agree on which
rules exist: every manual recite knows, with its name, edition and citation system, and
then for each rule the manuals that state it, each with its own number and its own default
severity. A manual silent on a rule is absent from that map rather than present and `off`,
and the difference matters — recite rejects a `[severity]` line that *enables* a rule the
chosen manual does not state, as a configuration error rather than a line to ignore. (An
`= "off"` line it accepts, the rule being inert there anyway.) So the settings panel shows
the rules of the manual in force, and an override left over from another manual is held
but not written out: switch from ALWD to the McGill Guide and back, and it returns.

### The Worker

`run_worker_first` sends every request through `src/index.js`, which pulls the file out of
the `ASSETS` binding and attaches the headers. Serving assets directly would be a hop
shorter, but the content security policy is what makes "nothing leaves your browser" a
property of the deployment rather than a claim in the copy:

```
default-src 'self'; script-src 'self' 'wasm-unsafe-eval'; style-src 'self';
connect-src 'self'; form-action 'none'; frame-ancestors 'none'; base-uri 'none'
```

There is no origin the page may talk to but the one it came from, no inline script or
style, and `form-action 'none'` means nothing can be posted anywhere at all. Which is why
every style is in `app.css` and nothing is built with `innerHTML`.

`build.sh` stamps each WebAssembly binary's own hash into its filename and rewrites the one
reference to it in the generated glue. The Worker serves anything hashed as `immutable`,
which is the difference between a returning visitor revalidating a couple of megabytes
and not asking.

### Reading a PDF

`crates/recite-pdf` is a second WebAssembly module, and it is separate for a reason worth
stating plainly: `lopdf` and what it depends on come to about 570 KB compressed, which is
most of what the linter itself weighs. Somebody checking a `.docx` should not be made to
download a PDF reader, so the page fetches it on the first PDF and not before. What
crosses back is JSON — the document as blocks of text with their formatting — which
`recite-wasm` turns into a `recite` document through `lint_document`. Everything after
that, the scanner and the rules and the report, is the same code either way.

The reason there is a reader here at all, rather than a fourth arm in recite's own
`SourceFormat`, is that a PDF does not record its paragraphs. It records where the ink
goes. Every one of recite's rules is written against a paragraph, so the paragraphs have
to be inferred:

* **Runs to lines**, from the text and graphics matrices, and the gaps between runs
  become spaces — a PDF need not contain any, since justified text is routinely set by
  moving the cursor between the words.
* **Lines to paragraphs.** A line ends its paragraph when the first word of the next line
  would have fitted beside it. Measuring from the right margin instead does not work:
  unjustified text stops short of the margin on *every* line, and a block quotation stops
  short of it on all of them. The same question is asked across a page break, because a
  citation routinely runs on from the foot of one page to the head of the next.
* **Furniture.** A first or last line of a page whose shape — its text with the digits
  masked — recurs across most of the document is a running header, and goes. That is what
  removes `Case 1:24-cv-00817 Document 42 Filed 03/11/25 Page 7 of 31` without knowing
  anything about court filing stamps. Position matters too: `(2010).`, alone on the last
  line of a footnote, is only a page number if it is down in the margin.
* **Footnotes**, from the smaller type at the foot of the page, split into notes on their
  superscript markers — which matters twice over, because most of the citations in a brief
  are in the notes, and because a marker left in place glues a digit onto the sentence it
  follows.
* **Typeface**, from the font descriptor's italic flag or angle, or a `/BaseFont` named
  `…-ItalicMT`. Underlining is not a font property at all but a thin filled rectangle, so
  those are collected too and text sitting just above one is marked underlined. Without
  that, a brief that underlines its case names — which ALWD expressly permits — would
  report a typeface error on every one of them.

It is inference, and the tests in that crate are the specification: each builds a PDF a
few lines long and asserts what comes out. `cargo run -p recite-pdf --example read-pdf --
brief.pdf` prints what the reader made of a file, which is where to start when one reads
badly.

What it will not do: a PDF of scanned images has no text in it at all, and a two-column
law-review layout is read straight across the gutter, so the paragraphs it produces run
the columns together. Both are reported rather than passed off as a document with nothing
wrong — a page most of whose lines cross one gutter is a page in columns, and a document
where enough of them do says so at the top of the report. The signal is the second
column's left edge rather than the width of the gap, because a left column that ends
short of its measure leaves a gap starting anywhere while the right column begins flush
on every line. A court caption is the case this has to not fire on, and the test for it
is that a column of type has substantial text on both sides of the gutter where
`JANE ROE, )` has one character on one of them.

What stays silent is columns that do not share a baseline grid — a figure pushing one of
them down the page. Their lines never meet, so no line has a gutter inside it, and the
interleaving is as quiet as it ever was.

### Rendering a long brief

Two limits, both learned by hitting them. A 440 KB document where every paragraph carries
four citations produces 18,000 findings; building that many cards at once locks the tab
for about ten seconds. So the findings list renders a page of 250 at a time, and the
document lays out in chunks of 250 paragraphs between timer ticks — timers rather than
`requestAnimationFrame`, because frames stop in a background tab and a document half laid
out because somebody checked their email is not acceptable. `content-visibility` then
keeps paint off the paragraphs nobody has scrolled to.

Selecting a finding that has not been rendered yet — from a click in the document, or from
`j` running off the end — pages the list forward until it exists.

A third, learned the same way: the jump to a finding is not animated. `content-visibility`
means most of the document has never been laid out and is standing in at
`contain-intrinsic-size`, which on an 86-page brief is short of the truth by a third. A
smooth scroll fixes its destination once, from that estimate, and then travels for the
better part of a second — laying out every block it passes as it goes, so the document
grows underneath it and it stops a screen or more short of the citation. Going straight
there is exact, because the browser resolves the position and scrolls in one go and
scroll anchoring holds what has arrived while the rest settles behind it.

A finding also has to have something in the document to jump *to*, which is not automatic:
a rule that reports something missing — a citation sentence with no full stop, a URL with
no date — points at a place rather than at text, and an empty span marks nothing. Those are
widened to the character they sit after. And several rules routinely fire on one citation,
so each mark carries every finding it covers rather than only the worst of them; without
that, nine of the sample brief's findings had nowhere to be clicked from.

## The sample brief

`tools/make-sample.py` writes `public/samples/sample-brief.docx`: a plausible memorandum
seeded with citation errors of every kind recite reports — 36 findings across 23 rules —
and with a good number of correct citations, so a first-time visitor can watch the linter
stay quiet where nothing is wrong. It is a script rather than a checked-in binary for the
reason recite's own docx tests build their fixtures programmatically: you can read what is
in it, including which case names are italicised.

## After a change to the linter

There is no pin. `crates/recite-wasm` depends on `crates/recite-core` by path, in the
same workspace, so what deploys is what is checked out and `crates/recite-wasm/build.rs`
stamps the commit into the binary for the About dialog. It used to be a git revision from
another repository, and it drifted eighteen commits behind with nothing to say so.

```bash
make wasm && make size
make perf                  # optional: time it in headless Chromium, needs Playwright
cd web && npx wrangler deploy
```

CI builds this side of the boundary on every pull request, and `make check` runs the same
checks locally, so a linter change that breaks the browser is a red build rather than a
surprise. Three things it still will not catch:

1. **Load the sample brief.** A clock or filesystem call in the linter is a lint error
   now, not a dead tab — but a rule that changes its mind about a citation is neither.
   The panic hook puts a real message in the console if anything does go wrong.
2. **The counts in this file** — the rule counts above, and the sample brief's findings —
   are written down here and nowhere else. The application reads both from the catalog at
   runtime and needs no help.
3. **A new manual** appears in the picker the day the catalog carries it, under its own
   id until `SCHEMA_LABELS` in `public/assets/settings.js` gives it a short label.

A new `CiteKind` or `BlockKind` variant fails to compile in `cite_kind` and `block_kind`,
which is the intended behaviour; add the arm.

`crates/recite-pdf` does not depend on the linter at all — it depends on `lopdf` and
`recite-reading`, and hands back JSON — so a change to the rules cannot break it. If
recite ever grows a PDF reader of its own, that crate is what should be deleted.

## Timing it in the browser

```bash
make perf                  # or ./tools/wasm-perf.sh, against an existing web/public/pkg
```

Everything else that measures recite measures it on the host, and the host is the one
place the page's numbers cannot come from: the same Rust on wasm32 runs behind a
different compiler backend and allocator, without SIMD, and every report crosses into
JavaScript as a string of JSON that is parsed again. `web/tools/perf.mjs` drives
headless Chromium, through Playwright, against `web/public` served locally, and measures
two things: the module directly, from a Worker (`web/tools/perf-worker.js`) — fetch,
compile, the cold first lint, the warm rebuild on a settings change, the brief-sized
case, throughput, and the scaling ratios `crates/recite-core/tests/performance.rs`
guards — and the page as a visitor meets it, pressing **Lint a sample brief** and reading
the figure the tallies show. It prints a table and fails on a budget, the way
`tools/wasm-size.sh` does; the budgets are at the top of `perf.mjs`, an order of
magnitude above what was measured, and `RECITE_TIMING_SLACK` widens them as it does the
host suite's.

Playwright is not a dependency of the site, so it is looked for rather than installed —
in `web/node_modules`, then in the global npm tree. `npm install -g playwright && playwright
install chromium` is the one-time setup.

The first run found two things the host suite could not see, both in code only the page
runs: grouping findings under their citations compared every finding against every
citation, so a paragraph of forty thousand cited lines took seventeen seconds in the
browser where the linter itself took two; and the table of authorities checked each new
location of an authority against every earlier one, so a document citing the same case
two hundred thousand times took eighty seconds where it now takes eleven. Both are
linear now, and the guards here are what would notice either coming back.

For a sense of the gap, on the same machine: the brief-sized document lints in about
12 ms on the host and 20 ms in Chromium; prose goes at 50 MiB/s and 22; the
citation-dense corpus at 2.7 MiB/s and 2.0. Parsing the report's JSON in JavaScript
costs about a fifth of computing it. The page's own figure for the sample brief — the
one the tallies show — is 6 to 8 ms once the module is warm, and the first document
after a page load pays about 200 ms for the tables and the reporter alternation, which
the page hides behind the warm-up it starts at boot.

## Requirements

* Rust with the `wasm32-unknown-unknown` target, and `wasm-pack`
* Node, for Wrangler — v4 or newer, for `[assets]` with `run_worker_first`
* Python 3, only to regenerate the sample

## What it cannot tell you

recite checks the *form* of a citation and its internal consistency, and, with the
lookup, that an opinion of that name sits at the citation. It cannot tell you that the
pincite says what you claim, or that the decision has not been overruled. See the [recite README](https://github.com/TGRGIT/recite-legal-linter) for the rest
of the limitations, and for the caution about rule numbers: editions renumber, so check
any number against the edition you use before relying on it in correspondence.

For a PDF, add the reader's own limits, because they are different in kind: the
paragraphs, the footnotes and the running headers are *inferred* from the page and can be
inferred wrongly. The document view is there to be checked against — if a finding looks
wrong, look at the block it came from first.
