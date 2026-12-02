/**
 * Consent, and what counts as it.
 *
 * The page sends one thing anywhere, and it sends it because somebody pressed a button
 * in a dialog that showed them the literal text first. Everything here is about the ways
 * that can go wrong without looking wrong.
 */

import { describe, it } from 'node:test';
import assert from 'node:assert/strict';

import {
  consent, lookupable, keyOf, checkedIn, unanswered, mergeExchanges, lookupApplies,
  offering, isAllowed, setAllowed, ALLOW_KEY,
} from '../public/assets/verify.js';

/**
 * A `<dialog>`, in the respects that matter: `returnValue` is a property of the element
 * and persists across closes, a submit button sets it, and Escape does not.
 */
function dialogStub() {
  const closers = [];
  return {
    returnValue: '',
    opened: 0,
    showModal() { this.opened += 1; },
    addEventListener(type, fn) { if (type === 'close') closers.push(fn); },
    press(value) { this.returnValue = value; this.close(); },
    escape() { this.close(); },           // Escape closes without setting returnValue
    close() { const fns = closers.splice(0); for (const fn of fns) fn(); },
  };
}

describe('consent', () => {
  it('is given by pressing Send', async () => {
    const dialog = dialogStub();
    const answer = consent(dialog);
    dialog.press('send');
    assert.equal(await answer, true);
  });

  it('is withheld by Cancel', async () => {
    const dialog = dialogStub();
    const answer = consent(dialog);
    dialog.press('cancel');
    assert.equal(await answer, false);
  });

  it('is withheld by Escape', async () => {
    const dialog = dialogStub();
    const answer = consent(dialog);
    dialog.escape();
    assert.equal(await answer, false);
  });

  /**
   * The one that matters. `returnValue` is not cleared by closing, so a dialog that was
   * sent once is still holding `'send'` the next time it opens — and Escape, which sets
   * nothing, reads it back. Somebody who agreed to check one document's citations would
   * have been taken to have agreed to check the next one's by pressing Escape.
   */
  it('does not carry over from the last time the dialog was open', async () => {
    const dialog = dialogStub();
    const first = consent(dialog);
    dialog.press('send');
    assert.equal(await first, true);

    const second = consent(dialog);
    dialog.escape();
    assert.equal(await second, false, 'Escape is not consent, whatever was pressed before');
    assert.equal(dialog.opened, 2);
  });

  /**
   * The dialog behind the switch in Settings answers to Allow, and only to Allow: the
   * word the button carries is the word the question asks for, so a dialog wired to the
   * wrong one can never read a Cancel as a yes.
   */
  it('is given by the button the question names, and by no other', async () => {
    const dialog = dialogStub();
    const allow = consent(dialog, 'allow');
    dialog.press('allow');
    assert.equal(await allow, true);

    const wrongWord = consent(dialog, 'allow');
    dialog.press('send');
    assert.equal(await wrongWord, false, "'send' is the other dialog's yes, not this one's");
  });
});

/**
 * The standing permission. Before anything else the page asks whether this browser has
 * allowed the check at all, and the answer is no unless the switch in Settings was
 * turned on — through a dialog saying what would be sent — and the store still says so.
 */
describe('whether the check is offered at all', () => {
  const catalog = {
    rules: [{ id: 'lookup-not-found', source: 'courtlistener', severity: { alwd: 'warning' } }],
  };
  const report = { schema: 'alwd', citations: [{ volume: 410, reporter: 'U.S.', page: 113 }] };

  it('is not, until the writer has allowed it in Settings', () => {
    // Everything else says yes: the deployment has a key, the manual has a use for the
    // answer, and the document holds a citation a database could resolve.
    assert.equal(offering(report, catalog, { present: true, allowed: false }), null);
  });

  it('is not, on a deployment without the feature, whatever the writer allowed', () => {
    assert.equal(offering(report, catalog, { present: false, allowed: true }), null);
  });

  it('is, once both say yes, with the count the button carries', () => {
    assert.deepEqual(offering(report, catalog, { present: true, allowed: true }), { count: 1, checked: 0 });
  });

  it('is not under a manual with no use for it, or for a document with nothing to ask about', () => {
    const on = { present: true, allowed: true };
    assert.equal(offering({ ...report, schema: 'mcgill' }, catalog, on), null);
    assert.equal(offering({ schema: 'alwd', citations: [{ short_form: true }] }, catalog, on), null);
    assert.equal(offering(null, catalog, on), null);
  });
});

describe('the permission, as this browser remembers it', () => {
  /** `safeStorage`'s shape: get, set, remove. */
  const store = () => {
    const m = new Map();
    return {
      get: (k) => m.get(k) ?? null,
      set: (k, v) => { m.set(k, v); return true; },
      remove: (k) => { m.delete(k); },
      size: () => m.size,
    };
  };

  it('is withheld until something says allowed, exactly', () => {
    const s = store();
    assert.equal(isAllowed(s), false);
    s.set(ALLOW_KEY, 'on');     // some other spelling is not a yes
    assert.equal(isAllowed(s), false);
    s.set(ALLOW_KEY, 'allowed');
    assert.equal(isAllowed(s), true);
  });

  it('is written by the switch and removed, not merely falsified, when it goes off', () => {
    const s = store();
    setAllowed(s, true);
    assert.equal(isAllowed(s), true);
    setAllowed(s, false);
    assert.equal(isAllowed(s), false);
    assert.equal(s.size(), 0, 'nothing is left behind to read as a yes later');
  });
});

describe('what a lookup would ask about', () => {
  const report = {
    citations: [
      { volume: 410, reporter: 'U.S.', page: 113 },
      { volume: 410, reporter: 'U.S.', page: 113 },   // the same case cited twice
      { volume: 347, reporter: 'U.S.', page: 483 },
      { short_form: true, kind: 'case' },             // nothing a database could resolve
      { volume: 2025, reporter: null, page: 91 },
    ],
  };

  it('is each resolvable citation once', () => {
    assert.deepEqual(lookupable(report).map(keyOf), ['410 U.S. 113', '347 U.S. 483']);
  });

  it('is nothing at all for a report without citations', () => {
    assert.deepEqual(lookupable(null), []);
    assert.equal(checkedIn(null), 0);
    assert.deepEqual(unanswered(null), []);
  });
});

describe('whether the manual in force has any use for a lookup', () => {
  // The catalog as it travels: a rule is absent from `severity` under a manual that does
  // not state it, which is stronger than a severity of "off".
  const catalog = {
    rules: [
      { id: 'reporter-ordinal-form', source: '', severity: { alwd: 'error', mcgill: 'error' } },
      { id: 'lookup-not-found', source: 'courtlistener', severity: { alwd: 'warning', bluebook: 'warning' } },
    ],
  };

  it('is yes where the manual states a rule a verdict produces', () => {
    assert.equal(lookupApplies(catalog, 'alwd'), true);
    assert.equal(lookupApplies(catalog, 'bluebook'), true);
  });

  it('is no where it states none of them', () => {
    // The McGill Guide states no `lookup-*` rule, so a verdict could not produce a
    // finding under it whatever anybody set — and its tables are Canadian, so no
    // reporter CourtListener names would resolve either. A run would buy nothing.
    assert.equal(lookupApplies(catalog, 'mcgill'), false);
  });

  it('is no before the catalog has arrived, rather than throwing', () => {
    assert.equal(lookupApplies(null, 'alwd'), false);
    assert.equal(lookupApplies({}, 'alwd'), false);
  });
});

describe('how much of a document has been checked', () => {
  const report = (lookups) => ({
    citations: [
      { volume: 410, reporter: 'U.S.', page: 113 },
      { volume: 347, reporter: 'U.S.', page: 483 },
      { volume: 410, reporter: 'U.S.', page: 113 },   // the same authority twice
    ],
    ...(lookups === undefined ? {} : { lookups }),
  });

  it('counts the distinct citations that have an answer', () => {
    assert.equal(checkedIn(report({ '410 U.S. 113': {} })), 1);
    assert.deepEqual(unanswered(report({ '410 U.S. 113': {} })), ['347 U.S. 483']);
  });

  it('is zero on a document nothing has been asked about', () => {
    // `lookups` is omitted from the wire format when it is empty, so this is `undefined`.
    assert.equal(checkedIn(report(undefined)), 0);
    assert.deepEqual(unanswered(report(undefined)), ['410 U.S. 113', '347 U.S. 483']);
  });

  it('does not count an answer for a citation the document no longer has', () => {
    // The exchanges outlive a re-lint and are thrown away only when the file's name or
    // byte length changes. An edit that keeps both leaves answers behind, and counting
    // them said "Checked 12 of 9" on the control that reports the progress.
    const stale = report({ '410 U.S. 113': {}, '1 F.3d 2': {}, '99 U.S. 1': {} });
    assert.equal(checkedIn(stale), 1);
  });
});

describe('answers already in hand', () => {
  const ex = (keys, body) => ({ keys: keys.map((k) => ({ volume: k[0], reporter: k[1], page: k[2] })), status: 200, body });

  it('keeps what an interrupted run did reach', () => {
    // The throttle message invites a second press. Replacing rather than merging meant
    // that press discarded the sixty citations the first attempt had answered.
    const first = ex([[410, 'U.S.', 113]], 'roe');
    const second = ex([[347, 'U.S.', 483]], 'brown');
    const held = mergeExchanges([first], [second]);
    assert.equal(held.length, 2);
    assert.deepEqual(held.map((e) => e.body), ['roe', 'brown']);
  });

  it('lets a fresh answer replace a stale one for the same citations', () => {
    const stale = ex([[410, 'U.S.', 113]], 'old');
    const fresh = ex([[410, 'U.S.', 113]], 'new');
    const held = mergeExchanges([stale], [fresh]);
    assert.equal(held.length, 1, 'one entry per citation set, not two');
    assert.equal(held[0].body, 'new');
  });

  it('survives an empty run and an empty history', () => {
    const one = ex([[410, 'U.S.', 113]], 'roe');
    assert.deepEqual(mergeExchanges([one], []), [one]);
    assert.deepEqual(mergeExchanges([], [one]), [one]);
    assert.deepEqual(mergeExchanges(undefined, undefined), []);
  });
});
