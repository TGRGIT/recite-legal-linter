/**
 * The account layer under the picker, run with everything it reaches for stubbed: what
 * it stores, when, and what it never does.
 *
 * The refresh token is the one credential this page keeps, so most of this is about it:
 * it is stored only when the reader asked to stay signed in, replaced when the provider
 * rotates it, removed on sign-out and on a dead grant, cleared at boot where the
 * deployment withholds the choice, and never joined in storage by an access token.
 */

import { describe, it, beforeEach } from 'node:test';
import assert from 'node:assert/strict';
import { webcrypto } from 'node:crypto';

import { createConnect, safeStorage, storageKey, SignedOut, SOURCES } from '../public/assets/connect.js';

const STATUS = {
  google: { clientId: 'g', authorize: 'https://accounts.google.com/o/oauth2/v2/auth', scopes: 'drive.readonly openid' },
  microsoft: { clientId: 'm', authorize: 'https://login.microsoftonline.com/t/oauth2/v2.0/authorize', scopes: 'Files.Read.All openid' },
  remember: true,
  hosts: { google_api: 'https://www.googleapis.com', microsoft_graph: 'https://graph.microsoft.com' },
};

let store;
let calls;
let replies;
let opened;
let handler;
let clock;
let popups = [];

function fakeStorage() {
  const m = new Map();
  return { getItem: (k) => m.get(k) ?? null, setItem: (k, v) => m.set(k, v), removeItem: (k) => m.delete(k), map: m };
}

function build(over = {}) {
  store = over.store ?? fakeStorage();
  calls = [];
  opened = [];
  popups = [];
  clock = 1_000_000;
  replies = {
    '/api/connect/status': () => new Response(JSON.stringify(over.status ?? STATUS)),
    '/api/connect/google/token': () => new Response(JSON.stringify({ access_token: 'at1', expires_in: 3600, refresh_token: 'rt1' })),
    '/api/connect/microsoft/token': () => new Response(JSON.stringify({ access_token: 'mt1', expires_in: 3600, refresh_token: 'mrt1' })),
    '/api/connect/google/refresh': () => new Response(JSON.stringify({ access_token: 'at2', expires_in: 3600 })),
    '/api/connect/microsoft/refresh': () => new Response(JSON.stringify({ access_token: 'mt2', expires_in: 3600, refresh_token: 'mrt2' })),
    '/api/connect/google/revoke': () => new Response(JSON.stringify({ revoked: true })),
    'https://www.googleapis.com/oauth2/v3/userinfo': () => new Response(JSON.stringify({ name: 'Ana Ferreira', email: 'ana@firm.example' })),
    'https://graph.microsoft.com/v1.0/me': () => new Response(JSON.stringify({ displayName: 'Ana Ferreira', mail: 'ana@firm.example' })),
    ...over.replies,
  };
  const fetch = async (url, init = {}) => {
    calls.push({ url, init, body: init.body ? JSON.parse(init.body) : null, auth: init.headers instanceof Headers ? init.headers.get('authorization') : init.headers?.authorization });
    const r = replies[url] ?? replies[new URL(url, 'https://recite.firm.example').pathname];
    if (!r) return new Response('not found', { status: 404 });
    return r(url, init);
  };
  return createConnect({
    fetch,
    storage: safeStorage(store),
    now: () => clock,
    // What the opener policy leaves the page holding once the popup reaches the provider:
    // a handle whose `closed` reads true. A sign-in must not be abandoned for it.
    open: over.open ?? (() => ({ closed: true, close() { this.shut = true; } })),
    navigate: (popup, url) => { opened.push(url); popups.push(popup); },
    listen: (h) => { handler = h; return () => { handler = null; }; },
    crypto: webcrypto,
    origin: 'https://recite.firm.example',
    mayGo: over.mayGo ?? (async () => true),
    onChange: over.onChange ?? (() => {}),
    signInTimeoutMs: 1000,
  });
}

/** The popup opens after the PKCE digest, which is asynchronous; wait for it. */
async function untilOpened(n = opened.length + 1) {
  for (let i = 0; i < 200 && opened.length < n; i += 1) await new Promise((r) => setTimeout(r, 2));
}

/** Play the callback page: read the state out of the popup URL and post the code back. */
function completePopup(code = 'the-code') {
  const url = new URL(opened.at(-1));
  handler({ type: 'recite-connect', code, state: url.searchParams.get('state') });
  return url;
}

describe('signing in', () => {
  it('opens the provider with PKCE and the redirect URI, and asks for a refresh token only to stay signed in', async () => {
    const c = build();
    await c.probe();
    const p = c.signIn('google', { remember: true });
    await untilOpened(1);
    const url = completePopup();
    await p;
    assert.equal(url.origin + url.pathname, STATUS.google.authorize);
    assert.equal(url.searchParams.get('code_challenge_method'), 'S256');
    assert.equal(url.searchParams.get('redirect_uri'), 'https://recite.firm.example/oauth/callback');
    assert.equal(url.searchParams.get('access_type'), 'offline');
    assert.equal(url.searchParams.get('prompt'), 'consent');
    const exchange = calls.find((x) => x.url === '/api/connect/google/token');
    assert.equal(exchange.body.code, 'the-code');
    assert.match(exchange.body.code_verifier, /^[A-Za-z0-9_-]{43,128}$/);
    assert.ok(c.connected('google'));
    assert.deepEqual(c.account('google'), { name: 'Ana Ferreira', email: 'ana@firm.example' });

    const m = build();
    await m.probe();
    const q = m.signIn('microsoft', { remember: false });
    await untilOpened(1);
    const murl = completePopup();
    await q;
    assert.equal(murl.searchParams.get('access_type'), null);
    assert.ok(!murl.searchParams.get('scope').includes('offline_access'));
    // The code comes back in the fragment, which never reaches the Worker or its logs.
    assert.equal(murl.searchParams.get('response_mode'), 'fragment');
  });

  it('ignores a callback for somebody else’s state', async () => {
    const c = build();
    await c.probe();
    const p = c.signIn('google');
    await untilOpened(1);
    handler({ type: 'recite-connect', code: 'stolen', state: 'not-ours' });
    await new Promise((r) => setTimeout(r, 20));
    assert.ok(!calls.some((x) => x.url === '/api/connect/google/token'), 'no exchange yet');
    completePopup('ours');
    await p;
    assert.equal(calls.find((x) => x.url === '/api/connect/google/token').body.code, 'ours');
  });

  it('refuses a provider the deployment has not configured', async () => {
    const c = build({ status: { ...STATUS, microsoft: false } });
    await c.probe();
    await assert.rejects(() => c.signIn('microsoft'), /not configured/);
    assert.deepEqual(c.sources().map((s) => s.id), ['google-drive']);
    assert.equal(SOURCES.length, 3);
  });
});

describe('the sign-in window', () => {
  it('is not abandoned because the opener policy makes `closed` read true', async () => {
    const c = build();
    await c.probe();
    const p = c.signIn('google');
    await untilOpened(1);
    await new Promise((r) => setTimeout(r, 700)); // past the old 500 ms poll, inside the 1 s timeout
    completePopup();
    await p;
    assert.ok(c.connected('google'));
  });

  it('is opened before anything is awaited, and a blocked one fails at once', async () => {
    let opens = 0;
    const blocked = build({ open: () => { opens += 1; return null; } });
    const t0 = Date.now();
    // Called without a probe: the window must be asked for before the first await.
    await assert.rejects(() => blocked.signIn('google'), /blocked the sign-in window/);
    assert.equal(opens, 1);
    assert.ok(Date.now() - t0 < 500, 'no waiting on a window that never opened');
    assert.ok(!calls.some((x) => x.url === '/api/connect/status'), 'nothing is fetched first');
  });

  it('is closed, and the sign-in ends, when the reader cancels', async () => {
    const c = build();
    await c.probe();
    const ctl = new AbortController();
    const p = c.signIn('google', { signal: ctl.signal });
    await untilOpened(1);
    ctl.abort();
    await assert.rejects(p, /cancelled/);
    assert.ok(popups[0].shut, 'the window is closed');
    assert.ok(!calls.some((x) => x.url === '/api/connect/google/token'));
  });
});

describe('the status probe', () => {
  it('a failed probe keeps saved sign-ins and is asked again', async () => {
    const s = fakeStorage();
    s.setItem(storageKey('google'), JSON.stringify({ v: 1, refresh: 'saved', account: null, at: 1 }));
    let up = false;
    const c = build({
      store: s,
      replies: {
        '/api/connect/status': () => (up ? new Response(JSON.stringify(STATUS)) : new Response('bad gateway', { status: 502 })),
      },
    });
    const first = await c.probe();
    assert.equal(first.unavailable, true);
    assert.ok(s.getItem(storageKey('google')), 'the saved sign-in survives a failed probe');
    assert.ok(c.connected('google'));
    up = true;
    const second = await c.probe();
    assert.ok(second.google, 'the probe was not cached as a failure');
    assert.deepEqual(c.sources().map((x) => x.id), ['google-drive', 'onedrive', 'sharepoint']);
  });

  it('a probe that throws is treated the same way', async () => {
    const s = fakeStorage();
    s.setItem(storageKey('microsoft'), JSON.stringify({ v: 1, refresh: 'saved-m', account: null, at: 1 }));
    const c = build({ store: s, replies: { '/api/connect/status': () => { throw new TypeError('offline'); } } });
    await c.probe();
    assert.ok(s.getItem(storageKey('microsoft')));
  });
});

describe('what is stored', () => {
  async function signedIn(remember, over = {}) {
    const c = build(over);
    await c.probe();
    const p = c.signIn('google', { remember });
    await untilOpened(1);
    completePopup();
    await p;
    return c;
  }

  it('the refresh token and the account, never the access token, and only when asked', async () => {
    await signedIn(true);
    const raw = JSON.parse(store.getItem(storageKey('google')));
    assert.equal(raw.v, 1);
    assert.equal(raw.refresh, 'rt1');
    assert.equal(raw.account.email, 'ana@firm.example');
    assert.ok(!JSON.stringify(raw).includes('at1'), 'no access token in storage');

    await signedIn(false);
    assert.equal(store.getItem(storageKey('google')), null);
  });

  it('is read back at boot, and the account is known before any request', async () => {
    const s = fakeStorage();
    s.setItem(storageKey('google'), JSON.stringify({ v: 1, refresh: 'saved', account: { name: 'Ana', email: 'a@x' }, at: 1 }));
    const c = build({ store: s });
    assert.ok(c.connected('google'));
    assert.equal(c.account('google').name, 'Ana');
    assert.ok(c.remembers('google'));
    assert.equal(calls.length, 0);
    // The first token needed is fetched through the refresh route.
    await c.probe();
    assert.equal(await c.token('google'), 'at2');
    assert.equal(calls.find((x) => x.url === '/api/connect/google/refresh').body.refresh_token, 'saved');
  });

  it('is cleared at boot where the deployment withholds the choice, or has dropped the provider', async () => {
    const s = fakeStorage();
    s.setItem(storageKey('google'), JSON.stringify({ v: 1, refresh: 'saved', account: null, at: 1 }));
    s.setItem(storageKey('microsoft'), JSON.stringify({ v: 1, refresh: 'saved-m', account: null, at: 1 }));
    const c = build({ store: s, status: { ...STATUS, remember: false, microsoft: false } });
    await c.probe();
    assert.equal(s.getItem(storageKey('google')), null, 'the token is gone from storage');
    assert.equal(s.getItem(storageKey('microsoft')), null, 'a provider no longer configured is gone');
    assert.ok(!c.connected('microsoft'));
    // Google is still "connected" for this tab, but has nothing to renew with.
    await assert.rejects(() => c.token('google'), (e) => e instanceof SignedOut);
  });

  it('a rotated refresh token replaces the old one', async () => {
    const c = build();
    await c.probe();
    const p = c.signIn('microsoft', { remember: true });
    await untilOpened(1);
    completePopup();
    await p;
    assert.equal(JSON.parse(store.getItem(storageKey('microsoft'))).refresh, 'mrt1');
    clock += 3600 * 1000;
    assert.equal(await c.token('microsoft'), 'mt2');
    assert.equal(JSON.parse(store.getItem(storageKey('microsoft'))).refresh, 'mrt2');
  });

  it('a dead grant ends the sign-in and removes the token', async () => {
    const c = await signedIn(true, {
      replies: { '/api/connect/google/refresh': () => new Response(JSON.stringify({ error: 'invalid_grant' }), { status: 401 }) },
    });
    clock += 3600 * 1000;
    await assert.rejects(() => c.token('google'), (e) => e.signedOut === true);
    assert.equal(store.getItem(storageKey('google')), null);
    assert.ok(!c.connected('google'));
  });

  it('signing out removes the token here and revokes it at Google', async () => {
    const c = await signedIn(true);
    await c.signOut('google');
    assert.equal(store.getItem(storageKey('google')), null);
    assert.ok(!c.connected('google'));
    assert.equal(calls.find((x) => x.url === '/api/connect/google/revoke').body.token, 'rt1');
  });

  it('storage that throws leaves the sign-in working for this tab', async () => {
    const throwing = { getItem() { throw new Error('blocked'); }, setItem() { throw new Error('blocked'); }, removeItem() { throw new Error('blocked'); } };
    const c = await signedIn(true, { store: throwing });
    assert.ok(c.connected('google'));
    assert.equal(await c.token('google'), 'at1');
  });
});

describe('sending a request', () => {
  it('attaches the bearer only where the policy allows, and never follows a redirect with it', async () => {
    const asked = [];
    const c = build({
      mayGo: async (url) => { asked.push(url); return !url.includes('sharepoint'); },
      replies: { 'https://www.googleapis.com/drive/v3/files/x': () => new Response('{"id":"x"}') },
    });
    await c.probe();
    const p = c.signIn('google');
    await untilOpened(1);
    completePopup();
    await p;
    const ok = await c.send({ backend: 'google', method: 'GET', url: 'https://www.googleapis.com/drive/v3/files/x', bearer: true, headers: [['Accept', 'application/json']] });
    assert.equal(ok.status, 200);
    const sent = calls.at(-1);
    assert.equal(sent.auth, 'Bearer at1');
    assert.equal(sent.init.redirect, 'manual');
    await assert.rejects(
      () => c.send({ backend: 'microsoft', method: 'GET', url: 'https://contoso.sharepoint.com/dl', bearer: true, headers: [] }),
      /will not send a microsoft token/,
    );
    assert.ok(asked.includes('https://contoso.sharepoint.com/dl'));
  });

  it('a bare download carries no token and follows redirects', async () => {
    const c = build({ replies: { 'https://contoso.sharepoint.com/dl?tempauth=1': () => new Response(new Uint8Array([1, 2, 3])) } });
    await c.probe();
    const got = await c.send({ backend: 'microsoft', method: 'GET', url: 'https://contoso.sharepoint.com/dl?tempauth=1', bearer: false, headers: [], binary: true });
    assert.deepEqual([...got.bytes], [1, 2, 3]);
    assert.equal(got.bytesRead, 3);
    assert.ok(!calls.at(-1).auth, 'no authorization header');
    assert.equal(calls.at(-1).init.redirect, 'follow');
  });

  it('a download stops at the limit and says so, rather than reading the rest', async () => {
    let pulled = 0;
    const body = new ReadableStream({
      pull(controller) {
        pulled += 1;
        if (pulled > 100) { controller.close(); return; }
        controller.enqueue(new Uint8Array(1024));
      },
    });
    const c = build({ replies: { 'https://contoso.sharepoint.com/big?tempauth=1': () => new Response(body) } });
    await c.probe();
    const got = await c.send({ backend: 'microsoft', method: 'GET', url: 'https://contoso.sharepoint.com/big?tempauth=1', bearer: false, headers: [], binary: true }, { limit: 2048 });
    assert.equal(got.status, 200);
    assert.equal(got.bytes, null);
    assert.equal(got.overLimit, true);
    assert.ok(pulled < 10, `read ${pulled} chunks of a body it had already refused`);
  });

  it('a 401 is retried once with a renewed token, and a request with no sign-in is refused', async () => {
    let n = 0;
    const c = build({ replies: { 'https://www.googleapis.com/drive/v3/files/y': () => new Response(n++ === 0 ? 'stale' : '{"id":"y"}', { status: n === 1 ? 401 : 200 }) } });
    await c.probe();
    const p = c.signIn('google', { remember: true });
    await untilOpened(1);
    completePopup();
    await p;
    const r = await c.send({ backend: 'google', method: 'GET', url: 'https://www.googleapis.com/drive/v3/files/y', bearer: true, headers: [] });
    assert.equal(r.status, 200);
    assert.equal(calls.filter((x) => x.url.endsWith('/files/y')).length, 2);
    assert.equal(calls.filter((x) => x.url.endsWith('/files/y')).at(-1).auth, 'Bearer at2');
    await assert.rejects(() => c.send({ backend: 'microsoft', method: 'GET', url: 'https://graph.microsoft.com/v1.0/me', bearer: true, headers: [] }), (e) => e instanceof SignedOut);
  });
});
