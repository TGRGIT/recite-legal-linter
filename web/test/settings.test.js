/**
 * What counts as an override.
 *
 * The panel holds a severity the reader chose even when the manual in force has no use
 * for it, so that going back to the manual it was chosen under restores it. That is the
 * right behaviour and it has a sharp edge: a held severity is not the same thing as a
 * difference, and the panel, the rule list and the `recite.toml` it writes all have to
 * agree about which is which. They did not. Switching from ALWD to the Bluebook left
 * `usc-date-parenthetical` reported as "warning → warning", counted on the panel, and
 * written into the configuration as a line that changes nothing.
 *
 * `isOverridden` is the single answer to that question now, and these are the cases it
 * has to keep getting right. All of it is plain state and no DOM, which is why it can be
 * tested here at all — `test/dom-stub.js` cannot render the panel.
 */

import { describe, it } from 'node:test';
import assert from 'node:assert/strict';

import {
  DEFAULTS, freshState, isDefault, isOverridden, toToml, applies, effectiveSeverity,
  forumApplies, forumGroups,
} from '../public/assets/settings.js';

/**
 * A catalog in the shape `crates/recite-wasm` sends: a rule absent from a schema's
 * `severity` map is a rule that schema does not state. These three cover the cases the
 * real catalog has — a rule the manuals disagree about, one they agree on, and one only
 * some of them state.
 */
const catalog = {
  schemas: [
    { id: 'alwd', name: 'ALWD Guide to Legal Citation', edition: 'ALWD Guide to Legal Citation (7th ed.)' },
    { id: 'bluebook', name: 'The Bluebook (21st ed.)', edition: 'The Bluebook: A Uniform System of Citation (21st ed.)' },
    { id: 'mcgill', name: 'McGill', edition: 'Canadian Guide to Uniform Legal Citation (9th ed.)' },
  ],
  rules: [
    {
      id: 'usc-date-parenthetical',
      severity: { alwd: 'off', bluebook: 'warning', mcgill: 'warning' },
      area: 'statutes', title: 'Date parenthetical', topic: 'statutes — date',
    },
    {
      id: 'reporter-unknown',
      severity: { alwd: 'warning', bluebook: 'warning', mcgill: 'warning' },
      area: 'cases', title: 'Unrecognised reporter', topic: 'cases — reporter',
    },
    {
      // `Id.` is not a Canadian citation form: McGill does not state this one.
      id: 'id-not-italic',
      severity: { alwd: 'warning', bluebook: 'warning' },
      area: 'typeface', title: '"Id." is not italicised', topic: 'typeface — id',
    },
  ],
};

const ruleOf = (id) => catalog.rules.find((r) => r.id === id);

function stateOn(schema, severity = {}) {
  return { ...freshState(), schema, severity };
}

describe('what counts as an override', () => {
  it('is a severity that differs from the manual in force', () => {
    const state = stateOn('alwd', { 'usc-date-parenthetical': 'warning' });
    assert.equal(isOverridden(ruleOf('usc-date-parenthetical'), state), true);
  });

  it('is not a severity the manual in force already gives the rule', () => {
    // Chosen under ALWD, where the rule is off. The Bluebook has it at warning already,
    // so under the Bluebook this says nothing the Bluebook was not saying.
    const state = stateOn('bluebook', { 'usc-date-parenthetical': 'warning' });
    assert.equal(isOverridden(ruleOf('usc-date-parenthetical'), state), false);
  });

  it('is not a rule the manual in force does not state', () => {
    const state = stateOn('mcgill', { 'id-not-italic': 'off' });
    assert.equal(applies(ruleOf('id-not-italic'), 'mcgill'), false);
    assert.equal(isOverridden(ruleOf('id-not-italic'), state), false);
  });

  it('is not a rule the catalog has never heard of', () => {
    // `ruleOf` returns undefined for an id out of an older recite.toml. Reading `.id`
    // off it before the guard is how this used to throw.
    const state = stateOn('alwd', { 'rule-that-went-away': 'off' });
    assert.doesNotThrow(() => isOverridden(undefined, state));
    assert.equal(isOverridden(undefined, state), false);
  });

  it('survives the manual it was chosen under, without being in force meanwhile', () => {
    const severity = { 'usc-date-parenthetical': 'warning' };
    assert.equal(isOverridden(ruleOf('usc-date-parenthetical'), stateOn('alwd', severity)), true);
    assert.equal(isOverridden(ruleOf('usc-date-parenthetical'), stateOn('bluebook', severity)), false);
    // Back again, and it is a difference once more — which is why it is held, not deleted.
    assert.equal(isOverridden(ruleOf('usc-date-parenthetical'), stateOn('alwd', severity)), true);
  });
});

describe('the configuration it writes', () => {
  it('writes a severity that differs', () => {
    const toml = toToml(stateOn('alwd', { 'usc-date-parenthetical': 'warning' }), catalog);
    assert.match(toml, /\[severity]/);
    assert.match(toml, /"usc-date-parenthetical" = "warning"/);
  });

  it('writes no line for a severity the manual already gives', () => {
    const toml = toToml(stateOn('bluebook', { 'usc-date-parenthetical': 'warning' }), catalog);
    assert.doesNotMatch(toml, /usc-date-parenthetical/);
    assert.doesNotMatch(toml, /\[severity]/);
  });

  it('writes no line for a rule the manual does not state', () => {
    const toml = toToml(stateOn('mcgill', { 'id-not-italic': 'off' }), catalog);
    assert.doesNotMatch(toml, /id-not-italic/);
  });

  it('is empty when every held override is a no-op under the manual in force', () => {
    const state = stateOn(DEFAULTS.schema, { 'reporter-unknown': 'warning' });
    assert.equal(toToml(state, catalog), '');
    assert.equal(isDefault(state, catalog), true);
  });

  it('still reports the severity the rule will be checked at', () => {
    // Not written is not the same as not chosen: the rule list has to go on showing the
    // held value under the manual that agrees with it.
    const state = stateOn('bluebook', { 'usc-date-parenthetical': 'warning' });
    assert.equal(effectiveSeverity(ruleOf('usc-date-parenthetical'), state), 'warning');
  });
});

describe('the court the document is going to', () => {
  const withForumRule = {
    ...catalog,
    rules: [...catalog.rules, {
      id: 'authority-persuasive',
      severity: { alwd: 'warning', bluebook: 'warning' },
      area: 'authority', title: 'Persuasive authority', topic: 'authority',
    }],
  };

  it('is written as [authority] court', () => {
    const state = { ...freshState(), schema: 'alwd', forum: 'N.D. Cal.' };
    assert.equal(toToml(state, withForumRule), '[authority]\ncourt = "N.D. Cal."');
  });

  it('is not written when none is chosen', () => {
    assert.equal(toToml({ ...freshState(), schema: 'alwd' }, withForumRule), '');
  });

  it('is held but not written under a manual that does not grade authority', () => {
    const state = { ...freshState(), schema: 'mcgill', forum: 'N.D. Cal.' };
    assert.equal(forumApplies(withForumRule, 'mcgill'), false);
    assert.ok(!toToml(state, withForumRule).includes('[authority]'));
    assert.equal(state.forum, 'N.D. Cal.');
  });

  it('is offered federal courts first, then each state under its name', () => {
    const groups = forumGroups([
      { abbrev: 'Cal.', name: 'Supreme Court of California', class: 'state-high', place: 'ca' },
      { abbrev: 'N.D. Cal.', name: 'N.D. Cal.', class: 'district', place: 'ca' },
      { abbrev: 'U.S.', name: 'Supreme Court of the United States', class: 'scotus' },
      { abbrev: 'Ala.', name: 'Supreme Court of Alabama', class: 'state-high', place: 'al' },
    ]);
    assert.deepEqual(groups.map(([label, list]) => [label, list.map((c) => c.abbrev)]), [
      ['Supreme Court', ['U.S.']],
      ['Federal district courts', ['N.D. Cal.']],
      ['State courts — Alabama', ['Ala.']],
      ['State courts — California', ['Cal.']],
    ]);
  });
});
