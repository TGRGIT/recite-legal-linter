/**
 * The walkthrough: one citation at a time, what you wrote against what the manual asks
 * for, and a decision to make about each.
 *
 * The report carries the itinerary — `report.corrections`, one entry per citation that
 * has something wrong with it, in document order, each with the text as written, the
 * text with every uncontested correction applied, and the spans where two rules disagree.
 * None of that arithmetic happens here: it is `recite::apply` in the linter, so the
 * conflict policy and the gap-closing after a deletion are tested in one place rather
 * than reimplemented in a browser where they would drift.
 *
 * Three things shape the design.
 *
 * **The itinerary is frozen when it starts.** Not derived from the visible findings: the
 * severity filter and the search box rebuild that list on every keystroke, and a
 * walkthrough whose position evaporates because somebody typed in a search box is not a
 * walkthrough. It is a fixed route through the document, in document order, which is
 * also the order somebody reads their own brief.
 *
 * **Nothing animates the scroll.** The document's blocks carry `content-visibility:
 * auto`, so the ones nobody has scrolled to have never been laid out and stand in at an
 * estimate. An animated scroll fixes its destination from that estimate and then travels,
 * laying out real blocks as it goes, so the document grows underneath it and the
 * destination moves. `bringIntoView` in selection.js already deals with this and is reused
 * exactly as it is. What moves here is the card, which is a fixed-size thing on top of
 * a layout that is not changing.
 *
 * **The decision is the writer's.** Where two rules want the same bytes differently,
 * recite refuses to guess and sends a choice; where a rule has no mechanical correction
 * at all — about half of them — there is nothing to offer but the diagnosis. Both of
 * those are presented as what they are, rather than dressed up as a fix.
 */

import { el, clear, plural } from './dom.js';
import { keyOf, hasTriple, courtListenerUrl, VERDICT_COPY, caseLink, outboundLink } from './verify.js';

/** What the writer decided about one citation. */
const KEEP = 'keep';       // leave it alone
const ACCEPT = 'accept';   // take recite's corrected text
const CUSTOM = 'custom';   // their own wording

/**
 * Split `a` → `b` into runs, so the card can show what actually changed.
 *
 * A word-level longest-common-subsequence. Citations are short — a few dozen words — so
 * the quadratic table is a few hundred cells, and word-level is the right grain: a
 * character diff of "Company" → "Co." reads as noise, and the thing a reader is checking
 * is whether the *citation* changed in the way they expect.
 */
function diffWords(a, b) {
  const split = (s) => s.split(/(\s+)/).filter((t) => t !== '');
  const x = split(a);
  const y = split(b);
  const n = x.length;
  const m = y.length;

  const lcs = Array.from({ length: n + 1 }, () => new Uint16Array(m + 1));
  for (let i = n - 1; i >= 0; i -= 1) {
    for (let j = m - 1; j >= 0; j -= 1) {
      lcs[i][j] = x[i] === y[j]
        ? lcs[i + 1][j + 1] + 1
        : Math.max(lcs[i + 1][j], lcs[i][j + 1]);
    }
  }

  const runs = [];
  const push = (kind, text) => {
    if (text === '') return;
    const last = runs[runs.length - 1];
    if (last && last.kind === kind) last.text += text;
    else runs.push({ kind, text });
  };

  let i = 0;
  let j = 0;
  while (i < n && j < m) {
    if (x[i] === y[j]) { push('same', x[i]); i += 1; j += 1; }
    else if (lcs[i + 1][j] >= lcs[i][j + 1]) { push('del', x[i]); i += 1; }
    else { push('ins', y[j]); j += 1; }
  }
  while (i < n) { push('del', x[i]); i += 1; }
  while (j < m) { push('ins', y[j]); j += 1; }
  return runs;
}

/**
 * The edits `resolve` would apply, in the order they appear.
 *
 * The same list the text is built from, handed out so a caller rebuilding a file can
 * splice these rather than the whole citation.
 */
function appliedEdits(step, picked) {
  return [
    ...(step.edits ?? []),
    ...(step.choices ?? [])
      .map((c, i) => (picked[i] == null ? null : { start: c.start, end: c.end, replacement: picked[i] }))
      .filter(Boolean),
  ].sort((a, b) => a.start - b.start);
}

/**
 * The citation with the uncontested corrections and the writer's settled choices applied.
 *
 * Both sets of offsets are against `original`, which is why the edits come over the wire
 * and not just the corrected string: a choice cannot be spliced into `corrected`, because
 * `corrected` has already moved every offset after the first edit. Applied right to left,
 * so each remaining span is still valid when its turn comes.
 *
 * The edit spans are the ones the library would really use — a deletion that closes the
 * gap it leaves reports the widened range — so this splice produces the same text
 * `recite::apply` would, rather than an approximation of it.
 */
export function resolve(step, picked) {
  return applyEdits(step.original, appliedEdits(step, picked));
}

/** Splice `edits` into `original`. Right to left, so each span is still valid in turn. */
export function applyEdits(original, edits) {
  let out = original;
  for (const e of [...edits].sort((a, b) => b.start - a.start)) {
    out = out.slice(0, e.start) + e.replacement + out.slice(e.end);
  }
  return out;
}

/**
 * The edits that swap this citation to a parallel reporter.
 *
 * A narrow edit on the `volume reporter page` span, so `Roe v. Wade, 410 U.S. 113, 164
 * (1973)` keeps its name, its parenthetical and every byte between them — line breaks
 * included, which is why this splices rather than replacing the citation.
 *
 * Any correction that falls inside the triple is dropped: the swap rewrites that text
 * wholesale, so a spacing fix within it has nothing left to fix. Corrections elsewhere
 * in the citation are kept, because a writer who swaps the reporter still wants the
 * comma after the case name.
 */
export function reporterSwap(step, citation, picked, alternative) {
  const { tripleStart: from, tripleEnd: to } = citation;
  if (from == null || to == null) return null;
  const clear = appliedEdits(step, picked).filter((e) => e.end <= from || e.start >= to);
  return [...clear, { start: from, end: to, replacement: alternative }]
    .sort((a, b) => a.start - b.start);
}

/**
 * The edits a rebuilt file needs, from the decisions that changed something.
 *
 * The narrow edits where there are any, and the whole citation only where the writer
 * typed their own wording — which is the one case with nothing finer to splice. A
 * decision's offsets are relative to the citation and the file wants them relative to
 * the block.
 */
export function rebuildEdits(changes, citations) {
  const edits = [];
  for (const { step, decision } of changes) {
    const citation = citations[step.citation];
    if (decision.edits?.length) {
      for (const e of decision.edits) {
        edits.push({
          block: citation.block,
          start: citation.start + e.start,
          end: citation.start + e.end,
          text: e.replacement,
        });
      }
    } else {
      edits.push({ block: citation.block, start: citation.start, end: citation.end, text: decision.text });
    }
  }
  return edits;
}

export function createWalkthrough({ root, onSelect, onFinish, lint }) {
  const findingsTab = document.querySelector('[data-tab="findings"]');
  const findingsTabText = findingsTab?.textContent ?? 'Findings';
  const label = (walking) => {
    if (findingsTab) findingsTab.textContent = walking ? 'Walkthrough' : findingsTabText;
  };

  let report = null;
  let steps = [];
  let at = -1;
  /** What the writer settled, by citation index: `{ mode, text, edits }`. */
  const decided = new Map();
  /**
   * Which option they chose for each contested span, by citation index.
   *
   * Held apart from `decided` on purpose. Picking an option is not a decision — it is
   * half of one, and the citation is still in front of them. Writing it into `decided`
   * made an entry with no `mode` and no `text`, which `collect` then handed to the
   * rebuild as a change to `undefined`; and `decide` overwrote the whole entry, so a
   * settled citation looked unsettled again on the way Back.
   */
  const picks = new Map();

  function isOpen() {
    return !root.hidden;
  }

  function start(nextReport) {
    report = nextReport;
    // Frozen here, and deliberately not re-derived: this is a route through the
    // document, not a view of whatever the filter currently shows.
    steps = (report.corrections ?? []).slice();
    decided.clear();
    picks.clear();
    if (steps.length === 0) return false;
    root.hidden = false;
    // Below 900px the panes are tabs, and this one is now showing the walkthrough
    // rather than the findings list. A tab that lies about its contents is worse than
    // no tab.
    label(true);
    go(0);
    return true;
  }

  function stop() {
    root.hidden = true;
    label(false);
    clear(root);
    at = -1;
  }

  function go(next) {
    if (steps.length === 0) return;
    at = Math.max(0, Math.min(steps.length - 1, next));
    render();
    // The same jump the findings list uses, with its settling correction — never a
    // smooth scroll, for the reason in this file's header.
    onSelect(steps[at].findings[0]);
  }

  function decide(mode, text, edits) {
    const step = steps[at];
    // The edits are kept, not just the text they produce. Replacing a whole citation
    // means writing the block's text back over the file, and the block's text is the
    // file's with hard line breaks turned into spaces — so a citation that wraps comes
    // back unwrapped and the writer's paragraph has silently been reflowed. Splicing the
    // narrow edits leaves every byte between them, line breaks included, alone.
    decided.set(step.citation, { mode, text, edits: edits ?? [] });
    if (at === steps.length - 1) finish();
    else go(at + 1);
  }

  function finish() {
    onFinish(collect());
  }

  /**
   * Every decision, in document order, for the summary and the rebuild.
   *
   * A citation nobody answered is one they kept. That has to be spelled out rather than
   * left to `??`, because a half-made decision is an entry too: `decided.get` returning
   * `{ picked }` and no `text` is not a missing decision, and the caller compares
   * `decision.text` against the original to find what changed.
   */
  function collect() {
    return steps.map((step) => {
      const decision = decided.get(step.citation);
      return {
        step,
        decision: decision?.text === undefined
          ? { mode: KEEP, text: step.original, edits: [] }
          : decision,
      };
    });
  }

  // ── the card ──────────────────────────────────────────────────────────────

  function render() {
    const step = steps[at];
    const citation = report.citations[step.citation];
    const findings = step.findings.map((i) => report.diagnostics[i]);
    const picked = picks.get(step.citation) ?? step.choices?.map(() => null) ?? [];

    clear(root);
    root.append(
      progress(),
      el('div', { class: 'walk-body' }, [
        el('div', { class: 'walk-texts' }, [
          asWritten(step, findings),
          proposed(step, picked),
        ]),
        el('div', { class: 'walk-side' }, [
          why(findings),
          verified(step, citation, picked),
          links(citation),
        ]),
      ]),
      actions(step, picked),
    );
  }

  function progress() {
    const done = at;
    const pct = steps.length > 1 ? (done / (steps.length - 1)) * 100 : 100;
    return el('div', { class: 'walk-progress' }, [
      el('div', { class: 'walk-count' }, [
        el('b', { text: String(at + 1) }),
        ` of ${steps.length}`,
      ]),
      el('div', {
        class: 'walk-track',
        role: 'progressbar',
        'aria-valuenow': String(at + 1),
        'aria-valuemin': '1',
        'aria-valuemax': String(steps.length),
        'aria-label': 'Citations reviewed',
      }, fill(pct)),
      el('button', {
        type: 'button', class: 'btn btn-quiet btn-small walk-close',
        onclick: () => stop(),
      }, 'Close'),
    ]);
  }

  /**
   * The bar itself, filled through the CSSOM rather than a `style` attribute.
   *
   * The Worker serves `style-src 'self'` with no `'unsafe-inline'`, and that blocks a
   * `style` attribute wherever it is set — including `setAttribute('style', …)`, which
   * is what `el` does with a `style` key. The bar was written that way and therefore
   * never moved in production, while every local measurement of it was taken against a
   * static server that sends no policy at all. Assigning to `element.style` is a CSSOM
   * write, which the policy does not govern; checked against the deployed site.
   */
  function fill(pct) {
    const bar = el('div', { class: 'walk-fill' });
    bar.style.width = `${pct}%`;
    return bar;
  }

  function asWritten(step, findings) {
    // The document's own words, with the spans the rules point at picked out. Offsets in
    // a finding are against the block; the card shows the citation, so they are shifted.
    const citation = report.citations[step.citation];
    const marks = findings
      .map((f) => ({ start: f.start - citation.start, end: f.end - citation.start, sev: f.severity }))
      .filter((m) => m.start >= 0 && m.end <= step.original.length && m.start < m.end)
      .sort((a, b) => a.start - b.start);

    const parts = [];
    let cursor = 0;
    for (const m of marks) {
      if (m.start < cursor) continue;            // overlapping marks: the first wins
      if (m.start > cursor) parts.push(step.original.slice(cursor, m.start));
      parts.push(el('mark', { class: `walk-hit walk-hit-${m.sev}` }, step.original.slice(m.start, m.end)));
      cursor = m.end;
    }
    if (cursor < step.original.length) parts.push(step.original.slice(cursor));

    return el('div', { class: 'walk-text walk-yours' }, [
      el('h4', { text: 'As written' }),
      el('p', { class: 'walk-cite' }, parts),
    ]);
  }

  /** Every contested span has been answered — or there were none. */
  function settled(step, picked) {
    return !step.choices?.length || step.choices.every((_, i) => picked[i] != null);
  }

  function proposed(step, picked) {
    if (!step.corrected && !step.choices?.length) {
      return el('div', { class: 'walk-text walk-theirs' }, [
        el('h4', { text: 'Suggested' }),
      ]);
    }

    const body = [];
    if (step.choices?.length) {
      body.push(el('div', { class: 'walk-choices' }, step.choices.map((c, i) => choice(c, i, picked, step))));
    }
    // The preview is the text the button would commit, settled choices included, so the
    // writer is never shown one thing and given another.
    const preview = resolve(step, picked);
    if (preview !== step.original) {
      body.push(el('p', { class: 'walk-cite walk-diff' },
        diffWords(step.original, preview).map((run) =>
          run.kind === 'same' ? run.text : el('span', { class: `d-${run.kind}` }, run.text))));
    }
    if (step.choices?.length && !settled(step, picked)) {
      body.push(el('p', { class: 'walk-pending', text: 'Settle the disagreement above to see the full correction.' }));
    }
    body.push(shortForms(step), yours(step));

    return el('div', { class: 'walk-text walk-theirs' }, [
      el('h4', { text: 'Suggested' }),
      ...body,
    ]);
  }

  /** Two rules, one span, incompatible answers — so the writer picks. */
  function choice(c, index, picked, step) {
    return el('div', { class: 'walk-choice' }, [
      el('p', { class: 'walk-choice-q' }, [
        'Two rules disagree about ',
        el('code', {}, c.was),
        ':',
      ]),
      el('div', { class: 'walk-opts', role: 'radiogroup', 'aria-label': `Which form of ${c.was}` },
        c.options.map(([replacement, rule]) =>
          el('button', {
            type: 'button',
            class: `walk-opt${picked[index] === replacement ? ' is-picked' : ''}`,
            role: 'radio',
            'aria-checked': String(picked[index] === replacement),
            onclick: () => {
              const next = picked.slice();
              next[index] = replacement;
              picks.set(step.citation, next);
              render();
            },
          }, [
            el('span', { class: 'walk-opt-text', text: replacement || '(remove)' }),
            el('span', { class: 'walk-opt-rule', text: rule }),
          ]))),
    ]);
  }

  /**
   * A short form, where this case has already been cited in full.
   *
   * Offered, never demanded. recite can tell that a short form here would be
   * intelligible — the case is in the document already — but it has no rule saying a
   * repeated full citation is wrong, so claiming one is required would be inventing a
   * finding. More than one is offered because which name a reader recognises is a
   * judgement ALWD leaves open.
   */
  function shortForms(step) {
    if (!step.shortForms?.length) return null;
    return el('div', { class: 'walk-short' }, [
      el('p', { class: 'walk-short-q' },
        'Already cited in full above, so a short form is available:'),
      el('div', { class: 'walk-opts' }, step.shortForms.map((form) =>
        el('button', {
          type: 'button',
          class: 'walk-opt walk-opt-short',
          onclick: () => decide(CUSTOM, form, []),
        }, el('span', { class: 'walk-opt-text', text: form })))),
    ]);
  }

  /**
   * The writer's own wording, checked as they type — and a way to commit it.
   *
   * The button is the whole point of the field and was missing: it linted what you typed
   * and then had nowhere to put it, so the only wordings the walkthrough would take were
   * the ones it had thought of. Enter does the same thing, because a single-line field
   * that ignores Enter is a field that has lost your sentence.
   *
   * Committed as `CUSTOM` with no edits: this is the one decision with nothing finer to
   * splice than the citation itself, so the rebuild replaces the whole span. A citation
   * that wraps a line will come back unwrapped, which is the cost of having typed it out
   * rather than accepted a correction.
   */
  function yours(step) {
    const saved = decided.get(step.citation);
    const field = el('input', {
      type: 'text',
      class: 'walk-input',
      value: saved?.mode === CUSTOM ? saved.text : '',
      placeholder: 'or type your own…',
      spellcheck: 'false',
      'aria-label': 'Your own wording for this citation',
    });
    const verdict = el('span', { class: 'walk-verdict' });
    const typed = () => field.value.trim();
    const usable = () => typed() !== '' && typed() !== step.original;

    const commit = el('button', {
      type: 'button',
      class: 'btn btn-small walk-own-use',
      // Enabled from the start where they have been here before: coming Back to a
      // citation refills the field with what they typed, and a button that is dead
      // beside text they can see says the text has been forgotten.
      disabled: usable() ? null : '',
      title: 'Use what you typed for this citation',
    }, 'Use mine');

    const settle = () => { if (usable()) decide(CUSTOM, typed(), []); };

    commit.addEventListener('click', settle);
    field.addEventListener('keydown', (e) => {
      if (e.key !== 'Enter') return;
      e.preventDefault();
      settle();
    });

    let timer = null;
    field.addEventListener('input', () => {
      clearTimeout(timer);
      commit.disabled = !usable();
      const text = typed();
      if (text === '') { clear(verdict); verdict.className = 'walk-verdict'; return; }
      verdict.className = 'walk-verdict is-checking';
      verdict.textContent = 'checking…';
      // Debounced: a lint is a worker round trip over the whole document, which is
      // milliseconds on a memo and a good fraction of a second on an 86-page brief.
      timer = setTimeout(async () => {
        const problems = await lint(text);
        if (field.value.trim() !== text) return;      // they kept typing
        verdict.className = `walk-verdict ${problems.length ? 'is-bad' : 'is-good'}`;
        verdict.textContent = problems.length
          ? `${plural(problems.length, 'finding')}: ${problems[0]}`
          : 'checks out';
      }, 350);
    });

    return el('div', { class: 'walk-own' }, [field, commit, verdict]);
  }

  function why(findings) {
    return el('div', { class: 'walk-why' }, [
      el('h4', { text: findings.length === 1 ? 'What is wrong' : `What is wrong (${findings.length})` }),
      el('ul', { class: 'walk-why-list' }, findings.map((f) =>
        el('li', { class: `walk-why-item walk-why-${f.severity}` }, [
          el('code', { class: 'rule-id', text: f.rule }),
          el('span', { class: 'walk-why-msg' }, [
            f.message,
            el('span', { class: 'walk-why-ref', text: ` ${f.schemaRule}` }),
          ]),
        ]))),
    ]);
  }

  /**
   * What CourtListener said, where the writer asked it.
   *
   * Absent unless they ran a verification: `report.lookups` is empty on a deployment
   * with no API key, and has no entry for a citation that was not checked.
   *
   * What a verdict *finds wrong* is already a finding — `lookup-not-found` and the rest
   * are folded into the report by the linter, under the reader's own severities, so a
   * citation to a case that does not exist is in this itinerary because of them. What
   * is left here is the part that is not a finding: who the case is, when it was
   * decided, and where else it is reported.
   */
  function verified(step, citation, picked) {
    if (!hasTriple(citation)) return null;
    const verdict = report.lookups?.[keyOf(citation)];
    if (!verdict) return null;

    const head = (text, state) =>
      el('p', { class: `cl-verdict is-${state}`, text });
    const section = (...body) =>
      el('div', { class: 'walk-verified' }, [el('h4', { text: 'CourtListener' }), ...body]);

    if (verdict.status === 'notFound') {
      return section(
        head(VERDICT_COPY.notFound, 'absent'),
        el('p', { class: 'walk-cl-note', text: VERDICT_COPY.notFoundNote }),
      );
    }
    if (verdict.status === 'reporterUnknown') {
      return section(
        head(VERDICT_COPY.reporterUnknown, 'unknown'),
        verdict.detail ? el('p', { class: 'walk-cl-note', text: verdict.detail }) : null,
      );
    }

    const many = verdict.status === 'ambiguous';
    const matches = verdict.matches ?? [];
    if (matches.length === 0) return null;

    return section(
      many ? head(VERDICT_COPY.many(matches.length), 'many') : null,
      ...matches.map((m) => el('div', { class: 'walk-cl-match' }, [
        el('p', { class: 'cl-name-line' }, [
          caseLink(m),
          m.year ? el('span', { class: 'walk-cl-year', text: ` (${m.year})` }) : null,
        ]),
        alternatives(step, citation, picked, m),
      ])),
    );
  }

  /**
   * The other reporters this case may be cited to, ALWD's own first.
   *
   * Offered as a one-click swap only where the citation has no pinpoint. Page 164 of
   * United States Reports is not page 164 of the Supreme Court Reporter and nothing
   * converts one to the other, so applying a swap to a pinpointed citation would
   * produce a citation that is wrong in the way that looks right. Where that is the
   * case they are listed and not offered, and the card says why.
   */
  function alternatives(step, citation, picked, match) {
    const written = keyOf(citation);
    const all = match.alternatives ?? [];
    const others = all.filter((a) => a !== written);
    if (others.length === 0) return null;

    const first = all[0];
    const tag = (a) => (a === first ? 'ALWD' : null);
    // Worth saying out loud. Where the reporter they chose is the one the guide asks
    // for, the list below is a set of alternatives they should not take, and a panel
    // that offered three swaps without mentioning that would read as three corrections.
    const chosenIsRight = first === written
      ? el('p', { class: 'walk-alts-ok', text: 'This is the reporter ALWD asks for.' })
      : null;

    if (citation.pincite) {
      return el('div', { class: 'walk-alts' }, [
        chosenIsRight,
        el('p', { class: 'walk-alts-q', text: 'Also published as:' }),
        el('ul', { class: 'walk-alts-list' }, others.map((a) =>
          el('li', {}, [
            el('code', { text: a }),
            tag(a) ? el('span', { class: 'walk-alts-tag', text: ' ALWD' }) : null,
          ]))),
        el('p', { class: 'walk-cl-note' },
          'Not offered as a swap: this citation pinpoints a page, and the same page '
          + 'number does not mean the same page in another reporter.'),
      ]);
    }

    return el('div', { class: 'walk-alts' }, [
      chosenIsRight,
      el('p', { class: 'walk-alts-q', text: 'Cite it to another reporter instead:' }),
      el('div', { class: 'walk-opts' }, others.map((a) => {
        const edits = reporterSwap(step, citation, picked, a);
        return el('button', {
          type: 'button',
          class: 'walk-opt walk-opt-alt',
          disabled: edits ? null : '',
          onclick: () => decide(CUSTOM, applyEdits(step.original, edits), edits),
        }, [
          el('span', { class: 'walk-opt-text', text: a }),
          tag(a) ? el('span', { class: 'walk-opt-rule', text: 'ALWD default' }) : null,
        ]);
      })),
    ]);
  }

  function links(citation) {
    const url = courtListenerUrl(citation);
    if (!url) return null;
    return el('p', { class: 'walk-links' }, [
      outboundLink(url, `${keyOf(citation)} on CourtListener ↗`, { class: 'walk-cl' }),
      el('span', { class: 'walk-cl-note', text: VERDICT_COPY.nothingSent }),
    ]);
  }

  function actions(step, picked) {
    const canAccept = Boolean(step.corrected) && settled(step, picked);

    return el('div', { class: 'walk-actions' }, [
      el('button', {
        type: 'button', class: 'btn btn-quiet', disabled: at === 0 ? '' : null,
        onclick: () => go(at - 1),
      }, '← Back'),
      el('div', { class: 'walk-spacer' }),
      el('button', {
        type: 'button', class: 'btn btn-quiet', onclick: () => decide(KEEP, step.original),
      }, 'Keep mine'),
      el('button', {
        type: 'button',
        class: 'btn btn-primary',
        disabled: canAccept ? null : '',
        title: canAccept ? null : 'Settle the disagreement first',
        onclick: () => decide(ACCEPT, resolve(step, picked), appliedEdits(step, picked)),
      }, at === steps.length - 1 ? 'Use this · finish' : 'Use this →'),
    ]);
  }

  return {
    start,
    stop,
    isOpen,
    next: () => go(at + 1),
    previous: () => go(at - 1),
    decisions: collect,
  };
}
