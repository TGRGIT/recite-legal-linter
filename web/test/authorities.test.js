/**
 * The table of authorities.
 *
 * Which authority an `Id.` or a `supra` means is decided in Rust and arrives on the
 * citation as `authority: [section, entry]`. What is here is the join the page makes on
 * it — from a citation to its entry, and from an entry's places back to citations — and
 * the one way that goes wrong without throwing: a place attributed to the wrong citation,
 * which still renders as a perfectly good chip.
 */

import { describe, it, beforeEach } from 'node:test';
import assert from 'node:assert/strict';

import { install, descendants, containing, click } from './dom-stub.js';

import {
  entryOf, describeReference, tally, renderAuthorities, emblem, renderChain,
} from '../public/assets/authorities.js';

let root;
beforeEach(() => { root = install(); });

/** `Roe ... Id. ... Posner ... Posner, supra ... Roe, 410 U.S. at 166.` */
const REPORT = {
  blocks: [
    { index: 0, kind: 'paragraph', label: 'paragraph 1', text: '' },
    { index: 1, kind: 'paragraph', label: 'paragraph 2', text: '' },
    { index: 2, kind: 'footnote', label: 'footnote 1', text: '' },
  ],
  citations: [
    { block: 0, start: 0, end: 10, kind: 'case', authority: [0, 0] },
    { block: 0, start: 12, end: 22, kind: 'id', authority: [0, 0] },
    { block: 1, start: 0, end: 30, kind: 'secondary', authority: [2, 0] },
    { block: 2, start: 0, end: 20, kind: 'supra', authority: [2, 0] },
    { block: 2, start: 22, end: 40, kind: 'case', shortForm: true, authority: [0, 0] },
    // After a string citation: the linter could not say, so nor does the page.
    { block: 2, start: 42, end: 45, kind: 'id' },
  ],
  authorities: {
    sections: [
      {
        title: 'Cases',
        entries: [{
          citation: 'Roe v. Wade, 410 U.S. 113 (1973)',
          count: 2,
          appearances: [
            { citation: 0, form: 'full' },
            { citation: 1, form: 'id' },
            { citation: 4, form: 'short' },
          ],
        }],
      },
      { title: 'Statutes and Regulations', entries: [] },
      {
        title: 'Other Authorities',
        entries: [{
          citation: 'Richard A. Posner, The Problems of Jurisprudence',
          count: 1,
          appearances: [
            { citation: 2, form: 'full' },
            { citation: 3, form: 'supra' },
          ],
        }],
      },
    ],
  },
};

describe('tracing a citation to its authority', () => {
  it('names the authority an Id. or a supra stands for', () => {
    assert.equal(describeReference(REPORT, 1), 'Id. — refers to Roe v. Wade, 410 U.S. 113 (1973)');
    assert.equal(describeReference(REPORT, 3),
      'supra — refers to Richard A. Posner, The Problems of Jurisprudence');
    assert.equal(describeReference(REPORT, 4), 'Short form of Roe v. Wade, 410 U.S. 113 (1973)');
  });

  it('says nothing about a full citation, or one the linter could not trace', () => {
    assert.equal(describeReference(REPORT, 0), null);
    assert.equal(describeReference(REPORT, 5), null);
    assert.equal(entryOf(REPORT, REPORT.citations[5]), null);
  });

  it('counts references apart from citations', () => {
    assert.equal(tally(REPORT.authorities.sections[0].entries[0]),
      'cited 2 times · 1 short form · 1 Id.');
    assert.equal(tally(REPORT.authorities.sections[2].entries[0]), 'cited 1 time · 1 supra');
  });
});

describe('the table', () => {
  it('leaves out empty sections', () => {
    renderAuthorities(root, REPORT);
    assert.ok(containing(root, 'Cases'));
    assert.equal(containing(root, 'Statutes and Regulations'), null);
  });

  it('takes each place to the citation it names', () => {
    const shown = [];
    renderAuthorities(root, REPORT, { onShow: (entry, citation) => shown.push([entry.citation, citation]) });
    const places = descendants(root).filter((n) => n.tagName === 'BUTTON' && n.className.includes('toa-place'));
    assert.deepEqual(places.map((n) => n.textContent), [
      'paragraph 1full', 'paragraph 1Id.', 'footnote 1short form',
      'paragraph 2full', 'footnote 1supra',
    ]);
    click(places[4]);
    click(places[1]);
    assert.deepEqual(shown, [
      ['Richard A. Posner, The Problems of Jurisprudence', 3],
      ['Roe v. Wade, 410 U.S. 113 (1973)', 1],
    ]);
  });
});

describe('the chain behind a mandatory authority', () => {
  const CHAIN = [
    { court: 'U.S.', name: 'Supreme Court of the United States', role: 'cited', overNext: 'hears appeals from' },
    { court: '9th Cir.', name: 'United States Court of Appeals for the Ninth Circuit', role: 'via', overNext: 'hears appeals from' },
    { court: 'N.D. Cal.', name: 'United States District Court for the Northern District of California', role: 'forum' },
  ];

  it('reads from the deciding court down to the forum', () => {
    const node = renderChain(CHAIN);
    const lines = descendants(node).filter((n) => n.tagName === 'LI').map((n) => n.textContent);
    assert.deepEqual(lines, [
      'USU.S.Supreme Court of the United Statesdecided the case',
      'hears appeals from',
      '99th Cir.United States Court of Appeals for the Ninth Circuit',
      'hears appeals from',
      'NDCN.D. Cal.United States District Court for the Northern District of Californiayour court',
    ]);
  });

  it('marks each court with a monogram, not a seal', () => {
    assert.equal(emblem('U.S.'), 'US');
    assert.equal(emblem('9th Cir.'), '9');
    assert.equal(emblem('2d Cir.'), '2');
    assert.equal(emblem('1st Cir.'), '1');
    assert.equal(emblem('D.C. Cir.'), 'DC');
    assert.equal(emblem('Fed. Cir.'), 'Fed');
    assert.equal(emblem('Cal. Ct. App.'), 'CCA');
  });

  it('is drawn only where the linter sent one', () => {
    const report = structuredClone(REPORT);
    report.authorities.sections[0].entries[0].chain = CHAIN;
    report.authorities.sections[0].entries[0].level = 'mandatory';
    renderAuthorities(root, report);
    const chains = descendants(root).filter((n) => n.className === 'toa-chain');
    assert.equal(chains.length, 1);
  });
});
