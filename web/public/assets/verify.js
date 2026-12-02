/**
 * Checking citations against CourtListener — the one thing this page sends anywhere.
 *
 * Everything about that lives here, so that "the feature is not present" is a single
 * condition rather than a flag threaded through the interface. Where {@link probe}
 * answers false, no caller has anything to show and nothing below ever runs.
 *
 * # What is sent
 *
 * `volume reporter page`, one citation per line, and nothing else. The text comes from
 * the linter — `lookup_plan` in the WebAssembly module, which is recite's own
 * `render_batch` — so what {@link plan} returns for the confirmation dialog is not a
 * description of the request, it is the request. The document is not sent, no sentence
 * of it is sent, and the relay rejects anything that is not a citation triple, so that
 * is enforced at the far end too rather than promised here.
 *
 * # What comes back
 *
 * Nothing here reads it. The relay hands CourtListener's answer over verbatim, this
 * keeps the bytes, and the linter parses them on the next lint — so what a status code
 * means, which parallel reporters ALWD would accept, which are database identifiers to
 * drop, and whether a missing case is worth a finding are all decided by the same Rust
 * the command-line tool runs. The answers become part of the report rather than a layer
 * over it, which is what puts a citation CourtListener has never heard of into the
 * walkthrough: the rules cannot know that, so without this it would have no finding and
 * the walkthrough would never stop at it.
 *
 * # Being a good citizen
 *
 * Requests go one at a time, never in parallel: CourtListener throttles to sixty valid
 * citations a minute and a fan-out would spend that in a second. A throttled answer
 * stops the run rather than starting a retry loop, and says how long to wait. A failure
 * of any kind leaves the page exactly as it was — verification is an extra, and an
 * extra that breaks the report it decorates is worse than no extra.
 */

import { el } from './dom.js';
import { applies } from './settings.js';

/** Where the relay lives. Same origin: `connect-src 'self'` permits this and no more. */
const STATUS = '/api/lookup/status';
const LOOKUP = '/api/lookup';

/**
 * Whether the manual in force has any use for a database lookup.
 *
 * Asked of the catalog rather than of a list of schema ids, because the answer is
 * already written down there and a list here would go stale silently. The five rules a
 * verdict produces — `lookup-not-found` and the rest — are stated by the American
 * manuals and not by the McGill Guide, and a rule a manual does not state cannot fire
 * whatever severity anybody sets. So under McGill a lookup produces no findings at all.
 *
 * It produces no citation form either, and for the same underlying reason: McGill is a
 * different citation *system*, so the tables compiled for it are the Canadian ones, and
 * no reporter CourtListener names for an American opinion resolves in them. What a run
 * would buy under McGill is nothing, at the cost of the minute's quota and of sending
 * citations that did not need to go.
 *
 * So the control is absent there — absent rather than disabled, the same rule the key
 * itself is gated by, because a button somebody cannot press is still a claim that the
 * page talks to something. If recite ever states a lookup rule under the McGill Guide,
 * this starts answering true on its own and nothing here has to change.
 */
export function lookupApplies(catalog, schema) {
  return (catalog?.rules ?? []).some((rule) => rule.source === 'courtlistener' && applies(rule, schema));
}

/**
 * Whether the page has anything to offer: the control, or nothing.
 *
 * `null` means no control at all. Otherwise how many citations a run would ask about
 * and how many already have an answer, which is what the button's label is made of.
 *
 * Four answers have to be yes, and the order is deliberate: the deployment has the
 * feature (`present`), the writer has allowed it in Settings (`allowed`), the manual in
 * force has a use for it, and the document holds a citation a database could resolve.
 * `allowed` is the one this page adds to what the deployment and the manual decide, and
 * it is asked before the others so that a document is never read for the purpose of
 * offering something the writer has not said yes to.
 */
export function offering(report, catalog, { present, allowed }) {
  if (!present || !allowed) return null;
  if (!report || !lookupApplies(catalog, report.schema)) return null;
  const count = lookupable(report).length;
  // Nothing a database could resolve: short forms, statutes, a brief citing only
  // public-domain citations. Offering to check nothing would be noise.
  if (count === 0) return null;
  return { count, checked: checkedIn(report) };
}

/**
 * The writer's standing answer to "may this page check citations against CourtListener?"
 *
 * Kept under one key in this browser's storage, and read as a yes only when it says
 * exactly that: an absent key, a blocked store and a value from some other version of
 * this page all read as no. The safe direction is the default one, and nothing but the
 * switch in Settings writes a yes.
 */
export const ALLOW_KEY = 'recite.lookup';

export function isAllowed(storage) {
  return storage.get(ALLOW_KEY) === 'allowed';
}

/** True when the store kept the yes; a browser that will not keep site data answers false. */
export function setAllowed(storage, on) {
  if (!on) { storage.remove(ALLOW_KEY); return true; }
  return storage.set(ALLOW_KEY, 'allowed');
}

/** How recite spells a citation key, so a verdict can be found again by name. */
export const keyOf = (c) => `${c.volume} ${c.reporter} ${c.page}`;

/** Does the citation carry the volume, reporter and page a database is asked about? */
export const hasTriple = (c) => c?.volume != null && c?.page != null && Boolean(c?.reporter);

/** The citations in a report that a database could resolve at all. */
export function lookupable(report) {
  const seen = new Set();
  const out = [];
  for (const c of report?.citations ?? []) {
    if (!hasTriple(c)) continue;
    const key = keyOf(c);
    if (seen.has(key)) continue;
    seen.add(key);
    out.push({ volume: c.volume, reporter: c.reporter, page: c.page });
  }
  return out;
}

export function createVerifier({ call }) {
  /** `null` until asked, then true or false for the life of the page. */
  let present = null;

  /**
   * Whether this deployment has the feature at all.
   *
   * A deployment with no API key configured answers `{ available: false }`, and the
   * page then offers no control — absent rather than disabled, because a button
   * somebody cannot press is still a claim that the page talks to something. A network
   * failure answers false for the same reason: if the question cannot be asked, the
   * honest interface is the one without the feature in it.
   */
  async function probe() {
    if (present !== null) return present;
    try {
      const res = await fetch(STATUS, { headers: { accept: 'application/json' } });
      present = res.ok && (await res.json())?.available === true;
    } catch {
      present = false;
    }
    return present;
  }

  /**
   * What a run would send: the literal text, split into requests the API will take.
   *
   * Shown to the writer before anything leaves, which is the most convincing form of
   * "this is optional" available and costs one `<pre>`.
   */
  async function plan(report) {
    const keys = lookupable(report);
    if (keys.length === 0) return { requests: [], citations: 0 };
    return call('lookupPlan', { keys });
  }

  /**
   * Send it. `onProgress({ done, total })` after each request.
   *
   * Resolves to `{ exchanges, failed, retryAfter }` and never rejects: a lookup that
   * fails should leave a working report rather than an error page, and the exchanges
   * that did come back are worth keeping even when a later one did not.
   */
  async function run(plan, onProgress) {
    const exchanges = [];
    let failed = null;
    let retryAfter = null;

    for (const [index, request] of (plan.requests ?? []).entries()) {
      let res;
      try {
        res = await fetch(LOOKUP, {
          method: 'POST',
          headers: { 'content-type': 'application/json' },
          body: JSON.stringify({ text: request.text }),
        });
      } catch {
        failed = 'CourtListener could not be reached.';
        break;
      }

      const body = await res.text();
      if (res.status === 429) {
        // Their throttle, or ours. Either way the answer is to wait, not to try again.
        // Expected rather than exceptional above sixty citations: that is the whole
        // per-minute budget, so a document with more spends it on the first request.
        // Saying what to do about it matters, and so does saying that doing it is
        // cheap — the answers already in hand are cached, so a second run spends quota
        // only on the citations that have not been checked yet.
        retryAfter = Number(res.headers.get('retry-after')) || null;
        const wait = retryAfter ? `in ${retryAfter} second${retryAfter === 1 ? '' : 's'}` : 'in a minute';
        failed = `CourtListener allows 60 citations a minute. Check the rest ${wait} — `
          + 'the ones already checked will not be asked again.';
        break;
      }
      if (!res.ok) {
        failed = messageFrom(body) ?? `The lookup failed (HTTP ${res.status}).`;
        break;
      }

      exchanges.push({ keys: request.keys, status: res.status, body });
      onProgress?.({ done: index + 1, total: plan.requests.length });
    }

    return { exchanges, failed, retryAfter };
  }

  return { probe, plan, run };
}

/**
 * Wait for the writer to answer a dialog. True only if they pressed the button that
 * means yes — `Send` on the confirmation dialog, `Allow` on the one behind the switch in
 * Settings — and never for any other way out of it.
 *
 * Here rather than in the caller because consent is the fourth of the five things that
 * make this optional, and the other four are in this file. It is also the one with a
 * trap in it: `returnValue` belongs to the dialog and not to the opening, so it survives
 * every close and is still holding whatever the last one set. A dialog dismissed with
 * Escape sets nothing at all — so on a second opening, Escape read back the `'send'` of
 * the first and the citations went, unasked. Clearing it on the way in is what makes the
 * answer belong to the question.
 */
export async function consent(dialog, yes = 'send') {
  dialog.returnValue = '';
  const answer = await new Promise((resolve) => {
    dialog.addEventListener('close', () => resolve(dialog.returnValue), { once: true });
    dialog.showModal();
  });
  return answer === yes;
}

/**
 * Fold a run's exchanges into the ones already held. Later answers win.
 *
 * A run that stops on a throttle leaves the citations it did reach answered, and the
 * obvious second press — which the throttle message invites — must not throw those away
 * and ask for everything again. Keyed by the citations a request carried, so a fresh
 * answer replaces the stale one for the same citations and nothing else is disturbed.
 */
export function mergeExchanges(held, fresh) {
  const key = (e) => JSON.stringify(e.keys);
  const byKeys = new Map((held ?? []).map((e) => [key(e), e]));
  for (const e of fresh ?? []) byKeys.set(key(e), e);
  return [...byKeys.values()];
}

/**
 * How many of *this report's* citations came back with an answer.
 *
 * Not the number of keys in `report.lookups`, which is the obvious reading and is wrong
 * in one direction: the exchanges outlive a re-lint and are discarded only when the
 * file's name or byte length changes, so a document edited without changing either can
 * be holding answers for citations it no longer contains. Counting those gave "Checked
 * 12 of 9" on a control whose whole job is to say how much of the work is done, and now
 * that the same control opens a panel built from the document alone, the count and the
 * rows under it would disagree.
 */
export function checkedIn(report) {
  return lookupable(report).length - unanswered(report).length;
}

/**
 * The citations a database could have answered and has not.
 *
 * Computed by difference rather than recorded, because there is nothing to record it
 * in: a key is missing from `report.lookups` when its request was never sent — a run
 * stopped by a throttle, a network failure, a document checked before half its
 * citations were written — and also when the answer came back unreadable and
 * `merge_verdicts` skipped it. A lookup is an extra, and an extra is not allowed to
 * stop a document being linted, so neither of those raises anything the report could
 * carry. The difference is the page's to take, and it is exactly the set a second
 * press should be offering to check.
 */
export function unanswered(report) {
  const answered = new Set(Object.keys(report?.lookups ?? {}));
  return lookupable(report).map(keyOf).filter((key) => !answered.has(key));
}

// ── what CourtListener said, in words ─────────────────────────────────────
//
// Two surfaces show a verdict — the walkthrough card and the results panel — and a fact
// described two ways is two facts to the reader, so the sentences live here once.

/**
 * The public CourtListener page for a citation, or null.
 *
 * `/c/<reporter>/<volume>/<page>/` is a documented, unauthenticated redirector — their
 * own help page offers `/c/U.S./410/113/` as the way to reach Roe v. Wade by hacking a
 * URL. No key, no request from this page: it is a link the reader may choose to follow,
 * which is a different thing from the lookup API, and the only thing that reaches
 * CourtListener is a citation everybody already has.
 */
export function courtListenerUrl(citation) {
  if (!hasTriple(citation)) return null;
  const part = (s) => encodeURIComponent(String(s));
  return `https://www.courtlistener.com/c/${part(citation.reporter)}/`
    + `${part(citation.volume)}/${part(citation.page)}/`;
}

export const VERDICT_COPY = Object.freeze({
  notFound: 'No case at this citation.',
  notFoundNote: 'The reporter is one they carry, but nothing sits at that volume and page. '
    + 'Worth checking the volume and the first page against the source.',
  reporterUnknown: 'They do not carry this reporter.',
  many: (n) => `${n} cases are reported at this citation.`,
  nothingSent: ' — nothing is sent until you click',
});

/**
 * An outbound link. The Worker sends `referrer-policy: no-referrer` for the whole page;
 * `rel` says so in the markup too, where a reader can audit it, and survives somebody
 * changing that header.
 */
export function outboundLink(href, text, props = {}) {
  return el('a', { ...props, href, target: '_blank', rel: 'noreferrer noopener', text });
}

/** Who the case is, linked where the linter kept an address for it. */
export function caseLink(match) {
  return match.url
    ? outboundLink(match.url, match.caseName)
    : el('span', { text: match.caseName });
}

function messageFrom(body) {
  try {
    const parsed = JSON.parse(body);
    return typeof parsed?.error === 'string' ? parsed.error : null;
  } catch {
    return null;
  }
}
