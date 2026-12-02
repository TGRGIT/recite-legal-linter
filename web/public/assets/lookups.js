/**
 * What CourtListener said, in full: the other half of the report — one row per citation
 * a database could resolve, whether or not anything is wrong with it, saying what came
 * back. A brief whose citations are all correct is the case where that is most worth
 * seeing: *these forty citations are real cases, and here is who they are.*
 *
 * **It does not repeat the findings list.** `lookup-not-found`, `lookup-ambiguous`,
 * `lookup-reporter-unknown`, `lookup-year-mismatch` and `lookup-case-name-mismatch` are
 * rules, with the reader's own
 * severities and the reader's own right to switch them off, and they are already on
 * screen beside this. What is here is what is *not* a finding: who the case is, when it
 * was decided, where else it is reported, and the citation as the manual would write
 * it. The status word says what the database answered; it does not say whether that is
 * a problem.
 *
 * **Nothing here is sent.** The panel is built from answers already in hand and from
 * the linter's own tables. The one control that sends anything is the retry, and it
 * goes back through the same confirmation dialog as the first press, showing the same
 * literal text.
 *
 * # Rendering somebody else's strings
 *
 * Every value below that came from the API — a case name, an explanation, a date —
 * goes into the page as `el`'s `text:` or as a string child, both of which are
 * `textContent`. Never as an attribute, and in particular never as an `href`: the only
 * two addresses this module writes are `match.url`, which the linter blanks for any
 * host that is not courtlistener.com, and `courtListenerUrl`, which it builds out of
 * three numbers the page already has.
 */

import { el, append, clear, plural } from './dom.js';
import { placeOf } from './render.js';
import {
  keyOf, hasTriple, lookupable, courtListenerUrl, VERDICT_COPY, caseLink, outboundLink,
} from './verify.js';

/**
 * One row's worth of facts, joined from the report, the verdicts and the assembled
 * citations.
 *
 * Driven from `lookupable(report)` and not from `report.lookups`, for two reasons.
 * The order: the verdicts arrive from a Rust `BTreeMap`, which is sorted by volume,
 * then reporter, then page — a fine order for a map and the wrong one for a reader, who
 * is looking at their own brief in the next pane. And the membership: `state.lookups`
 * outlives a re-lint, so a document edited to drop a citation can still be holding an
 * answer for it, and a row for a citation that is no longer in the document would be a
 * report on a file nobody has open.
 */
export function lookupRows(report, cites) {
  // Which citations in the document each key stands for. A key is `volume reporter
  // page`, so every repeat of one authority collapses into it — and the row says how
  // many, because "checked 40 citations" against a brief with 60 of them in it is
  // otherwise a discrepancy the reader has to work out for themselves.
  const occurrences = new Map();
  (report?.citations ?? []).forEach((citation) => {
    if (!hasTriple(citation)) return;
    const key = keyOf(citation);
    if (!occurrences.has(key)) occurrences.set(key, []);
    occurrences.get(key).push(citation);
  });

  return lookupable(report).map((k) => {
    const key = keyOf(k);
    const here = occurrences.get(key) ?? [];
    const citation = here[0] ?? null;
    const verdict = report?.lookups?.[key];
    const assembled = cites?.[key] ?? [];
    const matches = (verdict?.matches ?? []).map((match, i) => ({
      match,
      cite: assembled[i] ?? null,
    }));

    return {
      key,
      written: written(report, citation) ?? key,
      where: citation ? placeOf(report, citation.block) : null,
      occurrences: here.length,
      citation,
      // `detail` is an `Option<String>` on the wire and the linter's own back-filled
      // verdict carries an empty one, so `Some("")` is a value that serialises. Tested
      // for truth rather than for presence: `'detail' in verdict` renders a blank
      // paragraph under a heading, which reads as a missing sentence.
      detail: verdict?.detail || null,
      state: stateOf(verdict),
      matches,
    };
  });
}

/**
 * Which of the six answers this is.
 *
 * Five of them are the linter's `status`. The sixth, `foundBare`, is CourtListener
 * answering 200 with no opinion attached — `Verdict::Found(None)` — which produces no
 * finding, renders as nothing in the walkthrough, and is therefore invisible today.
 * Silence is the wrong answer to "what did they say about this one?", so it gets a row.
 */
function stateOf(verdict) {
  if (!verdict) return 'neverChecked';
  if (verdict.status === 'found') return verdict.matches?.length ? 'found' : 'foundBare';
  return verdict.status;
}

/**
 * The citation as the document has it.
 *
 * `citation.start` and `citation.end` are UTF-16 code units over the block's text, and
 * a JavaScript string is indexed in UTF-16 code units, so this slice needs no
 * conversion. Worth saying, because the reflex in this codebase — see AGENTS.md — is to
 * look for one: the conversion happens on the way out of the WebAssembly, and by the
 * time an offset is here the two coordinate systems are the same system.
 */
function written(report, citation) {
  if (!citation) return null;
  const text = report?.blocks?.[citation.block]?.text;
  if (typeof text !== 'string') return null;
  return text.slice(citation.start, citation.end).trim() || null;
}

/** The status word. Never colour alone: the word is the answer, the tint is emphasis. */
const PILL = {
  found: { text: 'Found', class: 'sev-good' },
  foundBare: { text: 'No opinion', class: 'sev-neutral' },
  ambiguous: { text: 'Several cases', class: 'sev-neutral' },
  notFound: { text: 'Not found', class: 'sev-warn' },
  reporterUnknown: { text: 'Reporter not carried', class: 'sev-neutral' },
  neverChecked: { text: 'Not checked', class: 'sev-neutral' },
};

/**
 * The panel. `root` is emptied and refilled; nothing above it is touched.
 *
 * Returns a teardown, which must be called before rebuilding and when the dialog
 * closes. The only thing it has to undo is the throttle countdown, and a `setInterval`
 * ticking against a detached button is the kind of thing that survives every test and
 * runs for as long as the tab is open.
 */
export function renderLookups(root, { report, cites, waiting, failure, retryAt, onRetry }) {
  clear(root);
  const rows = lookupRows(report, cites);
  // The states that actually name a case. Not `status === 'found'`, which also covers
  // the answer that recognises a citation and attaches no opinion to it — that row says
  // as much itself, and counting it here would make the summary contradict the row
  // directly beneath it.
  const named = rows.filter((r) => r.state === 'found' || r.state === 'ambiguous').length;

  // `append` from `dom.js`, not `Element.append` — the native one stringifies a `null`
  // child into the text "null" and puts it on the page, which is what a conditional
  // section written the obvious way produces on the day the condition is false.
  append(root, [
    lede(rows, named, waiting),
    manualNote(report),
    failure ? el('p', { class: 'cl-failure', text: failure }) : null,
    el('div', {
      class: 'cl-rows',
      // No `tabindex`: the dialog is the scroller, so this is not a region a keyboard
      // has to reach into, and making it focusable gave `showModal` something to focus
      // and scroll to — which took the panel past its own heading on the way in.
      'aria-label': 'Every citation and what came back',
      // Whether a full citation's case name is italic is the one thing about these
      // lines the page is entitled to decide, because it is a property of the document
      // being written and not of the answer: ALWD 19.2(a)(2) sets an academic
      // footnote's in roman. Carried as an attribute so the stylesheet applies it —
      // the content security policy forbids an inline style, and a class per row would
      // say the same thing forty times.
      dataset: { doctype: report?.documentType ?? 'practice' },
    }, rows.map(row)),
  ]);

  return foot(root, { rows, waiting, retryAt, onRetry });
}

/**
 * The count, in terms the rows below can be held to.
 *
 * "Citations a database could resolve" was the first wording and it is wrong at both
 * ends: it is the set recite could *ask* about, and the rows that came back `notFound`
 * or `reporterUnknown` are precisely the ones a database could not resolve. A summary
 * that contradicts the list under it is worse than no summary.
 */
function lede(rows, named, waiting) {
  const parts = [`${plural(rows.length, 'citation')} recite could ask about`];
  if (named) parts.push(`${named} with a case on record`);
  if (waiting?.length) parts.push(`${waiting.length} not checked`);
  return el('p', { class: 'dialog-lede', text: `${parts.join(' · ')}.` });
}

/**
 * Whose citation form this is, said once rather than on every row.
 *
 * The line beside each case is assembled under one manual and must say which. It also
 * has to say what recite does *not* know, and there is a real one here: ALWD, the
 * Bluebook and the Indigo Book are identical on every field recite models for a full
 * case citation, so the three render the same bytes. A panel that printed the chosen
 * manual's name and stopped would be claiming a distinction the linter cannot make.
 *
 * Those three are the only manuals this is ever written for. A manual that states no
 * CourtListener rule has no control to open this panel with — see `lookupApplies` in
 * verify.js — so there is no fourth sentence here explaining that the Canadian tables
 * carry no American reporter. A reader who would need it never gets this far.
 */
function manualNote(report) {
  // The name goes where it needs no article: the manuals disagree about carrying one —
  // "ALWD Guide to Legal Citation" against "The Bluebook (21st ed.)" — so a sentence
  // with "the" written into it is wrong for half of them.
  const name = report?.schemaName ?? 'the selected manual';
  return el('p', { class: 'cl-note cl-manual' },
    `The citation forms below are written as ${name} asks, from recite’s own tables — `
    + 'which read ALWD, the Bluebook and the Indigo Book alike for a full case citation.');
}

function row(r) {
  const pill = PILL[r.state] ?? PILL.neverChecked;
  return el('div', { class: 'cl-row' }, [
    el('div', { class: 'cl-head' }, [
      el('span', { class: `sev ${pill.class}`, text: pill.text }),
      el('span', { class: 'cl-written', text: r.written }),
      r.where
        ? el('span', {
          class: 'cl-where',
          text: r.occurrences > 1 ? `${r.where} · and ${r.occurrences - 1} more` : r.where,
        })
        : null,
    ].filter(Boolean)),
    ...body(r),
    links(r.citation),
  ].filter(Boolean));
}

/** What to say under the head, by what came back. */
function body(r) {
  if (r.state === 'notFound') {
    return [
      el('p', { class: 'cl-verdict is-absent', text: VERDICT_COPY.notFound }),
      el('p', { class: 'cl-note', text: VERDICT_COPY.notFoundNote }),
    ];
  }
  if (r.state === 'reporterUnknown') {
    return [
      el('p', { class: 'cl-verdict is-unknown', text: VERDICT_COPY.reporterUnknown }),
      r.detail ? el('p', { class: 'cl-note', text: r.detail }) : null,
    ].filter(Boolean);
  }
  if (r.state === 'foundBare') {
    return [
      el('p', { class: 'cl-verdict is-unknown', text: 'The citation is recognised, with no opinion attached.' }),
      el('p', { class: 'cl-note' },
        'CourtListener answered for this citation and sent no case with the answer, so '
        + 'there is no name, no date and no citation form to give.'),
    ];
  }
  if (r.state === 'neverChecked') {
    // Deliberately not "not sent yet". There are two ways to have no answer — a request
    // that was never made, and one that was made and refused — and the page cannot tell
    // them apart from the report. Whichever it was, the banner at the top of the panel
    // has already said so once, which is the right number of times to say it.
    return [el('p', { class: 'cl-note', text: 'No answer for this one yet.' })];
  }

  const many = r.state === 'ambiguous';
  return [
    many
      ? el('p', { class: 'cl-verdict is-many', text: VERDICT_COPY.many(r.matches.length) })
      : null,
    ...r.matches.map(({ match, cite }) => el('div', { class: 'cl-match' }, [
      name(match),
      full(match, cite),
      decided(match),
      alternatives(r.key, match, cite),
    ].filter(Boolean))),
  ].filter(Boolean);
}

/** Who the case is, linked where the linter kept an address for it. */
function name(match) {
  if (!match.caseName) {
    // The linter falls through three of CourtListener's name fields before giving up,
    // so an empty one is a record with no name rather than a field this forgot to read.
    // Its own wording, so the panel and a finding's note say it the same way.
    return el('p', { class: 'cl-name-line' }, el('span', { class: 'cl-noname', text: '(unnamed opinion)' }));
  }
  return el('p', { class: 'cl-name-line' }, caseLink(match));
}

/**
 * The citation as the manual would write it.
 *
 * Assembled in the linter and handed over in two pieces — the case name, and everything
 * after it including the comma — so that the page decides only what the page is
 * entitled to decide, which is the typeface. A full citation's case name is italic in a
 * practice document and roman in an academic footnote; that is a document-type
 * question, and the report already says which.
 */
function full(match, cite) {
  if (!cite) return null;
  if (cite.unavailable) {
    return el('p', { class: 'cl-note' },
      'No citation form: none of the reporters CourtListener names for this case is one '
      + 'these tables carry, so there is nothing recite would vouch for.');
  }
  return el('div', { class: 'cl-form' }, [
    el('p', { class: 'cl-full' }, [
      cite.caseName ? el('span', { class: 'cl-name', text: cite.caseName }) : null,
      ...rest(cite),
    ].filter(Boolean)),
    cite.courtUnknown
      ? el('p', { class: 'cl-note' },
        'The reporter does not identify the deciding court, and a lookup answer does not '
        + 'carry one — CourtListener’s record has no court in it. Fill the '
        + 'parenthetical from the opinion.')
      : null,
    cite.yearUnknown && !match.dateFiled
      ? el('p', { class: 'cl-note', text: 'No date of decision in the answer, so no year is offered.' })
      : null,
  ].filter(Boolean));
}

/**
 * Everything after the name, with the hole where a court belongs marked.
 *
 * The linter writes a literal `[court]` into the parenthetical rather than closing up
 * around it, so that a line copied out of here is one the writer's eye and recite's own
 * court rules both catch. Marking it is the same argument continued: a citation with a
 * silent gap in it is worse than one that is visibly unfinished.
 */
function rest(cite) {
  const text = cite.rest ?? '';
  const at = cite.courtUnknown ? text.indexOf('[court]') : -1;
  if (at === -1) return [text];
  return [
    text.slice(0, at),
    el('span', { class: 'cl-gap', text: '[court]' }),
    text.slice(at + '[court]'.length),
  ];
}

/**
 * When it was decided.
 *
 * Two forms, because there are two facts. A date CourtListener stands behind is printed
 * as one. A date it marks an estimate produces no year in the citation above — the
 * linter will not offer a year it is unsure of — and without this line that citation
 * looks like it lost its parenthetical to a bug.
 */
function decided(match) {
  if (!match.dateFiled) return null;
  if (match.year != null) return el('p', { class: 'cl-note', text: `Decided ${match.dateFiled}.` });
  return el('p', { class: 'cl-note' },
    `CourtListener records ${match.dateFiled} and marks it an estimate, so no year is `
    + 'offered in the citation above.');
}

/**
 * Where else the case is reported.
 *
 * Listed, never offered as a swap. Swapping a reporter is an edit, it belongs to the
 * walkthrough, and it carries a trap this panel has no way to state: the same page
 * number does not mean the same page in another reporter, so a swap applied to a
 * pinpointed citation is wrong in the way that looks right.
 *
 * Two reporters are left out, and for two different reasons. The one the writer used,
 * because they can see it. And the one the assembled citation above is built on, which
 * under ALWD is often *not* the one they used — a state case is cited to its regional
 * reporter, so `248 N.Y. 339` comes back as `162 N.E. 99` — and listing that as
 * somewhere else the case is reported would contradict the line directly above it.
 */
function alternatives(key, match, cite) {
  const used = cite?.triple ?? null;
  const others = (match.alternatives ?? []).filter((a) => a !== key && a !== used);
  if (others.length === 0) return null;
  return el('div', { class: 'cl-alts-wrap' }, [
    el('p', { class: 'cl-note', text: 'Also reported at:' }),
    el('ul', { class: 'cl-alts' }, others.map((a) => el('li', {}, el('code', { text: a })))),
  ]);
}

/** The public page for a citation — a link the reader may follow, and nothing sent. */
function links(citation) {
  const url = courtListenerUrl(citation);
  if (!url) return null;
  return el('p', { class: 'cl-link' }, [
    outboundLink(url, 'Look it up on CourtListener ↗'),
    el('span', { class: 'cl-note', text: VERDICT_COPY.nothingSent }),
  ]);
}

/**
 * The retry, and the wait before it is worth pressing.
 *
 * It asks for the whole plan again rather than only the citations that have no answer,
 * and that is the cheaper of the two rather than the lazier. The relay caches on the
 * exact request text in the exact order sent, and the linter sorts and batches before
 * it builds one, so a repeat of the full plan is byte-identical and every chunk already
 * answered is served from that cache without reaching CourtListener or spending any of
 * the minute's quota. A narrowed request is different text, which is a guaranteed cache
 * miss on citations that have already been paid for — and it would leave the exchanges
 * held against chunks that match nothing, so the old answers would sit beside the new
 * ones instead of being replaced.
 *
 * It is also what the throttle message already promises: *the ones already checked will
 * not be asked again.* That sentence is true because of the cache, not because of a
 * narrower request.
 */
function foot(root, { rows, waiting, retryAt, onRetry }) {
  if (rows.length === 0) return () => {};

  const left = waiting?.length ?? 0;
  const label = left
    ? `Check the rest (${left})`
    : `Check all ${rows.length} again`;
  const button = el('button', {
    type: 'button',
    class: 'btn btn-primary',
    onclick: () => { if (button.getAttribute('aria-disabled') !== 'true') onRetry?.(); },
  }, label);

  append(root, [el('div', { class: 'cl-foot' }, [
    button,
    el('span', { class: 'cl-note' },
      left
        ? 'Goes back through the same dialog, showing the same lines. The answers already '
          + 'in hand are cached, so they are not asked for again.'
        : 'Answers are cached for a day; asking again after that re-checks them.'),
  ])]);

  if (!retryAt) return () => {};

  // A throttle says when, so the button says when too rather than inviting a press that
  // will be refused. `aria-disabled` and not `disabled`, because a disabled button is
  // not focusable and a reader who cannot see it greyed out would get no explanation
  // at all.
  let timer = null;
  const tick = () => {
    const left_s = Math.ceil((retryAt - Date.now()) / 1000);
    if (left_s > 0) {
      button.setAttribute('aria-disabled', 'true');
      button.textContent = `${label} — wait ${left_s}s`;
      return;
    }
    button.removeAttribute('aria-disabled');
    button.textContent = label;
    clearInterval(timer);
    timer = null;
  };
  tick();
  if (button.getAttribute('aria-disabled') === 'true') timer = setInterval(tick, 1000);
  return () => { if (timer) clearInterval(timer); timer = null; };
}
