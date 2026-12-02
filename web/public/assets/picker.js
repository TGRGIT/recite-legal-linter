/**
 * The picker: one search over Google Drive, OneDrive and SharePoint, one browse view
 * for all three, and a pasted link recognised in the same field.
 *
 * Every decision about the protocol — which link is which document, what to ask each
 * API, what an answer means, how three stores' rows become one shape, how the merged
 * list is ranked, where a token may go — is made in Rust (`recite-connect`, through the
 * linter worker's `connect` op). This file is what the reader sees and presses: the
 * field, the chips, the tree, the rows, the keys, and the requests going out through
 * `connect.send` and coming back to be handed to Rust.
 *
 * The document travels from the provider's API into this tab and then into `onOpen`,
 * exactly as a dropped file does. recite's own server never sees it.
 */

import { el, clear, plural } from './dom.js';
import { SOURCES } from './connect.js';

const DEBOUNCE_MS = 200;
const MAX_ROWS = 100;

const PATHS = {
  doc: 'M4 1.5h5l3 3v10H4zM9 1.5v3h3M6 8h4M6 10.5h4',
  folder: 'M1.5 4.5h4l1.5 1.5h7.5v7h-13z',
  other: 'M2.5 2.5h11v11h-11zM2.5 6.5h11M6.5 2.5v11',
  search: 'M11.5 7a4.5 4.5 0 1 1-9 0 4.5 4.5 0 0 1 9 0zM10.5 10.5l3 3',
  clock: 'M8 3v5.5l3 2M14.5 8a6.5 6.5 0 1 1-13 0 6.5 6.5 0 0 1 13 0z',
  check: 'm3.5 8.5 3 3 6-7',
  warn: 'M14.5 8a6.5 6.5 0 1 1-13 0 6.5 6.5 0 0 1 13 0zM8 5v3.5M8 11h.01',
  shield: 'M8 1.5 13 3.5v4.2c0 3.2-2 5.8-5 6.8-3-1-5-3.6-5-6.8V3.5L8 1.5Zm-2.2 6.5 1.6 1.6L10.4 6.4',
  chevron: 'm6 4 4 4-4 4',
  external: 'M6 3h7v7M13 3 5 11',
  cross: 'M14.5 8a6.5 6.5 0 1 1-13 0 6.5 6.5 0 0 1 13 0zm-9-2.5 5 5m0-5-5 5',
};

/** An inline icon. `createElementNS`, because `el` builds HTML elements. */
export function icon(name, cls = 'ic') {
  const ns = 'http://www.w3.org/2000/svg';
  const svg = document.createElementNS(ns, 'svg');
  svg.setAttribute('viewBox', '0 0 16 16');
  svg.setAttribute('class', cls);
  svg.setAttribute('aria-hidden', 'true');
  const path = document.createElementNS(ns, 'path');
  path.setAttribute('d', PATHS[name]);
  svg.appendChild(path);
  return svg;
}

const sourceOf = (id) => SOURCES.find((s) => s.id === id);
const mark = (id, extra = '') => {
  const s = sourceOf(id);
  return el('span', { class: `sm sm-${s?.mark.toLowerCase() ?? 'x'} ${extra}`.trim(), text: s?.mark ?? '?', title: s?.label ?? id });
};
/** The 16 px source mark, for the results screen's source line and Settings. */
export const sourceMark = mark;
const backendHint = (backend) => (backend === 'google' ? 'google-drive' : 'onedrive');
const labelsOf = (ids) => {
  const names = ids.map((id) => sourceOf(id)?.label ?? id);
  if (names.length <= 1) return names.join('');
  return `${names.slice(0, -1).join(', ')} and ${names[names.length - 1]}`;
};

/** `14:02 today`, `Yesterday`, `Mon`, `9 Sep`, `9 Sep 2025`. */
export function when(iso, now = new Date()) {
  if (!iso) return '';
  const d = new Date(iso);
  if (Number.isNaN(d.getTime())) return '';
  const sameDay = (a, b) => a.getFullYear() === b.getFullYear() && a.getMonth() === b.getMonth() && a.getDate() === b.getDate();
  const hhmm = d.toLocaleTimeString(undefined, { hour: '2-digit', minute: '2-digit' });
  if (sameDay(d, now)) return `${hhmm} today`;
  const yesterday = new Date(now); yesterday.setDate(now.getDate() - 1);
  if (sameDay(d, yesterday)) return 'Yesterday';
  const days = (now - d) / 86_400_000;
  if (days < 6 && days > 0) return d.toLocaleDateString(undefined, { weekday: 'short' });
  return d.toLocaleDateString(undefined, { day: 'numeric', month: 'short', ...(d.getFullYear() !== now.getFullYear() ? { year: 'numeric' } : {}) });
}

/** The name with the query's words emphasised — once, in Rust's ranking order's list. */
function highlighted(name, terms) {
  if (!terms.length) return [name];
  const re = new RegExp(`(${terms.map((t) => t.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')).join('|')})`, 'ig');
  return name.split(re).map((part, i) => (i % 2 === 1 ? el('mark', { text: part }) : part));
}

export function formatSize(n) {
  if (n === undefined || n === null) return '';
  if (n < 1024) return `${n} B`;
  if (n < 1024 * 1024) return `${Math.round(n / 1024)} KB`;
  return `${(n / (1024 * 1024)).toFixed(n < 10 * 1024 * 1024 ? 1 : 0)} MB`;
}

/**
 * `root` is the `<dialog>`; `connect` the account layer; `call` the linter worker;
 * `onOpen({ name, bytes, provenance, entry })` receives a fetched document; `maxBytes`
 * is the page's size limit, which Rust checks against the listing before a download and
 * against what was read after one.
 */
export function createPicker({ root, connect, call, onOpen, maxBytes, onStatus = () => {} }) {
  const rust = (op, args) => call('connect', { op, args });
  const state = {
    query: '',
    mode: 'recent',           // recent | search | browse | link
    filter: 'all',            // all | a source id
    search: fresh(),
    recent: fresh(),
    browse: { trail: [], listing: [], loading: false, error: null },
    link: { loading: false, entry: null, refused: null, locator: null },
    refusal: null,            // { refused, message, entry } shown instead of the list
    sheet: null,              // a backend being connected
    menu: null,               // a backend whose account menu is open
    busy: null,               // 'Opening …' while a document is fetched
    sel: 0,
    roots: { key: '', entries: [] },
  };
  // One counter per lane, so that starting one kind of work never strands another: a
  // search is superseded only by a newer search (or recent list, or link), a listing only
  // by a newer listing, and an open by a newer open, by closing the picker, or by the
  // reader going somewhere else. Each lane clears its own "…" state when it ends,
  // however it ends.
  let viewSeq = 0;
  let browseSeq = 0;
  let openSeq = 0;
  let debounce = null;
  /** The sign-in in flight, so Cancel and closing the picker can end it. */
  let pending = null;

  function fresh() { return { groups: {}, pending: new Set(), failed: {}, merged: [], startedAt: 0, tookMs: 0 }; }

  // ── the frame ─────────────────────────────────────────────────────────────
  const input = el('input', {
    // `text`, not `search`: a search field answers Escape by clearing itself and keeps the
    // key, so the dialog would not close on the one key everyone presses to close it.
    class: 'pk-input', type: 'text', spellcheck: 'false', autocomplete: 'off',
    'aria-label': 'Search your documents, or paste a link',
    oninput: () => setQuery(input.value),
    onkeydown: onKey,
  });
  const clearBtn = el('button', { type: 'button', class: 'pk-clear icon-btn', 'aria-label': 'Clear', onclick: () => { input.value = ''; setQuery(''); input.focus(); } }, icon('cross'));
  const filters = el('div', { class: 'pk-filters' });
  const nav = el('nav', { class: 'pk-nav', 'aria-label': 'Browse' });
  const statusLine = el('div', { class: 'pk-status' });
  const content = el('div', { class: 'pk-content' });
  const main = el('div', { class: 'pk-main' }, statusLine, content);
  clear(root).append(
    el('div', { class: 'pk-search' }, icon('search'), input, clearBtn,
      el('button', { type: 'button', class: 'btn btn-quiet btn-small pk-close', onclick: () => root.close() }, 'Close', el('kbd', { text: 'esc' }))),
    filters,
    el('div', { class: 'pk-body' }, nav, main),
    el('div', { class: 'pk-foot' },
      el('span', { class: 'keys' },
        el('span', {}, el('kbd', { text: '↑' }), el('kbd', { text: '↓' }), ' move'),
        el('span', {}, el('kbd', { text: '↵' }), ' open'),
        el('span', {}, el('kbd', { text: '←' }), ' up a level'),
      ),
      el('span', { class: 'priv' }, icon('shield'), 'Documents travel from their source to this tab. recite’s server never sees one.'),
    ),
  );
  root.addEventListener('close', () => { pending?.abort(); pending = null; state.menu = null; state.sheet = null; cancelOpen(); });
  root.addEventListener('click', (e) => { if (state.menu && !e.target.closest('.acct')) { state.menu = null; renderFilters(); } });

  // ── helpers over the account layer and Rust ───────────────────────────────
  const connectedIds = () => connect.connectedSources().map((s) => s.id);
  const configuredIds = () => connect.sources().map((s) => s.id);
  const hosts = () => connect.hosts();

  const limits = () => ({ max_bytes: maxBytes, read_pdf: true });

  /** The answer to a request, in the shape Rust reads. */
  function answerOf(got) {
    return {
      status: got.status,
      body: got.body ?? '',
      retry_after: got.retry_after,
      bytes_read: got.bytesRead,
      over_limit: got.overLimit ?? false,
    };
  }

  /**
   * Drive a machine Rust started (`open-entry`, `open-link`, `list`) to its end: make the
   * request it asks for, sit out the wait it asks for, hand back the answer, and repeat.
   * Every decision — the order, the pages, the throttle budget, what a status means — is
   * Rust's; this is the socket and the timer. Resolves with what the machine came to and
   * the bytes of the last answer; throws with `.refused` on a refusal. `stale()` says
   * the reader has moved on, and the machine is dropped where it stands.
   */
  async function drive(started, stale = () => false) {
    let { held, step } = started;
    let got = null;
    for (;;) {
      if (step.refused) throw refusalError(step);
      if ('done' in step) return { done: step.done, bytes: got?.bytes ?? null };
      let request = step.send;
      if (step.wait) {
        await new Promise((resolve) => setTimeout(resolve, step.wait.ms));
        request = step.wait.request;
      }
      if (stale()) return null;
      got = await connect.send(request, { limit: maxBytes });
      if (stale()) return null;
      ({ held, step } = await rust('feed', { held, answer: answerOf(got) }));
    }
  }

  /** Run a search or recent request and read its rows in Rust. */
  async function fetchEntries(request, { hint }) {
    const got = await connect.send(request);
    const res = await rust('parse-entries', { backend: request.backend, hint, url: request.url, answer: answerOf(got) });
    if (res.refused) throw refusalError(res);
    return res.ok;
  }

  function refusalError(res) {
    const e = new Error(res.message ?? 'refused');
    e.refused = res.refused;
    return e;
  }

  const failureText = (backend, e) => {
    const label = backend === 'google' ? 'Google Drive' : 'Microsoft';
    if (e?.signedOut) return `Your ${label} sign-in has expired or was revoked.`;
    return `${label} did not answer${e?.message ? `: ${e.message}` : '.'}`;
  };

  // ── loading: recent, search, browse, link ─────────────────────────────────
  async function fanOut(bucket, op, extra, query) {
    const ids = connectedIds();
    ++viewSeq;
    cancelOpen();
    const b = fresh();
    b.startedAt = performance.now();
    state[bucket] = b;
    render();
    if (ids.length === 0) return;
    const requests = await rust(op, { ...extra, sources: ids, hosts: hosts() });
    // The bucket is this call's own: a newer search replaces it, and only then is it stale.
    const current = () => state[bucket] === b;
    if (!current()) return;
    for (const req of requests) {
      b.pending.add(req.backend);
      fetchEntries(req, { hint: backendHint(req.backend) })
        .then((listing) => { b.groups[req.backend] = listing.entries; })
        .catch((e) => { b.failed[req.backend] = failureText(req.backend, e); if (e?.signedOut) renderFilters(); })
        .finally(async () => {
          // Always settle the bucket, whatever the reader did meanwhile: coming back to it
          // must not find a source "still answering" that answered long ago.
          b.pending.delete(req.backend);
          b.merged = await rust('merge', { groups: Object.values(b.groups), query });
          b.tookMs = performance.now() - b.startedAt;
          if (current()) { state.sel = 0; render(); }
        });
    }
    render();
  }

  const loadRecent = () => fanOut('recent', 'recent', {}, '');
  const runSearch = (q) => fanOut('search', 'search', { query: q }, q);

  async function resolveLink(text, locator) {
    const seq = ++viewSeq;
    cancelOpen();
    state.mode = 'link';
    state.link = { loading: true, entry: null, refused: null, locator };
    render();
    const stale = () => seq !== viewSeq || state.mode !== 'link';
    try {
      // Say what the link names, and download nothing until the reader opens it.
      const out = await drive(await rust('open-link', { locator, describe: true, hosts: hosts(), limits: limits() }), stale);
      if (!out || stale()) return;
      if (out.done.what === 'folder') { state.link.loading = false; input.value = ''; state.query = ''; browseTo(out.done.entry, { reset: true }); return; }
      state.link = { loading: false, entry: out.done.entry, refused: null, locator };
    } catch (e) {
      if (stale()) return;
      const backend = locator.kind === 'microsoft-link' ? 'microsoft' : 'google';
      const refused = e.refused
        ? { refused: e.refused, message: e.message }
        : { refused: { reason: e.signedOut ? 'unauthorized' : 'upstream' }, message: failureText(backend, e) };
      state.link = { loading: false, entry: null, refused, locator };
      if (e?.signedOut) renderFilters();
    }
    state.sel = 0;
    render();
  }

  async function browseTo(entry, { reset = false } = {}) {
    if (!entry?.place) return;
    const seq = ++browseSeq;
    cancelOpen();
    state.mode = 'browse';
    state.refusal = null;
    state.browse.trail = reset ? [entry] : [...state.browse.trail, entry];
    state.browse.listing = [];
    state.browse.loading = true;
    state.browse.error = null;
    state.sel = 0;
    render();
    const stale = () => seq !== browseSeq;
    try {
      // Every page, up to Rust's limit: a library of 300 filings lists as one folder does.
      // The children sit under this folder wherever it was reached from — a search, a
      // link or the tree — so the path is the folder's own, not the breadcrumb trail's.
      const { place, source } = entry;
      const path = isRoot(entry) ? [] : [...(entry.path ?? []), entry.name];
      const out = await drive(await rust('list', { place, source, path, hosts: hosts(), limits: limits() }), stale);
      if (!out || stale()) return;
      state.browse.listing = out.done.entries;
    } catch (e) {
      if (stale()) return;
      state.browse.error = e.refused ? e.message : failureText(entry.source === 'google-drive' ? 'google' : 'microsoft', e);
      if (e?.signedOut) renderFilters();
    }
    state.browse.loading = false;
    render();
  }

  function up() {
    if (state.mode !== 'browse' || state.browse.trail.length < 2) return;
    const trail = state.browse.trail.slice(0, -1);
    state.browse.trail = trail.slice(0, -1);
    browseTo(trail[trail.length - 1]);
  }

  function setQuery(text) {
    state.query = text;
    state.refusal = null;
    clearTimeout(debounce);
    const q = text.trim();
    if (q === '') {
      state.mode = state.browse.trail.length ? 'browse' : 'recent';
      if (state.mode === 'recent') loadRecent(); else render();
      return;
    }
    debounce = setTimeout(async () => {
      const locator = await rust('locator', { text: q });
      if (state.query.trim() !== q) return;
      if (locator) resolveLink(q, locator);
      else { state.mode = 'search'; runSearch(q); }
    }, DEBOUNCE_MS);
  }

  // ── opening a document ────────────────────────────────────────────────────
  /**
   * `refresh` fetches the entry's metadata afresh first: its revision and modified time,
   * so that the report says which revision it read, and — for Microsoft — a new download
   * URL, since Graph's lasts about an hour. A Microsoft row is always re-read before it is
   * downloaded for the same reason: a listing can sit on screen longer than its URLs live.
   */
  async function openEntry(entry, { refresh = false } = {}) {
    if (!entry) return 'cancelled';
    // A folder from a search, the recent list or a link starts a new trail; one from the
    // tree goes one level down it.
    if (entry.kind === 'folder') { browseTo(entry, { reset: state.mode !== 'browse' }); return 'cancelled'; }
    const seq = ++openSeq;
    state.busy = `Opening ${entry.name}…`;
    state.refusal = null;
    render();
    const stale = () => seq !== openSeq;
    try {
      // Rust decides whether to read the entry again first (always for Microsoft, whose
      // download URLs expire; on `refresh` for Google) and refuses what it must.
      const out = await drive(await rust('open-entry', { entry, refresh, hosts: hosts(), limits: limits() }), stale);
      if (!out || stale()) return 'cancelled';
      state.busy = null;
      if (out.done.what === 'folder') { browseTo(out.done.entry, { reset: state.mode !== 'browse' }); return 'cancelled'; }
      onOpen({
        name: out.done.file_name,
        bytes: out.bytes,
        entry: out.done.entry,
        provenance: { ...out.done.provenance, fetched_at: new Date().toISOString() },
      });
      root.close();
      return 'opened';
    } catch (err) {
      if (stale()) return 'cancelled';
      state.busy = null;
      state.refusal = {
        refused: err.refused ?? { reason: err.signedOut ? 'unauthorized' : 'upstream' },
        message: err.refused ? err.message : (err.signedOut ? failureText(entry.source === 'google-drive' ? 'google' : 'microsoft', err) : err.message),
        entry,
      };
      if (err?.signedOut) renderFilters();
      render();
      return 'refused';
    }
  }

  /** Abandon the open in flight, if any: its answer, when it comes, is dropped. */
  function cancelOpen() {
    openSeq += 1;
    state.busy = null;
  }

  const isRoot = (e) => state.roots.entries.some((r) => r.id === e.id && r.source === e.source);

  // ── rendering ─────────────────────────────────────────────────────────────
  function bucket() { return state.mode === 'search' ? state.search : state.recent; }

  function visibleRows() {
    if (state.mode === 'browse') return state.browse.listing.filter((e) => state.filter === 'all' || e.source === state.filter);
    if (state.mode === 'link') return state.link.entry ? [state.link.entry] : [];
    return bucket().merged.filter((e) => state.filter === 'all' || e.source === state.filter).slice(0, MAX_ROWS);
  }

  function render() { renderFilters(); renderNav(); renderMain(); }

  function counts() {
    const rows = state.mode === 'browse' ? state.browse.listing : (state.mode === 'link' ? [] : bucket().merged);
    const c = { all: rows.length };
    for (const r of rows) c[r.source] = (c[r.source] ?? 0) + 1;
    return c;
  }

  function renderFilters() {
    clear(filters);
    const configured = configuredIds();
    if (!configured.length) return;
    const c = counts();
    const chip = (id, label, marks, n, on, onclick, hollow = false) =>
      el('button', {
        type: 'button', class: `src${on ? ' is-on' : ''}${hollow ? ' off' : ''}`, onclick,
        'aria-pressed': String(on),
      }, marks, label, n !== undefined ? el('span', { class: 'n', text: String(n) }) : null);
    const connected = connectedIds();
    filters.append(chip('all', 'All sources', el('span', { class: 'marks' }, connected.map((id) => mark(id, 'xs'))), c.all,
      state.filter === 'all', () => { state.filter = 'all'; state.sel = 0; render(); }));
    for (const id of configured) {
      const s = sourceOf(id);
      if (connected.includes(id)) {
        filters.append(chip(id, s.label, mark(id), c[id] ?? 0, state.filter === id, () => { state.filter = state.filter === id ? 'all' : id; state.sel = 0; render(); }));
      } else {
        filters.append(chip(id, `${s.label} · connect`, mark(id, 'off'), undefined, false, () => openSheet(s.backend), true));
      }
    }
    // Who is signed in, at the end of the row, one chip per sign-in.
    const acctRow = el('span', { class: 'accts' });
    for (const b of ['google', 'microsoft']) {
      if (!connect.connected(b)) continue;
      const a = connect.account(b);
      const name = a?.name || a?.email || (b === 'google' ? 'Google' : 'Microsoft');
      const initials = name.split(/\s+/).map((w) => w[0]).join('').slice(0, 2).toUpperCase();
      const chipEl = el('span', { class: 'acct', 'aria-haspopup': 'menu' },
        el('button', { type: 'button', class: 'acct-btn', onclick: (e) => { e.stopPropagation(); state.menu = state.menu === b ? null : b; renderFilters(); } },
          el('span', { class: 'avatar', text: initials }), el('b', { text: name }), icon('chevron', 'ic chev')),
        state.menu === b ? el('div', { class: 'menu', role: 'menu' },
          el('p', {}, el('b', { text: name }), a?.email ? el('br') : null, a?.email ?? ''),
          el('p', {}, `Signed in with ${b === 'google' ? 'Google' : 'Microsoft'}${b === 'microsoft' ? ' — OneDrive and SharePoint' : ''}. `,
            el('b', { text: connect.remembers(b) ? 'This device stays signed in.' : 'Signed in for this tab only.' })),
          el('div', { class: 'row' },
            el('span', { class: 'fine', text: b === 'google'
              ? 'Sign out removes the saved sign-in from this browser and revokes it with Google.'
              : 'Sign out removes the saved sign-in from this browser. Microsoft lets it expire on its own.' }),
            el('button', { type: 'button', class: 'btn btn-small', onclick: () => signOut(b) }, 'Sign out')),
        ) : null);
      acctRow.append(chipEl);
    }
    filters.append(acctRow);
  }

  function renderNav() {
    clear(nav);
    const configured = connect.sources();
    nav.append(el('h4', { text: 'Here' }));
    if (state.mode === 'search' || state.mode === 'link') {
      nav.append(navItem(icon('search'), state.mode === 'link' ? 'This link' : 'Search results', true, () => {}));
    }
    nav.append(navItem(icon('clock'), 'Recent', state.mode === 'recent', () => { input.value = ''; state.query = ''; state.browse.trail = []; state.mode = 'recent'; loadRecent(); input.focus(); }));
    nav.append(el('h4', { text: 'Browse' }));
    const connected = connectedIds();
    for (const s of configured) {
      nav.append(navItem(mark(s.id, connected.includes(s.id) ? '' : 'off'), s.label, false, connected.includes(s.id) ? null : () => openSheet(s.backend),
        connected.includes(s.id) ? null : el('span', { class: 'connect', text: 'Connect' })));
      if (!connected.includes(s.id)) continue;
      for (const r of state.roots.entries.filter((e) => e.source === s.id)) {
        const on = state.mode === 'browse' && state.browse.trail[0]?.id === r.id;
        nav.append(navItem(null, r.name, on, () => browseTo(r, { reset: true }), null, 'sub'));
      }
    }
  }

  function navItem(glyph, label, on, onclick, trailing = null, extra = '') {
    return el('button', {
      type: 'button', class: `nav-item${on ? ' is-on' : ''} ${extra}`.trim(), onclick: onclick ?? undefined,
      disabled: !onclick,
    }, glyph, el('span', { class: 'lbl', text: label }), trailing);
  }

  function renderMain() {
    clear(statusLine);
    clear(content);
    statusLine.className = 'pk-status';
    if (state.sheet) { statusLine.hidden = true; content.append(renderSheet(state.sheet)); return; }
    statusLine.hidden = false;
    if (!configuredIds().length) {
      statusLine.append('No source is configured on this deployment.');
      return;
    }
    if (state.busy) {
      statusLine.append(el('span', { class: 'spin' }), state.busy);
      return;
    }
    if (state.refusal) {
      statusLine.append(mark(state.refusal.entry?.source ?? connectedIds()[0] ?? 'google-drive'), ` ${sourceOf(state.refusal.entry?.source)?.label ?? ''}`);
      content.append(renderRefusal(state.refusal.refused, state.refusal.message, state.refusal.entry));
      return;
    }
    if (state.mode === 'browse') return renderBrowse();
    if (state.mode === 'link') return renderLink();
    renderList();
  }

  function renderList() {
    const b = bucket();
    const ids = connectedIds();
    const rows = visibleRows();
    const failedBackends = Object.keys(b.failed);
    if (!ids.length) {
      statusLine.append('Connect a source to search it, or paste a link.');
      content.append(el('div', { class: 'empty' }, el('b', { text: 'Nothing is connected yet' }),
        `Sign in to ${labelsOf(configuredIds())} and their documents appear here.`));
      return;
    }
    if (failedBackends.length) {
      statusLine.classList.add('warn');
      statusLine.append(icon('warn'));
      for (const bk of failedBackends) {
        statusLine.append(el('b', { text: b.failed[bk] }), ' ');
      }
      if (rows.length) statusLine.append(`Showing ${plural(rows.length, 'result')} from the rest. `);
      statusLine.append(el('span', { class: 'end' }, ...failedBackends.map((bk) =>
        el('button', { type: 'button', class: 'linkish', onclick: () => (connect.connected(bk) ? (state.mode === 'search' ? runSearch(state.query.trim()) : loadRecent()) : openSheet(bk)) },
          connect.connected(bk) ? `Retry ${bk === 'google' ? 'Google Drive' : 'Microsoft'}` : `Sign in to ${bk === 'google' ? 'Google' : 'Microsoft'} again`))));
    } else if (b.pending.size) {
      statusLine.append(el('span', { class: 'spin' }), el('b', { text: state.mode === 'search' ? `${plural(b.merged.length, 'result')} so far` : 'Recent' }),
        ` · ${labelsOf([...b.pending].map(backendHint))} ${b.pending.size === 1 ? 'is' : 'are'} still answering`);
    } else if (state.mode === 'search') {
      statusLine.append(el('b', { text: b.merged.length ? plural(b.merged.length, 'result') : 'No results' }),
        ` across ${labelsOf(ids)} · ${(b.tookMs / 1000).toFixed(1)} s`);
    } else {
      statusLine.append(el('b', { text: 'Recent' }), ` across ${labelsOf(ids)}`);
    }
    if (!rows.length && !b.pending.size) {
      content.append(el('div', { class: 'empty' },
        el('b', { text: state.mode === 'search' ? `Nothing matches “${state.query.trim()}”` : 'Nothing recent' }),
        state.mode === 'search' ? 'Every connected source answered. Try fewer words, or browse a folder on the left.' : 'Documents you open in these sources will appear here.'));
      return;
    }
    const list = el('ul', { class: 'rows', role: 'listbox' });
    const terms = state.mode === 'search' ? state.query.trim().toLowerCase().split(/\s+/).filter(Boolean) : [];
    rows.forEach((e, i) => list.append(row(e, i, terms)));
    for (const bk of b.pending) { void bk; list.append(ghost(), ghost()); }
    content.append(list);
  }

  function renderBrowse() {
    const trail = state.browse.trail;
    const first = trail[0];
    const crumbs = el('div', { class: 'crumbs' }, mark(first.source));
    trail.forEach((t, i) => {
      if (i > 0) crumbs.append(icon('chevron'));
      const last = i === trail.length - 1;
      crumbs.append(last ? el('b', { text: t.name }) : el('button', { type: 'button', class: 'crumb-btn', text: t.name, onclick: () => { state.browse.trail = trail.slice(0, i); browseTo(t); } }));
    });
    const rows = visibleRows();
    const folders = rows.filter((e) => e.kind === 'folder').length;
    crumbs.append(el('span', { class: 'end', text: state.browse.loading ? 'Listing…' : `${plural(folders, 'folder')} · ${plural(rows.length - folders, 'document')}` }));
    statusLine.hidden = true;
    content.append(crumbs);
    if (state.browse.error) {
      content.append(el('div', { class: 'pk-status warn' }, icon('warn'), el('b', { text: state.browse.error })));
      return;
    }
    const list = el('ul', { class: 'rows', role: 'listbox' });
    if (state.browse.loading) { list.append(ghost(), ghost(), ghost()); }
    else if (!rows.length) { content.append(el('div', { class: 'empty' }, el('b', { text: 'Nothing here' }), 'This folder holds no documents recite reads.')); return; }
    rows.forEach((e, i) => list.append(row(e, i, [], { browse: true })));
    content.append(list);
  }

  function renderLink() {
    const { loading, entry, refused, locator } = state.link;
    const hint = locator?.kind === 'microsoft-link' ? 'sharepoint' : 'google-drive';
    statusLine.append(mark(entry?.source ?? hint), loading ? ' Resolving the link…' : ` A ${sourceOf(entry?.source ?? hint)?.label ?? ''} link`);
    if (loading) { statusLine.prepend(el('span', { class: 'spin' })); return; }
    if (refused) { content.append(renderRefusal(refused.refused, refused.message, null)); return; }
    if (!entry) return;
    const card = el('div', { class: `card${state.sel === 0 ? ' is-sel' : ''}` },
      icon(entry.kind === 'folder' ? 'folder' : (entry.readable === false || entry.kind === 'other' ? 'other' : 'doc')),
      el('span', { class: 'name', text: entry.name }),
      el('span', { class: 'path' }, mark(entry.source), (entry.path?.length ? entry.path : [sourceOf(entry.source)?.label ?? '']).join(' › ')),
      el('span', { class: 'meta', text: [kindLabel(entry), formatSize(entry.size), entry.modified ? `changed ${when(entry.modified)}${entry.modified_by ? ` by ${entry.modified_by}` : ''}` : '', entry.revision ? 'revision known' : ''].filter(Boolean).join(' · ') }),
      el('span', { class: 'act' }, el('button', { type: 'button', class: 'btn btn-primary', onclick: () => openEntry(entry) }, 'Open', el('kbd', { class: 'inbtn', text: '↵' }))));
    content.append(card, el('div', { class: 'empty small', text: 'A link to a folder or a library lists it here instead.' }));
  }

  const kindLabel = (e) => ({ docx: e.google_doc ? 'Google Doc' : 'Word', pdf: 'PDF', markdown: 'Markdown', 'plain-text': 'Text', folder: 'Folder', other: 'Not a document recite reads' })[e.kind] ?? '';

  function row(e, i, terms, { browse = false } = {}) {
    const dim = e.kind === 'other';
    const sub = browse
      ? (e.kind === 'folder' ? '' : [kindLabel(e), formatSize(e.size)].filter(Boolean).join(' · '))
      : (e.path?.length ? e.path.join(' › ') : (sourceOf(e.source)?.label ?? ''));
    const whenText = [when(e.modified), e.modified_by].filter(Boolean).join(' · ');
    return el('li', {
      class: `row${e.kind === 'folder' ? ' folder' : ''}${dim ? ' dim' : ''}${state.sel === i ? ' is-sel' : ''}`,
      role: 'option', 'aria-selected': String(state.sel === i), dataset: { i: String(i) },
      onclick: () => { state.sel = i; openEntry(e); },
      onmousemove: () => { if (state.sel !== i) { state.sel = i; markSelection(); } },
    },
      icon(e.kind === 'folder' ? 'folder' : (dim ? 'other' : 'doc')),
      el('span', { class: 'name' }, ...highlighted(e.name, terms)),
      el('span', { class: 'path', text: sub }),
      el('span', { class: 'when', text: whenText }),
      mark(e.source));
  }

  const ghost = () => el('li', { class: 'ghost', 'aria-hidden': 'true' }, el('i'), el('i'), el('i'), el('i'));

  function markSelection() {
    for (const li of content.querySelectorAll('.row')) {
      const on = Number(li.dataset.i) === state.sel;
      li.classList.toggle('is-sel', on);
      li.setAttribute('aria-selected', String(on));
      if (on) li.scrollIntoView({ block: 'nearest' });
    }
  }

  function renderRefusal(refused, message, entry) {
    const reason = refused?.reason ?? 'upstream';
    const tone = ['no-access', 'unauthorized', 'not-found'].includes(reason) ? 'error' : (['upstream', 'bad-answer', 'redirected', 'throttled'].includes(reason) ? '' : 'warn');
    const title = {
      'no-access': 'You don’t have access to this document.',
      unauthorized: 'Your sign-in has expired or was revoked.',
      'not-found': 'Nothing is at that link.',
      'not-a-document': `${refused.name} is ${refused.what}.`,
      'too-large': `${refused.name} is ${formatSize(refused.size)}; the limit is ${formatSize(refused.limit)}.`,
      'export-too-large': `${refused.name || entry?.name || 'This document'} is too large for Google to export.`,
      'wrong-kind': `${refused.name} is not ${refused.wanted}.`,
      'not-read-here': `${refused.name} cannot be read here.`,
      throttled: 'The service asked recite to wait.',
      redirected: 'The service redirected the request.',
    }[reason] ?? 'The document could not be opened.';
    const body = {
      'no-access': `${entry ? `It is ${entry.path?.length ? `in ${entry.path.join(' › ')}` : `in ${sourceOf(entry.source)?.label}`}${entry.modified_by ? `, last changed by ${entry.modified_by}` : ''}. ` : ''}Ask its owner to share it with you. Nothing was downloaded.`,
      unauthorized: 'Sign in again to continue; the link stays where it is.',
      'not-a-document': 'recite reads documents — Google Docs, Word, PDF, Markdown and text — and has no way to read this as a brief. Nothing was downloaded.',
      'too-large': 'The size came from the file’s details, so nothing was downloaded.',
      'export-too-large': 'Google caps a Doc’s export at 10 MB. Download it as Word from Google Docs and drop the file here.',
      throttled: refused.wait_ms ? `Try again in ${Math.ceil(refused.wait_ms / 1000)} s.` : 'Try again shortly.',
    }[reason] ?? message;
    const card = el('div', { class: `card ${tone}`.trim() },
      icon(reason === 'not-a-document' ? 'other' : 'warn'),
      el('span', { class: 'name', text: title }),
      el('p', { text: body }));
    const acts = el('div', { class: 'acts' });
    if (reason === 'unauthorized') {
      // From the document when there is one, else from the link that was pasted: a
      // Microsoft refusal in browse or search has an entry and no link.
      const backend = entry
        ? (entry.source === 'google-drive' ? 'google' : 'microsoft')
        : (state.link.locator?.kind === 'microsoft-link' ? 'microsoft' : 'google');
      acts.append(el('button', { type: 'button', class: 'btn btn-small btn-primary', onclick: () => openSheet(backend) }, 'Sign in again'));
    }
    if (reason === 'no-access' && entry?.web_url) {
      acts.append(el('a', { class: 'btn btn-small', href: entry.web_url, target: '_blank', rel: 'noopener noreferrer' }, `Open in ${sourceOf(entry.source)?.label}`, icon('external', 'ic xs')));
    }
    acts.append(el('button', { type: 'button', class: 'btn btn-small btn-quiet', onclick: () => { state.refusal = null; if (state.mode === 'link') { input.value = ''; setQuery(''); } render(); input.focus(); } }, 'Back to the list'));
    card.append(acts);
    return card;
  }

  // ── connecting a source ───────────────────────────────────────────────────
  function openSheet(backend) { state.sheet = backend; state.menu = null; render(); }

  function renderSheet(backend) {
    const status = connect.snapshot().status ?? {};
    const isG = backend === 'google';
    const label = isG ? 'Google Drive' : 'OneDrive and SharePoint';
    const remember = el('input', { type: 'checkbox', id: 'pk-remember', checked: true });
    const help = el('span', { class: 'help' });
    const syncHelp = () => {
      help.textContent = remember.checked
        ? (isG ? 'A sign-in token is kept in this browser’s storage, so the next visit needs no sign-in. Sign out removes it and revokes it with Google.'
               : 'A sign-in token is kept in this browser’s storage, so the next visit needs no sign-in. Sign out removes it from this browser; Microsoft lets it expire on its own.')
        : 'Nothing is stored. Your sign-in ends when you close this tab.';
    };
    remember.addEventListener('change', syncHelp);
    syncHelp();
    const error = el('p', { class: 'sheet-error', hidden: true });
    const go = el('button', { type: 'button', class: 'btn btn-primary' }, `Continue with ${isG ? 'Google' : 'Microsoft'}`);
    go.addEventListener('click', async () => {
      go.disabled = true; go.textContent = 'Waiting for the sign-in window…';
      error.hidden = true;
      pending?.abort();
      pending = new AbortController();
      try {
        // Called synchronously in the click, so the popup it opens first is not blocked.
        await connect.signIn(backend, { remember: status.remember && remember.checked, signal: pending.signal });
        pending = null;
        state.sheet = null;
        state.roots.key = '';
        await ensureRoots();
        if (state.mode === 'search') runSearch(state.query.trim()); else if (state.mode === 'recent') loadRecent(); else render();
        input.focus();
      } catch (e) {
        error.hidden = false; error.textContent = e.message || 'The sign-in could not be completed.';
        go.disabled = false; go.textContent = `Continue with ${isG ? 'Google' : 'Microsoft'}`;
      }
    });
    return el('div', { class: 'sheet' },
      el('h3', {}, isG ? mark('google-drive', 'lg') : el('span', { class: 'marks' }, mark('onedrive', 'lg'), mark('sharepoint', 'lg')), `Connect ${label}`),
      el('p', { text: isG
        ? 'You sign in with Google in a new window, under your organisation’s own login. This page never sees your password.'
        : 'You sign in with your Microsoft work account in a new window, under your organisation’s own policy. This page never sees your password.' }),
      el('ul', { class: 'scopes' },
        el('li', {}, icon('check'), el('span', { text: isG ? 'Read documents in your Drive and in shared drives you can already open' : 'Read files in your OneDrive and in SharePoint libraries you can already open' })),
        el('li', {}, icon('check'), el('span', { text: 'Nothing else — recite cannot change, share or delete anything' }))),
      status.remember ? el('div', { class: 'check' }, remember, el('label', { for: 'pk-remember', text: 'Stay signed in on this device' }), help) : null,
      el('p', { class: 'fine' }, icon('shield'), el('span', { text: `The document travels from ${isG ? 'Google' : 'Microsoft'} to this tab. It is not sent to recite’s server, which only holds the key that lets this page ask ${isG ? 'Google' : 'Microsoft'}.` })),
      error,
      el('div', { class: 'acts' }, el('button', { type: 'button', class: 'btn', onclick: () => { pending?.abort(); pending = null; state.sheet = null; render(); input.focus(); } }, 'Cancel'), go));
  }

  async function signOut(backend) {
    state.menu = null;
    await connect.signOut(backend);
    state.roots.key = '';
    await ensureRoots();
    if (state.mode === 'browse' && sourceOf(state.browse.trail[0]?.source)?.backend === backend) { state.browse.trail = []; state.mode = 'recent'; }
    if (state.mode === 'search') runSearch(state.query.trim()); else if (state.mode === 'recent') loadRecent(); else render();
  }

  async function ensureRoots() {
    const ids = connectedIds();
    const key = ids.join(',');
    if (state.roots.key === key) return;
    state.roots = { key, entries: ids.length ? await rust('roots', { sources: ids }) : [] };
  }

  // ── keys ──────────────────────────────────────────────────────────────────
  function onKey(e) {
    const rows = visibleRows();
    if (e.key === 'ArrowDown') { e.preventDefault(); state.sel = Math.min(state.sel + 1, Math.max(rows.length - 1, 0)); markSelection(); }
    else if (e.key === 'ArrowUp') { e.preventDefault(); state.sel = Math.max(state.sel - 1, 0); markSelection(); }
    else if (e.key === 'Enter') { e.preventDefault(); if (rows[state.sel]) openEntry(rows[state.sel]); }
    else if (e.key === 'ArrowLeft' && input.value === '' && state.mode === 'browse') { e.preventDefault(); up(); }
    else if (e.key === 'Escape') { e.preventDefault(); root.close(); }
  }

  // ── the public face ───────────────────────────────────────────────────────
  async function open() {
    await connect.probe();
    const before = state.roots.key;
    await ensureRoots();
    if (!root.open) root.showModal();
    // An account signed out elsewhere — Settings — since the picker was last on screen:
    // nothing it listed may still be shown.
    const changed = state.roots.key !== before;
    if (changed && state.mode === 'browse' && !connectedIds().includes(state.browse.trail[0]?.source)) {
      state.browse.trail = [];
      state.mode = 'recent';
    }
    if (state.mode === 'recent' || (state.mode === 'search' && !state.query)) loadRecent();
    else if (changed && state.mode === 'search') runSearch(state.query.trim());
    else render();
    input.focus();
    input.select();
  }

  /** Fetch a document again — the results screen's Refresh — without the picker on screen. */
  async function refetch(entry) {
    await connect.probe();
    onStatus(`Fetching ${entry.name} again…`);
    const result = await openEntry(entry, { refresh: true });
    if (result === 'refused') { onStatus(state.refusal.message, true); state.refusal = null; }
    // Opening the picker meanwhile is the reader choosing something else; say the
    // refresh did not happen rather than leave its line up or pretend it did.
    else if (result === 'cancelled') onStatus(`${entry.name} was not fetched again.`, true);
    else onStatus('');
  }

  connect.probe().then(() => { renderFilters(); renderNav(); });
  return { open, close: () => root.close(), refetch, isOpen: () => root.open };
}
