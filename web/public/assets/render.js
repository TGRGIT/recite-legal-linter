/**
 * Rendering: the document, with every citation marked and every finding highlighted in
 * place, and the findings themselves, each explained from the rule catalog.
 */

import { el, append, clear, noun } from './dom.js';
import { ruleOf, schemaLabel } from './settings.js';

const SEVERITY_ORDER = { error: 0, warning: 1 };

/** Where a finding came from, when it did not come from a manual. */
function sourceLabel(source) {
  return source === 'courtlistener' ? 'CourtListener' : source;
}

// ── document ──────────────────────────────────────────────────────────────

/**
 * Cut `length` characters into runs, each carrying the set of spans covering it.
 *
 * A sweep rather than a span-per-segment scan: a single enormous paragraph carrying
 * thousands of citations is a shape recite's own performance tests care about, and it is
 * not the place to introduce a quadratic.
 */
function sweep(length, groups) {
  const events = [];
  for (const [name, spans] of Object.entries(groups)) {
    for (const span of spans) {
      const start = Math.max(0, Math.min(length, span.start));
      const end = Math.max(start, Math.min(length, span.end));
      if (start === end) continue;
      events.push({ at: start, delta: 1, name, span });
      events.push({ at: end, delta: -1, name, span });
    }
  }
  if (events.length === 0) return [{ start: 0, end: length, active: {} }];
  events.sort((a, b) => a.at - b.at || a.delta - b.delta);

  const runs = [];
  const active = new Map();
  let cursor = 0;
  let i = 0;
  while (i < events.length) {
    const at = events[i].at;
    if (at > cursor) {
      runs.push({ start: cursor, end: at, active: snapshot(active) });
      cursor = at;
    }
    while (i < events.length && events[i].at === at) {
      const { delta, name, span } = events[i];
      const list = active.get(name) ?? [];
      if (delta === 1) list.push(span);
      else list.splice(list.indexOf(span), 1);
      active.set(name, list);
      i += 1;
    }
  }
  if (cursor < length) runs.push({ start: cursor, end: length, active: {} });
  return runs;
}

function snapshot(active) {
  const out = {};
  for (const [name, list] of active) if (list.length) out[name] = [...list];
  return out;
}

/**
 * The span to mark for a finding — which is not always the span the finding reports.
 *
 * Some rules point at a place rather than at text: `citation-sentence-period` says a
 * period is missing, and the only honest span for a thing that is not there is an empty
 * one. But an empty span produces no `<mark>`, and a finding with no mark in the document
 * is a finding the reader cannot click, cannot see, and — worse — cannot be taken to from
 * the list, because there is nothing there to scroll to. So a place is widened to the
 * character it sits after, or, at the very start of a block, the one it sits before.
 */
function spanOf(finding, length) {
  if (finding.start !== finding.end) return { start: finding.start, end: finding.end };
  if (finding.start > 0) return { start: finding.start - 1, end: finding.start };
  return { start: 0, end: Math.min(1, length) };
}

/**
 * Which citations in this block nothing was found against.
 *
 * "Clean" means no finding overlaps the citation's own span. That is the honest reading
 * and it is deliberately not "the document has no findings": a brief with one bad
 * citation in it has forty good ones, and saying so is the point of the mark.
 *
 * A finding that reports something MISSING has an empty span (see `spanOf`), and an empty
 * span at the citation's end would otherwise touch nothing. It is widened here the same
 * way the mark is, so a citation whose only fault is an absent pincite is not ticked.
 */
function cleanCitations(marks, citations, length) {
  return citations.map((c) => {
    // Clamped the same way `sweep` clamps its spans. The tick is placed by matching a
    // citation's end against a run boundary, and `sweep` ends its last run at `length`;
    // an unclamped end past that matched no run and the citation silently lost its tick.
    const start = Math.max(0, Math.min(length, c.start));
    const end = Math.max(start, Math.min(length, c.end));
    return { ...c, start, end, clean: !marks.some((m) => m.start < end && start < m.end) };
  });
}

/**
 * One block of the document, with its citations, findings and italics laid over it.
 *
 * `describe(index)` is what a citation says when pointed at — for an `Id.` or a `supra`,
 * the authority it stands for — or `null` for nothing.
 */
function renderBlock(block, findings, citations, describe) {
  // One pass over the findings' spans, shared by the clean test and the sweep. It was
  // three: `cleanCitations` mapped them, the sweep mapped them again, and `cleanCount`
  // mapped them once per citation.
  const marks = findings.map((f) => spanOf(f, block.text.length));
  const marked = cleanCitations(marks, citations, block.text.length);
  const runs = sweep(block.text.length, {
    emphasis: (block.emphasis ?? []).map(([start, end]) => ({ start, end })),
    citation: marked,
    finding: findings.map((f, i) => ({ ...f, ...marks[i] })),
  });
  const ticked = new Set();

  const text = el('div', { class: 'block-text' });
  for (const run of runs) {
    let node = document.createTextNode(block.text.slice(run.start, run.end));
    if (run.active.emphasis) node = el('em', {}, node);
    if (run.active.citation) {
      // A citation is drawn as clean only where NO citation covering this run has a
      // finding: citations nest — `(citing A; B)` — and a clean one wrapped around a
      // faulty one must not lend it the tick.
      const allClean = run.active.citation.every((c) => c.clean);
      // The innermost citation is the one being pointed at: `(citing A; B)` sits inside
      // the citation that carries it, and an `Id.` is never the outer one.
      const inner = run.active.citation.reduce((a, b) => (b.start >= a.start ? b : a));
      const says = describe(inner.index);
      node = el('span', {
        class: `cit${allClean ? ' cit-clean' : ''}${says ? ' cit-ref' : ''}`,
        // Every citation covering the run, so the table of authorities can light up
        // each place an authority is cited, however the sweep has cut it up.
        dataset: { cites: run.active.citation.map((c) => c.index).join(' ') },
        title: says,
      }, node);
    }
    if (run.active.finding) {
      const covering = run.active.finding;
      const worst = covering.reduce(
        (a, b) => (SEVERITY_ORDER[a.severity] <= SEVERITY_ORDER[b.severity] ? a : b));
      node = el('mark', {
        class: `hit hit-${worst.severity}`,
        dataset: {
          // `finding` is the one a click on the mark selects — the worst of them, which
          // is also the colour it is wearing. `findings` is all of them, because several
          // rules routinely fire on one citation and the list has a card for each: an
          // attribute selector matches a word in a space-separated list, so a finding
          // lying underneath a worse one is still somewhere the list can scroll to.
          finding: String(worst.index),
          findings: covering.map((f) => f.index).join(' '),
        },
        title: `${worst.rule}: ${worst.message}`,
      }, node);
    }
    text.appendChild(node);
    // One tick per citation, after its last run — not on the `.cit` span, which the sweep
    // splits into one element per run of overlapping marks, and which would therefore
    // wear a tick in the middle of the citation wherever italics start or stop.
    for (const c of run.active.citation ?? []) {
      // At most one tick per citation, and at most one per position. Citations nest and
      // can end together — `Doe v. Roe, 400 F.3d 100 (7th Cir. 2005) (citing 42 U.S.C.
      // § 1983)` ends the outer and the nested statute on the same character — which
      // rendered `✓✓`.
      if (!c.clean || c.end !== run.end || ticked.has(c.end)) continue;
      ticked.add(c.end);
      // Empty element: the glyph is CSS content, so it is not part of the document text
      // the reader copies out, and `aria-hidden` keeps a screen reader from announcing a
      // tick after every clean citation in the brief. `speak: never` was the first
      // attempt and does nothing — it is a CSS Speech property no browser implements.
      text.appendChild(el('span', {
        class: 'cit-tick',
        'aria-hidden': 'true',
        title: 'checked — nothing found against this citation',
      }));
    }
  }

  return el('div', { class: `block block-${block.kind}`, dataset: { block: String(block.index) } }, [
    el('div', { class: 'block-label', text: place(block) }),
    text,
  ]);
}

/**
 * Where a block is, as somebody reading the document would say it.
 *
 * "paragraph 84" is not something anyone can find in a PDF, and it is the only address
 * recite has for the other formats — a `.docx` is repaginated by whatever opens it, so
 * it has no pages to give. The page comes first when there is one.
 */
export function place(block) {
  if (!block) return null;
  return block.page ? `page ${block.page} · ${block.label}` : block.label;
}

/** The same, for a block the report may no longer have: "block 12" rather than nothing. */
export function placeOf(report, index) {
  return place(report?.blocks?.[index]) ?? `block ${index}`;
}

/** Blocks per chunk when laying out the document. */
const DOC_CHUNK = 250;

export function renderDocument(root, report, { describe = () => null } = {}) {
  clear(root);
  const byBlock = new Map();
  const bucket = (index) => {
    let entry = byBlock.get(index);
    if (!entry) byBlock.set(index, (entry = { findings: [], citations: [] }));
    return entry;
  };
  report.diagnostics.forEach((d, index) => bucket(d.block).findings.push({ ...d, index }));
  report.citations.forEach((c, index) => bucket(c.block).citations.push({ ...c, index }));

  // A brief with thousands of paragraphs is thousands of nodes plus a marked span for
  // every citation in it. Built in one go that is seconds of a frozen tab, so it goes in
  // chunks, yielding between them; `content-visibility` then keeps paint off the blocks
  // nobody has scrolled to.
  const blocks = report.blocks.filter((b) => b.text.trim() !== '');
  let next = 0;
  const step = () => {
    if (root.dataset.run !== String(run)) return;   // a newer document arrived
    const fragment = document.createDocumentFragment();
    for (const block of blocks.slice(next, next + DOC_CHUNK)) {
      const found = byBlock.get(block.index) ?? { findings: [], citations: [] };
      fragment.appendChild(renderBlock(block, found.findings, found.citations, describe));
    }
    root.appendChild(fragment);
    next += DOC_CHUNK;
    // A timer rather than `requestAnimationFrame`: frames stop in a background tab, and
    // a document half laid out because somebody looked at their email is not acceptable.
    if (next < blocks.length) setTimeout(step, 0);
  };
  const run = (Number(root.dataset.run ?? 0) + 1) % 1024;
  root.dataset.run = String(run);
  step();
}

// ── findings ──────────────────────────────────────────────────────────────

/** How much of the surrounding text a snippet carries on each side. */
const SNIPPET_CONTEXT = 90;

/**
 * The stretch of a block a finding is read in: what the rule points at, and enough
 * either side to make sense of it — cut on a word boundary rather than through one.
 *
 * Exported because the JSON export carries the same stretch. A finding's own `snippet`
 * is the matched text by itself — `F.2d`, `Id.` — which is not something anyone can
 * review away from the document, and that export does not carry the document.
 */
export function contextRange(finding, text) {
  let start = Math.max(0, finding.start - SNIPPET_CONTEXT);
  let end = Math.min(text.length, finding.end + SNIPPET_CONTEXT);

  if (start > 0) {
    const space = text.indexOf(' ', start);
    if (space !== -1 && space < finding.start) start = space + 1;
  }
  if (end < text.length) {
    const space = text.lastIndexOf(' ', end);
    if (space !== -1 && space > finding.end) end = space;
  }
  return { start, end };
}

/**
 * The snippet, with the part the rule points at picked out — and the document's own
 * italics preserved.
 *
 * That last part is not decoration. Four rules exist only because recite can read
 * character formatting, and a finding that says "the comma after the case name is
 * italicised" is unreadable beside a snippet set uniformly upright: the formatting *is*
 * the evidence. So the snippet runs the same sweep the document view does.
 */
function renderSnippet(finding, block) {
  const line = el('p', { class: 'snippet' });
  if (!block) return append(line, [finding.snippet]);

  const text = block.text;
  // The cut is marked with an ellipsis on whichever side it happened.
  const { start, end } = contextRange(finding, text);

  const focus = spanOf(finding, text.length);
  const runs = sweep(end - start, {
    emphasis: (block.emphasis ?? []).map(([a, b]) => ({ start: a - start, end: b - start })),
    focus: [{ start: focus.start - start, end: focus.end - start }],
  });

  if (start > 0) line.append('…');
  for (const run of runs) {
    let node = document.createTextNode(text.slice(start + run.start, start + run.end));
    if (run.active.emphasis) node = el('em', {}, node);
    if (run.active.focus) node = el('span', { class: 'focus' }, node);
    line.appendChild(node);
  }
  if (end < text.length) line.append('…');
  return line;
}

function renderWhy(rule, report, catalog) {
  if (!rule) return null;
  const examples = [
    ...rule.bad.map((t) => ['bad', '✗', t]),
    ...rule.good.map((t) => ['good', '✓', t]),
  ];
  return el('details', { class: 'why' }, [
    el('summary', { text: 'What this rule is' }),
    el('div', { class: 'why-body' }, [
      el('p', { class: 'why-title', text: rule.title }),
      el('p', { class: 'why-summary', text: rule.summary }),
      el('p', { class: 'why-manual' }, [
        // One entry per manual that states this rule. A manual that does not state it
        // is left out rather than shown empty — the rule does not exist there, and a
        // dash would read as a number nobody has filled in. A rule from CourtListener
        // has no manual number at all and says where it came from instead.
        ...(rule.source
          ? [el('span', {}, [el('b', { text: 'Source ' }), sourceLabel(rule.source)])]
          : catalog.schemas.filter((s) => rule.refs[s.id]).map((s) =>
              el('span', {}, [el('b', { text: `${schemaLabel(s.id)} ` }), rule.refs[s.id]]))),
        el('span', {}, [el('b', { text: 'Topic ' }), rule.topic]),
      ]),
      examples.length
        ? el('div', { class: 'examples' }, examples.map(([kind, mark, text]) =>
            el('div', { class: `example example-${kind}` }, [
              el('span', { class: 'example-mark', text: mark }),
              el('code', { text }),
            ])))
        : null,
      report.format === 'text' && rule.id.endsWith('-not-italic')
        ? el('p', { class: 'set-help', text: 'Plain text carries no typeface, so this rule is quiet here.' })
        : null,
    ]),
  ]);
}

function renderFinding(finding, report, catalog) {
  const rule = ruleOf(catalog, finding.rule);
  const block = report.blocks[finding.block];
  const label = placeOf(report, finding.block);
  const where = finding.line ? `${label} · line ${finding.line}` : label;

  return el('li', {
    class: `finding finding-${finding.severity}`,
    dataset: { finding: String(finding.index) },
    tabindex: '0',
    role: 'button',
    'aria-label': `${finding.severity}: ${finding.message}`,
  }, [
    el('div', { class: 'finding-head' }, [
      el('span', { class: `sev sev-${finding.severity}`, text: finding.severity }),
      el('code', { class: 'rule-id', text: finding.rule }),
      el('span', { class: 'finding-where', text: where }),
    ]),
    el('p', { class: 'finding-msg', text: finding.message }),
    renderSnippet(finding, block),
    finding.suggestion
      ? el('p', { class: 'fix' }, [
          el('span', { class: 'fix-arrow', text: '→' }),
          el('code', { text: finding.suggestion }),
        ])
      : null,
    finding.notes?.length
      ? el('ul', { class: 'notes' }, finding.notes.map((n) => el('li', { text: n })))
      : null,
    el('p', { class: 'why-manual' }, [
      el('span', {}, [el('b', { text: finding.schemaRule })]),
      rule ? el('span', { text: rule.topic }) : null,
    ]),
    renderWhy(rule, report, catalog),
  ]);
}

/**
 * Findings per page.
 *
 * Nobody reads eighteen thousand findings, but a document can produce them, and building
 * that many cards costs seconds. A page at a time, with the rest a click away — and
 * `reveal` for when a selection lands beyond what is on screen.
 */
const PAGE = 250;

export function renderFindings(root, report, catalog, { severity, query, groupBy }) {
  clear(root);
  const q = query.trim().toLowerCase();

  const kept = report.diagnostics
    .map((d, index) => ({ ...d, index }))
    .filter((d) => severity === 'all' || d.severity === severity)
    .filter((d) => {
      if (q === '') return true;
      const rule = ruleOf(catalog, d.rule);
      return `${d.rule} ${d.message} ${d.snippet} ${rule?.title ?? ''} ${rule?.topic ?? ''}`
        .toLowerCase().includes(q);
    });

  if (kept.length === 0) return { visible: kept, reveal: () => {} };

  const ordered = groupBy === 'rule' ? byRule(kept) : kept.map((d) => ({ finding: d }));

  let shown = 0;
  let more = null;

  const renderPage = () => {
    if (more) more.remove();
    const fragment = document.createDocumentFragment();
    const upto = Math.min(ordered.length, shown + PAGE);
    for (const entry of ordered.slice(shown, upto)) {
      fragment.appendChild(entry.head
        ? el('li', { class: 'group-head' }, [
            el('code', { text: entry.head }),
            el('span', { class: 'count', text: String(entry.count) }),
          ])
        : renderFinding(entry.finding, report, catalog));
    }
    shown = upto;
    root.appendChild(fragment);
    if (shown < ordered.length) {
      more = el('li', { class: 'more' },
        el('button', {
          type: 'button', class: 'btn',
          text: `Show ${Math.min(PAGE, ordered.length - shown)} more of ${ordered.length - shown} remaining`,
          onclick: renderPage,
        }));
      root.appendChild(more);
    } else {
      more = null;
    }
  };

  renderPage();

  return {
    visible: kept,
    /** Page forward until the card for `index` exists, for a selection made elsewhere. */
    reveal(index) {
      const at = ordered.findIndex((e) => e.finding?.index === index);
      if (at === -1) return;
      while (shown <= at && more) renderPage();
    },
  };
}

/** Group by rule, worst severity first, then commonest. */
function byRule(kept) {
  const groups = new Map();
  for (const d of kept) {
    if (!groups.has(d.rule)) groups.set(d.rule, []);
    groups.get(d.rule).push(d);
  }
  return [...groups.entries()]
    .sort((a, b) => SEVERITY_ORDER[a[1][0].severity] - SEVERITY_ORDER[b[1][0].severity]
                 || b[1].length - a[1].length
                 || a[0].localeCompare(b[0]))
    .flatMap(([ruleId, findings]) => [
      { head: ruleId, count: findings.length },
      ...findings.map((finding) => ({ finding })),
    ]);
}

// ── summary ───────────────────────────────────────────────────────────────

/**
 * Citations in the whole report that no finding overlaps.
 *
 * Counted the same way the document view marks them, from the same spans, so the figure
 * in the summary and the ticks in the text can never disagree.
 */
function cleanCount(report) {
  const findingsByBlock = new Map();
  for (const d of report.diagnostics) {
    if (!findingsByBlock.has(d.block)) findingsByBlock.set(d.block, []);
    findingsByBlock.get(d.block).push(d);
  }
  const citationsByBlock = new Map();
  for (const c of report.citations) {
    if (!citationsByBlock.has(c.block)) citationsByBlock.set(c.block, []);
    citationsByBlock.get(c.block).push(c);
  }
  const lengthOf = new Map(report.blocks.map((b) => [b.index, b.text.length]));
  let n = 0;
  // Once per block rather than once per citation: this used to re-map every finding in
  // the block through `spanOf` for each citation in it, which is O(citations × findings)
  // to produce one integer.
  for (const [block, cites] of citationsByBlock) {
    const length = lengthOf.get(block) ?? 0;
    const marks = (findingsByBlock.get(block) ?? []).map((f) => spanOf(f, length));
    n += cleanCitations(marks, cites, length).filter((c) => c.clean).length;
  }
  return n;
}

export function renderTallies(root, report) {
  clear(root);
  const tally = (cls, value, label) =>
    el('div', { class: cls }, [el('dd', { text: String(value) }), el('dt', { text: label })]);

  if (report.stats.blocks === 0) {
    // Nothing was read at all — a PDF of scanned pages, most likely. "Clean" would be
    // a report on a document recite never saw, which is the one answer it must not give.
    root.appendChild(tally('tally-warn', 'No text', 'nothing to check'));
  } else if (report.stats.errors === 0 && report.stats.warnings === 0) {
    root.appendChild(tally('tally-clean', 'Clean', 'no findings'));
  } else {
    if (report.stats.errors) root.appendChild(tally('tally-error', report.stats.errors, noun(report.stats.errors, 'error')));
    if (report.stats.warnings) root.appendChild(tally('tally-warn', report.stats.warnings, noun(report.stats.warnings, 'warning')));
  }
  root.appendChild(tally('', report.stats.citations, `${noun(report.stats.citations, 'citation')} checked`));
  // How many of them nothing was found against. Worth its own figure rather than being
  // left as "citations minus findings" arithmetic the reader has to do: several rules
  // routinely fire on one citation, so the two numbers do not subtract.
  const clean = cleanCount(report);
  if (report.stats.citations > 0 && clean < report.stats.citations) {
    root.appendChild(tally('tally-clean', clean, 'with nothing found'));
  }
  root.appendChild(tally('', `${report.elapsedMs < 1 ? '<1' : Math.round(report.elapsedMs)} ms`, 'to check'));
}
