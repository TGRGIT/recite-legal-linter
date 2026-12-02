/**
 * Getting a report out of the tab: as text, as JSON, or as the settings that produced it.
 * Written from what is already here; nothing is sent anywhere.
 */

import { el, plural } from './dom.js';
import { placeOf, contextRange } from './render.js';
import { toToml, tomlOrDefault, isDefault, ruleOf } from './settings.js';
import { toast } from './chrome.js';

/** `brief.docx` → `brief`; a name with no extension is kept whole. */
export function stem(filename) {
  const dot = filename.lastIndexOf('.');
  return dot > 0 && dot < filename.length - 1 ? filename.slice(0, dot) : filename;
}

export function exportReport(kind, { report, settings, catalog }) {
  if (!report && kind !== 'toml') return;
  const base = stem(report?.path ?? 'recite');

  if (kind === 'toml') {
    download(`${base}.recite.toml`, `${tomlOrDefault(settings, catalog)}\n`, 'text/plain');
  } else if (kind === 'json') {
    download(`${base}.recite.json`, JSON.stringify(withoutTheDocument(report), null, 2),
      'application/json');
  } else {
    download(`${base}.recite.txt`, textReport(report, { settings, catalog }), 'text/plain');
  }
}

/**
 * The report, without the document in it.
 *
 * `report.blocks` carries the text of every block, because the document view is built
 * from it — which makes the report as it stands in this tab a copy of the brief. A file
 * somebody exports is a file somebody sends, and "every finding with its rule" is not
 * what they would mean to attach. So the blocks keep their addresses and lose their
 * text.
 *
 * Each finding takes with it the stretch it is read in — the same context the findings
 * list puts on screen — because its own `snippet` is the matched text by itself, `F.2d`
 * or `Id.`, and an offset into a block that is no longer there points at nothing. That
 * is a line of a brief per finding rather than the brief.
 */
export function withoutTheDocument(report) {
  return {
    ...report,
    diagnostics: report.diagnostics.map((finding) => {
      const text = report.blocks[finding.block]?.text;
      if (text === undefined) return finding;
      const { start, end } = contextRange(finding, text);
      return { ...finding, context: text.slice(start, end) };
    }),
    blocks: report.blocks.map(({ text, emphasis, ...address }) => address),
  };
}

/** The report as the command line prints it. */
export function textReport(report, { settings, catalog }) {
  const lines = [];
  for (const d of report.diagnostics) {
    const rule = ruleOf(catalog, d.rule);
    lines.push(`${report.path}:${placeOf(report, d.block)} ${d.severity}[${d.rule}]  ${d.schemaRule}`
      + (rule ? ` — ${rule.topic}` : ''));
    lines.push(`  ${d.message}`);
    lines.push(`  | ${d.snippet}`);
    if (d.suggestion) lines.push(`  suggestion: ${JSON.stringify(d.suggestion)}`);
    for (const note of d.notes) lines.push(`  note: ${note}`);
    lines.push('');
  }
  const { errors, warnings, citations } = report.stats;
  lines.push(
    `${plural(errors, 'error')}, ${plural(warnings, 'warning')} — `
    + `${plural(citations, 'citation')} checked against ${report.schemaEdition}`);
  if (!isDefault(settings, catalog)) {
    lines.push('', '# settings', ...toToml(settings, catalog).split('\n').map((l) => `# ${l}`));
  }
  return `${lines.join('\n')}\n`;
}

export function download(filename, text, type) {
  const url = URL.createObjectURL(new Blob([text], { type: `${type};charset=utf-8` }));
  const link = el('a', { href: url, download: filename });
  document.body.appendChild(link);
  link.click();
  link.remove();
  setTimeout(() => URL.revokeObjectURL(url), 10_000);
  toast(`Saved ${filename}`);
}

export async function copy(text) {
  try {
    await navigator.clipboard.writeText(text);
    toast('Copied');
  } catch {
    toast('Could not copy — your browser blocked it');
  }
}
