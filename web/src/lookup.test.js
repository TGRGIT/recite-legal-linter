/**
 * Tests for the CourtListener relay.
 *
 * The relay holds a credential on a public hostname, so most of what follows is about
 * what must *not* happen: the key must not reach the page, prose must not reach
 * CourtListener, and a redirect must not be followed with a token attached.
 *
 * Everything the Workers runtime provides is standard in Node 22 except the Cache API,
 * which is stubbed below with a Map.
 */

import { describe, it, beforeEach } from 'node:test';
import assert from 'node:assert/strict';

import { lookup, status, available, isReporter, MAX_CITATIONS } from './lookup.js';
import { readFileSync } from 'node:fs';

const KEY = 'test-key-not-a-real-one';
const ROE = '410 U.S. 113';
const BROWN = '347 U.S. 483';

/** What CourtListener answers, trimmed to the fields the relay never looks at. */
const ANSWER = JSON.stringify([
  { citation: ROE, start_index: 0, end_index: 12, status: 200, clusters: [{ case_name: 'Roe v. Wade' }] },
]);

let sent;
let reply;
let store;

function stubCaches() {
  store = new Map();
  globalThis.caches = {
    default: {
      async match(request) {
        const held = store.get(request.url);
        return held ? held.clone() : undefined;
      },
      async put(request, response) {
        store.set(request.url, response);
      },
    },
  };
}

function stubFetch() {
  sent = [];
  reply = () => new Response(ANSWER, { status: 200 });
  globalThis.fetch = async (url, init) => {
    sent.push({ url, init, body: init.body?.toString() });
    return reply();
  };
}

const ctx = { waitUntil: (p) => p };
const env = (over = {}) => ({ COURT_LISTENER_API_KEY: KEY, ...over });

const post = (text) =>
  new Request('https://recite.firm.example/api/lookup', {
    method: 'POST',
    headers: { 'content-type': 'application/json', 'cf-connecting-ip': '203.0.113.9' },
    body: JSON.stringify({ text }),
  });

beforeEach(() => {
  stubCaches();
  stubFetch();
});

describe('the relay only exists when it is configured', () => {
  it('reports its own availability', async () => {
    assert.equal(available(env()), true);
    assert.equal(available({}), false);
    assert.equal(available({ COURT_LISTENER_API_KEY: '' }), false);
    assert.deepEqual(await (await status({})).json(), { available: false });
    assert.deepEqual(await (await status(env())).json(), { available: true });
  });

  it('is absent rather than forbidden without a key', async () => {
    const res = await lookup(post(ROE), {}, ctx);
    assert.equal(res.status, 404);
    assert.equal(sent.length, 0);
  });
});

describe('only citations cross the boundary', () => {
  it('passes a citation list through', async () => {
    const res = await lookup(post(`${ROE}\n\n${BROWN}`), env(), ctx);
    assert.equal(res.status, 200);
    assert.equal(await res.text(), ANSWER, 'the body comes back verbatim');
    assert.equal(sent.length, 1);
    assert.equal(new URLSearchParams(sent[0].body).get('text'), `${ROE}\n\n${BROWN}`);
  });

  /**
   * Prose that is shaped like a line the relay would take.
   *
   * These are the samples that matter, and the ones the suite used to lack: every
   * earlier prose sample happened to carry a comma or a lowercase word outside the
   * reporter, so none of them ever reached the reporter pattern and the whole filter
   * could be replaced with `[\s\S]` without a single test going red. Each of these is
   * `<number> <sentence> <number>` — the shape a modified client would use to push
   * document text through an endpoint that carries this site's API key.
   */
  it('refuses a sentence wearing a citation\'s shape', async () => {
    for (const text of [
      '1 our client admits liability for the March incident 2',
      '1 Our Client Admits Liability For The March Incident 2',
      '1 Our.Client.Admits.Liability.For.The.March.Incident 2',
      '3 the settlement figure is four million dollars 4',
      '5 do not circulate this draft outside the firm 6',
      '1 plaintiff will accept 2 million to settle today 3',
    ]) {
      const res = await lookup(post(text), env(), ctx);
      assert.equal(res.status, 400, `should have refused: ${text}`);
      assert.equal(sent.length, 0, `nothing may be sent for: ${text}`);
    }
  });

  it('refuses prose', async () => {
    for (const text of [
      'The plaintiff was not, on any view of the evidence, a foreseeable claimant.',
      'Confidential — internal draft, do not circulate.',
      // A citation with a sentence wrapped around it is still a sentence.
      'As held in Roe v. Wade, 410 U.S. 113, the right is qualified.',
      // And so is one with a case name in front of it.
      'Roe v. Wade 410 U.S. 113',
    ]) {
      const res = await lookup(post(text), env(), ctx);
      assert.equal(res.status, 400, `should have refused: ${text}`);
      assert.equal(sent.length, 0, `nothing may be sent for: ${text}`);
    }
  });

  it('refuses a batch larger than the per-minute budget', async () => {
    const many = Array.from({ length: 61 }, (_, i) => `${i + 1} U.S. 1`).join('\n');
    const res = await lookup(post(many), env(), ctx);
    assert.equal(res.status, 400);
    assert.match((await res.json()).error, /limit is 60/);
    assert.equal(sent.length, 0);
  });

  it('refuses a body too large to be a citation list', async () => {
    const res = await lookup(post('4 U.S. 1\n'.repeat(2000)), env(), ctx);
    assert.equal(res.status, 400);
    assert.equal(sent.length, 0);
  });

  it('refuses anything that is not the expected JSON', async () => {
    const raw = (body) =>
      new Request('https://recite.firm.example/api/lookup', { method: 'POST', body });
    assert.equal((await lookup(raw('not json'), env(), ctx)).status, 400);
    assert.equal((await lookup(raw('{"document":"..."}'), env(), ctx)).status, 400);
    assert.equal((await lookup(raw('{"text":123}'), env(), ctx)).status, 400);
    assert.equal(sent.length, 0);
  });

  /**
   * Every one of these is an `abbrev` in recite's own tables — Appendix 1,
   * reporters_ca.toml and the Free Law Project import — and each is a shape the filter
   * has to keep letting through. `Dane, Abr.` and the 64-character insurance reporter
   * are here because the pattern this replaced refused them: a comma and a length the
   * old character class did not allow.
   */
  it('accepts the shapes real reporters take', async () => {
    for (const reporter of [
      'U.S.', 'F.3d', 'F. Supp. 2d', 'N.Y.S.2d', 'So. 2d', 'Ohio St. 3d', "F. App'x",
      'U.S.L.W.', 'Cal. App. 4th Supp.', 'Mass. App. Ct.', 'Vet. App.', 'A.L.R. Fed. 2d',
      "Ct. Int'l Trade", 'Pa. D. & C.5th', 'Cong. Index(CCH)', 'Abb. Pr. (n.s.)',
      'La.App. 1 Cir.', 'Dane, Abr.', 'Envtl. L. Rep. (Envtl. Law Inst.)',
      'Committee of the Privy Council', 'Fed. Tax Coordinator Second Series (RIA)',
      'Personal and Comm. Liab. Life Health & Accid. Ins. Cas. 2d (CCH)',
      'DLR (4th)', 'Sask R', 'CanLII', 'Man R (2d)', 'Nfld & PEIR', 'Idaho', 'Alaska',
    ]) {
      assert.ok(isReporter(reporter), `a real reporter must pass: ${reporter}`);
      const res = await lookup(post(`410 ${reporter} 113`), env(), ctx);
      assert.equal(res.status, 200, `a real reporter must pass: ${reporter}`);
      sent.length = 0;
    }
  });
});

describe('the credential', () => {
  it('is attached going out', async () => {
    await lookup(post(ROE), env(), ctx);
    assert.equal(sent[0].init.headers.authorization, `Token ${KEY}`);
  });

  it('never comes back', async () => {
    const res = await lookup(post(ROE), env(), ctx);
    const seen = [await res.clone().text(), JSON.stringify([...res.headers])].join(' ');
    assert.ok(!seen.includes(KEY), 'the key must not reach the page');
  });

  it('is not carried through a redirect', async () => {
    reply = () => new Response('', { status: 302, headers: { location: 'https://elsewhere.invalid/' } });
    const res = await lookup(post(ROE), env(), ctx);
    assert.equal(res.status, 502);
    assert.equal(sent[0].init.redirect, 'manual', 'the fetch must not follow it either');
  });
});

describe('being a good citizen', () => {
  /**
   * The batch size is one number in two languages. The linter builds the requests and
   * this refuses them, so if the linter's were the larger of the two it would produce
   * requests that could never be sent — and nothing else would catch it, because both
   * sides are individually consistent.
   */
  it('splits batches at the same size the linter does', () => {
    const rust = readFileSync(new URL('../../crates/recite-wasm/src/lookup.rs', import.meta.url), 'utf8');
    const found = rust.match(/const RELAY_CITATIONS_PER_REQUEST: usize = (\d+);/);
    assert.ok(found, 'the linter must declare a batch size');
    assert.equal(Number(found[1]), MAX_CITATIONS);
  });

  it('does not tell the caller whether the answer came from the shared cache', async () => {
    // The cache is shared, so a hit/miss signal lets anyone who guesses a citation list
    // learn whether somebody else has looked it up. `sent.length` is how *these* tests
    // tell hit from miss; a visitor gets nothing.
    const miss = await lookup(post(ROE), env(), ctx);
    const hit = await lookup(post(ROE), env(), ctx);
    assert.equal(sent.length, 1);
    for (const res of [miss, hit]) {
      const names = [...res.headers].map(([k]) => k.toLowerCase());
      assert.ok(!names.some((n) => n.includes('cache') && n !== 'cache-control'),
        `no cache oracle in ${JSON.stringify(names)}`);
    }
    assert.equal(miss.headers.get('cache-control'), 'no-store');
  });

  it('answers a repeated batch from cache without asking again', async () => {
    await lookup(post(`${ROE}\n${BROWN}`), env(), ctx);
    assert.equal(sent.length, 1);
    const again = await lookup(post(`${ROE}\n${BROWN}`), env(), ctx);
    assert.equal(sent.length, 1, 'the second lookup must not reach CourtListener');
    assert.equal(await again.text(), ANSWER);
  });

  /**
   * The answers are indexed by position, so the cache has to be too.
   *
   * CourtListener returns `start_index` offsets into the text it was given, and recite
   * matches each answer to a citation by those offsets. This once hashed the lines
   * *sorted* while sending the caller's order, so one request in any other order
   * poisoned a shared entry for as long as it lived: every later lookup of those citations
   * got verdicts attributed to the wrong citation, and `apply_verdicts` turned them into
   * findings against citations that were correct — `347 U.S. 483 was decided in 1973`,
   * with an offer to rewrite the writer's `(1954)`.
   */
  it('does not serve one order of citations from another order\'s cache entry', async () => {
    const answerFor = (text) =>
      JSON.stringify(text.split('\n').map((citation) => ({
        citation,
        start_index: text.indexOf(citation),
        status: 200,
        clusters: [{ case_name: citation === ROE ? 'Roe v. Wade' : 'Brown v. Board' }],
      })));

    reply = () => new Response(answerFor(new URLSearchParams(sent.at(-1).body).get('text')), { status: 200 });

    const first = `${ROE}\n${BROWN}`;
    const second = `${BROWN}\n${ROE}`;
    await lookup(post(first), env(), ctx);
    const res = await lookup(post(second), env(), ctx);

    assert.equal(sent.length, 2, 'a different order is a different request, not a cache hit');
    // The decisive part: whatever comes back has to be indexed against the text that was
    // sent. Served from the first order's entry, `start_index: 0` would name Roe while
    // position 0 of the request holds Brown.
    const body = JSON.parse(await res.text());
    assert.equal(body[0].start_index, 0);
    assert.equal(body[0].citation, BROWN, 'the answer at offset 0 must be the citation sent at offset 0');
  });

  it('still hits the cache for the identical request, which is what lookup_plan builds', async () => {
    await lookup(post(`${ROE}\n${BROWN}`), env(), ctx);
    const again = await lookup(post(`${ROE}\n${BROWN}`), env(), ctx);
    assert.equal(sent.length, 1);
  });

  it('sends the citations in the order it was given, so the offsets still line up', async () => {
    await lookup(post(`${BROWN}\n\n${ROE}`), env(), ctx);
    assert.equal(new URLSearchParams(sent[0].body).get('text'), `${BROWN}\n\n${ROE}`);
  });

  it('separates the citations with a blank line, whatever the page sent', async () => {
    // eyecite, which CourtListener runs over this text, reads two citations to the same
    // reporter on adjacent lines as one and drops the second. `render_batch` writes a
    // blank line for that reason, and the relay must not collapse it back.
    await lookup(post(`${ROE}\n${BROWN}`), env(), ctx);
    assert.equal(new URLSearchParams(sent[0].body).get('text'), `${ROE}\n\n${BROWN}`);
  });

  it('passes a throttle back rather than retrying it', async () => {
    reply = () =>
      new Response('{"detail":"Request was throttled."}', {
        status: 429,
        headers: { 'retry-after': '42' },
      });
    const res = await lookup(post(ROE), env(), ctx);
    assert.equal(res.status, 429);
    assert.equal(res.headers.get('retry-after'), '42');
    assert.equal(sent.length, 1, 'one attempt, not two');
    assert.equal(store.size, 0, 'a throttle must not be cached at all');
  });

  it('does not cache a server error either', async () => {
    reply = () => new Response('upstream on fire', { status: 500 });
    const res = await lookup(post(ROE), env(), ctx);
    assert.equal(res.status, 500);
    assert.equal(store.size, 0);
  });

  it('stops a visitor who is over the per-address limit', async () => {
    const limiter = { limit: async () => ({ success: false }) };
    const res = await lookup(post(ROE), env({ LOOKUP_RATE: limiter }), ctx);
    assert.equal(res.status, 429);
    assert.equal(sent.length, 0);
  });

  it('works unguarded where the binding is absent, as in wrangler dev', async () => {
    const res = await lookup(post(ROE), env(), ctx);
    assert.equal(res.status, 200);
  });

  it('survives CourtListener being unreachable', async () => {
    globalThis.fetch = async () => {
      throw new TypeError('network');
    };
    const res = await lookup(post(ROE), env(), ctx);
    assert.equal(res.status, 502);
  });
});
