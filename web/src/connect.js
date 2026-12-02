/**
 * The connect broker: the Worker's part in signing a reader in to Google Drive or
 * Microsoft 365.
 *
 * A static page cannot hold an OAuth client secret — anything shipped to the browser is
 * public — so the secret lives here, as a Cloudflare secret, and the page asks this
 * Worker to exchange an authorisation code, or a refresh token, for an access token. That
 * is the whole of its part. It never sees a document, a file name or a listing: the page
 * fetches those from the provider's API directly, with the token this hands back.
 *
 * # What it holds
 *
 * Nothing. Every route here is stateless: a code or a refresh token comes in, the
 * provider's answer goes back with everything but the tokens and their lifetime stripped,
 * and nothing is cached, logged or written. A refresh token in transit is the closest this
 * Worker comes to a session, and it is in transit for one request.
 *
 * # What it is configured by
 *
 * Two flags, one per provider and both off by default: `CONNECT_GOOGLE = "on"` and
 * `CONNECT_MICROSOFT = "on"`. A provider is live only with its flag on *and* its client
 * bound — `GOOGLE_OAUTH_CLIENT_ID` / `GOOGLE_OAUTH_CLIENT_SECRET`, or `MS_OAUTH_CLIENT_ID` /
 * `MS_OAUTH_CLIENT_SECRET` with `MS_TENANT` (and `MS_AUTHORITY` / `MS_GRAPH` for a national
 * cloud) — so a secret left bound does not keep a provider on, and turning one off is a
 * variable, not a secret deletion. A provider that is off is not configured: its routes
 * answer 404, its status is `false`, and the page renders nothing for it — a fork or a local
 * `wrangler dev` behaves as the site did before any of this existed. `CONNECT_REMEMBER=off`
 * withholds the "stay signed in" choice from the page. `MS_DOWNLOAD_HOSTS` names the
 * tenant's `*.sharepoint.com` hosts the page may download from.
 */

const GOOGLE_AUTHORIZE = 'https://accounts.google.com/o/oauth2/v2/auth';
const GOOGLE_TOKEN = 'https://oauth2.googleapis.com/token';
const GOOGLE_REVOKE = 'https://oauth2.googleapis.com/revoke';
const GOOGLE_API = 'https://www.googleapis.com';
const GOOGLE_SCOPES = 'https://www.googleapis.com/auth/drive.readonly openid email profile';

const MS_AUTHORITY = 'https://login.microsoftonline.com';
const MS_GRAPH = 'https://graph.microsoft.com';
const MS_SCOPES = 'Files.Read.All Sites.Read.All openid profile email';

/** A code, a verifier and a redirect URI are a few hundred bytes; a refresh token a
 *  couple of kilobytes at most. Anything larger is not one of those. */
const MAX_BODY_BYTES = 8_192;

const json = (body, status, extra) =>
  new Response(JSON.stringify(body), {
    status,
    headers: { 'content-type': 'application/json; charset=utf-8', 'cache-control': 'no-store', ...extra },
  });

const set = (v) => typeof v === 'string' && v.trim().length > 0;

/** A feature flag: on only when it says so. Anything else — absent, empty, "off" — is off. */
const words = (v) => (typeof v === 'boolean' ? String(v) : typeof v === 'string' ? v.trim().toLowerCase() : '');

/** On only when a variable says so; a TOML `true` in `[vars]` counts. */
export const flag = (v) => ['on', 'true', '1', 'yes'].includes(words(v));

/** Which providers this deployment has switched on and has a client for. */
export const configured = (env) => ({
  google: flag(env.CONNECT_GOOGLE)
    && set(env.GOOGLE_OAUTH_CLIENT_ID) && set(env.GOOGLE_OAUTH_CLIENT_SECRET),
  microsoft: flag(env.CONNECT_MICROSOFT)
    && set(env.MS_OAUTH_CLIENT_ID) && set(env.MS_OAUTH_CLIENT_SECRET) && set(env.MS_TENANT),
});

export const available = (env) => {
  const c = configured(env);
  return c.google || c.microsoft;
};

/**
 * Whether the page may offer to keep a refresh token. On unless the deployment says no, in
 * any of the spellings `flag` reads as yes turned round — `off`, `false`, `0`, `no`, or a
 * TOML `false` — so that an organisation that meant to switch it off has.
 */
export const remember = (env) => !['off', 'false', '0', 'no'].includes(words(env.CONNECT_REMEMBER));

const graphHost = (env) => (set(env.MS_GRAPH) ? env.MS_GRAPH.replace(/\/+$/, '') : MS_GRAPH);
const authority = (env) => (set(env.MS_AUTHORITY) ? env.MS_AUTHORITY.replace(/\/+$/, '') : MS_AUTHORITY);

/** The API hosts the page fetches from, which the protocol crate builds requests against. */
export const hosts = (env) => ({ google_api: GOOGLE_API, microsoft_graph: graphHost(env) });

/**
 * The origins the content security policy lets the page connect to, beyond itself — and
 * only for the providers that are configured. Nothing configured, nothing added: the
 * header is byte-for-byte what it was before this file existed, and a test holds that.
 */
export function connectSources(env) {
  const c = configured(env);
  const out = [];
  if (c.google) out.push(GOOGLE_API);
  if (c.microsoft) {
    out.push(graphHost(env));
    // Graph hands the page a pre-authenticated download URL on the tenant's own host;
    // `fetch` must be allowed to reach it, and it is the deployment that knows the name.
    for (const raw of String(env.MS_DOWNLOAD_HOSTS ?? '').split(/\s+/).filter(Boolean)) {
      const h = raw.replace(/\/+$/, '');
      if (/^https:\/\/[a-z0-9.-]+$/i.test(h)) out.push(h);
    }
  }
  return out;
}

/** What the page asks at boot: which providers, their public ids, the choices, the hosts. */
export function status(env) {
  const c = configured(env);
  return json({
    google: c.google
      ? { clientId: env.GOOGLE_OAUTH_CLIENT_ID, authorize: GOOGLE_AUTHORIZE, scopes: GOOGLE_SCOPES }
      : false,
    microsoft: c.microsoft
      ? {
          clientId: env.MS_OAUTH_CLIENT_ID,
          authorize: `${authority(env)}/${encodeURIComponent(env.MS_TENANT)}/oauth2/v2.0/authorize`,
          scopes: MS_SCOPES,
        }
      : false,
    remember: remember(env),
    hosts: hosts(env),
  }, 200);
}

const backends = { google: true, microsoft: true };

/**
 * Only this deployment's own page may drive the broker. Without this, any site a reader
 * visits could post to it — a `text/plain` body needs no preflight — and spend the sign-in
 * budget of the reader's whole office, which shares one address, or make the Worker send
 * the client secret upstream on its behalf. A browser names the origin on every POST, and
 * the page always sends JSON, which a cross-site form or no-cors fetch cannot.
 */
function crossSite(request) {
  const origin = request.headers.get('origin');
  if (origin !== null && origin !== new URL(request.url).origin) return true;
  const site = request.headers.get('sec-fetch-site');
  if (site !== null && site !== 'same-origin') return true;
  const type = (request.headers.get('content-type') ?? '').split(';')[0].trim().toLowerCase();
  return type !== 'application/json';
}

async function readBody(request) {
  if (crossSite(request)) return { error: 'Only this site’s own page may call this.', status: 403 };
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
  if (typeof parsed !== 'object' || parsed === null) return { error: 'Expected a JSON object.' };
  return { body: parsed };
}

/** A string field of a bounded size and a plain character set, or nothing. */
function field(body, name, max, pattern = /^[\x21-\x7e]+$/) {
  const v = body[name];
  if (typeof v !== 'string' || v.length === 0 || v.length > max || !pattern.test(v)) return null;
  return v;
}

/** The one redirect URI this deployment registers: its own origin, `/oauth/callback`. */
export const redirectUri = (request) => new URL('/oauth/callback', request.url).toString();

/**
 * Its own budget, `CONNECT_RATE`, not the CourtListener relay's: a firm's staff often
 * share one egress address, and citation lookups spending the relay's twenty a minute
 * must not lock anyone out of signing in, nor the reverse.
 */
async function overRate(request, env) {
  if (!env.CONNECT_RATE) return null;
  const ip = request.headers.get('cf-connecting-ip') ?? 'unknown';
  const { success } = await env.CONNECT_RATE.limit({ key: ip });
  if (success) return null;
  return json({ error: 'Too many sign-in requests from this address. Try again shortly.' }, 429, {
    'retry-after': '60',
  });
}

function tokenEndpoint(env, backend) {
  return backend === 'google'
    ? GOOGLE_TOKEN
    : `${authority(env)}/${encodeURIComponent(env.MS_TENANT)}/oauth2/v2.0/token`;
}

function credentials(env, backend) {
  return backend === 'google'
    ? { client_id: env.GOOGLE_OAUTH_CLIENT_ID, client_secret: env.GOOGLE_OAUTH_CLIENT_SECRET }
    : { client_id: env.MS_OAUTH_CLIENT_ID, client_secret: env.MS_OAUTH_CLIENT_SECRET };
}

/**
 * Forward a token request with the secret added, and hand back only what the page may
 * hold: the access token, how long it lives, the refresh token if one was issued (and the
 * page asked to stay signed in — that was decided at authorisation, by the scopes), and
 * the scopes granted. An `id_token` is dropped: the page learns who signed in from the
 * API, with the access token, not from a claim this Worker would have to verify.
 */
async function exchange(env, backend, form) {
  let upstream;
  try {
    upstream = await fetch(tokenEndpoint(env, backend), {
      method: 'POST',
      headers: { 'content-type': 'application/x-www-form-urlencoded', accept: 'application/json' },
      body: new URLSearchParams({ ...form, ...credentials(env, backend) }),
      // Never carry the secret to somewhere else's server.
      redirect: 'manual',
    });
  } catch {
    return json({ error: `${backend} could not be reached.` }, 502);
  }
  if (upstream.status >= 300 && upstream.status < 400) {
    return json({ error: `${backend} redirected the request; not following it.` }, 502);
  }
  let answer;
  try {
    answer = await upstream.json();
  } catch {
    return json({ error: `${backend} answered with something other than JSON.` }, 502);
  }
  if (!upstream.ok || typeof answer?.access_token !== 'string') {
    const code = typeof answer?.error === 'string' ? answer.error : `HTTP ${upstream.status}`;
    // The one failure the page acts on by itself: the saved sign-in is dead. Everything
    // else is reported and left for the reader to retry.
    const dead = code === 'invalid_grant' || code === 'interaction_required' || code === 'invalid_token';
    return json({ error: code, description: typeof answer?.error_description === 'string' ? answer.error_description.slice(0, 200) : undefined }, dead ? 401 : 502);
  }
  const out = { access_token: answer.access_token, expires_in: Number(answer.expires_in) || 3600 };
  // Where the deployment keeps no sign-in, the page is not handed one to keep.
  if (typeof answer.refresh_token === 'string' && remember(env)) out.refresh_token = answer.refresh_token;
  if (typeof answer.scope === 'string') out.scope = answer.scope;
  return json(out, 200);
}

/** `POST /api/connect/{backend}/token`: an authorisation code, with its PKCE verifier. */
export async function token(request, env, backend) {
  if (!backends[backend] || !configured(env)[backend]) {
    return json({ error: `${backend} sign-in is not configured on this deployment.` }, 404);
  }
  const { body, error, status: refused } = await readBody(request);
  if (error) return json({ error }, refused ?? 400);
  const code = field(body, 'code', 2048);
  const verifier = field(body, 'code_verifier', 128, /^[A-Za-z0-9._~-]{43,128}$/);
  if (!code || !verifier) return json({ error: 'Expected {"code": "...", "code_verifier": "..."}.' }, 400);
  if (body.redirect_uri !== undefined && body.redirect_uri !== redirectUri(request)) {
    return json({ error: 'The redirect URI is not this deployment’s.' }, 400);
  }
  const limited = await overRate(request, env);
  if (limited) return limited;
  return exchange(env, backend, {
    grant_type: 'authorization_code',
    code,
    code_verifier: verifier,
    redirect_uri: redirectUri(request),
  });
}

/** `POST /api/connect/{backend}/refresh`: a refresh token for a new access token. */
export async function refresh(request, env, backend) {
  if (!backends[backend] || !configured(env)[backend]) {
    return json({ error: `${backend} sign-in is not configured on this deployment.` }, 404);
  }
  if (!remember(env)) return json({ error: 'Staying signed in is off on this deployment.' }, 404);
  const { body, error, status: refused } = await readBody(request);
  if (error) return json({ error }, refused ?? 400);
  const refreshToken = field(body, 'refresh_token', 4096);
  if (!refreshToken) return json({ error: 'Expected {"refresh_token": "..."}.' }, 400);
  const limited = await overRate(request, env);
  if (limited) return limited;
  const form = { grant_type: 'refresh_token', refresh_token: refreshToken };
  // Microsoft wants the scopes named again; Google refuses them on a refresh.
  if (backend === 'microsoft') form.scope = `${MS_SCOPES} offline_access`;
  return exchange(env, backend, form);
}

/**
 * `POST /api/connect/google/revoke`: end a saved sign-in at Google, so that a copy of the
 * token taken earlier stops working too. Microsoft has no per-token revocation, so there
 * is no such route for it and the page says what sign-out does there instead.
 */
export async function revoke(request, env) {
  if (!configured(env).google) return json({ error: 'Google sign-in is not configured on this deployment.' }, 404);
  const { body, error, status: refused } = await readBody(request);
  if (error) return json({ error }, refused ?? 400);
  const tok = field(body, 'token', 4096);
  if (!tok) return json({ error: 'Expected {"token": "..."}.' }, 400);
  const limited = await overRate(request, env);
  if (limited) return limited;
  try {
    const upstream = await fetch(GOOGLE_REVOKE, {
      method: 'POST',
      headers: { 'content-type': 'application/x-www-form-urlencoded' },
      body: new URLSearchParams({ token: tok }),
      redirect: 'manual',
    });
    // Google answers 200 for a live token and 400 for one already dead; both mean the
    // token no longer works, which is what the page wanted.
    return json({ revoked: upstream.status === 200, status: upstream.status }, 200);
  } catch {
    return json({ error: 'Google could not be reached.' }, 502);
  }
}
