/**
 * The results panel.
 *
 * The join it performs is the part worth testing, because every way it can go wrong
 * produces a panel that still looks like a panel: a row for a citation the document no
 * longer contains, a row missing for a citation that was never sent, a verdict
 * attributed to the wrong case because two lists were walked in different orders, an
 * empty paragraph where an explanation was supposed to be. None of those throws, and
 * none of them is visible without knowing what the answer should have been.
 *
 * The rendering is checked for one thing only, and it is the one that matters: a case
 * name arrives from a database and is somebody else's string, so it has to reach the
 * page as text and never as markup.
 */

import { describe, it, beforeEach } from 'node:test';
import assert from 'node:assert/strict';

import { install, descendants, containing, byText, click } from './dom-stub.js';

import { lookupRows, renderLookups } from '../public/assets/lookups.js';

let root;
beforeEach(() => { root = install(); });

/**
 * A report of two authorities, the second cited twice.
 *
 * Deliberately in an order that disagrees with the one the verdicts arrive in: a Rust
 * `BTreeMap` sorts `1 F.3d 2` before `410 U.S. 113`, and the document does not.
 */
function report(lookups) {
  return {
    schema: 'alwd',
    schemaName: 'the ALWD Guide to Legal Citation',
    documentType: 'practice',
    blocks: [
      { index: 0, label: 'paragraph 1', text: 'See Roe v. Wade, 410 U.S. 113 (1973).' },
      { index: 1, label: 'paragraph 2', text: 'And Doe v. Roe, 1 F.3d 2 (1st Cir. 1993); see 1 F.3d 2.' },
    ],
    citations: [
      { block: 0, start: 4, end: 36, kind: 'case', volume: 410, reporter: 'U.S.', page: 113 },
      { block: 1, start: 4, end: 39, kind: 'case', volume: 1, reporter: 'F.3d', page: 2 },
      { block: 1, start: 45, end: 54, kind: 'case', volume: 1, reporter: 'F.3d', page: 2 },
    ],
    ...(lookups === undefined ? {} : { lookups }),
  };
}

const ROE = {
  citation: '410 U.S. 113',
  status: 'found',
  matches: [{
    caseName: 'Roe v. Wade',
    dateFiled: '1973-01-22',
    year: 1973,
    url: 'https://www.courtlistener.com/opinion/108713/roe-v-wade/',
    alternatives: ['410 U.S. 113', '93 S. Ct. 705'],
  }],
};

const ROE_CITE = [{ caseName: 'Roe v. Wade', rest: ', 410 U.S. 113 (1973)' }];

describe('the rows the panel is built from', () => {
  it('are one per citation a database could resolve, in document order', () => {
    const rows = lookupRows(report({ '410 U.S. 113': ROE }), { '410 U.S. 113': ROE_CITE });
    assert.deepEqual(rows.map((r) => r.key), ['410 U.S. 113', '1 F.3d 2']);
  });

  it('collapse the repeats of one authority into one row that says how many', () => {
    const [, second] = lookupRows(report({}), {});
    assert.equal(second.occurrences, 2);
    assert.equal(second.where, 'paragraph 2');
  });

  it('quote the citation as the document has it, not as it was sent', () => {
    const [first] = lookupRows(report({}), {});
    assert.equal(first.written, 'Roe v. Wade, 410 U.S. 113 (1973)');
  });

  it('survive a report that has never been checked at all', () => {
    // `lookups` is omitted from the wire format entirely when it is empty, so this is
    // `undefined` and not `{}`. A reader that indexes it without a guard throws here.
    const rows = lookupRows(report(undefined), undefined);
    assert.deepEqual(rows.map((r) => r.state), ['neverChecked', 'neverChecked']);
  });

  it('leave out an answer for a citation the document no longer contains', () => {
    // The exchanges outlive a re-lint, so an edited brief can still be holding one.
    const rows = lookupRows(report({ '410 U.S. 113': ROE, '99 U.S. 1': { status: 'notFound' } }), {});
    assert.deepEqual(rows.map((r) => r.key), ['410 U.S. 113', '1 F.3d 2']);
  });

  it('tell a found citation with no opinion attached from one with an opinion', () => {
    const rows = lookupRows(report({
      '410 U.S. 113': ROE,
      '1 F.3d 2': { citation: '1 F.3d 2', status: 'found' },
    }), {});
    assert.deepEqual(rows.map((r) => r.state), ['found', 'foundBare']);
  });

  it('take an empty explanation as no explanation', () => {
    // The linter back-fills a verdict for a citation the API passed over, and its
    // explanation is the empty string — which serialises, because it is `Some("")`.
    const [first] = lookupRows(report({
      '410 U.S. 113': { citation: '410 U.S. 113', status: 'reporterUnknown', detail: '' },
    }), {});
    assert.equal(first.detail, null);
  });

  it('pair each answer with the citation assembled for it, by position', () => {
    const two = {
      citation: '1 F.3d 2',
      status: 'ambiguous',
      matches: [{ caseName: 'First', alternatives: [] }, { caseName: 'Second', alternatives: [] }],
    };
    const cites = { '1 F.3d 2': [{ caseName: 'First', rest: ', 1 F.3d 2' }, { caseName: 'Second', rest: ', 1 F.3d 2' }] };
    const [, second] = lookupRows(report({ '1 F.3d 2': two }), cites);
    assert.equal(second.state, 'ambiguous');
    assert.deepEqual(second.matches.map((m) => [m.match.caseName, m.cite.caseName]),
      [['First', 'First'], ['Second', 'Second']]);
  });
});

describe('the panel', () => {
  const open = (extra = {}) => renderLookups(root, {
    report: report({ '410 U.S. 113': ROE }),
    cites: { '410 U.S. 113': ROE_CITE },
    waiting: ['1 F.3d 2'],
    failure: null,
    retryAt: null,
    onRetry: () => {},
    ...extra,
  });

  it('shows the case, the date and the assembled citation', () => {
    open();
    assert.ok(containing(root, 'Roe v. Wade, 410 U.S. 113 (1973)'), 'the assembled citation');
    assert.ok(containing(root, 'Decided 1973-01-22.'), 'the date');
    assert.ok(containing(root, '93 S. Ct. 705'), 'the parallel reporter');
  });

  it('says which manual the citation form is written under', () => {
    open();
    assert.ok(containing(root, 'the ALWD Guide to Legal Citation'));
  });

  it('offers to check the ones that were not, and says how many', () => {
    let asked = 0;
    open({ onRetry: () => { asked += 1; } });
    click(byText(root, 'Check the rest (1)'));
    assert.equal(asked, 1);
  });

  it('holds the retry back while a throttle is still running, and says for how long', () => {
    const teardown = open({ retryAt: Date.now() + 30_000 });
    const button = descendants(root).find((n) => n.tagName === 'BUTTON');
    assert.equal(button.getAttribute('aria-disabled'), 'true');
    assert.match(button.textContent, /wait \d+s$/);
    teardown();
  });

  it('declines a press it has held back', () => {
    let asked = 0;
    const teardown = open({ retryAt: Date.now() + 30_000, onRetry: () => { asked += 1; } });
    descendants(root).find((n) => n.tagName === 'BUTTON').dispatch('click');
    assert.equal(asked, 0);
    teardown();
  });

  it('counts the rows the way the rows describe themselves', () => {
    // A `found` verdict with no opinion attached is not a case on record, and the row
    // says so. Counting it in the lede made the summary contradict the row beneath it.
    renderLookups(root, {
      report: report({
        '410 U.S. 113': ROE,
        '1 F.3d 2': { citation: '1 F.3d 2', status: 'found' },
      }),
      cites: { '410 U.S. 113': ROE_CITE },
      waiting: [],
      onRetry: () => {},
    });
    assert.ok(containing(root, '2 citations recite could ask about · 1 with a case on record.'));
  });

  it('says once, at the top, what went wrong with the run', () => {
    open({ failure: 'CourtListener could not be reached.' });
    assert.equal(
      descendants(root).filter((n) => n.className === 'cl-failure').length, 1);
  });

  it('puts nothing at all where there is no failure to report', () => {
    // `Element.append` stringifies what it is given, so the conditional section every
    // module writes as `x ? el(…) : null` arrives on the page as the word "null" unless
    // it goes through `dom.js`'s helper. It did, once, above the first row.
    open({ failure: null });
    assert.doesNotMatch(root.textContent, /null/);
  });

  it('does not list the reporter its own citation is built on as somewhere else', () => {
    // ALWD cites a state case to its regional reporter, so a citation written to the
    // official reports comes back assembled to a different one. Listing that one under
    // "also reported at" contradicts the line directly above it.
    renderLookups(root, {
      report: report({
        '410 U.S. 113': {
          citation: '410 U.S. 113',
          status: 'found',
          matches: [{ caseName: 'Palsgraf v. Long Island R.R.', alternatives: ['162 N.E. 99', '410 U.S. 113'] }],
        },
      }),
      cites: { '410 U.S. 113': [{ caseName: 'Palsgraf v. Long Island R.R.', rest: ', 162 N.E. 99 (1928)', triple: '162 N.E. 99' }] },
      waiting: [],
      onRetry: () => {},
    });
    assert.equal(descendants(root).filter((n) => n.className === 'cl-alts').length, 0);
  });

  it('marks the hole where a court belongs rather than closing up around it', () => {
    renderLookups(root, {
      report: report({ '1 F.3d 2': { citation: '1 F.3d 2', status: 'found', matches: [{ caseName: 'Doe v. Roe', alternatives: [] }] } }),
      cites: { '1 F.3d 2': [{ caseName: 'Doe v. Roe', rest: ', 1 F.3d 2 ([court] 1993)', courtUnknown: true }] },
      waiting: [],
      onRetry: () => {},
    });
    const gap = descendants(root).find((n) => n.className === 'cl-gap');
    assert.equal(gap?.textContent, '[court]');
    assert.ok(containing(root, 'does not identify the deciding court'));
  });

  it('renders a case name as text, never as markup', () => {
    // It is a string from a database, and `el()` has no `innerHTML` in it — this is the
    // assertion that keeps it that way. The stub parses no HTML, so what is checked is
    // that the name arrives as one text node and adds no elements of its own.
    const hostile = '<img src=x onerror=alert(1)>';
    renderLookups(root, {
      report: report({ '410 U.S. 113': { ...ROE, matches: [{ ...ROE.matches[0], caseName: hostile }] } }),
      cites: { '410 U.S. 113': [{ caseName: hostile, rest: ', 410 U.S. 113 (1973)' }] },
      waiting: [],
      onRetry: () => {},
    });
    assert.ok(containing(root, hostile), 'the name is on the page, literally');
    assert.equal(descendants(root).filter((n) => n.tagName === 'IMG').length, 0);
  });

  it('links only to courtlistener.com, and only where the linter kept an address', () => {
    open();
    for (const a of descendants(root).filter((n) => n.tagName === 'A')) {
      assert.match(a.getAttribute('href'), /^https:\/\/www\.courtlistener\.com\//);
      assert.equal(a.getAttribute('rel'), 'noreferrer noopener');
    }
  });
});
