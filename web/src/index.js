/**
 * recite-web — the Cloudflare Worker.
 *
 * It serves a static application and nothing else. There is no lint endpoint, no upload
 * handler, no storage binding: the linter is a WebAssembly module that runs in the
 * visitor's tab, so a document never becomes a request body. What the Worker does add is
 * the set of headers that make that guarantee enforceable from the outside — a content
 * security policy with no network origins the page may talk to, and cross-origin
 * isolation headers — plus cache-control tuned to the two kinds of file here: a 2.1 MB
 * WebAssembly binary that is content-addressed by its build, and an HTML shell that must
 * never be stale.
 *
 * There is one exception, and it is deliberately narrow. `/api/lookup` relays citation
 * triples to CourtListener so that a writer can check a citation against the database,
 * because a static page cannot hold an API key. It carries `410 U.S. 113` and nothing
 * else — see ./lookup.js, which enforces that — and it answers at all only where the
 * key is configured. The document still never becomes a request body.
 *
 * And a second, of the same shape. `/api/connect/…` exchanges an OAuth code or refresh
 * token for an access token, because a static page cannot hold a client secret either —
 * see ./connect.js. With it, the page fetches a brief out of Google Drive or SharePoint
 * *itself*, from the provider's API into the tab; the Worker sees the token once, in
 * transit, and the document never. Where a provider is configured, and only then, its
 * API host joins `connect-src` below.
 */

import { lookup, status } from './lookup.js';
import * as connect from './connect.js';

/**
 * `connect-src 'self'` and no other origin: the page may speak to this Worker and to
 * nothing else. That is what confines the CourtListener relay to a shape this
 * deployment controls — the browser cannot reach courtlistener.com directly even if
 * something in the page tried, so every outbound citation passes the validation in
 * ./lookup.js on the way.
 */
/**
 * The policy, for a deployment. `extra` is the provider API hosts the page may fetch a
 * document from — nothing when no provider is configured, in which case this is the
 * string it has always been, and `src/connect.test.js` holds it to that. Those hosts
 * accept writes too, so with a provider on, `connect-src` alone no longer proves nothing
 * leaves the page; `script-src 'self'` — no script but ours — is what does.
 */
export function cspFor(env = {}) {
  const extra = connect.connectSources(env);
  return [
    "default-src 'self'",
    "script-src 'self' 'wasm-unsafe-eval'",
    "style-src 'self'",
    "img-src 'self' data:",
    "font-src 'self'",
    ["connect-src 'self'", ...extra].join(' '),
    "worker-src 'self'",
    "form-action 'none'",
    "frame-ancestors 'none'",
    "base-uri 'none'",
    "object-src 'none'",
  ].join('; ');
}

const SECURITY_HEADERS = {
  'referrer-policy': 'no-referrer',
  'x-content-type-options': 'nosniff',
  'x-frame-options': 'DENY',
  'cross-origin-opener-policy': 'same-origin',
  'cross-origin-resource-policy': 'same-origin',
  // No sensor, no camera, and — the point of the exercise — no way to phone home.
  'permissions-policy': 'camera=(), microphone=(), geolocation=(), interest-cohort=()',
  'strict-transport-security': 'max-age=31536000; includeSubDomains',
};

/** The build stamps a hash into these paths, so they can be cached indefinitely. */
const IMMUTABLE = /^\/(pkg|assets)\/.+\.[0-9a-f]{8,}\.(js|css|wasm)$/;

/** The routes that take a body: the relay, and the connect broker's three. */
const CONNECT_ROUTE = /^\/api\/connect\/(google|microsoft)\/(token|refresh|revoke)$/;

export default {
  async fetch(request, env, ctx) {
    const url = new URL(request.url);
    const secure = (response) => withHeaders(response, env);

    // The relay, before the method check below: it is the one endpoint that takes a
    // POST. `secure` puts the same headers on its answers as on every asset.
    if (url.pathname === '/api/lookup') {
      if (request.method !== 'POST') {
        return secure(new Response('Method not allowed', { status: 405, headers: { allow: 'POST' } }));
      }
      return secure(await lookup(request, env, ctx));
    }
    if (url.pathname === '/api/lookup/status' && request.method === 'GET') {
      return secure(status(env));
    }
    if (url.pathname === '/api/connect/status' && request.method === 'GET') {
      return secure(connect.status(env));
    }
    const m = CONNECT_ROUTE.exec(url.pathname);
    if (m) {
      if (request.method !== 'POST') {
        return secure(new Response('Method not allowed', { status: 405, headers: { allow: 'POST' } }));
      }
      const [, backend, what] = m;
      if (what === 'token') return secure(await connect.token(request, env, backend));
      if (what === 'refresh') return secure(await connect.refresh(request, env, backend));
      if (backend === 'google') return secure(await connect.revoke(request, env));
      return secure(new Response('Not found', { status: 404 }));
    }
    // No other API surface exists, configured or not. `/__lookup/` is the synthetic keys
    // the relay caches answers under: same-origin URLs so that the Cache API will hold
    // them, and this is what stops one being fetched directly — knowing a citation list,
    // anyone could compute its key.
    if (url.pathname.startsWith('/api/') || url.pathname.startsWith('/__lookup/')) {
      return secure(new Response('Not found', { status: 404 }));
    }

    if (request.method !== 'GET' && request.method !== 'HEAD') {
      return secure(new Response('Method not allowed', { status: 405, headers: { allow: 'GET, HEAD' } }));
    }

    const asset = await env.ASSETS.fetch(request);
    const headers = new Headers(asset.headers);
    for (const [k, v] of Object.entries(SECURITY_HEADERS)) headers.set(k, v);
    headers.set('content-security-policy', cspFor(env));

    if (IMMUTABLE.test(url.pathname)) {
      headers.set('cache-control', 'public, max-age=31536000, immutable');
    } else if (asset.status === 200) {
      // Everything else is small and revalidates cheaply; a stale shell pointing at a
      // build that no longer exists is the one failure mode worth ruling out.
      headers.set('cache-control', 'public, max-age=0, must-revalidate');
    }

    return new Response(asset.body, {
      status: asset.status,
      statusText: asset.statusText,
      headers,
    });
  },
};

/** The security headers, on a response this Worker made rather than fetched. */
function withHeaders(response, env) {
  const out = new Response(response.body, response);
  for (const [k, v] of Object.entries(SECURITY_HEADERS)) out.headers.set(k, v);
  out.headers.set('content-security-policy', cspFor(env));
  return out;
}
