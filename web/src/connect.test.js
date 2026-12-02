/**
 * Tests for the connect broker.
 *
 * It holds two client secrets on a public hostname, so most of what follows is about what
 * must not happen: a secret must not reach the page, an id_token must not be handed on, a
 * redirect must not be followed, an unconfigured provider must not exist, and the content
 * security policy must not change for a deployment that configures nothing.
 */

import { describe, it, beforeEach } from 'node:test';
import assert from 'node:assert/strict';

import {
  configured, available, remember, status, token, refresh, revoke, connectSources, redirectUri,
} from './connect.js';
import { cspFor } from './index.js';

const ENV = {
  CONNECT_GOOGLE: 'on',
  CONNECT_MICROSOFT: 'on',
  GOOGLE_OAUTH_CLIENT_ID: 'g-client',
  GOOGLE_OAUTH_CLIENT_SECRET: 'g-secret-never-to-the-page',
  MS_OAUTH_CLIENT_ID: 'ms-client',
  MS_OAUTH_CLIENT_SECRET: 'ms-secret-never-to-the-page',
  MS_TENANT: 'contoso.onmicrosoft.com',
  MS_DOWNLOAD_HOSTS: 'https://contoso.sharepoint.com https://contoso-my.sharepoint.com/ javascript:alert(1)',
};

let sent;
let reply;

function stubFetch() {
  sent = [];
  reply = () => new Response(JSON.stringify({
    access_token: 'at', expires_in: 3599, refresh_token: 'rt', scope: 'x', id_token: 'jwt.never.forwarded',
  }), { status: 200 });
  globalThis.fetch = async (url, init) => {
    sent.push({ url, init, form: Object.fromEntries(new URLSearchParams(init.body?.toString() ?? '')) });
    return reply();
  };
}

const VERIFIER = 'v'.repeat(43);
const post = (path, body) =>
  new Request(`https://recite.firm.example${path}`, {
    method: 'POST',
    headers: { 'content-type': 'application/json' },
    body: typeof body === 'string' ? body : JSON.stringify(body),
  });

describe('configuration', () => {
  it('a provider exists only with an id and a secret, and Microsoft needs its tenant', () => {
    assert.deepEqual(configured({}), { google: false, microsoft: false });
    assert.equal(available({}), false);
    assert.deepEqual(configured({ GOOGLE_OAUTH_CLIENT_ID: 'x' }), { google: false, microsoft: false });
    assert.deepEqual(configured({ ...ENV, MS_TENANT: undefined }), { google: true, microsoft: false });
    assert.deepEqual(configured(ENV), { google: true, microsoft: true });
    assert.equal(remember({}), true);
    assert.equal(remember({ CONNECT_REMEMBER: 'off' }), false);
    assert.equal(remember({ CONNECT_REMEMBER: 'OFF' }), false);
  });

  it('the status names public ids and never a secret', async () => {
    const s = await status(ENV).json();
    assert.equal(s.google.clientId, 'g-client');
    assert.match(s.microsoft.authorize, /^https:\/\/login\.microsoftonline\.com\/contoso\.onmicrosoft\.com\/oauth2\/v2\.0\/authorize$/);
    assert.equal(s.remember, true);
    assert.equal(s.hosts.microsoft_graph, 'https://graph.microsoft.com');
    assert.ok(!JSON.stringify(s).includes('secret'));
    const off = await status({}).json();
    assert.deepEqual([off.google, off.microsoft], [false, false]);
    const us = await status({ ...ENV, MS_AUTHORITY: 'https://login.microsoftonline.us/', MS_GRAPH: 'https://graph.microsoft.us' }).json();
    assert.ok(us.microsoft.authorize.startsWith('https://login.microsoftonline.us/contoso'));
    assert.equal(us.hosts.microsoft_graph, 'https://graph.microsoft.us');
  });
});

describe('the flags', () => {
  beforeEach(stubFetch);

  it('each provider is off until its own flag says on, whatever secrets are bound', async () => {
    const secretsOnly = { ...ENV, CONNECT_GOOGLE: undefined, CONNECT_MICROSOFT: undefined };
    assert.deepEqual(configured(secretsOnly), { google: false, microsoft: false });
    assert.deepEqual(connectSources(secretsOnly), []);
    assert.equal(cspFor(secretsOnly).includes('googleapis'), false);
    const s = await status(secretsOnly).json();
    assert.deepEqual([s.google, s.microsoft], [false, false]);
    const r = await token(post('/api/connect/google/token', { code: 'c', code_verifier: VERIFIER }), secretsOnly, 'google');
    assert.equal(r.status, 404);
    assert.equal(sent.length, 0);

    for (const off of ['off', 'OFF', '', 'false', '0', 'no', false, 0]) {
      assert.equal(configured({ ...ENV, CONNECT_GOOGLE: off }).google, false, JSON.stringify(off));
    }
    assert.deepEqual(configured({ ...ENV, CONNECT_MICROSOFT: 'off' }), { google: true, microsoft: false });
    assert.deepEqual(connectSources({ ...ENV, CONNECT_GOOGLE: 'off' }), [
      'https://graph.microsoft.com', 'https://contoso.sharepoint.com', 'https://contoso-my.sharepoint.com',
    ]);
    // A TOML `true` in `[vars]` arrives as a boolean.
    for (const on of ['on', 'ON', 'true', '1', 'yes', ' on\n', true]) {
      assert.equal(configured({ ...ENV, CONNECT_GOOGLE: on }).google, true, JSON.stringify(on));
    }
  });
});

describe('who may call the broker', () => {
  beforeEach(stubFetch);
  const from = (headers, body = { code: 'c', code_verifier: VERIFIER }) =>
    new Request('https://recite.firm.example/api/connect/google/token', {
      method: 'POST', headers, body: JSON.stringify(body),
    });

  it('its own page, sending JSON, and nobody else', async () => {
    const own = { 'content-type': 'application/json', origin: 'https://recite.firm.example', 'sec-fetch-site': 'same-origin' };
    assert.equal((await token(from(own), ENV, 'google')).status, 200);
    const refused = [
      // Another site, as a no-cors fetch or a form can send it: no preflight to fail.
      { 'content-type': 'text/plain', origin: 'https://evil.example', 'sec-fetch-site': 'cross-site' },
      // Another site that got JSON past a preflight somehow, or names no origin.
      { 'content-type': 'application/json', origin: 'https://evil.example' },
      { 'content-type': 'application/json', 'sec-fetch-site': 'cross-site' },
      // The right origin, but not the page's JSON.
      { 'content-type': 'text/plain', origin: 'https://recite.firm.example' },
    ];
    for (const headers of refused) {
      assert.equal((await token(from(headers), ENV, 'google')).status, 403, JSON.stringify(headers));
    }
    const limiter = { calls: 0, async limit() { this.calls += 1; return { success: true }; } };
    const env = { ...ENV, CONNECT_RATE: limiter };
    await refresh(new Request('https://recite.firm.example/api/connect/google/refresh', {
      method: 'POST', headers: refused[0], body: JSON.stringify({ refresh_token: 'rt' }),
    }), env, 'google');
    await revoke(new Request('https://recite.firm.example/api/connect/google/revoke', {
      method: 'POST', headers: refused[0], body: JSON.stringify({ token: 'rt' }),
    }), env);
    assert.equal(sent.length, 1, 'nothing refused reached a provider');
    assert.equal(limiter.calls, 0, 'nor spent anyone’s budget');
  });
});

describe('the content security policy', () => {
  const TODAY = "default-src 'self'; script-src 'self' 'wasm-unsafe-eval'; style-src 'self'; img-src 'self' data:; font-src 'self'; connect-src 'self'; worker-src 'self'; form-action 'none'; frame-ancestors 'none'; base-uri 'none'; object-src 'none'";

  it('is byte-for-byte what it was, on a deployment that configures nothing', () => {
    assert.equal(cspFor({}), TODAY);
    assert.equal(cspFor(), TODAY);
    assert.equal(cspFor({ COURT_LISTENER_API_KEY: 'k' }), TODAY);
  });

  it('adds only the configured providers’ API hosts, and only well-formed download hosts', () => {
    assert.deepEqual(connectSources({}), []);
    assert.deepEqual(connectSources({ CONNECT_GOOGLE: 'on', GOOGLE_OAUTH_CLIENT_ID: 'x', GOOGLE_OAUTH_CLIENT_SECRET: 'y' }), ['https://www.googleapis.com']);
    assert.deepEqual(connectSources(ENV), [
      'https://www.googleapis.com',
      'https://graph.microsoft.com',
      'https://contoso.sharepoint.com',
      'https://contoso-my.sharepoint.com',
    ]);
    const csp = cspFor(ENV);
    assert.ok(csp.includes("connect-src 'self' https://www.googleapis.com https://graph.microsoft.com https://contoso.sharepoint.com https://contoso-my.sharepoint.com;"), csp);
    // Nothing else moved.
    assert.ok(csp.includes("script-src 'self' 'wasm-unsafe-eval'"));
    assert.ok(csp.includes("form-action 'none'"));
    assert.ok(!csp.includes('javascript:'));
  });
});

describe('the token route', () => {
  beforeEach(stubFetch);

  it('does not exist for a provider that is not configured', async () => {
    const r = await token(post('/api/connect/google/token', { code: 'c', code_verifier: VERIFIER }), {}, 'google');
    assert.equal(r.status, 404);
    const m = await token(post('/api/connect/microsoft/token', { code: 'c', code_verifier: VERIFIER }), { ...ENV, MS_TENANT: '' }, 'microsoft');
    assert.equal(m.status, 404);
    const x = await token(post('/api/connect/github/token', { code: 'c', code_verifier: VERIFIER }), ENV, 'github');
    assert.equal(x.status, 404);
    assert.equal(sent.length, 0);
  });

  it('refuses a body of the wrong shape before anything is sent', async () => {
    for (const body of [
      'not json',
      { code: 'c' },
      { code_verifier: VERIFIER },
      { code: 'c', code_verifier: 'too short' },
      { code: 'c', code_verifier: VERIFIER, redirect_uri: 'https://evil.example/oauth/callback' },
      { code: 'c\n\nx', code_verifier: VERIFIER },
      { code: 'c'.repeat(3000), code_verifier: VERIFIER },
    ]) {
      const r = await token(post('/api/connect/google/token', body), ENV, 'google');
      assert.equal(r.status, 400, JSON.stringify(body).slice(0, 60));
    }
    assert.equal(sent.length, 0);
  });

  it('adds the secret, uses its own redirect URI, and hands back only the tokens', async () => {
    const req = post('/api/connect/google/token', { code: 'the-code', code_verifier: VERIFIER, redirect_uri: 'https://recite.firm.example/oauth/callback' });
    const r = await token(req, ENV, 'google');
    assert.equal(r.status, 200);
    assert.equal(sent.length, 1);
    assert.equal(sent[0].url, 'https://oauth2.googleapis.com/token');
    assert.equal(sent[0].init.redirect, 'manual');
    assert.deepEqual(sent[0].form, {
      grant_type: 'authorization_code',
      code: 'the-code',
      code_verifier: VERIFIER,
      redirect_uri: 'https://recite.firm.example/oauth/callback',
      client_id: 'g-client',
      client_secret: 'g-secret-never-to-the-page',
    });
    const body = await r.json();
    assert.deepEqual(body, { access_token: 'at', expires_in: 3599, refresh_token: 'rt', scope: 'x' });
    assert.ok(!('id_token' in body));
    assert.equal(r.headers.get('cache-control'), 'no-store');
    assert.equal(redirectUri(req), 'https://recite.firm.example/oauth/callback');
  });

  it('goes to the tenant’s endpoint for Microsoft', async () => {
    const r = await token(post('/api/connect/microsoft/token', { code: 'c', code_verifier: VERIFIER }), ENV, 'microsoft');
    assert.equal(r.status, 200);
    assert.equal(sent[0].url, 'https://login.microsoftonline.com/contoso.onmicrosoft.com/oauth2/v2.0/token');
    assert.equal(sent[0].form.client_secret, 'ms-secret-never-to-the-page');
  });

  it('a dead grant is a 401 the page reads as signed out; anything else is a 502', async () => {
    reply = () => new Response(JSON.stringify({ error: 'invalid_grant', error_description: 'Token has been expired or revoked.' }), { status: 400 });
    let r = await token(post('/api/connect/google/token', { code: 'c', code_verifier: VERIFIER }), ENV, 'google');
    assert.equal(r.status, 401);
    assert.equal((await r.json()).error, 'invalid_grant');
    reply = () => new Response('<html>', { status: 500 });
    r = await token(post('/api/connect/google/token', { code: 'c', code_verifier: VERIFIER }), ENV, 'google');
    assert.equal(r.status, 502);
    reply = () => new Response('', { status: 302, headers: { location: 'https://evil.example/' } });
    r = await token(post('/api/connect/google/token', { code: 'c', code_verifier: VERIFIER }), ENV, 'google');
    assert.equal(r.status, 502);
    assert.match((await r.json()).error, /redirected/);
    reply = () => { throw new Error('down'); };
    r = await token(post('/api/connect/google/token', { code: 'c', code_verifier: VERIFIER }), ENV, 'google');
    assert.equal(r.status, 502);
  });
});

describe('the rate limit', () => {
  beforeEach(stubFetch);
  const limiter = (ok) => ({ calls: 0, async limit() { this.calls += 1; return { success: ok }; } });

  it('is its own, not the CourtListener relay’s', async () => {
    const lookup = limiter(false);
    const r = await token(post('/api/connect/google/token', { code: 'c', code_verifier: VERIFIER }), { ...ENV, LOOKUP_RATE: lookup }, 'google');
    assert.equal(r.status, 200, 'an exhausted lookup budget does not block a sign-in');
    assert.equal(lookup.calls, 0);
    const own = limiter(false);
    const limited = await refresh(post('/api/connect/google/refresh', { refresh_token: 'rt' }), { ...ENV, CONNECT_RATE: own }, 'google');
    assert.equal(limited.status, 429);
    assert.equal(own.calls, 1);
  });
});

describe('the refresh route', () => {
  beforeEach(stubFetch);

  it('exchanges a refresh token and returns the rotated one', async () => {
    reply = () => new Response(JSON.stringify({ access_token: 'at2', expires_in: 3600, refresh_token: 'rt2' }), { status: 200 });
    const r = await refresh(post('/api/connect/microsoft/refresh', { refresh_token: 'rt1' }), ENV, 'microsoft');
    assert.equal(r.status, 200);
    assert.deepEqual(await r.json(), { access_token: 'at2', expires_in: 3600, refresh_token: 'rt2' });
    assert.equal(sent[0].form.grant_type, 'refresh_token');
    assert.equal(sent[0].form.refresh_token, 'rt1');
    assert.ok(sent[0].form.scope.includes('offline_access'), 'Microsoft is told the scopes again');
    await refresh(post('/api/connect/google/refresh', { refresh_token: 'rt1' }), ENV, 'google');
    assert.equal(sent[1].form.scope, undefined, 'Google is not');
  });

  it('is absent where the deployment does not allow staying signed in, however it says so', async () => {
    for (const no of ['off', 'OFF', ' off\n', 'false', 'no', '0', false]) {
      const env = { ...ENV, CONNECT_REMEMBER: no };
      assert.equal(remember(env), false, JSON.stringify(no));
      const r = await refresh(post('/api/connect/google/refresh', { refresh_token: 'rt1' }), env, 'google');
      assert.equal(r.status, 404, JSON.stringify(no));
      // And the token route hands the page nothing it could keep.
      const t = await token(post('/api/connect/google/token', { code: 'c', code_verifier: VERIFIER }), env, 'google');
      assert.equal((await t.json()).refresh_token, undefined, JSON.stringify(no));
    }
    for (const yes of [undefined, '', 'on', true]) assert.equal(remember({ CONNECT_REMEMBER: yes }), true, String(yes));
    assert.equal(sent.filter((s) => s.form.grant_type === 'refresh_token').length, 0);
  });

  it('refuses a bad body and reports a dead token as 401', async () => {
    assert.equal((await refresh(post('/api/connect/google/refresh', {}), ENV, 'google')).status, 400);
    reply = () => new Response(JSON.stringify({ error: 'invalid_grant' }), { status: 400 });
    assert.equal((await refresh(post('/api/connect/google/refresh', { refresh_token: 'rt' }), ENV, 'google')).status, 401);
  });
});

describe('the revoke route', () => {
  beforeEach(stubFetch);

  it('carries a sign-out to Google, and exists for nobody else', async () => {
    reply = () => new Response('{}', { status: 200 });
    const r = await revoke(post('/api/connect/google/revoke', { token: 'rt' }), ENV);
    assert.equal(r.status, 200);
    assert.deepEqual(await r.json(), { revoked: true, status: 200 });
    assert.equal(sent[0].url, 'https://oauth2.googleapis.com/revoke');
    assert.equal(sent[0].form.token, 'rt');
    assert.equal(sent[0].form.client_secret, undefined, 'revocation needs no secret and gets none');
    assert.equal((await revoke(post('/api/connect/google/revoke', { token: 'rt' }), {})).status, 404);
    assert.equal((await revoke(post('/api/connect/google/revoke', {}), ENV)).status, 400);
  });

  it('spends the same budget as signing in', async () => {
    reply = () => new Response('{}', { status: 200 });
    const limiter = { calls: 0, async limit() { this.calls += 1; return { success: false }; } };
    const r = await revoke(post('/api/connect/google/revoke', { token: 'rt' }), { ...ENV, CONNECT_RATE: limiter });
    assert.equal(r.status, 429);
    assert.equal(limiter.calls, 1);
    assert.equal(sent.length, 0);
  });
});
