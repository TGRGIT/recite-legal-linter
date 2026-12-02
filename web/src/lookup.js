/**
 * The CourtListener relay.
 *
 * A static page cannot hold an API key — anything shipped to the browser is public — so
 * the key lives here, as a Cloudflare secret, and the page asks this Worker instead of
 * asking CourtListener. That is the whole reason this endpoint exists. It is not a
 * lint endpoint and it is not a general proxy: it accepts citation triples, adds a
 * credential, and hands the answer back untouched.
 *
 * # What may cross
 *
 * Only `volume reporter page`, one per line and separated by a blank line — the output of
 * recite's `render_batch`. Every non-empty line is matched against {@link TRIPLE} and its
 * reporter against {@link isReporter}, and anything else is a 400 before anything is sent
 * anywhere.
 *
 * That check narrows "your document is not sent" from a promise the page makes to
 * something the deployment tests: no shape a document's text takes — a sentence, a
 * heading, a case name, a party list — survives it. It is a *shape* filter and not a
 * proof, because some real reporter abbreviations are themselves English phrases; see
 * {@link isReporter} for exactly what that leaves open and what closing it would cost.
 *
 * # What it does not do
 *
 * It does not read the response. Every verdict, every parallel reporter, every decision
 * about what a status code means is made in Rust, by the same code the command-line
 * tool runs, and the body goes back to the page verbatim for the WebAssembly module to
 * parse. A relay that understood the payload would be a second implementation of the
 * thing that is already tested.
 *
 * That constraint is also why the cache below is keyed by the whole request rather than
 * by citation. Caching each citation separately would save more quota, but the answers
 * carry `start_index` offsets into the text that was sent, so serving a mixture of
 * fresh and remembered answers would mean rewriting those offsets here — which is
 * exactly the reading-the-payload this must not do. Keying by the batch keeps the
 * cached body byte-for-byte the one CourtListener sent. It still pays: `lookup_plan`
 * sorts and de-duplicates, so re-checking a document after an edit that did not change
 * its citations produces the identical request.
 */

/**
 * One citation, as `render_batch` writes it: a volume, a reporter, a first page.
 *
 * The outer shape only. {@link isReporter} does the work, because a single character
 * class cannot tell a reporter from a sentence — it once allowed sixty characters of
 * anything, spaces included, and `1 our client admits liability for the March incident 2`
 * went through it and was relayed verbatim with this site's key attached.
 */
const TRIPLE = /^(\d{1,5}) (.{1,64}) (\d{1,6})$/;

/**
 * Whether `reporter` is shaped like a reporter abbreviation rather than like prose.
 *
 * Measured against recite's own tables — Appendix 1, the McGill list and the Free Law
 * Project's reporters-db, 1,104 abbreviations between them. Every one of them passes
 * what follows, including the awkward ones: `Ct. Int'l Trade`, `Pa. D. & C.5th`,
 * `Cong. Index(CCH)`, `Abb. Pr. (n.s.)`, `La.App. 1 Cir.`, `Dane, Abr.` and
 * `Personal and Comm. Liab. Life Health & Accid. Ins. Cas. 2d (CCH)` — the last two of
 * which the old pattern wrongly refused.
 *
 * Five constraints, each a measured property of that set rather than a guess:
 *
 * 1. At most twelve tokens and sixty-four characters, and no token over eighteen —
 *    `Tex.Bankr.Ct.Rep.` is the longest. All three are the real maximum.
 * 2. Every token is a numeral, `of`/`the`/`and`/`&`, or a name.
 * 3. A lowercase token is one of those three words or an initialism like `n.s.` — which
 *    is what stops a sentence, because those four are the only lowercase words in the
 *    whole of the tables and prose is mostly lowercase words that are not abbreviated.
 * 4. A token that is not abbreviated — carries no `.` — must be capitalised.
 * 5. At most five such bare words, which is what `Fed. Tax Coordinator Second Series
 *    (RIA)` needs and no reporter needs more of.
 *
 * **What this is and is not.** It is a shape filter, and it cannot be more than that,
 * because some real reporters *are* prose: `Committee of the Privy Council` and
 * `Carpenter's Report of Burr's Trial` are both in the tables. So a modified client can
 * still push perhaps five Title-Case words per line through this endpoint, and a claim
 * that the relay makes "your document is not sent" an enforced property would be false.
 * What is true is narrower and still worth having: the shipped page only ever sends
 * `render_batch` output, and no shape a document's text actually takes — sentences,
 * headings, a case name, a party list — survives this. Making it exact would mean
 * shipping recite's reporter tables into the Worker and matching against them, which
 * buys certainty at the price of a copy of that table here going stale against the one
 * in the linter, and citing a reporter recite has just learned about would start failing
 * with a 400 that nothing in this repository tests for.
 */
export function isReporter(reporter) {
  if (reporter.length > MAX_REPORTER) return false;
  // Parentheses group a publisher or a series — `(CCH)`, `(2d)`, `(Envtl. Law Inst.)` —
  // and are not part of any token. `Cong. Index(CCH)` has no space before its own.
  const tokens = reporter.replace(/[()]/g, ' ').split(/\s+/).filter(Boolean);
  if (tokens.length === 0 || tokens.length > MAX_TOKENS) return false;

  let bare = 0;
  for (const token of tokens) {
    // `Dane, Abr.` and `Cranch, Pat. Dec.` carry a comma inside the abbreviation.
    const word = token.replace(/,$/, '');
    if (word.length > MAX_TOKEN) return false;
    if (NUMERAL.test(word) || JOINER.test(word)) continue;
    if (!NAME.test(word)) return false;
    if (/^[a-z]/.test(word)) {
      if (!INITIALISM.test(word)) return false;
    } else if (!word.includes('.')) {
      bare += 1;
    }
  }
  return bare <= MAX_BARE_WORDS;
}

/** `2d`, `3d`, `4th`, and the bare `1` of `La.App. 1 Cir.`. */
const NUMERAL = /^\d{1,4}(?:st|nd|rd|d|th)?$/;

/** Every lowercase word in the tables, and the ampersand of `Pa. D. & C.5th`. */
const JOINER = /^(?:of|the|and|&)$/;

/** `n.s.`, the one lowercase abbreviation in the tables — new series, as in `Abb. Pr.` */
const INITIALISM = /^(?:[a-z]\.){1,4}$/;

/**
 * A name or an abbreviation: letters and digits, joined by the punctuation reporters
 * use — `U.S.`, `N.Y.S.2d`, `App'x`, `Trade-Mark`, `N.–M.`, `P&F`, `Orphans’`.
 */
const NAME = /^[A-Za-z][A-Za-z0-9]*(?:[.'’&\u2013-]+[A-Za-z0-9]+)*['’.]?$/;

/** The longest reporter in the tables is 64 characters; the most tokens, twelve. */
const MAX_REPORTER = 64;
const MAX_TOKENS = 12;

/** `Tex.Bankr.Ct.Rep.` and `Ops.Cal.Atty.Gen.`, at seventeen, are the longest tokens. */
const MAX_TOKEN = 18;

/** `Fed. Tax Coordinator Second Series (RIA)` — no reporter spells out more. */
const MAX_BARE_WORDS = 5;

/**
 * Citations per request.
 *
 * CourtListener allows 250, and throttles to 60 *valid* citations a minute. Sixty is
 * the number that matters: at this cap a single request cannot on its own exceed the
 * per-minute budget, whoever sends it.
 *
 * The linter splits its batches at the same number — `RELAY_CITATIONS_PER_REQUEST` in
 * crates/recite-wasm/src/lookup.rs — and they have to agree, because if the plan were
 * allowed to be larger it would build requests this would then refuse. A test holds
 * the two together.
 */
export const MAX_CITATIONS = 60;

/** A request body larger than this is not a citation list. 60 × ~40 bytes, with room. */
const MAX_BODY_BYTES = 8_192;

const UPSTREAM = 'https://www.courtlistener.com/api/rest/v4/citation-lookup/';

/**
 * How long an answer is worth keeping.
 *
 * A found case is an immutable fact — `410 U.S. 113` was Roe last year and will be next
 * year — but a 200 body is a mixture: the per-citation items inside it carry their own
 * statuses, and a `404` means only that CourtListener has not ingested that opinion
 * *yet*. Telling the two apart would mean reading the payload, which is the one thing
 * this relay does not do, so the perishable half sets the term for the whole body. A day
 * still spares the repeat lookups that actually happen — the same brief re-checked after
 * an edit — while a citation that was missing this morning can be found this evening.
 */
const CACHE_SECONDS = 60 * 60 * 24;

const json = (body, status, extra) =>
  new Response(JSON.stringify(body), {
    status,
    headers: { 'content-type': 'application/json; charset=utf-8', 'cache-control': 'no-store', ...extra },
  });

/**
 * Whether the feature exists at all.
 *
 * No secret bound, no feature: the page asks this on load and, told `false`, offers no
 * verification control at all. A fork, a preview deploy or a local `wrangler dev` with
 * no secret behaves exactly as the site did before any of this was written, with no
 * configuration to set and no code path to disable.
 */
export const available = (env) => typeof env.COURT_LISTENER_API_KEY === 'string'
  && env.COURT_LISTENER_API_KEY.length > 0;

export function status(env) {
  return json({ available: available(env) }, 200);
}

export async function lookup(request, env, ctx) {
  if (!available(env)) {
    // 404, not 403: an endpoint that is not configured does not exist.
    return json({ error: 'Citation lookup is not configured on this deployment.' }, 404);
  }

  const body = await readBody(request);
  if (body.error) return json({ error: body.error }, 400);

  const lines = body.text.split('\n').map((l) => l.trim()).filter(Boolean);
  if (lines.length === 0) return json({ error: 'No citations were sent.' }, 400);
  if (lines.length > MAX_CITATIONS) {
    return json(
      { error: `${lines.length} citations in one request; the limit is ${MAX_CITATIONS}.` },
      400,
    );
  }
  const bad = lines.find((l) => {
    const parts = TRIPLE.exec(l);
    return parts === null || !isReporter(parts[2]);
  });
  if (bad !== undefined) {
    // Quote it back: the page builds these, so a rejection here is a bug worth seeing.
    return json({ error: `Not a citation: ${JSON.stringify(bad.slice(0, 80))}` }, 400);
  }

  // Rejoined with a BLANK line, which is what `render_batch` writes and what the page
  // sent. CourtListener runs eyecite over this text, and eyecite reads two citations to
  // the same reporter on adjacent lines as one, dropping the second; the answers also
  // carry `start_index` offsets into the text, so rejoining it any other way would move
  // the citations out from under them.
  const text = lines.join('\n\n');
  const key = await cacheKey(request, text);
  const cache = caches.default;
  const hit = await cache.match(key);
  if (hit) return withRelayHeaders(hit);

  const limited = await overRate(request, env);
  if (limited) return limited;

  let upstream;
  try {
    upstream = await fetch(UPSTREAM, {
      method: 'POST',
      headers: {
        // The only thing this Worker adds.
        authorization: `Token ${env.COURT_LISTENER_API_KEY}`,
        'content-type': 'application/x-www-form-urlencoded',
        accept: 'application/json',
      },
      body: new URLSearchParams({ text }),
      // Never carry the token to somewhere else's server. This is the rule recite's
      // own client applies on the command line (`RedirectAuthHeaders::Never`).
      redirect: 'manual',
    });
  } catch {
    return json({ error: 'CourtListener could not be reached.' }, 502);
  }

  if (upstream.status >= 300 && upstream.status < 400) {
    return json({ error: 'CourtListener redirected the request; not following it.' }, 502);
  }

  const payload = await upstream.text();
  const answer = new Response(payload, {
    status: upstream.status,
    headers: {
      'content-type': 'application/json; charset=utf-8',
      // A throttled answer says when to come back. recite reads `Retry-After`, a
      // `wait_until` timestamp and the prose of a `detail` message, so pass the header
      // along rather than inventing a number.
      ...(upstream.headers.has('retry-after')
        ? { 'retry-after': upstream.headers.get('retry-after') }
        : {}),
    },
  });

  // Only a good answer is worth remembering. A 429 or a 500 cached for a day would
  // outlive the condition that caused it by a long way.
  if (upstream.status === 200) {
    const keep = answer.clone();
    keep.headers.set('cache-control', `public, max-age=${CACHE_SECONDS}`);
    ctx.waitUntil(cache.put(key, keep));
  }
  return withRelayHeaders(answer);
}

async function readBody(request) {
  const declared = Number(request.headers.get('content-length') ?? '0');
  if (declared > MAX_BODY_BYTES) return { error: 'Request too large.' };
  let parsed;
  try {
    const raw = await request.text();
    if (raw.length > MAX_BODY_BYTES) return { error: 'Request too large.' };
    parsed = JSON.parse(raw);
  } catch {
    return { error: 'Expected a JSON body.' };
  }
  if (typeof parsed?.text !== 'string') return { error: 'Expected {"text": "..."}.' };
  return { text: parsed.text };
}

/**
 * A same-origin URL standing in for the citation list.
 *
 * The cache is keyed by URL, so the citations are hashed into the path. `/__lookup/` is
 * a path the Worker owns and never serves, so this cannot collide with an asset.
 *
 * **The exact text that was sent, in the order it was sent** — never the lines sorted.
 * CourtListener indexes its answers by `start_index` into the text it was given, so a
 * body cached under a sorted key and served to a caller who asked in another order
 * would attribute every verdict to the wrong citation, and `apply_verdicts` would then
 * report another case's year, court and name as findings against correct citations.
 *
 * Nothing is lost by keying on the order: `lookup_plan` sorts and de-duplicates before
 * it builds a request, so every batch the page sends is already in one canonical order
 * and re-checking an unchanged document still hits.
 */
async function cacheKey(request, text) {
  const digest = await crypto.subtle.digest('SHA-256', new TextEncoder().encode(text));
  const hex = [...new Uint8Array(digest)].map((b) => b.toString(16).padStart(2, '0')).join('');
  return new Request(new URL(`/__lookup/${hex}`, request.url).toString(), { method: 'GET' });
}

/**
 * Per-address request limiting, if the deployment has the binding.
 *
 * This guards the shared key against one visitor spending everyone's quota; it is not
 * an attempt to mirror CourtListener's own counter. Their throttle is the authority,
 * and when it fires its 429 is passed through with whatever wait it named rather than
 * retried — a relay that retried a throttle automatically would be the opposite of a
 * good citizen.
 */
async function overRate(request, env) {
  if (!env.LOOKUP_RATE) return null;
  const ip = request.headers.get('cf-connecting-ip') ?? 'unknown';
  const { success } = await env.LOOKUP_RATE.limit({ key: ip });
  if (success) return null;
  return json({ error: 'Too many lookups from this address. Try again shortly.' }, 429, {
    'retry-after': '60',
  });
}

/**
 * No `x-lookup-cache: hit|miss`.
 *
 * It was there for diagnosis, and it answered a question no visitor should be able to
 * ask: the cache is shared, so anyone who guesses a citation list can learn from the
 * header alone whether somebody else has already looked it up — unauthenticated,
 * unmetered, and about other people's reading. Which citations someone is checking is
 * closer to sensitive than the citations are.
 */
function withRelayHeaders(response) {
  const out = new Response(response.body, response);
  out.headers.set('cache-control', 'no-store');
  return out;
}
