/**
 * Signing in to a source, and holding what that leaves behind.
 *
 * Three sources — Google Drive, OneDrive, SharePoint — behind two sign-ins: Google's,
 * and one Microsoft sign-in that covers both of its. This module is the account layer
 * under the picker: which providers this deployment has a client for, who is signed in
 * to each, the access token in memory, the refresh token in storage when the reader asked
 * to stay signed in, and the two things every request needs — a live token, and the
 * answer to whether the token may go to that URL at all, which is decided in Rust.
 *
 * What it never does: hold a document, read an access token back from storage (there is
 * none there), or attach a token to a URL the protocol crate has not agreed to.
 */

export const SOURCES = [
  { id: 'google-drive', backend: 'google', label: 'Google Drive', mark: 'G' },
  { id: 'onedrive', backend: 'microsoft', label: 'OneDrive', mark: 'O' },
  { id: 'sharepoint', backend: 'microsoft', label: 'SharePoint', mark: 'S' },
];
export const BACKENDS = ['google', 'microsoft'];
export const CHANNEL = 'recite-connect';
export const storageKey = (backend) => `recite.connect.${backend}`;

/** The sign-in was refused or has ended; the caller shows the signed-out state. */
export class SignedOut extends Error {
  constructor(backend, message = 'signed out') {
    super(message);
    this.backend = backend;
    this.signedOut = true;
  }
}

/**
 * `localStorage`, when it can be had. A private window or blocked site data makes the
 * accessor throw, and a sign-in that only works where storage does would be wrong: the
 * fallback remembers for this page's lifetime and no longer.
 */
export function safeStorage(backing) {
  const memory = new Map();
  const real = () => {
    if (backing !== undefined) return backing;
    try { return globalThis.localStorage; } catch { return undefined; }
  };
  return {
    get(key) {
      try { const s = real(); if (s) return s.getItem(key); } catch { /* fall through */ }
      return memory.get(key) ?? null;
    },
    set(key, value) {
      try { const s = real(); if (s) { s.setItem(key, value); return true; } } catch { /* fall through */ }
      memory.set(key, value);
      return false;
    },
    remove(key) {
      try { const s = real(); if (s) s.removeItem(key); } catch { /* nothing to do */ }
      memory.delete(key);
    },
  };
}

const enc = (bytes) => btoa(String.fromCharCode(...bytes)).replace(/\+/g, '-').replace(/\//g, '_').replace(/=+$/, '');

/**
 * The account layer. Everything it reaches for is injectable so it can be run under
 * `node --test`: `fetch`, `storage`, `now`, `open` (the popup), `listen` (the callback
 * channel), `crypto`, `origin`, and `mayGo(url, backend)` — the protocol crate's
 * `token-may-go-to`, through the linter worker.
 */
export function createConnect({
  fetch = globalThis.fetch?.bind(globalThis),
  storage = safeStorage(),
  now = Date.now,
  // The popup is opened blank and at once, inside the reader's click, and only then sent
  // to the provider: a browser blocks a popup opened after an `await`, and Safari counts
  // the PKCE digest as one. A same-origin blank window may still be navigated by this
  // page; once it reaches the provider, the opener policy severs the handle — which is
  // why nothing below reads `popup.closed`, which then reports `true` for a window the
  // reader is still signing in to.
  open = () => globalThis.open('about:blank', 'recite-connect', 'popup,width=520,height=680'),
  navigate = (popup, url) => { popup.location.href = url; },
  listen = (handler) => {
    const ch = new BroadcastChannel(CHANNEL);
    ch.onmessage = (e) => handler(e.data);
    return () => ch.close();
  },
  crypto = globalThis.crypto,
  origin = globalThis.location?.origin ?? '',
  mayGo = async () => true,
  onChange = () => {},
  signInTimeoutMs = 5 * 60 * 1000,
} = {}) {
  /** Per backend: `{ access, expiresAt, refresh, account, remember }`. */
  const accounts = { google: null, microsoft: null };
  let status = null;

  const changed = () => onChange(snapshot());

  function snapshot() {
    return {
      status,
      accounts: Object.fromEntries(BACKENDS.map((b) => [b, accounts[b] ? {
        account: accounts[b].account, remember: accounts[b].remember, connected: true,
      } : null])),
    };
  }

  /** What was saved on this device, read once at boot. Never an access token. */
  function load() {
    for (const b of BACKENDS) {
      let raw;
      try { raw = JSON.parse(storage.get(storageKey(b)) ?? 'null'); } catch { raw = null; }
      if (raw && typeof raw.refresh === 'string' && raw.v === 1) {
        accounts[b] = { access: null, expiresAt: 0, refresh: raw.refresh, account: raw.account ?? null, remember: true };
      }
    }
  }

  function persist(b) {
    const a = accounts[b];
    if (a && a.remember && a.refresh) {
      storage.set(storageKey(b), JSON.stringify({ v: 1, refresh: a.refresh, account: a.account, at: now() }));
    } else {
      storage.remove(storageKey(b));
    }
  }

  /** Ask the deployment what it has. Once; the answer does not change while the page is open. */
  /**
   * Ask the deployment what it has. A good answer is kept for the page's life; a failed
   * one — offline, a 5xx — is not an answer, so it is neither kept (the next call asks
   * again) nor acted on: a saved sign-in is only ever cleared on the deployment's word
   * that the provider or the choice to stay signed in has gone, never on a network error.
   */
  async function probe() {
    if (status) return status;
    let answer = null;
    try {
      const r = await fetch('/api/connect/status');
      if (r.ok) answer = await r.json();
    } catch { /* unreachable: treated below as no answer */ }
    if (!answer || typeof answer !== 'object') {
      changed();
      return { google: false, microsoft: false, remember: false, unavailable: true };
    }
    status = answer;
    // A deployment that will not have credentials in storage: whatever was saved goes.
    if (!status.remember) {
      for (const b of BACKENDS) {
        if (accounts[b]) { accounts[b].remember = false; accounts[b].refresh = null; persist(b); }
      }
    }
    // A saved sign-in for a provider no longer configured is dead weight.
    for (const b of BACKENDS) {
      if (!status[b] && accounts[b]) { accounts[b] = null; storage.remove(storageKey(b)); }
    }
    changed();
    return status;
  }

  const configured = (b) => Boolean(status?.[b]);
  const connected = (b) => Boolean(accounts[b]);
  const account = (b) => accounts[b]?.account ?? null;
  const remembers = (b) => Boolean(accounts[b]?.remember);
  const sources = () => SOURCES.filter((s) => configured(s.backend));
  const connectedSources = () => SOURCES.filter((s) => connected(s.backend));
  const hosts = () => status?.hosts ?? { google_api: 'https://www.googleapis.com', microsoft_graph: 'https://graph.microsoft.com' };

  async function pkce() {
    const bytes = new Uint8Array(48);
    crypto.getRandomValues(bytes);
    const verifier = enc(bytes);
    const digest = new Uint8Array(await crypto.subtle.digest('SHA-256', new TextEncoder().encode(verifier)));
    const nonce = new Uint8Array(16);
    crypto.getRandomValues(nonce);
    return { verifier, challenge: enc(digest), state: enc(nonce) };
  }

  /** The provider's authorisation URL for this sign-in. */
  function authorizeUrl(b, { challenge, state, remember }) {
    const p = status[b];
    const scope = remember && b === 'microsoft' ? `${p.scopes} offline_access` : p.scopes;
    const u = new URL(p.authorize);
    u.search = new URLSearchParams({
      client_id: p.clientId,
      redirect_uri: `${origin}/oauth/callback`,
      response_type: 'code',
      scope,
      code_challenge: challenge,
      code_challenge_method: 'S256',
      state,
      ...(b === 'google' && remember ? { access_type: 'offline', prompt: 'consent' } : {}),
      // Microsoft can hand the code back in the fragment, which a browser never sends, so it
      // never reaches the Worker or its logs. Google's code flow has only the query.
      ...(b === 'microsoft' ? { response_mode: 'fragment' } : {}),
    }).toString();
    return u.toString();
  }

  /**
   * Wait for the callback page to post the code back. There is no watching the popup: the
   * opener policy severs the handle once it reaches the provider, and `closed` then reads
   * `true` for a window still in use. A reader who gives up presses Cancel, which aborts
   * `signal`; a sign-in nobody finishes times out.
   */
  function awaitCallback(state, signal) {
    return new Promise((resolve, reject) => {
      let done = false;
      const finish = (fn) => (v) => {
        if (done) return;
        done = true;
        stop();
        clearTimeout(timer);
        signal?.removeEventListener('abort', onAbort);
        fn(v);
      };
      const ok = finish(resolve);
      const fail = finish(reject);
      const onAbort = () => fail(new Error('The sign-in was cancelled.'));
      const stop = listen((msg) => {
        if (!msg || msg.type !== CHANNEL) return;
        if (msg.state !== state) return; // somebody else's sign-in, or a replay
        if (msg.error) fail(new Error(msg.error_description || msg.error));
        else ok(msg.code);
      });
      const timer = setTimeout(() => fail(new Error('The sign-in did not complete.')), signInTimeoutMs);
      if (signal?.aborted) onAbort();
      else signal?.addEventListener('abort', onAbort);
    });
  }

  async function broker(path, body) {
    const r = await fetch(path, {
      method: 'POST',
      headers: { 'content-type': 'application/json' },
      body: JSON.stringify(body),
    });
    let answer = {};
    try { answer = await r.json(); } catch { /* an empty or non-JSON answer */ }
    return { status: r.status, answer };
  }

  /** Who signed in, from the API, with the token that just arrived. */
  async function whoami(b, access) {
    const h = hosts();
    const url = b === 'google' ? `${h.google_api}/oauth2/v3/userinfo` : `${h.microsoft_graph}/v1.0/me`;
    if (!(await mayGo(url, b))) return null;
    try {
      const r = await fetch(url, { headers: { authorization: `Bearer ${access}`, accept: 'application/json' } });
      if (!r.ok) return null;
      const v = await r.json();
      return b === 'google'
        ? { name: v.name ?? v.email ?? '', email: v.email ?? '' }
        : { name: v.displayName ?? '', email: v.mail ?? v.userPrincipalName ?? '' };
    } catch {
      return null;
    }
  }

  /**
   * Sign in to a backend: the PKCE popup, the code exchange through the Worker, and
   * the account's name from the API. `remember` keeps the refresh token on this device.
   */
  async function signIn(b, { remember = true, signal } = {}) {
    // Before any `await`, so the browser still counts it as the reader's click.
    const popup = open();
    if (!popup) {
      throw new Error('The browser blocked the sign-in window. Allow pop-ups for this site and try again.');
    }
    const shut = () => { try { popup.close(); } catch { /* severed or gone: nothing to do */ } };
    let code;
    let verifier;
    let keep;
    try {
      await probe();
      if (!configured(b)) throw new Error(`${b} sign-in is not configured on this deployment.`);
      keep = remember && Boolean(status.remember);
      const p = await pkce();
      verifier = p.verifier;
      if (signal?.aborted) throw new Error('The sign-in was cancelled.');
      navigate(popup, authorizeUrl(b, { challenge: p.challenge, state: p.state, remember: keep }));
      code = await awaitCallback(p.state, signal);
    } catch (e) {
      shut();
      throw e;
    }
    const { status: st, answer } = await broker(`/api/connect/${b}/token`, {
      code, code_verifier: verifier, redirect_uri: `${origin}/oauth/callback`,
    });
    if (st !== 200 || typeof answer.access_token !== 'string') {
      throw new Error(answer.description || answer.error || `The sign-in could not be completed (${st}).`);
    }
    accounts[b] = {
      access: answer.access_token,
      expiresAt: now() + (Number(answer.expires_in) || 3600) * 1000,
      refresh: keep && typeof answer.refresh_token === 'string' ? answer.refresh_token : null,
      account: null,
      remember: keep,
    };
    accounts[b].account = await whoami(b, answer.access_token);
    persist(b);
    changed();
    return accounts[b].account;
  }

  /** A live access token for `b`, renewed through the saved refresh token when it can be. */
  async function token(b) {
    const a = accounts[b];
    if (!a) throw new SignedOut(b);
    if (a.access && a.expiresAt - now() > 60_000) return a.access;
    if (!a.refresh) {
      accounts[b] = null; persist(b); changed();
      throw new SignedOut(b, 'Your sign-in has expired.');
    }
    const { status: st, answer } = await broker(`/api/connect/${b}/refresh`, { refresh_token: a.refresh });
    if (st === 401 || st === 404) {
      accounts[b] = null; persist(b); changed();
      throw new SignedOut(b, 'Your saved sign-in has expired or was revoked.');
    }
    if (st !== 200 || typeof answer.access_token !== 'string') {
      throw new Error(answer.error || `The sign-in could not be renewed (${st}).`);
    }
    a.access = answer.access_token;
    a.expiresAt = now() + (Number(answer.expires_in) || 3600) * 1000;
    // Microsoft rotates: the new one replaces the old, which stops working.
    if (typeof answer.refresh_token === 'string') { a.refresh = answer.refresh_token; persist(b); }
    return a.access;
  }

  /** End a sign-in on this device, and at Google where that is possible. */
  async function signOut(b) {
    const a = accounts[b];
    accounts[b] = null;
    persist(b);
    changed();
    if (a?.refresh && b === 'google') {
      try { await broker('/api/connect/google/revoke', { token: a.refresh }); } catch { /* it is gone here regardless */ }
    }
  }

  /**
   * Make a protocol request. The bearer goes on only where the crate says it may; a
   * `401` on a bearer request is tried once more with a renewed token, and a second
   * `401` ends the sign-in. Returns `{ status, body, retry_after }` for a JSON request
   * and `{ status, bytes }` for a binary one.
   */
  /**
   * Make one request the Rust side asked for. A download is read up to `limit` bytes and
   * no further; what was read, and whether reading stopped, go back to Rust, which
   * decides what that means. Throttles are Rust's too: this never waits on its own.
   */
  async function send(request, { limit = Infinity, retried = false } = {}) {
    const headers = new Headers();
    for (const [k, v] of request.headers ?? []) headers.set(k, v);
    if (request.bearer) {
      if (!(await mayGo(request.url, request.backend))) {
        throw new Error(`recite will not send a ${request.backend} token to ${new URL(request.url).host}.`);
      }
      headers.set('authorization', `Bearer ${await token(request.backend)}`);
    }
    const r = await fetch(request.url, {
      method: request.method,
      headers,
      body: request.body ?? undefined,
      // A redirect is never followed with a bearer attached; the download URL carries none.
      redirect: request.bearer ? 'manual' : 'follow',
    });
    if (r.status === 401 && request.bearer && !retried && accounts[request.backend]) {
      accounts[request.backend].expiresAt = 0;
      return send(request, { limit, retried: true });
    }
    if (request.binary && r.ok) {
      const bytes = await readUpTo(r, limit);
      return bytes
        ? { status: r.status, bytes, bytesRead: bytes.byteLength }
        : { status: r.status, bytes: null, overLimit: true };
    }
    return { status: r.type === 'opaqueredirect' ? 302 : r.status, body: await r.text(), retry_after: r.headers.get('retry-after') ?? undefined };
  }

  /** The body, or `null` once it passes `limit` — the rest is never downloaded. */
  async function readUpTo(response, limit) {
    if (!response.body) {
      const all = new Uint8Array(await response.arrayBuffer());
      return all.byteLength > limit ? null : all;
    }
    const reader = response.body.getReader();
    const chunks = [];
    let total = 0;
    for (;;) {
      const { done, value } = await reader.read();
      if (done) break;
      total += value.byteLength;
      if (total > limit) { await reader.cancel(); return null; }
      chunks.push(value);
    }
    const out = new Uint8Array(total);
    let at = 0;
    for (const c of chunks) { out.set(c, at); at += c.byteLength; }
    return out;
  }

  load();
  return {
    probe, configured, connected, account, remembers, sources, connectedSources, hosts,
    signIn, signOut, token, send, snapshot,
  };
}
