# Working on the recite web application

Three invariants hold this application up. Each is easy to break with a change that looks
reasonable in isolation, and none of them fails loudly.

## 1. The linter must stay compilable for the browser

`crates/recite-wasm` builds `crates/recite-core` for `wasm32-unknown-unknown` and runs it
in the visitor's tab. That target has no filesystem, no clock, no sockets and no threads.

**How that is kept true is the root `AGENTS.md` and `docs/ARCHITECTURE.md`** — read them
before changing anything on the linter side. In short: the core's dependency list has no
HTTP client in it, `clippy.toml` denies the std calls that compile for wasm and then panic
when called, and `tools/check-boundary.sh` fails if a file quietly opts out of that. The
linter and this application used to be two repositories with a pinned git revision between
them; the pin drifted eighteen commits and the consumer stopped compiling without anything
noticing. It is a path dependency in one workspace now, and CI builds this side.

The one thing no check can make safe is behaviour. After a change to the linter, load the
sample brief before deploying: a clock or filesystem call is now a lint error rather than
a dead tab, but a rule that changes its mind about a citation is neither.
`console_error_panic_hook` in `crates/recite-wasm` remains load-bearing, because a panic
here otherwise surfaces in the console as `unreachable executed` and nothing else.

## 2. The document does not leave the browser

The linter is WebAssembly running in the visitor's tab. The content security policy in
`src/index.js` is what makes that checkable from outside rather than a claim in the copy:
`connect-src 'self'` and **no external origin anywhere in it**. Do not add one. The
browser cannot reach courtlistener.com — or anywhere else — directly, and that is the
property the rest of this rests on.

Two things accept a body, and each is narrow in its own way. The second is described
under **A document from Google Drive or Microsoft 365** below. The first is
`POST /api/lookup`, and what it accepts is the constraint: `volume reporter page`, one per line and separated by a blank line,
validated by `isReporter` in `src/lookup.js`. Anything else is a 400. The blank line is
not decoration: CourtListener runs eyecite over the text, and eyecite reads two citations
to the same reporter on adjacent lines as one, so the relay rejoins the lines it has
validated with `\n\n` rather than `\n`.

**Be exact about what that buys, because it is easy to overclaim and this file used to.**
It is a *shape* filter, and a shape filter cannot be a proof, because some real reporters
are prose: `Committee of the Privy Council` and `Carpenter's Report of Burr's Trial` are
both `abbrev`s in recite's tables, so anything that accepts them accepts a few words of
Title-Case English. What is true, and worth keeping true:

* The shipped page only ever sends `render_batch` output, so no ordinary visitor leaks
  anything, whatever they do with the interface.
* No shape a document's text actually takes survives the filter — not a sentence, not a
  heading, not a case name, not a party list. `1 our client admits liability for the
  March incident 2` used to pass and be relayed verbatim with the site's key attached;
  it is a 400 now, and `src/lookup.test.js` keeps a set of prose lines wearing a
  citation's shape to make sure it stays one.
* It is **not** proof against a modified client. Do not write that it is.

Making it exact would mean shipping recite's reporter tables into the Worker and matching
against them. That is a real option, and the cost is a copy of a 1,104-entry table living
here and going stale against the one in the linter — the first citation to a reporter
recite has just learned about would start failing with a 400.

When changing that validation, measure it against
`crates/recite-core/src/data/reporters*.toml` rather than against intuition. Every
constraint in `isReporter` is a maximum taken from that set, and every one of the 1,104
abbreviations passes.

If something else ever needs the network it goes the same way: through the Worker, so the
page's reachable surface does not widen; carrying no document text; and off unless the
visitor asks for it. The API key cannot live in the page: anything the page holds, a
visitor holds.

### A document from Google Drive or Microsoft 365

The one exception to "no external origin", and it is stated exactly so that it cannot
widen quietly. Where a deployment has switched a provider on — `CONNECT_GOOGLE` or
`CONNECT_MICROSOFT` set to `"on"`, both off by default — **and** bound its OAuth client —
`GOOGLE_OAUTH_CLIENT_*`, or `MS_OAUTH_CLIENT_*` and `MS_TENANT` — `src/index.js` adds
**that provider's API host** to
`connect-src`: `https://www.googleapis.com`, or the Graph host plus the tenant's
`*.sharepoint.com` download hosts named in `MS_DOWNLOAD_HOSTS`. Nothing else in the
policy moves — not `script-src`, not `frame-src`, not `form-action 'none'` — and with
nothing configured the header is byte-for-byte what it was, which `src/connect.test.js`
asserts as a string.

Why the page reaches the provider itself rather than the Worker fetching for it: the
document. It travels from the provider's API into the tab, and recite's server never
sees it, which is the property everything else here exists to keep. What the Worker does
is what it did for CourtListener — hold the secret. `src/connect.js` exchanges an
authorisation code, or a refresh token, for an access token, strips the answer to the
tokens and their lifetime, caches nothing, follows no redirect, and answers 404 for a
provider with no secret bound. It carries a token in transit for one request and never a
document, a file name or a listing.

Three things to keep true, in the order they would break:

* **The picker decides nothing about the protocol.** Opening a document and listing a
  folder are machines in `recite-connect` (`open-entry`, `open-link`, `list`, then `feed`
  through the linter worker); `picker.js`'s `drive()` makes the request a step asks for,
  waits the `ms` a step asks for, and feeds the answer back. The order of requests, the
  page limit, the throttle budget, the size check and the wording of a refusal are all
  Rust's, shared with the command line. `connect.send` stops reading a download at the
  limit it is given and says so (`overLimit`); Rust decides what that means. If a new
  flow needs a sequence, add a machine, not a loop here.
* **The token goes where Rust says.** `recite-connect::token_may_go_to` decides whether a
  bearer may be attached to a URL — that provider's API host, `https`, nothing else, and
  in particular not the `*.sharepoint.com` download URL, which is pre-authenticated — and
  `public/assets/connect.js` asks it before every bearer it attaches. Do not attach one
  anywhere else, and do not decide the question in JavaScript.
* **Only the refresh token is stored, and only by choice.** The access token lives in
  memory. The refresh token goes to `localStorage` under `recite.connect.<backend>` when
  the reader leaves *Stay signed in on this device* ticked and the deployment has not set
  `CONNECT_REMEMBER=off`; it is removed on sign-out, on a dead grant, and at boot where the
  deployment withholds the choice. `web/test/connect.test.js` holds each of those. A
  refresh token is a long-lived credential to a firm's document store, readable by any
  script on this origin, which is why the policy above — no inline script, no third-party
  script — matters more with it than without.
* **Nothing watches the popup.** The page's `cross-origin-opener-policy: same-origin`
  severs the handle to the sign-in window once it reaches the provider, and `closed` then
  reads `true` for a window the reader is still using. The popup is opened blank inside the
  click — before any `await`, or Safari blocks it — then sent to the provider; a sign-in
  ends by the callback, by the reader pressing Cancel, or by the timeout. Do not add a
  `popup.closed` check back.
* **A failed status probe is not an answer.** A saved sign-in is cleared only when a
  successful `/api/connect/status` says the provider or the choice has gone, never on a
  network error; the probe is asked again, and again on `online`.
* **Absent, not disabled.** A flag off, or no client configured, means no button, no picker, no About
  sentence, and `/api/connect/status` says `false` for that provider. `docs/CLOUD-SOURCES.md`
  is the design, and `docs/mockups/cloud-sources.html` the screens.

## 3. Verification stays optional, in five places

Any one of them is enough to mean nothing is sent, and that redundancy is the point — a
claim that the page does not phone home survives only if it is enforced in more places
than one.

1. **Build.** `recite-core` has no HTTP client in its dependency list at all — sending a
   request is a `lookup::CitationSource`, and the only implementation that opens a socket
   is `recite-cli`'s, which is not in this binary. There is no code path in the shipped
   module that can open a connection.
2. **Deploy.** No `COURT_LISTENER_API_KEY` secret, no endpoint: `/api/lookup` answers 404
   and `/api/lookup/status` answers `{"available": false}`. A fork, a preview, or a local
   `wrangler dev` with no secret behaves as the site did before any of this existed.
3. **Capability.** Told `false`, the page renders no control — **absent, not disabled**.
   A button somebody cannot press is still a claim that the page talks to something.
4. **Consent.** Off by default and never a side effect: not of dropping a file, not of
   changing a setting, not of re-linting. It is given twice, and the two are different
   questions. The switch under **Settings → Checking against CourtListener** is the
   standing one — until it is on, the button is not on the page at all, and turning it
   on goes through a dialog that says what a check would send, to whom, and when
   (`#lookup-allow-dialog`; `offering` in `verify.js` is the gate, and `isAllowed` is
   what the browser remembers). Then, every time, someone presses the button with the
   count on it. `Reset to defaults` withdraws the standing answer with everything else.
5. **Disclosure.** The dialog shows the literal text that will be sent, because
   `lookup_plan` in `crates/recite-wasm` produces exactly that — it is the request, not a
   description of one. Keep it that way: the moment the dialog renders a summary instead,
   the strongest of the five stops being true.

Two smaller things that will not fail loudly:

* **The batch size is one number in two languages.** `RELAY_CITATIONS_PER_REQUEST` in
  `crates/recite-wasm/src/lookup.rs` builds the requests and `MAX_CITATIONS` in
  `src/lookup.js` refuses them, so if the first were larger it would produce requests that
  could never be sent. Both are 60 — CourtListener's per-minute citation throttle — and a
  test in `src/lookup.test.js` reads the Rust source to hold them together.
* **The relay does not read the answer.** Verdicts, parallel reporters and what a status
  code means are decided in Rust by the code the command-line tool runs, and the body goes
  back verbatim. That is also why its cache is keyed by the whole batch rather than by
  citation: answers carry `start_index` offsets into the text that was sent, so serving a
  mixture of fresh and remembered ones would mean rewriting those offsets in the Worker.
  For the same reason the key is the **exact text, in the order it was sent**. Hashing the
  lines sorted looks like a free cache hit and is a corruption: one request in a different
  order poisons the entry for as long as it lives, and every reader served from it gets
  verdicts attributed to the wrong citation — which `apply_verdicts` then reports as
  findings against citations that are correct, offering to rewrite a right answer into a
  wrong one.
  Nothing is lost by keying on order, because `lookup_plan` sorts before it builds the
  request and so every batch the page sends is already canonical.

## Building

```bash
rustup target add wasm32-unknown-unknown
cargo install wasm-pack
make wasm                  # or ./web/build.sh — both modules into web/public/pkg/
make size                  # what they weigh, against their budgets
cd web && npx wrangler dev
```

`web/public/pkg/` is generated, and the two `.wasm` files are content-addressed by the
build, so a stale `web/public/index.html` pointing at a hash that no longer exists is the
failure worth ruling out after a deploy. `DEPLOY.md` has the verification steps.

The linter is built from this workspace, so there is nothing to fetch and nothing to pin.

## Every offset on the wire is UTF-16

`crates/recite-wasm` speaks to a JavaScript string, which is indexed in UTF-16 code units,
and Rust hands out bytes. `§` is two bytes and one unit; a curly quotation mark or an em
dash is three and one. Every span that leaves the module — findings, citations, the
reporter triple, a correction's edits and its contested choices — is converted, and the
conversion is the only thing standing between a writer and `42 U.S.C. §1983` being
committed as `42 U.S.C. § 983`.

The trap is that it fails silently and selectively: a document of plain ASCII behaves
identically either way, so a field that escapes the conversion works in every test and
every demonstration until somebody's brief contains a section symbol. `.edits` and
`.choices` did escape it.

Two things hold it now. Every offset field in `crates/recite-wasm/src/wire.rs` is an
`offsets::Utf16`, which only `offsets::utf16_offsets` can make, so a field given a byte
offset does not compile; doctests on `Utf16` fail if a number ever converts into one.
And `crates/recite-wasm/tests/offsets.rs` lints documents built around multi-byte
characters and checks that splicing the edits reproduces the corrected text. A new
offset on the wire is a `Utf16` field; a new kind of span is a case in that test.

## Counts written down by hand

`README.md` records the rule count and the sample brief's findings ("36 findings
across 23 rules"), and `DEPLOY.md` repeats them as a post-deploy check. They are written in
those two files and nowhere else, and nothing fails when they go stale. A change to the
rules changes them — re-measure and update both.

The repository root's `README.md` states its own counts, and those *are* guarded: a test
in `crates/recite-cli/tests/cli.rs` reads the file and checks the numbers against what
`--list-rules` prints.
