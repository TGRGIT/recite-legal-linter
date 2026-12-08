# Deploying recite-web

Operational runbook for the site on a Cloudflare account of your own; `<hostname>` below
is yours. (The project's own deployment is recite.cooney.be.) The Worker serves a static
application and nothing else; there is no database, no secret, and no origin behind it.

> Routine redeploy, everything already set up:
> ```bash
> make wasm && cd web && npx wrangler deploy
> ```

## Prerequisites

* **Rust** with the wasm target — `rustup target add wasm32-unknown-unknown`
* **wasm-pack** — `cargo install wasm-pack`
* **Node**, and this repository's `npm install` (it pins Wrangler v4; a globally
  installed Wrangler 3.2x will reject `[assets]` with `run_worker_first`)
* **Cloudflare auth** as the account that will own the Worker, and the zone if you give
  it a hostname of your own:
  ```bash
  npx wrangler login          # interactive
  npx wrangler whoami         # names that account
  ```
  For CI instead: `CLOUDFLARE_API_TOKEN` with *Workers Scripts: Edit*, *Workers Routes:
  Edit* and *Zone: Read* on that zone, plus `CLOUDFLARE_ACCOUNT_ID`.

## First deploy

```bash
make wasm                     # compiles both modules into web/public/pkg/ — required, they are not committed
make size                     # and what they weigh, against their budgets
cd web && npx wrangler deploy
```

`wrangler deploy` refuses when the modules are not there: `wrangler.toml` runs
`tools/built.mjs` first, which asks for both modules and the hashed binary each one
names. Without it the deploy succeeds and the site is dead, because the page loads and
the linter behind it answers 404; the page then says the linter could not be loaded. The
check does not build, and it does not know whether a build is stale: after a `git pull`,
`make wasm` again. Run wrangler from `web/`. `wrangler dev` runs the same check and only
reports it, since a dev server whose build command fails stops answering.

That is the whole first-time setup, and it deploys a working site. Citation
verification is the one thing it leaves off — see **The CourtListener key** below, which
is optional and stays off until you set it.

`wrangler.toml` ships with no route, so a first deploy answers at
`recite-web.<subdomain>.workers.dev`. To serve the site at a hostname of your own,
uncomment `routes` with it

```toml
routes = [{ pattern = "<hostname>", custom_domain = true }]
```

and the deploy creates the Custom Domain itself: the proxied DNS record on your zone, the
route, and the certificate binding. Expect that deploy to sit for a minute or two while
the hostname is validated; later deploys are seconds. Then set `workers_dev = false`, so
the application has one canonical address.

A **single-level** subdomain is the cheap choice — a zone's free Universal SSL
certificate covers `example.com` and `*.example.com`, and nothing deeper;
`recite.web.example.com` would need Advanced Certificate Manager.

### The CourtListener key

Optional. Without it the site works exactly as it does today and the page offers no
verification control at all — `/api/lookup/status` answers `{"available": false}` and
nothing is rendered. Setting it turns the feature on with no code change and no redeploy:

```bash
npx wrangler secret put COURT_LISTENER_API_KEY     # paste the token, nothing else
```

Get a token from <https://www.courtlistener.com/profile/api/>. Secrets are write-only
once set: readable by the Worker at runtime, never by `wrangler`, never by the page. It
must not go into the repository, `wrangler.toml`, or `Cargo.lock`.

* **Rotate** by running the same command again.
* **Turn the feature off** with `npx wrangler secret delete COURT_LISTENER_API_KEY`,
  which takes the control off the page with no deploy.
* **Locally**, `wrangler dev` reads `.dev.vars` (gitignored):
  `COURT_LISTENER_API_KEY=…`. Leave it out to develop against the unconfigured path,
  which is what a fork gets.

The key is shared by everyone who uses the site, so the relay protects it: the
`[[ratelimits]]` binding caps requests per address, each request carries at most 60
citations, successful answers are cached for a day so a repeated document costs
nothing, and a throttle from CourtListener is passed back rather than retried. See
`src/lookup.js`.

A day rather than longer because a 200 body is a mixture. A found case is an immutable
fact, but a per-citation `404` means only that CourtListener has not ingested that
opinion yet, and the relay does not read the payload, so it cannot keep one and expire
the other. The perishable half sets the term.

### Google Drive and Microsoft 365

Optional, and off by default behind one flag per provider: `CONNECT_GOOGLE` and
`CONNECT_MICROSOFT`, each live only when set to `"on"` **and** that provider's client is
bound. A provider that is off gets no *Open from…* button and no Settings row, its
connect routes answer 404, and the content security policy does not name its hosts; with
both off the page is byte-for-byte what it is today. Switching one off again is a
variable change, and needs no secret deleted. Turning one on is a registration at the
provider and a few settings here.

**Google.** In a Google Cloud project owned by the organisation, an OAuth client of type
*Web application*, marked **Internal** on the consent screen (which is what lets the
restricted `drive.readonly` scope be used with no verification), with
`https://<hostname>/oauth/callback` as its only redirect URI. Then:

```bash
# wrangler.toml [vars]: CONNECT_GOOGLE = "on", GOOGLE_OAUTH_CLIENT_ID = "…apps.googleusercontent.com"
npx wrangler secret put GOOGLE_OAUTH_CLIENT_SECRET
```

**Microsoft.** In the tenant's Entra ID, an app registration that is **single-tenant**,
with a *Web* platform redirect URI of `https://<hostname>/oauth/callback`, delegated
permissions `Files.Read.All`, `Sites.Read.All`, `openid`, `profile`, `email` and
`offline_access` (granted by an administrator if the tenant requires it), and a client
secret. Then:

```bash
# wrangler.toml [vars]: CONNECT_MICROSOFT = "on", MS_OAUTH_CLIENT_ID, MS_TENANT = "contoso.onmicrosoft.com",
#   MS_DOWNLOAD_HOSTS = "https://contoso.sharepoint.com https://contoso-my.sharepoint.com"
npx wrangler secret put MS_OAUTH_CLIENT_SECRET
```

`MS_DOWNLOAD_HOSTS` matters: Graph hands the page a pre-authenticated download URL on the
tenant's own `sharepoint.com` hosts, and the page may only fetch from hosts the policy
names. `MS_AUTHORITY` and `MS_GRAPH` move both to a national cloud
(`login.microsoftonline.us`, `graph.microsoft.us`). `CONNECT_REMEMBER = "off"` withholds
*Stay signed in on this device* from every reader and makes the page clear any saved
sign-in it finds at boot — for an organisation that will not have credentials in browser
storage.

The broker has its own `[[ratelimits]]` binding, `CONNECT_RATE` (sixty requests a minute
per address), apart from the relay's `LOOKUP_RATE`, so that an office behind one address
checking citations cannot lock its own readers out of signing in.

What the deployment then holds: two client secrets, write-only, and nothing else. No
token is stored on the Worker; a refresh token, where a reader chose to keep one, is in
that reader's browser and can be revoked by them (*Sign out*), by the provider, or by an
administrator.

Verifying it: `curl -s https://<hostname>/api/connect/status` names the configured
providers (ids only, never a secret) and the policy header on `/` gains exactly the hosts
above under `connect-src`. Then open the page, press **Open from…**, connect a source,
and open a document from each of Google Drive, OneDrive and SharePoint: the summary
gains a source line, and the network tab shows the document arriving from the provider's
host and nothing but the token exchange reaching this Worker. Sign out, and confirm no
request after it carries a bearer.

### It is public, and that is the intent

There is no access gate in front of the site, and none is needed. A gate such as
Cloudflare Access exists to protect what is behind an origin; this origin holds nothing.
The document is read by a
WebAssembly module inside the visitor's tab, and no route will accept one: the routes
that take a body accept `volume reporter page` lines (`POST /api/lookup`) or an OAuth
code or refresh token (`POST /api/connect/…`) and reject everything else, so a document
cannot be pushed through either in any shape a document's text takes. Every other path
answers **405** to anything but `GET` or `HEAD`. The public site binds no OAuth client, so
there the connect routes do not exist at all.

That last check is a shape filter, not a proof — some real reporter abbreviations are
themselves short English phrases, so it cannot be one. `AGENTS.md` §2 states exactly what
it does and does not guarantee; the thing to carry away here is that the page as shipped
sends nothing but citation triples, and the endpoint refuses prose.


## Verifying a deploy

```bash
curl -sI https://<hostname>/ | grep -iE 'content-security-policy|cache-control'
curl -s  -o /dev/null -w '%{http_code}\n' -X POST https://<hostname>/    # 405
```

The security headers must be present on every response, including 404s — they come from
`src/index.js`, which runs first for every request. Then open the page and click **Lint a
sample brief**: 36 findings across 23 rules, in about 20 ms. The About dialog names the
`recite` revision the page was built from.

Then drop a PDF on it, because the PDF reader is a second module fetched on demand and a
deploy that missed it fails only there:

```bash
curl -s -o /dev/null -w '%{http_code}\n' https://<hostname>/pkg/pdf/recite_pdf.js  # 200
```

The reader is not exercised by the sample brief, which is a `.docx`. It also answers the
other question a PDF raises: the walkthrough is unavailable for one, because there is no
file to write a correction back into, and the button should be visibly inert and say why
when it is pressed.

With a key bound, one more pass — under one of the American manuals, because the control
is absent under the McGill Guide, which states no lookup rule and whose tables carry no
American reporter. With the sample brief open, no **Check** button stands over the
findings yet: open Settings, and under **Checking against CourtListener** the switch is
off. Turn it on, and a dialog says what a check sends and asks to allow it; Cancel
leaves the switch off and the page as it was. Allow, and **Check N citations** appears
over the findings. Press it, approve the lines, and the results panel
should open by itself with a row for every citation — a case name, a date,
and the citation as the manual in force writes it. Close it and press the button again,
now reading **Checked N of N**: the panel comes back and the network tab shows no request
to `/api/lookup`. That is the check worth making by hand, because a button that sends
something when the reader expects it only to show them something is the failure this
feature cannot afford.

## Caching, and why no purge is needed

`web/build.sh` stamps each WebAssembly binary's own hash into its filename, and the Worker
serves anything hashed as `public, max-age=31536000, immutable`. Every other asset — the
HTML shell, the stylesheet, the modules — is `max-age=0, must-revalidate`, so it
revalidates on each load and a deploy takes effect immediately. There is no cache to
purge after a release, and no way to be left holding a shell that points at a build that
no longer exists.

## Rolling back

```bash
npx wrangler deployments list
npx wrangler rollback [<version-id>]
```

Assets travel with the Worker version, so a rollback restores the page and its WebAssembly
together.

## Watching it

Workers Logs are on (`[observability]` in `wrangler.toml`) — Cloudflare dashboard, Workers
& Pages → `recite-web` → Observability. Live tail:

```bash
npx wrangler tail recite-web
```

The Worker never sees a document, and there is little in those logs. The one exception is
where Google sign-in is switched on: Google returns its authorisation code in the query
string of `/oauth/callback`, so the logs record that URL. The code is single-use, lives
for minutes, and can be exchanged only with the verifier the page holds in memory and the
client secret, neither of which is ever logged. Microsoft's code comes back in the URL
fragment, which a browser never sends, so it never reaches the Worker.

## Two modules

The page loads `public/pkg/recite.js` at boot and `public/pkg/pdf/recite_pdf.js` only when
somebody drops a PDF on it. The reader is about 570 KB compressed — most of what the
linter itself weighs — and the majority of visitors never fetch it. Both are hashed and
both are served `immutable`; nothing about the deploy treats them differently.

## Cost note

`run_worker_first = true` means every asset request is a Worker invocation, roughly ten per
page view. On the free tier's 100,000 requests a day that is around 10,000 visits — far
past anything this needs. Turning it off would halve the invocations and lose the headers,
which is the wrong trade for this application.
