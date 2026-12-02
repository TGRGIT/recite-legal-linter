/**
 * What leaves the tab as a file.
 *
 * The JSON export must not carry the document, and the text export must read as the
 * command line prints it. Both are plain functions of the report, which is why they can
 * be checked here without a browser.
 */

import { describe, it } from 'node:test';
import assert from 'node:assert/strict';

import { stem, textReport, withoutTheDocument } from '../public/assets/export.js';
import { freshState } from '../public/assets/settings.js';

const catalog = {
  schemas: [{ id: 'alwd', name: 'ALWD Guide to Legal Citation' }],
  rules: [{ id: 'reporter-series-year', topic: 'reporter series', severity: { alwd: 'warning' } }],
};

const report = {
  path: 'brief.docx',
  schemaEdition: 'ALWD Guide to Legal Citation (7th ed.)',
  stats: { errors: 0, warnings: 1, citations: 2 },
  blocks: [
    { index: 0, kind: 'paragraph', label: 'paragraph 1', page: null, emphasis: [],
      text: 'As held in Doe v. Roe, 400 F.2d 100 (7th Cir. 2005), the claim fails.' },
  ],
  diagnostics: [{
    block: 0, start: 27, end: 31, rule: 'reporter-series-year', severity: 'warning',
    schemaRule: 'ALWD 19.4(a)', message: 'F.2d covers 1924–1993; a 2005 decision belongs in F.3d',
    snippet: 'F.2d', suggestion: 'F.3d', notes: ['a note'],
  }],
};

describe('stem', () => {
  it('drops one extension and keeps everything else', () => {
    assert.equal(stem('brief.final.docx'), 'brief.final');
    assert.equal(stem('brief'), 'brief');
    assert.equal(stem('.hidden'), '.hidden');
    assert.equal(stem('trailing.'), 'trailing.');
  });
});

describe('the JSON export', () => {
  it('keeps every block address and drops the text', () => {
    const out = withoutTheDocument(report);
    assert.deepEqual(out.blocks, [{ index: 0, kind: 'paragraph', label: 'paragraph 1', page: null }]);
  });

  it('gives each finding the stretch it is read in', () => {
    const [finding] = withoutTheDocument(report).diagnostics;
    assert.ok(finding.context.includes('400 F.2d 100'));
    assert.ok(!('context' in report.diagnostics[0]), 'the report itself is untouched');
  });
});

describe('the text export', () => {
  it('prints a finding the way the command line does', () => {
    const text = textReport(report, { settings: freshState(), catalog });
    assert.ok(text.includes('brief.docx:paragraph 1 warning[reporter-series-year]  ALWD 19.4(a) — reporter series\n'));
    assert.ok(text.includes('  | F.2d\n  suggestion: "F.3d"\n  note: a note\n'));
    assert.ok(text.endsWith('0 errors, 1 warning — 2 citations checked against ALWD Guide to Legal Citation (7th ed.)\n'));
  });

  it('appends the settings only where they differ from the defaults', () => {
    const settings = freshState();
    assert.ok(!textReport(report, { settings, catalog }).includes('# settings'));
    settings.documentType = 'academic';
    const text = textReport(report, { settings, catalog });
    assert.ok(text.includes('# settings\n# [general]\n# document_type = "academic"'));
  });
});
