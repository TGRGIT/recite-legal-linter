/**
 * The switch in Settings, wired: the one bit that decides whether the page may check
 * citations against CourtListener at all, and every way it is set and read.
 *
 * `verify.test.js` covers the pure parts — the gate, the stored value, the dialog's
 * answer. This is the flow around them: a tick opens the dialog and Cancel puts the
 * switch back; Allow lets the button appear; turning it off drops the answers already
 * in hand and re-lints; a reset does the same; and a run refuses to start without it.
 * Each is a way for the page to send something the writer did not agree to, and each
 * would stay green in the pure tests.
 *
 * The page is a handful of nodes by id; `dom-stub.js` supplies elements and a dialog,
 * and `document.querySelector` is pointed at them here.
 */

import { describe, it, beforeEach } from 'node:test';
import assert from 'node:assert/strict';

import { install, dialog, descendants } from './dom-stub.js';
import { createVerification } from '../public/assets/verify-ui.js';
import { isAllowed, ALLOW_KEY } from '../public/assets/verify.js';

/** `safeStorage`'s shape, over a Map. `held` says whether a write was kept. */
function memoryStorage({ held = true } = {}) {
  const m = new Map();
  return {
    get: (k) => m.get(k) ?? null,
    set: (k, v) => { m.set(k, v); return held; },
    remove: (k) => { m.delete(k); },
  };
}

/** Let every promise the last action started settle. */
const settle = () => new Promise((resolve) => setTimeout(resolve, 0));

/**
 * Whether a checkbox is on. `el()` writes an initial `checked` as an attribute, which a
 * browser reads back through the property and the stub does not; after that the code
 * writes the property. Both are the same question here.
 */
const checked = (box) => box.checked ?? box.getAttribute('checked') !== null;

const catalog = {
  rules: [{ id: 'lookup-not-found', source: 'courtlistener', severity: { alwd: 'warning' } }],
};
const report = { schema: 'alwd', citations: [{ volume: 410, reporter: 'U.S.', page: 113 }] };

function page() {
  const root = install();
  const nodes = {
    '#verify-btn': document.createElement('button'),
    '#lookup-allow-dialog': dialog(),
    '#verify-dialog': dialog(),
    '#lookups-dialog': dialog(),
    '#toast': document.createElement('div'),
    '#intake-status': document.createElement('p'),
    '#intake': document.createElement('section'),
    '#about-lookup': document.createElement('p'),
    '#about-no-lookup': document.createElement('p'),
  };
  nodes['#verify-btn'].hidden = true;
  document.querySelector = (selector) => nodes[selector] ?? null;
  return { root, ...nodes };
}

function setUp({ present = true, storage = memoryStorage() } = {}) {
  const p = page();
  // The deployment's answer to "is there a key?", which the button and the switch are
  // both gated on.
  globalThis.fetch = async () => ({ ok: true, json: async () => ({ available: present }) });
  const state = {
    settings: { schema: 'alwd' }, catalog, report, file: { name: 'b.txt', bytes: new Uint8Array(1) },
    lookups: [], lastRun: null,
  };
  const relints = [];
  const verification = createVerification({
    state,
    call: async () => ({}),
    lintConfig: () => ({}),
    relint: async (file) => { relints.push(file); },
    storage,
  });
  const group = verification.settingsGroup();
  const box = descendants(group).find((n) => n.tagName === 'INPUT');
  const tick = async (on) => { box.checked = on; box.dispatch('change'); await settle(); };
  const answer = async (d, value) => { d.returnValue = value; d.close(); await settle(); };
  return { ...p, state, storage, verification, group, box, tick, answer, relints };
}

describe('the switch in Settings', () => {
  let t;
  beforeEach(() => { t = setUp(); });

  it('starts off, and the button is not offered while it is', async () => {
    assert.equal(checked(t.box), false);
    await t.verification.offer();
    assert.equal(t['#verify-btn'].hidden, true, 'a report a database could check, and no button');
  });

  it('opens the dialog when ticked, and Cancel puts it back', async () => {
    await t.tick(true);
    assert.equal(t['#lookup-allow-dialog'].open, true, 'the switch asks before it turns');
    assert.equal(isAllowed(t.storage), false, 'nothing is written while the question is open');
    await t.answer(t['#lookup-allow-dialog'], 'cancel');
    assert.equal(checked(t.box), false);
    assert.equal(isAllowed(t.storage), false);
    assert.equal(t['#verify-btn'].hidden, true);
  });

  it('is withheld by Escape as by Cancel', async () => {
    await t.tick(true);
    await t.answer(t['#lookup-allow-dialog'], '');
    assert.equal(checked(t.box), false);
    assert.equal(isAllowed(t.storage), false);
  });

  it('is given by Allow, and only then is the button offered', async () => {
    await t.tick(true);
    await t.answer(t['#lookup-allow-dialog'], 'allow');
    assert.equal(checked(t.box), true);
    assert.equal(isAllowed(t.storage), true);
    assert.equal(t['#verify-btn'].hidden, false);
    assert.equal(t['#verify-btn'].textContent, 'Check 1 citation');
  });

  it('turned off, drops the answers in hand and re-lints so their findings go too', async () => {
    await t.tick(true);
    await t.answer(t['#lookup-allow-dialog'], 'allow');
    t.state.lookups = [{ keys: [], status: 200, body: '{}' }];
    t.state.lastRun = { failed: null, retryAfter: null, at: 1 };
    t['#lookups-dialog'].showModal();

    await t.tick(false);
    assert.equal(isAllowed(t.storage), false);
    assert.deepEqual(t.state.lookups, []);
    assert.equal(t.state.lastRun, null);
    assert.equal(t['#lookups-dialog'].open, false, 'the panel that explained them goes with them');
    assert.deepEqual(t.relints, [t.state.file], 'once, for the document that had them');
  });

  it('turned off with nothing in hand, only takes the button away', async () => {
    await t.tick(true);
    await t.answer(t['#lookup-allow-dialog'], 'allow');
    await t.tick(false);
    assert.equal(t['#verify-btn'].hidden, true);
    assert.deepEqual(t.relints, [], 'nothing to re-lint for');
  });

  it('is withdrawn by a settings reset, answers and all', async () => {
    await t.tick(true);
    await t.answer(t['#lookup-allow-dialog'], 'allow');
    t.state.lookups = [{ keys: [], status: 200, body: '{}' }];
    await t.verification.withdraw({ relinting: false });
    assert.equal(checked(t.box), false);
    assert.equal(isAllowed(t.storage), false);
    assert.deepEqual(t.state.lookups, []);
    assert.deepEqual(t.relints, [], 'the reset re-lints on its own; this must not add a second');
  });

  it('turned off after the document was closed, drops the answers and re-lints nothing', async () => {
    await t.tick(true);
    await t.answer(t['#lookup-allow-dialog'], 'allow');
    t.state.lookups = [{ keys: [], status: 200, body: '{}' }];
    // `forget()` nulls the file and deliberately leaves the answers.
    t.state.file = null;
    t.state.report = null;
    await t.tick(false);
    assert.deepEqual(t.state.lookups, []);
    assert.deepEqual(t.relints, [], 'there is no document to re-lint');
    assert.equal(isAllowed(t.storage), false);
  });

  it('is what a run reads, not the button', async () => {
    // Nothing else on the page can start a run without it — the panel's retry included.
    await t.verification.run();
    await settle();
    assert.equal(t['#verify-dialog'].open, false, 'no confirmation dialog for a run that may not start');
    assert.match(t['#toast'].textContent, /off/);
  });

  it('is remembered across a visit, and read when the page loads', async () => {
    const storage = memoryStorage();
    storage.set(ALLOW_KEY, 'allowed');
    const again = setUp({ storage });
    assert.equal(checked(again.box), true);
    await again.verification.offer();
    assert.equal(again['#verify-btn'].hidden, false);
  });

  it('says so when the browser will not keep it, and only then', async () => {
    await t.tick(true);
    await t.answer(t['#lookup-allow-dialog'], 'allow');
    assert.equal(t['#toast'].textContent, '', 'a browser that kept it is told nothing');

    const forgetful = setUp({ storage: memoryStorage({ held: false }) });
    await forgetful.tick(true);
    await forgetful.answer(forgetful['#lookup-allow-dialog'], 'allow');
    assert.equal(checked(forgetful.box), true, 'still on for this visit');
    assert.match(forgetful['#toast'].textContent, /this visit only/);
  });
});

describe('where the switch stands', () => {
  it('is on the page only where the button could follow it', async () => {
    const t = setUp();
    await t.verification.describe();
    assert.equal(t.group.hidden, false);

    // The McGill Guide states no lookup rule, so no button could come of allowing it.
    t.state.settings.schema = 'mcgill';
    await t.verification.describe();
    assert.equal(t.group.hidden, true);
  });

  it('is absent on a deployment without the feature', async () => {
    const t = setUp({ present: false });
    await t.verification.describe();
    assert.equal(t.group.hidden, true);
    assert.equal(t['#about-lookup'].hidden, true);
  });
});
