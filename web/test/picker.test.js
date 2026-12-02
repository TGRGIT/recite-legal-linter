/**
 * The picker's own bookkeeping: what happens to work the reader has walked away from.
 *
 * The protocol is Rust's and is tested there; this is the part that is not — which
 * answer the picker still wants, and what it leaves on screen when it stops wanting one.
 * Every case below was a real way to strand the picker: an "Opening…" line that never
 * went, a document that opened after Escape, a source "still answering" long after it
 * had, a listing stuck on "Listing…", a folder from a search hung off the wrong trail,
 * and a signed-out account's documents still listed.
 *
 * The Rust side and the network are fakes that answer when a test says so, so each case
 * can put the reader's next action between a request and its answer.
 */

import { describe, it, beforeEach } from 'node:test';
import assert from 'node:assert/strict';

import { install, dialog, descendants, containing, click, type, byText } from './dom-stub.js';

install();
const { createPicker } = await import('../public/assets/picker.js');

const tick = () => new Promise((r) => setTimeout(r, 5));
const afterDebounce = () => new Promise((r) => setTimeout(r, 260));

function deferred() {
  let resolve;
  const promise = new Promise((r) => { resolve = r; });
  return { promise, resolve };
}

const SOURCES = [
  { id: 'google-drive', backend: 'google', label: 'Google Drive', mark: 'G' },
  { id: 'onedrive', backend: 'microsoft', label: 'OneDrive', mark: 'O' },
  { id: 'sharepoint', backend: 'microsoft', label: 'SharePoint', mark: 'S' },
];

const doc = (source, id, name, path = []) => ({ source, id, name, kind: 'docx', path });
const folder = (source, id, name, path = []) => ({ source, id, name, kind: 'folder', path, place: { kind: 'folder', id } });

const BRIEF = doc('google-drive', 'g1', 'Brief.docx');
const SHEET = { ...doc('google-drive', 'g2', 'Damages.xlsx'), kind: 'other' };
const MATTERS = folder('google-drive', 'gf', 'Matters');
const MEMO = doc('onedrive', 'm1', 'Memo.docx');
const LITIGATION = folder('sharepoint', 'sf', 'Litigation', ['Legal', 'Documents']);
const MY_DRIVE = { ...folder('google-drive', 'google:root', 'My Drive'), place: { kind: 'google-root' } };

/**
 * A picker over fake Rust and a fake network. `replies[url]` answers a request: a value,
 * or a `deferred()` the test resolves when it wants the answer to land.
 */
function harness({ connected = ['google-drive', 'onedrive', 'sharepoint'] } = {}) {
  const on = new Set(connected);
  const replies = {};
  const listed = [];
  const opened = [];
  const answer = (url) => {
    const r = replies[url];
    if (r === undefined) return Promise.resolve({ status: 200, body: '{}' });
    return r.promise ? r.promise : Promise.resolve(r);
  };
  const connect = {
    probe: async () => ({}),
    sources: () => SOURCES,
    connectedSources: () => SOURCES.filter((s) => on.has(s.id)),
    connected: (b) => SOURCES.some((s) => s.backend === b && on.has(s.id)),
    account: () => null,
    remembers: () => false,
    hosts: () => ({}),
    snapshot: () => ({ status: {} }),
    send: (req) => answer(req.url),
    signOut: async () => {},
  };
  // What each request's rows are, by URL.
  const rows = {
    'google:recent': [BRIEF, SHEET, MATTERS],
    'microsoft:recent': [MEMO],
    'google:search': [BRIEF],
    'microsoft:search': [LITIGATION, MEMO],
  };
  const call = async (_op, { op, args }) => {
    switch (op) {
      case 'roots': return args.sources.includes('google-drive') ? [MY_DRIVE] : [];
      case 'locator': return null;
      case 'recent':
      case 'search': {
        const backends = [...new Set(args.sources.map((id) => SOURCES.find((s) => s.id === id).backend))];
        return backends.map((backend) => ({ backend, url: `${backend}:${op}` }));
      }
      case 'parse-entries': return { ok: { entries: rows[args.url] ?? [] } };
      case 'merge': return args.groups.flat();
      case 'open-entry':
        return { held: { k: 'open', entry: args.entry }, step: { send: { url: `dl:${args.entry.id}`, binary: true, backend: 'google' } } };
      case 'list':
        listed.push(args);
        return { held: { k: 'list', id: args.place.id }, step: { send: { url: `list:${args.place.id}`, backend: 'google' } } };
      case 'feed':
        if (args.held.k === 'list') return { held: {}, step: { done: { entries: [doc('google-drive', 'c1', 'Child.docx')], truncated: false } } };
        if (args.held.entry.kind === 'other') return { held: {}, step: { refused: { reason: 'not-a-document' }, message: 'Damages.xlsx is a spreadsheet.' } };
        return { held: {}, step: { done: { what: 'document', entry: args.held.entry, file_name: args.held.entry.name, provenance: { origin: args.held.entry.source } } } };
      default: throw new Error(`unexpected op ${op}`);
    }
  };
  const said = [];
  const root = dialog();
  const picker = createPicker({
    root, connect, call, maxBytes: 1000,
    onOpen: (d) => opened.push(d.name),
    onStatus: (message, warn = false) => said.push([message, warn]),
  });
  const input = descendants(root).find((n) => n.tagName === 'INPUT');
  const status = () => descendants(root).find((n) => n.className.startsWith('pk-status')).textContent;
  const content = () => descendants(root).find((n) => n.className === 'pk-content').textContent;
  const rowNamed = (name) => descendants(root).find((n) => n.tagName === 'LI' && n.textContent.includes(name));
  const navItem = (label) => descendants(root).find((n) => n.tagName === 'BUTTON' && n.className.startsWith('nav-item') && n.textContent.includes(label));
  return { picker, root, input, replies, listed, opened, said, on, status, content, rowNamed, navItem };
}

describe('an open the reader walks away from', () => {
  let h;
  beforeEach(async () => { h = harness(); await h.picker.open(); await tick(); });

  it('leaves no "Opening…" behind when the reader goes to Recent', async () => {
    h.replies['dl:g1'] = deferred();
    click(h.rowNamed('Brief.docx'));
    await tick();
    assert.match(h.status(), /Opening Brief\.docx/);
    click(h.navItem('Recent'));
    await tick();
    h.replies['dl:g1'].resolve({ status: 200, bytes: new Uint8Array(3), bytesRead: 3 });
    await tick();
    assert.doesNotMatch(h.status(), /Opening/);
    assert.deepEqual(h.opened, [], 'the abandoned document does not open');
  });

  it('leaves none behind when the reader starts typing a search', async () => {
    h.replies['dl:g1'] = deferred();
    click(h.rowNamed('Brief.docx'));
    await tick();
    type(h.input, 'brief');
    await afterDebounce();
    await tick();
    assert.doesNotMatch(h.status(), /Opening/);
  });

  it('does not open after Escape', async () => {
    h.replies['dl:g1'] = deferred();
    click(h.rowNamed('Brief.docx'));
    await tick();
    h.root.close();
    h.replies['dl:g1'].resolve({ status: 200, bytes: new Uint8Array(3), bytesRead: 3 });
    await tick();
    assert.deepEqual(h.opened, [], 'nothing replaced the report the reader stayed on');
  });

  it('still opens when nobody walked away', async () => {
    click(h.rowNamed('Brief.docx'));
    await tick();
    assert.deepEqual(h.opened, ['Brief.docx']);
    assert.equal(h.root.open, false);
  });
});

describe('a source that answers late', () => {
  it('still lands in the list after the reader has looked at something else', async () => {
    const h = harness();
    h.replies['microsoft:recent'] = deferred();
    await h.picker.open();
    await tick();
    assert.match(h.status(), /still answering/);
    // The reader opens a Google row meanwhile, and it is refused.
    click(h.rowNamed('Damages.xlsx'));
    await tick();
    h.replies['microsoft:recent'].resolve({ status: 200, body: '{}' });
    await tick();
    click(byText(h.root, 'Back to the list'));
    await tick();
    assert.doesNotMatch(h.status(), /still answering/);
    assert.ok(h.rowNamed('Memo.docx'), 'Microsoft’s rows are there');
  });
});

describe('browsing', () => {
  it('a listing a search interrupted is there when the search is cleared', async () => {
    const h = harness();
    await h.picker.open();
    await tick();
    h.replies['list:gf'] = deferred();
    click(h.rowNamed('Matters'));
    await tick();
    type(h.input, 'x');
    await afterDebounce();
    h.replies['list:gf'].resolve({ status: 200, body: '{}' });
    await tick();
    type(h.input, '');
    await tick();
    assert.doesNotMatch(h.content(), /Listing…/);
    assert.ok(h.rowNamed('Child.docx'));
  });

  it('a folder from a search starts its own trail, under its own path', async () => {
    const h = harness();
    await h.picker.open();
    await tick();
    click(h.navItem('My Drive'));
    await tick();
    assert.deepEqual(h.listed.at(-1).path, [], 'a root’s children sit at the top');
    type(h.input, 'lit');
    await afterDebounce();
    await tick();
    click(h.rowNamed('Litigation'));
    await tick();
    const last = h.listed.at(-1);
    assert.equal(last.source, 'sharepoint');
    assert.deepEqual(last.path, ['Legal', 'Documents', 'Litigation']);
    assert.doesNotMatch(h.content(), /My Drive/, 'Google’s trail is not the SharePoint folder’s');
  });
});

describe('an account signed out elsewhere', () => {
  it('takes its documents out of the picker the next time it opens', async () => {
    const h = harness();
    await h.picker.open();
    await tick();
    type(h.input, 'brief');
    await afterDebounce();
    await tick();
    assert.ok(h.rowNamed('Brief.docx'));
    h.root.close();
    // Settings signs Google out without the picker being told.
    h.on.delete('google-drive');
    await h.picker.open();
    await tick();
    assert.equal(h.rowNamed('Brief.docx'), undefined);
    assert.ok(h.rowNamed('Memo.docx'), 'Microsoft’s results are still there');
  });

  it('and a browse inside it goes back to Recent', async () => {
    const h = harness();
    await h.picker.open();
    await tick();
    click(h.navItem('My Drive'));
    await tick();
    h.root.close();
    h.on.delete('google-drive');
    await h.picker.open();
    await tick();
    assert.equal(h.rowNamed('Child.docx'), undefined);
    assert.ok(h.rowNamed('Memo.docx'));
  });
});

describe('Refresh on the results screen', () => {
  it('fetches the latest revision without the picker on screen', async () => {
    const h = harness();
    await h.picker.refetch(BRIEF);
    assert.deepEqual(h.opened, ['Brief.docx']);
    assert.deepEqual(h.said, [['Fetching Brief.docx again…', false], ['', false]]);
  });

  it('says it did not happen when the picker is opened over it, and leaves the picker usable', async () => {
    const h = harness();
    h.replies['dl:g1'] = deferred();
    const refreshing = h.picker.refetch(BRIEF);
    await tick();
    await h.picker.open();
    await tick();
    h.replies['dl:g1'].resolve({ status: 200, bytes: new Uint8Array(3), bytesRead: 3 });
    await refreshing;
    assert.deepEqual(h.opened, []);
    assert.deepEqual(h.said.at(-1), ['Brief.docx was not fetched again.', true]);
    assert.doesNotMatch(h.status(), /Opening/);
    assert.equal(h.root.open, true);
  });
});
