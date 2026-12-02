# Reading documents from Google Drive and Microsoft 365

**Status: phases 1 and 2 are built.** This document
was the plan they were built from and is kept as the account of the design. What exists:
`crates/recite-connect` (the protocol), links as inputs on the command line
(`crates/recite-cli/src/cloud.rs`), the Worker's token broker (`web/src/connect.js`), the
picker (`web/public/assets/picker.js`, `connect.js`), provenance on the report, and the
guards and documentation the plan lists. Each provider is behind its own flag, off by
default, in both hosts: `[connect] google` and `[connect] microsoft` in `recite.toml`
for the command line, and `CONNECT_GOOGLE` and `CONNECT_MICROSOFT` on the Worker, which
also needs the provider's client bound. What does not, yet: the phase-3 items
(client-credential and service-account sign-in for headless runs, `--search` and `--list`
on the command line, the sidecar report) and everything in phase 4. The open questions
under *Open questions, for the spike* are still open — they need a real Workspace and
Entra tenant to answer — and until they are answered the Microsoft
browser path in particular is built to the documentation rather than proven against it.

## The short version

A firm's briefs live in Google Drive or SharePoint, not on the desk of whoever runs the
linter. The ask is: point recite at a document where it already lives, and get the
report — in the browser tab for one document, from the command line for a matter's whole
folder in CI.

One fact does most of the work. **Both platforms hand back a `.docx`.** Google Drive
exports a Google Doc as WordprocessingML with its footnotes, italics and suggested edits
intact, and a Word document in OneDrive or SharePoint *is* one. recite's `.docx` reader
therefore needs no change at all, and neither does anything after it: the scanner, the
rules, the report, the walkthrough and the table of authorities all see the same bytes a
dropped file would produce. The whole integration is a way of *obtaining* bytes, and
obtaining things from the world is what the adapters are for. `recite-core` does not
learn what Google is.

The second fact is the one the whole site is built around, and it is kept: **the document
still never reaches recite's server.** In the browser, the bytes travel from Google's or
Microsoft's API straight into the visitor's tab, over a connection the visitor's own
sign-in authorised. The Worker's only new job is to hold the OAuth client secret — exactly
the job it already does for the CourtListener key — and it never sees a document, a
token it keeps, or a file name. On the command line, recite fetches the bytes itself and
lints them where it runs, which is wherever the firm runs it.

```
  Google Drive / SharePoint ──── bytes ────▶ the visitor's tab ──▶ recite (WebAssembly)
                                                   │
                                          code + PKCE verifier
                                                   ▼
                                         the Worker: adds the client secret,
                                         returns a one-hour access token,
                                         stores nothing, sees no document
```

## What an enterprise deployment needs from it

These are the requirements the design is answering, so they are stated before it.

| Need | How it is met |
|---|---|
| The document does not leave the organisation's own systems and the user's machine | Browser: provider API → tab, never through recite's Worker. Command line: fetched and linted on the runner the firm controls. |
| Sign-in is the organisation's own — SSO, MFA, Conditional Access, device policy | Delegated OAuth through the provider's own login. recite builds none of it and inherits all of it. |
| Least privilege | Read-only delegated scopes in the browser. For headless runs, an app permission that can be scoped to named sites (`Sites.Selected`) or a service account that is simply given access to one shared drive. |
| The organisation registers and controls the application | Each deployment uses its own OAuth client: a Google Cloud project marked *Internal*, an Entra ID app registered *single-tenant*. The public site at recite.cooney.be ships no connector, because no secret is bound there. |
| What is retained is one credential, chosen and revocable | Access tokens live in the page's memory and die with the tab. A **refresh token** is kept in the browser's `localStorage` so that the next visit needs no sign-in — for the user who leaves *Stay signed in on this device* ticked, on a deployment that allows it. Sign out revokes it. The Worker stores nothing. See *Staying signed in*. |
| A report can be tied to a document version | The report records where the document came from and which revision it was: provider, file id, link, revision id, time fetched. Exports carry it. |
| Batch runs in CI over a library or a shared drive | The command line takes a folder or site locator and lints everything in it, with `--format github` and the existing exit codes. |
| Works through a corporate egress proxy, with corporate roots | The command line's HTTP agent already uses the platform's certificate store; proxy environment variables must be honoured too (to confirm, see the spike). |
| Government and national clouds | The Microsoft authority and Graph hosts are configuration, so `login.microsoftonline.us` and `graph.microsoft.us` work, and the token policy follows whichever pair is configured. |

## The shape

Three pieces, and the arrows still point inwards.

```
  ┌──────────────────┐   ┌──────────────────┐
  │   recite-cli     │   │   recite-wasm    │   web/  the page: the picker, the
  │  + cloud/ (ureq) │   │  + connect glue  │         popup, the fetch to the API
  └────────┬─────────┘   └────────┬─────────┘         the Worker: the token broker
           │                      │
           ▼                      ▼
  ┌────────────────────────────────────────────┐
  │              recite-connect                │   pure. no socket, no clock.
  │   locators · request shapes · response     │   which URL is which document,
  │   parsing · limits · where a token may go  │   what to ask for, what came back
  └────────────────────┬───────────────────────┘
                       │
                       ▼
  ┌────────────────────────────────────────────┐
  │                recite-core                 │   unchanged, save one value:
  │   (reads the bytes exactly as it does now) │   Provenance on the report
  └────────────────────────────────────────────┘
```

### `recite-connect`: the protocol, not the socket

A new crate, shaped like `recite-core`'s `lookup/` and for the same reason. The
CourtListener protocol lives in pure code and only the socket is the adapter's, so that
the batching, the throttle arithmetic and the response parsing are written once, tested
without a network, and shared by a terminal and a browser that could not be less alike.
The same is true here. Both hosts have to:

* recognise a pasted link — `docs.google.com/document/d/<id>/edit?usp=sharing`,
  `drive.google.com/file/d/<id>/view`, a `drive.google.com/drive/u/0/folders/<id>`, a
  `contoso.sharepoint.com/:w:/r/sites/...` short link, a
  `contoso-my.sharepoint.com/personal/...` path, a `1drv.ms` link — and say which
  provider and which kind of thing it names;
* build the requests: metadata first (name, MIME type, size, modified time, revision,
  web link), then either an *export* (a Google Doc) or a *download* (a file that is
  already `.docx`, `.pdf`, `.md` or `.txt`), with `supportsAllDrives=true` on every Drive
  call and `/shares/{encoded}/driveItem` to resolve a SharePoint sharing link;
* build the *search* and *listing* requests for every connected source at once — Drive's
  `files.list` with a `fullText contains` query or a parent, Microsoft Search's
  `/search/query` over `driveItem`, Graph's `children`, `recent` and `sites` — and reduce
  their very different answers to one `Entry { source, id, name, path, kind, size,
  modified, modified_by, web_url, revision, readable }`, so that a Google Doc, a Word file
  in OneDrive and a PDF in a SharePoint library are one row shape in the browser and one
  line shape on the command line;
* merge and rank: results from several sources interleaved by match quality then
  recency, with the highlighted spans computed once; folders before documents in a
  listing; a source's failure kept beside the others' results rather than replacing
  them. Pure functions over `Vec<Entry>`, tested with recorded answers from each API;
* read the answers: which MIME type maps to which `SourceFormat` and which extension
  the file should be named with (a Google Doc called *Motion to Dismiss* becomes
  `Motion to Dismiss.docx`); that a Google Sheet or Slides deck is refused with a
  sentence rather than exported to something recite cannot read; that a file's declared
  size is checked against `[general] max_file_size` *before* it is downloaded;
* hold the sequences: opening a document (metadata, a fresh download URL for Graph, the
  bytes), listing a place (every page, up to a limit) and walking a folder (depth first,
  with a depth cap, a document cap and a page cap, each reported rather than silent) are
  machines — `Open`, `List`, `Walk` — that hand the host a `Step` and take back an
  `Answer`. A throttle is a step too: `Wait { ms, request }` while the machine's wait
  budget lasts, a refusal after. The host sleeps; the machine decides. They are plain
  data, so the page can hold one between calls into the WebAssembly module;
* decide **where a token may be sent**. A Google access token goes to
  `www.googleapis.com` and nowhere else. A Graph token goes to the configured Graph
  host and nowhere else — and in particular *not* to the `*.sharepoint.com` download URL
  Graph redirects to, which is pre-authenticated and needs no bearer. This is policy,
  it is the same rule in both hosts, and it belongs in code that is tested without a
  socket, as `lookup::credential_may_go_to` already is.

It depends on `recite-core` (for `SourceFormat`, `Provenance` and the `[connect]` section) and on `serde`.
Nothing else. It is compiled into `recite-wasm`, so it is subject to the one rule:
`tools/check-boundary.sh`'s `BROWSER_CRATES` gains `crates/recite-connect/src`, its
forbidden-dependency check covers `crates/recite-connect/Cargo.toml` as it does the
core's, the wasm clippy job gains `-p recite-connect`, and it carries no allowance
attribute. Its
weight in the browser module is a few kilobytes of JSON field parsing; `tools/wasm-size.sh`
will say exactly.

The alternative — the page in JavaScript and the terminal in Rust, each parsing the same
URLs — is the one `web/AGENTS.md` argues against: a decision made twice drifts, and the
decision about where a token may go is not one to make twice.

### `recite-core`: one value

`LintReport` gains an optional `Provenance { origin, url, revision, fetched_at }`, all
strings, no provider enumeration. The core does not learn the word "Google"; it learns
that a document can have come from somewhere, which the JSON report and the exports then
carry. `path` stays the document's name, so `--format github` annotations and the
page's summary line keep their shape.

## In the browser

### The flow

1. The page asks `GET /api/connect/status` at boot, as it asks `/api/lookup/status`. The
   answer names which providers this deployment has a client for, with each one's public
   client id (and, for Microsoft, the tenant and authority). Told nothing is configured,
   the page renders **no control** — absent, not disabled, for the reason
   `web/AGENTS.md` §3 gives: a button somebody cannot press is still a claim that the
   page talks to something.
2. Where one is configured, the intake screen gains a third way in beside *drop a file*
   and *paste text*: one button, **Open from Drive, OneDrive or SharePoint**, also on
   `⌘K` from anywhere on the page. It opens **the picker**: a single search field over
   every connected source, source chips that filter one merged list, a tree on the left
   for browsing, and — with the field empty — the recent documents across all of them.
   See *The picker* below.
3. Signing in: the page generates a PKCE verifier and a `state` nonce, holds both in
   memory, and opens the provider's authorisation URL in a **popup**. The user signs in
   with their organisation's own login, under whatever policy it imposes.
4. The provider redirects the popup to `/oauth/callback`, a static page in `public/`
   with one same-origin script. It reads `code` and `state` from the URL, posts them on a
   `BroadcastChannel` the main page is listening to, and closes itself. Nothing is
   stored; nothing is written to the URL of the main page; the document already open
   in the main page is never navigated away from.
5. The main page checks `state`, then `POST`s `{code, code_verifier, redirect_uri}` to
   `/api/connect/{provider}/token`. The Worker adds the client secret, exchanges the code
   at the provider's token endpoint, and returns `{access_token, expires_in}` plus,
   where *Stay signed in* was ticked and the provider issued one, `refresh_token` — and
   nothing else. The Worker caches nothing and follows no redirect (`redirect: 'manual'`,
   as the lookup relay does). The access token goes into memory; the refresh token, if
   any, into `localStorage` — see *Staying signed in* below.
6. With the token in memory, the page calls `recite-connect` through the WebAssembly
   module — `connect_plan(link)` — to get the metadata request, makes it, hands the
   answer back — `connect_next(answer)` — and receives either the download request, a
   refusal (too large; a Spreadsheet; no access), or the finished
   `{name, bytes-to-fetch, format, provenance}`. The fetch goes **from the tab to the
   provider**. The bytes then go into `lintFile(name, bytes)` exactly as a dropped file
   does. From that line on, nothing is new.
7. The summary line shows where the document came from with a link back to it, and a
   **Refresh** control fetches the current revision again under the same token. The
   About dialog gains a sentence, chosen at runtime like the lookup sentence is, saying
   what this deployment can connect to and that the document travels from the provider to
   this tab and nowhere else.
8. Closing the document (`forget`) drops the access token with it. So does closing the
   tab. An access token that expires mid-session is renewed silently through the refresh
   route where a refresh token is held, and otherwise costs one more sign-in. The
   *account* — who is signed in, to which provider — outlives the document: it is shown
   in the connect panel and in Settings, where **Sign out** ends it.

### The Worker's four new things

* **`GET /api/connect/status`** — which providers are configured, from the presence of
  `GOOGLE_OAUTH_CLIENT_SECRET` and `MS_OAUTH_CLIENT_SECRET` as Cloudflare secrets, with
  the public ids from plain vars, and whether this deployment allows staying signed in
  (`remember`, from the `CONNECT_REMEMBER` var, on unless set to `off`). Unconfigured is
  `{ "google": false, "microsoft": false }` and the page behaves as it does today.
* **`POST /api/connect/{provider}/token`** — the broker. Validates the body's shape and
  size, rate-limits by address through the existing `[[ratelimits]]` pattern, adds the
  secret, forwards, strips anything but the access token, its lifetime and the refresh
  token from the answer, returns it with `cache-control: no-store`. What it takes is an
  authorisation code, which is single-use, expires in minutes, and is useless to anyone
  without the verifier held in the page's memory and the secret held in the Worker.
* **`POST /api/connect/{provider}/refresh`** — the same broker for `grant_type=refresh_token`.
  Takes `{refresh_token}`, adds the secret, forwards, returns the new access token and —
  Microsoft rotates them — the new refresh token when one is issued. A provider answer of
  `invalid_grant` (revoked, expired, password changed, Conditional Access) comes back as
  `401`, which the page reads as *signed out*. `POST /api/connect/google/revoke` carries a
  sign-out to Google's revocation endpoint; Microsoft has no per-token equivalent, so the
  route does not exist for it and the page says what sign-out does there.
* **The content security policy, per deployment.** `connect-src` gains a provider's API
  host *only when that provider is configured*: `https://www.googleapis.com` for Google;
  the configured Graph host plus the tenant's download hosts (`https://contoso.sharepoint.com
  https://contoso-my.sharepoint.com`, a var) for Microsoft. A deployment with nothing
  configured serves the header it serves today, byte for byte, and a test holds that
  true. This is the written-down exception to `web/AGENTS.md` §2's "do not add an
  origin", and it is narrower than it looks: the page may reach the API it fetches the
  document *from*. It is not a promise that nothing can leave: both APIs accept writes,
  from any origin, with whatever token is presented, so a script running in the page
  could send a document out through them. What rules that out is `script-src 'self'`
  — no injected or third-party script runs here — not `connect-src`. `form-action
  'none'` stays.
  `script-src` and `frame-src` do not change, which is why there is no Google Picker
  and no OneDrive picker below.

### Staying signed in

A lawyer who opens a brief from Drive on Monday should not sign in again on Tuesday. So
the sign-in dialog carries one checkbox, **Stay signed in on this device**, ticked by
default, and with it ticked the authorisation asks for a refresh token — Google's
`access_type=offline&prompt=consent`, Microsoft's `offline_access` scope — which the
page keeps in `localStorage` under `recite.connect.<provider>`, beside the account's
name and address so the panel can show who is signed in without a request.

**What that trades, said plainly.** A refresh token is a long-lived credential to the
user's document store, readable by any script that runs on this origin and surviving
the tab, the session and a reboot. The design's answer is the page's existing content
security policy — no inline script, no third-party script, `connect-src` limited to the
Worker and the provider APIs — which is the same wall that keeps the document in the
tab, and it is the reason the Picker and its third-party script stay out even more
firmly than before: a script that could read the document could now also read a
credential to every other document. It is a real widening of what an attacker who
gets script onto the page can take, and the plan chooses convenience knowingly. Three
things make it a choice rather than a fact:

* **The user's.** Untick the box and nothing is stored; the session is memory-only and
  ends with the tab, as the earlier draft of this plan had it for everyone.
* **The deployment's.** `CONNECT_REMEMBER=off` on the Worker removes the checkbox (absent,
  not disabled) and makes the page clear any stored token it finds at boot. A security
  team that will not have credentials in browser storage sets one variable.
* **Revocable.** **Sign out** — in the connect panel and in Settings under *Connected
  accounts* — clears the storage and, for Google, revokes the token at the provider so
  a copy taken earlier stops working too. Microsoft offers no per-token revocation; the
  page says *Signed out on this device* and, in the help text, that the token expires
  on its own and can be revoked for every device at `myaccount.microsoft.com`. A
  password change or an administrator's *revoke sessions* invalidates it at once.

**Mechanics.** The access token stays in memory and is renewed through the refresh
route when it is within a minute of expiry or a request comes back `401`. Renewal is
lazy — on opening the connect panel or fetching a document, never at boot — so a visitor
who drops a local file makes no request. Microsoft rotates refresh tokens on use; the
page stores the new one and the old stops working, which is why a token copied out of
storage has a shorter useful life there than at Google, whose refresh tokens for an
Internal app do not expire unless revoked or unused for six months. `invalid_grant`
from either clears the storage and shows the signed-out state with *Sign in again*. The
storage is read and written inside `try`/`catch`, as `recite.showClean` already is,
because a private window or blocked site data makes `localStorage` throw, and a
sign-in that works only where storage does would be wrong; the checkbox simply has no
effect there and the session is memory-only.

### Two mechanics worth knowing before building it

* **`cross-origin-opener-policy: same-origin` severs `window.opener`** — and, the other
  way round, the page's handle on the popup: once the popup reaches the provider its
  `closed` reads `true` although the reader is still signing in. So the page does not
  watch the popup at all. It opens it blank inside the click, sends it to the provider,
  and ends the sign-in on the callback, on Cancel, or on a timeout. The page serves
  it, and should keep serving it. A popup that goes to `accounts.google.com` and comes
  back to this origin lands in a new browsing-context group and can no longer see the
  window that opened it, which is why the callback page uses a `BroadcastChannel`
  rather than `window.opener.postMessage`. The channel is same-origin and does not care
  who opened whom. Confirm in the spike that `window.close()` still works from the
  callback (it should: the popup was opened by script, and that fact survives).
* **Graph's `/content` answers with a `302` to a pre-authenticated URL on
  `*.sharepoint.com`.** `fetch` follows it, and the content security policy is checked
  against the redirect target too — hence the download hosts in `connect-src`. The
  target must also serve CORS headers for a cross-origin `fetch` to read the body;
  Microsoft's own pickers do this, so it is expected to, but it is the single fact this
  design most depends on and cannot be checked from here. If it does not hold, the
  browser path for Microsoft is not "relay the download through the Worker" — that
  would put the document on recite's server, which is the one thing the site promises
  not to do — it is "command line only, and a Word add-in later".

### The picker

Three sources — Google Drive, OneDrive, SharePoint — two backends, one interface. The
user should never have to know which backend a document is behind, so the picker is
built around the one thing that is the same everywhere: a document has a name, a
place, a time and someone who last touched it.

**One field, three uses.** Type, and every connected source is searched at once. Paste a
link — any Google Docs, Drive, OneDrive or SharePoint shape — and the field recognises it
as you paste, resolves it, and shows one card with the file's name, place, size and
revision before a byte is downloaded. Leave it empty, and the list beneath is the recent
documents across all sources. The field has focus when the picker opens, so the first
keystroke is the query, and `↵` on the selected row opens it.

**Search is federated, and says so.** Drive's `files.list` with `fullText contains`
across all drives, filtered to the MIME types recite reads; Microsoft Search's
`/search/query` over `driveItem`, which covers OneDrive and SharePoint in one call.
Both go out in parallel after a 200 ms debounce; the rows are normalised into one shape
by `recite-connect` and ranked by match then recency *across* sources — never grouped
by provider, because where a document lives is not what it is. The status line over the
list is honest about a federated search: how many, from where, how long; a source still
answering shows skeleton rows beneath the ones that arrived; a source that failed is
named, its results are absent, the others stay, and one word retries it. Source chips
carry counts and filter the same list rather than switching tabs.

**Browse looks the same everywhere.** A tree on the left with each source's roots — *My
Drive* and *Shared drives*; *My files* and *Shared with me*; the sites you use and *All
sites* — and one listing on the right: breadcrumb starting with the source mark, folders
first, then documents by name, kind and size where the source gives them, a check-out
where SharePoint records one. A spreadsheet or a deck is listed dimmed with the reason
rather than omitted, so a folder's contents are complete. Drive's `files.list` by
parent, Graph's `/drives/{id}/items/{id}/children` and `/sites/{id}/drives` produce
the same `Entry` shape, so the page has one row component and the command line prints
one listing. The columns, glyphs, row height and keys do not change between sources;
only a 16 px mark and the words in the path do.

**Connecting a source happens in the picker.** A source configured on the deployment but
not signed in is present and hollow — dashed chip, outlined mark, *connect* in place of
a count — and the field's placeholder names only the connected sources. Clicking it
opens the sign-in sheet in the picker's own body: what will be read, *Stay signed in*,
one button. OneDrive and SharePoint are one Microsoft sign-in; connecting either
connects both, and the picker still shows them as two sources because they are two
places with different roots.

**Refusals are cards where the row was.** No access (red: *you cannot*, with the owner
and folder the metadata call returned and a link to the provider's request-access
page), not a document recite reads and over the size limit (amber: *recite will not*),
and a saved sign-in that has expired (a status line over the results from the sources
that still work, with *Sign in again*). Each ends with the same fact: nothing was
downloaded.

**Not a third-party Picker.** Google's Picker and Microsoft's OneDrive picker are the obvious
components, and both are ruled out for the same reason: each loads the provider's own
script into the page and opens the provider's own frame, which means `script-src` and
`frame-src` gain third-party origins, and the content security policy stops being a
statement that only same-origin code runs here. Google's Picker is also the *only* way
to use the narrow `drive.file` scope with an arbitrary file, which is what a public,
unverified app would need; that is a real path for a future public deployment and it is
recorded under *Considered and not done* rather than taken.

## On the command line

```bash
# One document, by link, with a token from the tools the firm already has.
export RECITE_GOOGLE_TOKEN="$(gcloud auth print-access-token)"
recite 'https://docs.google.com/document/d/1AbC.../edit'

export RECITE_MS_TOKEN="$(az account get-access-token --resource https://graph.microsoft.com --query accessToken -o tsv)"
recite 'https://contoso.sharepoint.com/:w:/r/sites/Litigation/Shared%20Documents/Matter%20123/Brief.docx'

# A folder, a library, a shared drive — everything recite reads inside it, recursively.
recite 'https://drive.google.com/drive/folders/0AB...'          --format github
recite 'https://contoso.sharepoint.com/sites/Litigation/Shared Documents/Matter 123/' -W

# Mixed with local paths, under one configuration.
recite --config recite.toml briefs/ 'https://drive.google.com/drive/folders/0AB...'
```

A link on the command line is recognised as one by `recite-connect`, the same code the
page uses, and the rest is `fsio`'s existing shape: each remote document becomes
`(name, bytes, format)` and goes through `lint_bytes`, which already exists for `--stdin`.
A document that could not be fetched — no access, not found, a token that has expired,
a size over the limit — is a `Failure` beside the reports, named in the summary, listed
under `failures` in JSON, and exits `2`, exactly as an unreadable file does. A run that
fetched half a folder never reads as a clean run over all of it.

**Authentication, in two steps.** The first release takes a **bearer token from the
environment** and nothing else: `RECITE_GOOGLE_TOKEN`, `RECITE_MS_TOKEN`. That is the
enterprise answer, not a shortcut. `gcloud` and `az` already know the organisation's
SSO, MFA and device policy, already run in its CI, and are already audited; recite
re-implementing that sign-in would be worse at it and would be one more thing the
security team has to review. The token is read from the environment only — never from
`recite.toml`, for the reason the CourtListener key never is: a config file can arrive
inside a repository you are merely linting.

The second step, for runs with nobody at a keyboard, is a **client credential**: for
Microsoft, an app registration with `Sites.Selected` (granted access to the named
libraries and nothing else) or `Files.Read.All`, exchanged at the tenant's token
endpoint with a client secret or certificate from the environment — a form post, no new
dependency; for Google, a service account that has simply been added to the shared
drive as a viewer, which needs a signed JWT and therefore an RS256 signer in
`recite-cli` (never in the core). Both are the adapter's business; `recite-connect`
only says what the token, once obtained, may be sent to.

**Configuration discovery.** A remote document has no directory to walk up from, so it
takes the configuration `--config` names, or the nearest `recite.toml` above the working
directory, and the help text says so. A `recite.toml` may set `[connect] microsoft_graph =
"https://graph.microsoft.us"` for a national cloud, and may not name a token or a token
endpoint. The core checks the section's shape when the file is read; which hosts it may
name is `recite-connect::choose_hosts`, applied when a link is used, and a host outside
the providers' own clouds is an error that names the setting and the environment
variable to use instead.

**Egress.** `ureq` is already built with the platform certificate verifier, so a proxy
that re-signs traffic with a corporate root works as it does for CourtListener. Whether
the agent honours `HTTPS_PROXY` without being told to is a spike item; if it does not,
`courtlistener.rs` and `cloud/` should be told to together, and the CLI test helper —
which strips the proxy variables from every run so the suite cannot go online — extends
its list with the two token variables.

## Provider specifics

### Google Drive and Google Docs

* **Scope:** `https://www.googleapis.com/auth/drive.readonly`. It is a *restricted*
  scope, which for an app published to the world means Google's verification and a
  security assessment; for an app whose OAuth client is marked **Internal** to a
  Workspace organisation it means nothing at all, and Internal is how an enterprise
  deployment is registered. `drive.file` — the unrestricted scope — grants access only
  to files the app itself created or a Picker opened, so it cannot serve a pasted link.
* **A Google Doc** (`application/vnd.google-apps.document`) is fetched with
  `files.export?mimeType=application/vnd.openxmlformats-officedocument.wordprocessingml.document`.
  Footnotes, italics and underlining come through; **suggested edits export as tracked
  changes**, which `[docx] tracked_changes` then reads as accepted or rejected, so a
  brief in Suggesting mode lints the way a Word document with revisions does. Export is
  capped at **10 MB** by Google, which is far above any brief and is reported plainly
  where it is hit. A native `.docx`, `.pdf`, `.md` or `.txt` stored in Drive is fetched
  with `files.get?alt=media`, which has no such cap; the page's 64 MiB limit and
  `[general] max_file_size` still apply, checked against the metadata's `size` first.
* **Sheets, Slides, Forms, Drawings** are refused by MIME type with a sentence, not
  exported to something that reads as a document with nothing wrong.
* **Shared drives** need `supportsAllDrives=true` on every request and
  `includeItemsFromAllDrives=true&corpora=allDrives` on listings. Forgetting either
  makes the firm's actual document store invisible, so `recite-connect` puts them on
  every request rather than leaving them to a caller.
* **Revision:** `headRevisionId` from the metadata goes into the provenance, with
  `modifiedTime` and `webViewLink`.
* **Google's authorisation code flow requires the client secret at the token endpoint
  even with PKCE** for a "Web application" client. This is why the Worker brokers the
  exchange rather than the page doing it alone, and why Google's browser-only
  alternative (Google Identity Services' token model, loaded from `accounts.google.com`)
  is not used: it would add a third-party script.
* **Refresh tokens** are issued only with `access_type=offline`, and only on the first
  consent unless `prompt=consent` is sent, so the page sends both when *Stay signed in*
  is ticked. For an Internal app they do not expire on a schedule; they die on revocation,
  six months without use, or a password change for some scopes. `POST oauth2.googleapis.com/revoke`
  invalidates one, which is what **Sign out** does through the Worker.

### Microsoft 365: OneDrive and SharePoint

* **Scopes, delegated:** `Files.Read.All` (every file the signed-in user can already
  open, including libraries shared with them) and `Sites.Read.All` for the later
  browsing of sites, plus `openid profile` for the sign-in itself, and `offline_access`
  when *Stay signed in* is ticked — which is what makes a refresh token come back.
  Microsoft rotates it on every use, and a tenant's policy sets its idle lifetime (90
  days by default). The app registration is **single-tenant**, with
  `https://<deployment>/oauth/callback` as its only redirect URI of type *Web* (the
  Worker holds a secret, so it is a confidential client). Whether admin consent is
  required is the tenant's policy, and the design has nothing to say about it except
  that the scopes are read-only and listed.
* **Sharing links** — `:w:/r/sites/...`, `-my.sharepoint.com/personal/...`, `1drv.ms` —
  are resolved by Graph: `GET /shares/{u!<base64url of the link>}/driveItem`. The
  answer carries the drive id, item id, name, size, `lastModifiedDateTime`, `webUrl`,
  `cTag`/`eTag` for the provenance, and `file.mimeType`.
* **Download** is `GET /drives/{drive}/items/{item}/content`, which redirects to the
  pre-authenticated URL discussed above. The bearer goes to Graph and not to the
  redirect target — the policy `recite-connect` tests.
* **Word does not need exporting.** A `.docx` is a `.docx`. A legacy `.doc` is not
  read, as it is not read from disk today; Graph's format conversion produces PDF, not
  WordprocessingML, and a PDF of a brief loses what the `.docx` reader exists to see.
* **Application permission for headless runs:** `Sites.Selected`, granted per site by an
  administrator, is the least privilege Graph offers for a service reading one matter's
  library, and it is what the plan recommends to a security review.
* **National clouds:** authority and Graph host are configuration — `login.microsoftonline.us`
  with `graph.microsoft.us` for GCC High — and the token policy follows the configured
  pair, so a token for one cloud can never be sent to another's host.

## What crosses the boundary

In the style of `docs/ARCHITECTURE.md`'s table, because the same discipline applies.

| It needs | It is given | Why this shape |
|---|---|---|
| the bytes of a document | `&[u8]`, as today | The reader does not know or care that they came from Drive. |
| to know a link's meaning | `recite-connect::Locator::parse(&str)` | One implementation of "which URL is which document", tested against a fixture list both hosts share. |
| to build and read requests | `recite-connect`'s machines — `Open`, `List`, `Walk` — a `Step` out, an `Answer` in | The sequences and their limits written once, driven by `fetch` and `setTimeout` in one host and `ureq` and `thread::sleep` in the other. |
| to know which API host a run uses | `recite-connect::choose_hosts(section, env…)` | The environment's override, a config's choice among the providers' own clouds, the default: policy, beside the token rule it protects. The core checks only the section's shape. |
| a token | the adapter's: a JS variable for the access token, `localStorage` for the refresh token, an environment variable on the command line | Never in the core, never in a config file, never in the Worker beyond the one exchange. |
| to know where the token may go | `recite-connect::token_may_go_to(url, provider)` | Policy, tested without a socket, the same rule in both hosts. |
| the time, for expiry and `Retry-After` | passed in: `Date.now()`, `SystemTime::now()` | As `throttle_wait` takes its `now`. |
| the client secret | a Cloudflare secret; an environment variable | Anything the page holds, a visitor holds. |
| where the document came from | `Provenance`, strings on the report | The core learns that a document has an origin, not what Google is. |

## What is never done

* The Worker never receives, relays or stores a document, a file name, a listing or a
  token beyond returning the one it just exchanged. Its logs, which `DEPLOY.md` says
  hold nothing sensitive, keep holding nothing sensitive — with one caveat below.
* No refresh token is requested unless the user leaves *Stay signed in* ticked, and none
  is kept anywhere but that browser's `localStorage`, from which **Sign out** removes it.
  The Worker sees one only in transit, on the way to the provider's token endpoint.
* No access token is written to storage, a cookie or a URL. The callback page's `code`
  is in a query string because Google's code flow puts it there; it is single-use,
  minutes-long, and bound to a verifier the page holds in memory, and the Worker's logs
  do record it (`DEPLOY.md` says so). Microsoft is asked for `response_mode=fragment`, so
  its code never reaches the Worker at all.
* No third-party script and no third-party frame. `script-src 'self' 'wasm-unsafe-eval'`
  and `frame-ancestors 'none'` do not change.
* Nothing is written back to Drive or SharePoint in the first three phases. Read-only
  scopes make that a property of the registration, not a promise in the copy.

## Testing it

* **`recite-connect`**, on the host, no network: a fixture file of links and the
  locator each must parse to, including the ones that go wrong (a Drive *folder* link
  where a file was expected; a link to a Sheet; a `sharepoint.com` link with a fragment;
  a URL with a token-shaped query parameter that must not be echoed); MIME to format
  and extension; the size check against a limit; `token_may_go_to` for both providers
  and both clouds, including the `sharepoint.com` redirect host; response parsing from
  recorded JSON, with fields missing and with paging cursors.
* **`recite-cli`**, end to end against a stand-in server on a loopback port, as
  `crates/recite-cli/tests/cli.rs` does for CourtListener: export against download by
  MIME type, the `302` to a second loopback host and that the bearer does *not* follow
  it, `401` and `403` as failures with exit `2`, `429` with `Retry-After` waited out
  once and given up on past the budget, folder listing across two pages, a token
  variable set with a `recite.toml` that tries to name another Graph host and is refused,
  and a local file and a remote one in the same run under one configuration. The test
  helper strips `RECITE_GOOGLE_TOKEN` and `RECITE_MS_TOKEN` from every run.
* **The Worker**, in `web/src/*.test.js` with the Workers globals Node already has:
  unconfigured means `404` on the token and refresh routes and `false` in the status;
  both routes refuse a body of the wrong shape or size; nothing but the access token,
  its lifetime and the refresh token reaches the caller (an `id_token` does not); an
  upstream `invalid_grant` is a `401`; `cache-control: no-store` on every answer;
  `CONNECT_REMEMBER=off` makes the status say so; and the content security policy header
  with nothing configured is *identical* to today's, asserted as a string, so the
  exception cannot widen silently.
* **The page**, in `web/test/` against the DOM stub: the state check rejects a
  mismatched nonce; the access token is dropped on `forget` and the refresh token is
  not; the refresh token is stored only when the box is ticked, is replaced when a
  rotated one arrives, is removed on sign-out and on `invalid_grant`, and is cleared at
  boot when the status withholds `remember`; a `localStorage` that throws leaves the
  sign-in working and memory-only; the provenance appears in the text and JSON exports
  and the document text still does not; the connect control is absent when the status
  says so, and the checkbox is absent when `remember` is.
* **Boundary and size:** `make check` covers the new crate on the wasm target;
  `tools/check-boundary.sh` fails if it grows an allowance; `tools/wasm-size.sh` reports
  its cost.
* **By hand, before a deploy**, added to `DEPLOY.md`'s list: open a Google Doc with
  footnotes and a suggested edit and confirm the footnote order and the tracked change
  read as they do from a downloaded copy; open a SharePoint link from a *different*
  site than the user's own; sign out and confirm the network tab shows no request
  carrying a bearer after it.

## Phases

Each phase ships on its own and is useful on its own.

| Phase | What | Why this order | Size |
|---|---|---|---|
| **0 · Spike** | Verify the five assumptions under *Open questions* with throwaway code, against a real Workspace tenant and a real Entra tenant. | Everything after depends on two provider behaviours nobody in this repository can confirm from the documentation alone. | S |
| **1 · Command line, bearer tokens** | `recite-connect`; `recite-cli`'s `cloud/`; links and folders as inputs; `RECITE_*_TOKEN`; failures and exit codes; `Provenance` in JSON. | The batch, CI-style run is the enterprise workflow with the highest value and the smallest surface — no OAuth interface, no Worker change, no CSP change. It also builds and tests the protocol crate the browser will reuse. | M |
| **2 · Browser, the picker** | Status route, token broker and refresh route, per-deployment CSP, callback page; the picker with federated search, the shared browse view, link resolution, recent, and in-picker sign-in; provenance on the summary and in exports; the About sentence; `AGENTS.md` and `DEPLOY.md` updated. | The thing a lawyer sees. Built on a protocol already tested in phase 1; the search and listing normalisation lands in `recite-connect` here. | L |
| **3 · Breadth** | Client-credential and service-account auth for headless runs; `recite --search` and `--list` on the command line over the same `Entry` shape; a report written back as a sidecar file beside the document, where the deployment opts in and the scope allows it. | Each is an extension of a route that already exists rather than a new one. | M |
| **4 · In the editor** | A Word add-in and a Google Docs add-on hosting the same WebAssembly module in the editor's own pane. | The natural end state — lawyers write in Word — but a third host with its own document access model (`Office.js` hands over flat OPC, not a `.zip`), and out of scope for "pull in and analyse". Sketched only. | L |

## Considered and not done

* **Relaying the download through the Worker.** The simplest way to avoid every CORS
  and CSP question, and it puts the document on recite's server. The whole architecture
  exists so that this does not happen; a Worker that streams briefs, even without
  storing them, is a Worker whose logs, whose provider and whose operator a firm has to
  trust with client documents. Not for a CORS problem.
* **Google Picker and the OneDrive picker.** Third-party script and frame in a page
  whose policy is that only same-origin code runs. Recorded, with the one thing they
  would buy — `drive.file` for a public deployment — so that a future public deployment
  can weigh it.
* **The page doing the token exchange alone.** Google requires the client secret for a
  web client's code exchange, so the Worker is needed for Google regardless, and one
  mechanism for both providers is better than two.
* **Memory-only sessions for everyone.** The first draft of this plan requested no
  refresh token at all, on the ground that a long-lived credential to a firm's document
  store has no safe home in a browser. That is still the more conservative position, and
  it is still available — untick the box, or set `CONNECT_REMEMBER=off` — but as the
  default it costs a sign-in per visit, and a tool a lawyer reaches for several times a
  day cannot ask for that. The trade is recorded under *Staying signed in* rather than
  hidden.
* **URL parsing in the page's JavaScript and again in Rust.** Two implementations of
  which link is which document, and of where a token may go. The lookup relay's history
  — a JavaScript check that once let a sentence through — is the argument.
* **Writing findings back as comments.** Drive's comments API cannot anchor a comment in
  a Google Doc from outside, and Graph does not expose Word's comments at all. A sidecar
  report file is honest about what the APIs can do; anchored comments are an add-in's job.
* **An `async` core.** Still not. The protocol crate returns requests as values and takes
  answers as values; whoever has a `fetch` or a `ureq` drives it.

## The interface

`docs/mockups/cloud-sources.html` is a set of static screens drawn in the application's
own stylesheet vocabulary — its tokens, type and components — so that what is proposed
looks like what exists. It opens from the repository with no build and no network, and
the states under each frame switch. The screens:

1. **Intake.** The dropzone and the two existing alternatives, joined by one button,
   *Open from Drive, OneDrive or SharePoint*, carrying the three source marks and `⌘K`.
   On a deployment with no client configured the button is not there.
2. **The picker: search.** The command-palette shape — field on top, source chips with
   counts, the tree on the left, one merged list — in five states: merged results; one
   source still answering, with skeleton rows; one source failed, named, with the others'
   results kept and a retry; nothing found; a link pasted and resolved into one card.
3. **The picker: browse.** The same frame in a Google shared drive, a OneDrive folder
   and a SharePoint library. What changes between them is the mark and the words in the
   crumb; what does not is everything else.
4. **Connecting a source.** A configured but unconnected source shown hollow in the chips
   and the tree, and the sign-in sheet — scopes, *Stay signed in*, one button — opening
   in the picker's own body.
5. **Fetching, and the report.** The three-step progress card where the report is about
   to appear, then the results screen with its source line — mark, path, revision,
   fetched when, *Refresh* — and the notice when a newer revision has been saved.
6. **Refusals.** No access, not a document, over the limit, and a saved sign-in that has
   expired while the other sources carry on.
7. **Settings › Connected sources.** Three rows, one per source, each saying whether this
   device stays signed in; the Microsoft rows say they share one sign-in; the help
   sentence differs between Google (revoked) and Microsoft (expires).
8. **On a phone.** The picker as the whole screen, the tree folded into a *Browse* chip.

Every screen is drawn in both colour schemes from the same tokens. The three source
marks — one hue each, one shape, a letter inside — are the only branding, and the only
thing that tells one source's row from another's.

## Open questions, for the spike

1. Does the pre-authenticated download URL Graph redirects to serve `Access-Control-Allow-Origin`
   for a cross-origin `fetch` from the page's origin? (If not: Microsoft is command-line
   only in the browser phase, and the add-in becomes the browser answer.)
2. With `cross-origin-opener-policy: same-origin` on the main page, does the callback
   popup's `BroadcastChannel` message arrive and does its `window.close()` succeed in
   current Chrome, Firefox, Safari and Edge?
3. Does a Google Doc's `.docx` export preserve footnote *reference order*, italics
   applied through named styles, and suggestions as `w:ins`/`w:del`, as read by
   `crates/recite-core/src/source/docx.rs`? Lint the export and a manual *Download as
   Word* side by side; the findings must match.
4. Does `ureq 3`'s default agent honour `HTTPS_PROXY`, or must it be told?
5. What does a Workspace administrator see when a user consents to an Internal app with
   `drive.readonly`, and what does an Entra administrator see for `Files.Read.All` —
   write both down, because a security review will ask.

## Documentation this touches

* `web/AGENTS.md` §2 — the "do not add an origin" rule gets its second written exception,
  stated as exactly as the first: which hosts, under which configuration, carrying what.
* `web/DEPLOY.md` — the new secrets and vars (`GOOGLE_OAUTH_CLIENT_ID`/`_SECRET`,
  `MS_OAUTH_CLIENT_ID`/`_SECRET`, `MS_TENANT`, `MS_DOWNLOAD_HOSTS`, `CONNECT_REMEMBER`),
  the redirect URI to register, the status check, the manual verification steps, and
  the sentence in *It is public, and that is the intent* that says why the public site
  has none of this bound.
* `docs/mockups/cloud-sources.html` — the screens, kept current with the panel as built.
* `docs/ARCHITECTURE.md` — `recite-connect` in the crate table and the boundary table;
  `Provenance` in *What crosses the boundary*.
* `README.md` — a *Reading from Google Drive and Microsoft 365* section under Usage,
  the environment variables beside `COURT_LISTENER_API_KEY`, and the rule that no
  credential is ever read from `recite.toml`.
* `AGENTS.md` — the crate list, and `recite-connect` named as a browser crate under the
  one rule.
* `tools/check-boundary.sh`, `Makefile`, `.github/workflows/ci.yml` — the new crate in the
  wasm clippy step, the boundary list and the size report.
