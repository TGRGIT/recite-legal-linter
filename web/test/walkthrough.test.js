/**
 * The walkthrough's decisions.
 *
 * Its arithmetic — which edits apply, what the corrected text is — belongs to
 * `recite::apply` and is tested there. What is here is the part that only exists in the
 * browser: what the writer chose, what survives moving between citations, and what is
 * handed to the rebuild at the end. Every one of the bugs these cover was invisible from
 * the outside, because a wrong decision still produces a card that looks right.
 */

import { describe, it, beforeEach } from 'node:test';
import assert from 'node:assert/strict';

import { install, byText, containing, click, type, descendants } from './dom-stub.js';

import {
  createWalkthrough, resolve, applyEdits, reporterSwap, rebuildEdits,
} from '../public/assets/walkthrough.js';

let root;
beforeEach(() => { root = install(); });

/**
 * `123 F.3rd 456 (2d Cir. 1920)` — two rules want the same five characters differently,
 * and one rule wants the court abbreviation fixed whatever they decide.
 */
const CONTESTED = {
  citations: [{ block: 0, start: 0, end: 28, kind: 'case', volume: 123, reporter: 'F.3d', page: 456, tripleStart: 0, tripleEnd: 13 }],
  diagnostics: [
    { rule: 'reporter-ordinal-form', severity: 'error', message: 'write F.3d', schemaRule: 'ALWD 12.4', block: 0, start: 4, end: 9 },
    { rule: 'court-abbreviation-form', severity: 'warning', message: 'write 2d Cir.', schemaRule: 'ALWD 12.6', block: 0, start: 15, end: 23 },
  ],
  corrections: [{
    citation: 0,
    findings: [0, 1],
    original: '123 F.3rd 456 (2d. Cir. 1920)',
    corrected: '123 F.3rd 456 (2d Cir. 1920)',
    edits: [{ start: 15, end: 23, replacement: '2d Cir.', rule: 'court-abbreviation-form' }],
    choices: [{
      start: 4,
      end: 9,
      was: 'F.3rd',
      options: [['F.3d', 'reporter-ordinal-form'], ['F.', 'reporter-series-year']],
    }],
  }],
  lookups: {},
};

/** Two citations, the first uncontested, so there is somewhere to go Back from. */
const TWO = {
  citations: [
    { block: 0, start: 0, end: 20, kind: 'case' },
    { block: 0, start: 40, end: 69, kind: 'case' },
  ],
  diagnostics: [
    { rule: 'case-name-et-al', severity: 'error', message: 'drop et al.', schemaRule: 'ALWD 12.2', block: 0, start: 5, end: 12 },
    { rule: 'reporter-ordinal-form', severity: 'error', message: 'write F.3d', schemaRule: 'ALWD 12.4', block: 0, start: 44, end: 49 },
  ],
  corrections: [
    {
      citation: 0,
      findings: [0],
      original: 'Roe et al. v. Wade',
      corrected: 'Roe v. Wade',
      edits: [{ start: 4, end: 11, replacement: '', rule: 'case-name-et-al' }],
    },
    CONTESTED.corrections[0],
  ],
  lookups: {},
};

function start(report) {
  const finished = [];
  const walk = createWalkthrough({
    root,
    onSelect: () => {},
    onFinish: (decisions) => finished.push(decisions),
    lint: async () => [],
  });
  walk.start(report);
  return { walk, finished };
}

describe('a contested span', () => {
  it('is not a decision on its own', () => {
    const { walk } = start(CONTESTED);
    click(byText(root, 'F.3dreporter-ordinal-form'));

    // Picking an option used to write a decision with no text in it. `collect` then
    // reported the citation as changed — to `undefined` — and the rebuild spliced that
    // over the writer's citation.
    const [{ decision }] = walk.decisions();
    assert.equal(decision.mode, 'keep');
    assert.equal(decision.text, '123 F.3rd 456 (2d. Cir. 1920)');
    assert.deepEqual(decision.edits, []);
  });

  it('holds "Use this" until it is settled, and releases it after', () => {
    start(CONTESTED);
    assert.equal(byText(root, 'Use this · finish').disabled, true);

    click(byText(root, 'F.3dreporter-ordinal-form'));
    assert.equal(byText(root, 'Use this · finish').disabled, false);
  });

  it('carries the pick into the decision', () => {
    const { walk } = start(CONTESTED);
    click(byText(root, 'F.3dreporter-ordinal-form'));
    click(byText(root, 'Use this · finish'));

    const [{ decision }] = walk.decisions();
    assert.equal(decision.mode, 'accept');
    assert.equal(decision.text, '123 F.3d 456 (2d Cir. 1920)');
  });

  it('is still settled after going Back to it', () => {
    const { walk } = start(TWO);
    click(byText(root, 'Keep mine'));            // citation 1 of 2, on to the next
    click(byText(root, 'F.3dreporter-ordinal-form'));
    click(byText(root, 'Use this · finish'));

    // `decide` used to replace the whole entry, picks included, so coming back showed a
    // citation whose disagreement had been settled as though it never had been.
    walk.previous();
    walk.next();
    assert.equal(byText(root, 'Use this · finish').disabled, false, 'the pick must have survived');
    assert.ok(containing(root, 'F.3d 456'), 'and the preview must still show it');
  });
});

describe('the writer\'s own wording', () => {
  it('can be committed, which is the whole point of the field', async () => {
    const { walk, finished } = start(CONTESTED);
    const field = descendants(root).find((n) => n.getAttribute('placeholder') === 'or type your own…');
    assert.ok(field, 'there is a field');

    const use = byText(root, 'Use mine');
    assert.equal(use.disabled, true, 'nothing typed, nothing to use');

    type(field, '123 F.3d 456 (2d Cir. 1920)');
    assert.equal(use.disabled, false);
    click(use);

    assert.equal(finished.length, 1, 'the last citation finishes the run');
    assert.equal(finished[0][0].decision.mode, 'custom');
    assert.equal(finished[0][0].decision.text, '123 F.3d 456 (2d Cir. 1920)');
  });

  it('commits on Enter too', () => {
    const { walk, finished } = start(CONTESTED);
    const field = descendants(root).find((n) => n.getAttribute('placeholder') === 'or type your own…');
    type(field, '123 F.3d 456 (1920)');
    field.dispatch('keydown', { key: 'Enter' });
    assert.equal(finished[0][0].decision.text, '123 F.3d 456 (1920)');
  });

  it('is still there, and still committable, after going Back to it', () => {
    const { walk } = start(TWO);
    const first = () => descendants(root).find((n) => n.getAttribute('placeholder') === 'or type your own…');
    type(first(), 'Roe v. Wade, 410 U.S. 113');
    click(byText(root, 'Use mine'));                 // on to citation 2 of 2
    walk.previous();

    assert.equal(first().value, 'Roe v. Wade, 410 U.S. 113', 'the wording comes back');
    assert.equal(byText(root, 'Use mine').disabled, false, 'and can be committed again');
  });

  it('will not commit the citation unchanged', () => {
    const { walk, finished } = start(CONTESTED);
    const field = descendants(root).find((n) => n.getAttribute('placeholder') === 'or type your own…');
    type(field, '123 F.3rd 456 (2d. Cir. 1920)');
    field.dispatch('keydown', { key: 'Enter' });
    assert.equal(finished.length, 0, 'that is "Keep mine", and it is already a button');
  });
});

describe('the progress bar', () => {
  it('sets its width where the content security policy allows it', () => {
    start(TWO);
    const fill = descendants(root).find((n) => n.className === 'walk-fill');
    // `style-src 'self'` blocks a `style` attribute and does not govern the CSSOM, so
    // the width has to arrive as a property assignment. As an attribute it was dropped
    // in production and the bar never moved.
    assert.equal(fill.getAttribute('style'), null, 'not an attribute the policy would drop');
    assert.equal(fill.style.width, '0%');
  });
});

describe('splicing', () => {
  it('leaves every byte between the edits alone', () => {
    // The line break is the point: replacing the whole citation would write the block's
    // text back over the file, and the block's text has the break turned into a space.
    const original = 'Smith v. Jones Company et al., 12\nF.3d 1, 4-19 (2d. Cir. 1990)';
    const out = applyEdits(original, [
      { start: 9, end: 22, replacement: 'Jones Co.' },
      { start: 48, end: 51, replacement: '2d' },
    ]);
    assert.ok(out.includes('12\nF.3d'), 'the hard line break survives');
  });

  it('drops corrections the reporter swap would overwrite anyway', () => {
    const step = CONTESTED.corrections[0];
    const citation = CONTESTED.citations[0];
    const edits = reporterSwap(step, citation, ['F.3d'], '162 N.E. 99');
    // The court fix at 15..23 is outside the triple and survives; the contested span at
    // 4..9 is inside it and does not.
    assert.deepEqual(edits.map((e) => [e.start, e.end]), [[0, 13], [15, 23]]);
    assert.equal(applyEdits(step.original, edits), '162 N.E. 99 (2d Cir. 1920)');
  });
});

describe('the edits a rebuilt file needs', () => {
  const citations = [
    { block: 3, start: 100, end: 130 },
    { block: 5, start: 40, end: 60 },
  ];

  it('shifts narrow edits from the citation to the block', () => {
    const changes = [{
      step: { citation: 0, original: 'Roe et al. v. Wade' },
      decision: { mode: 'accept', text: 'Roe v. Wade', edits: [{ start: 4, end: 11, replacement: '' }] },
    }];
    assert.deepEqual(rebuildEdits(changes, citations), [
      { block: 3, start: 104, end: 111, text: '' },
    ]);
  });

  it('replaces the whole citation where the writer typed their own', () => {
    const changes = [{
      step: { citation: 1, original: '1 F.3d 2' },
      decision: { mode: 'custom', text: '1 F.3d 2 (1st Cir. 1993)', edits: [] },
    }];
    assert.deepEqual(rebuildEdits(changes, citations), [
      { block: 5, start: 40, end: 60, text: '1 F.3d 2 (1st Cir. 1993)' },
    ]);
  });
});
