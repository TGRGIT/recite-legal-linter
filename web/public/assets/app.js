/**
 * recite-web.
 *
 * The whole application is here, in the tab: a file is read with FileReader, handed to a
 * WebAssembly build of the linter running in a Web Worker, and the report is rendered.
 * There is no request to the origin after the page and its assets have loaded, and the
 * Worker serving this page has no route that would accept one.
 *
 * This file is the page's state, the flow of a document through it, and the events that
 * drive that flow. What each part of the page looks like is in the module that draws it.
 */

import { $, $$, el, clear, plural } from './dom.js';
import { renderDocument, renderFindings, renderTallies, placeOf } from './render.js';
import { freshState, toToml, tomlOrDefault, schemaLabel } from './settings.js';
import { renderSettings } from './settings-panel.js';
import { createWalkthrough, rebuildEdits } from './walkthrough.js';
import { renderAuthorities, describeReference } from './authorities.js';
import { createLinter } from './linter.js';
import { show, status, toast, formatBytes } from './chrome.js';
import { createSelection, bringIntoView } from './selection.js';
import { exportReport, download, copy, stem } from './export.js';
import { lookupApplies } from './verify.js';
import { createVerification } from './verify-ui.js';
import { createConnect } from './connect.js';
import { createPicker, sourceMark, icon, when } from './picker.js';

const MAX_BYTES = 64 * 1024 * 1024;
const CURRENT_YEAR = new Date().getFullYear();

const state = {
  settings: freshState(),
  catalog: null,
  report: null,
  file: null,          // { name, bytes, provenance? }
  remote: null,        // the picker's entry for the open document, when it came from a source
  lookups: [],         // CourtListener exchanges for this file, if any were asked for
  lastRun: null,       // { failed, retryAfter, at } — what the last lookup run reported
  closeLookups: null,  // teardown for the results panel, while it is open
  visible: [],         // findings after filtering, in display order
  reveal: () => {},    // page the list forward until a given finding is on screen
  current: -1,         // index into report.diagnostics
  filter: { severity: 'all', query: '', groupBy: 'document' },
};

const call = createLinter({
  onCrash: (message) => status(`The linter failed: ${message}. Reload the page to try again.`, true),
});

/** The configuration every lint runs under: the panel's settings, and today's year. */
const lintConfig = () => ({
  configToml: toToml(state.settings, state.catalog),
  currentYear: CURRENT_YEAR,
});

const selection = createSelection(state);

const verification = createVerification({
  state,
  call,
  lintConfig,
  relint: (file) => lintFile(file.name, file.bytes, file.provenance ?? null),
});

// ── the cloud sources ─────────────────────────────────────────────────────

/**
 * Who is signed in to Google Drive, OneDrive and SharePoint, and the tokens that go with
 * that. Whether a token may go to a URL is Rust's to decide — `token-may-go-to` in the
 * shared protocol crate — and the account layer asks before every bearer it attaches.
 */
const connect = createConnect({
  mayGo: async (url, backend) =>
    (await call('connect', { op: 'token-may-go-to', args: { url, backend, hosts: connect.hosts() } })).ok,
  onChange: () => { renderCloudButton(); renderConnectedSources(); },
});

/** The picker. A document it opens arrives here exactly as a dropped file does. */
const picker = createPicker({
  root: $('#picker'),
  connect,
  call,
  maxBytes: MAX_BYTES,
  onStatus: (message, isError = false) => status(message, isError),
  onOpen: ({ name, bytes, provenance, entry }) => {
    const again = state.remote?.id === entry.id && state.file?.provenance?.revision;
    const same = again && state.file.provenance.revision === provenance.revision;
    state.remote = entry;
    void lintFile(name, bytes, provenance).then(() => {
      if (again) toast(same ? 'The same revision as before; checked again.' : 'Fetched the latest revision.');
    });
  },
});

const labelsOf = (names) => (names.length <= 1 ? names.join('') : `${names.slice(0, -1).join(', ')} and ${names[names.length - 1]}`);

/** The intake button, for the sources this deployment has — or nothing at all. */
function renderCloudButton() {
  const button = $('#cloud-btn');
  const sources = connect.sources();
  button.hidden = sources.length === 0;
  if (!sources.length) return;
  clear(button);
  button.append(
    el('span', { class: 'marks' }, sources.map((s) => sourceMark(s.id))),
    `Open from ${labelsOf(sources.map((s) => s.label))}`,
    el('kbd', { text: navigator.platform?.startsWith('Mac') ? '⌘K' : 'Ctrl K' }),
  );
  $('#about-connect').hidden = false;
  $('#about-connect-sources').textContent = labelsOf(sources.map((s) => s.label));
}

/**
 * Where the open document came from, under the summary: source, path, revision, when it
 * was fetched, a link back, and Refresh. Absent for a dropped file.
 */
function renderSourceLine(report) {
  const line = $('#source-line');
  clear(line);
  const p = report.provenance;
  if (!p) { line.hidden = true; return; }
  line.hidden = false;
  const entry = state.remote;
  const label = connect.sources().find((s) => s.id === p.origin)?.label ?? p.origin;
  const path = entry?.path?.length ? entry.path : [];
  line.append(
    sourceMark(p.origin),
    el('span', { class: 'crumb' }, ...path.flatMap((seg) => [seg, ' › ']), el('b', { text: entry?.name ?? report.path })),
    el('span', { class: 'crumb', text: [
      p.modified ? `revision saved ${when(p.modified)}${entry?.modified_by ? ` by ${entry.modified_by}` : ''}` : '',
      p.fetched_at ? `fetched ${when(p.fetched_at)}` : '',
    ].filter(Boolean).join(' · ') }),
    el('span', { class: 'end' },
      p.url ? el('a', { class: 'btn btn-quiet btn-small', href: p.url, target: '_blank', rel: 'noopener noreferrer' }, `Open in ${label}`, icon('external', 'ic xs')) : null,
      entry ? el('button', { type: 'button', class: 'btn btn-small', onclick: () => void picker.refetch(entry) }, icon('clock'), 'Refresh') : null,
    ),
  );
}

/** Settings › Connected sources: one row per source, and Sign out. */
function renderConnectedSources() {
  $('#settings-connect')?.remove();
  const sources = connect.sources();
  if (!sources.length) return;
  const group = el('div', { class: 'set-group', id: 'settings-connect' }, el('h3', { text: 'Connected sources' }));
  const help = {
    google: 'Sign out removes the saved sign-in from this browser and revokes it with Google, so a copy of it would stop working too.',
    microsoft: 'Sign out removes the saved Microsoft sign-in from this browser, for OneDrive and SharePoint together. Microsoft does not revoke one on its own; it expires when unused, and you can end it for every device at myaccount.microsoft.com.',
  };
  const seen = new Set();
  for (const s of sources) {
    const b = s.backend;
    const on = connect.connected(b);
    const a = connect.account(b);
    group.append(el('div', { class: 'acct-row' },
      sourceMark(s.id),
      el('span', { class: 'who' }, s.label, on && connect.remembers(b) ? el('span', { class: 'tag' }, icon('check'), 'stays signed in') : null),
      el('span', { class: 'what', text: on
        ? [a?.email || a?.name, b === 'microsoft' ? `one Microsoft sign-in with ${s.id === 'onedrive' ? 'SharePoint' : 'OneDrive'}` : null].filter(Boolean).join(' · ')
        : 'Not signed in' }),
      on
        ? el('button', { type: 'button', class: 'btn btn-small', onclick: () => void connect.signOut(b) }, 'Sign out')
        : el('button', { type: 'button', class: 'btn btn-small', onclick: () => void picker.open() }, 'Connect'),
    ));
    if (on && !seen.has(b) && (b === 'google' || s.id === 'sharepoint' || !sources.some((o) => o.id === 'sharepoint'))) {
      seen.add(b);
      group.append(el('div', { class: 'set-help', text: help[b] }));
    }
  }
  $('#settings-body').prepend(group);
}

// ── the walkthrough ───────────────────────────────────────────────────────

/**
 * Check a citation the writer typed, on its own.
 *
 * Deliberately in isolation rather than spliced back into the document: it is what the
 * card can afford per keystroke, and it answers the question the writer is actually
 * asking — "is this citation well formed?". It cannot answer the document-order
 * questions, so a short form checked this way will always look unmoored; the card says
 * as much by reporting what came back rather than passing judgement.
 */
async function lintCandidate(text) {
  try {
    const report = await call('lint', {
      bytes: new TextEncoder().encode(text),
      filename: 'citation.txt',
      ...lintConfig(),
    });
    return report.diagnostics.map((d) => d.message);
  } catch {
    return [];
  }
}

const walk = createWalkthrough({
  root: $('#walk'),
  onSelect: (index) => selection.select(index, { scrollDocument: true }),
  lint: lintCandidate,
  onFinish: (decisions) => {
    walk.stop();
    void finishWalkthrough(decisions);
  },
});

const NO_WALKTHROUGH =
  'A PDF’s paragraphs are worked out from where the ink is, and there is no file here '
  + 'to write a correction back into — the document a correction belongs in is the one '
  + 'the PDF was printed from. Every finding is in the list beside it.';
// Deliberately naming no other control: the check button is hidden on a deployment with
// no key and on a document a database could not resolve, and this message is written
// before `verification.offer` has decided.

/**
 * Whether this document can be walked through, and why not where it cannot.
 *
 * A PDF records where the ink goes and not what the paragraphs are, so its blocks are
 * inferred — lines from the positions of the glyphs, paragraphs from where a line stops
 * early. The findings survive that inference, because a finding is a report about text
 * recite read and is addressed the way the page addresses itself. A *correction* does
 * not: it is a new string, and there is no file to put it in. Nothing maps a character
 * in an inferred paragraph back to a byte in the PDF, and the format is not one a
 * writer edits anyway — the document a correction belongs in is the `.docx` the PDF was
 * printed from, which this page has never seen. So what the walkthrough could offer for
 * a PDF is a list of replacements for text it worked out from the page, to be
 * transcribed by hand into a different file, and that is a worse answer than saying so.
 *
 * `report.format`, not the filename: the file input restricts the extensions it offers
 * but a drop does not, and a PDF called `brief.txt` still goes through the PDF reader.
 * The literal `"pdf"` is set in one place, `lint_document`, which is the only way in.
 *
 * Present and explaining itself rather than hidden. AGENTS.md's "absent, not disabled"
 * is about the CourtListener control and does not reach here: that rule exists because
 * a visible button is a claim the page talks to something, and on a deployment with no
 * key the claim is false. This button claims nothing about the network, and hiding it
 * would teach a reader who walked through a `.docx` yesterday that the feature is gone.
 * `aria-disabled` rather than `disabled`, because a disabled button takes no focus and
 * shows no tooltip, so the explanation would reach nobody who could not see the grey.
 */
function offerWalkthrough(report) {
  const button = $('#walk-btn');
  const off = report?.format === 'pdf';
  button.setAttribute('aria-disabled', String(off));
  button.title = off ? NO_WALKTHROUGH : '';
}

/**
 * Hand the document back with the citations the writer chose.
 *
 * Plain text and Markdown are rebuilt from the file itself, byte for byte apart from the
 * citations that changed. A `.docx` cannot be: it keeps no map from a character in a
 * paragraph back to a position in the file, so what comes back instead is the list of
 * corrections, addressed the way the document addresses itself — "paragraph 12". That is
 * honest about what is possible rather than handing somebody a file that looks like
 * their brief and is not.
 *
 * A PDF has the same problem and a worse one on top of it, which is why `offerWalkthrough`
 * turns the walkthrough off for one and nothing here has to handle it. The check on
 * `rebuildable` still names the formats rather than trusting that: it guards the branch
 * that writes a file, and a guard on the destructive side of a decision should not depend
 * on a control elsewhere having been rendered correctly.
 */
async function finishWalkthrough(decisions) {
  const changes = decisions.filter((d) => d.decision.text !== d.step.original);
  if (changes.length === 0) { toast('Nothing changed'); return; }

  const rebuildable = /\.(txt|text|md|markdown)$/i.test(state.file?.name ?? '');
  if (rebuildable) {
    try {
      const edits = rebuildEdits(changes, state.report.citations);
      const { text } = await call('rewrite', { bytes: state.file.bytes, filename: state.file.name, edits });
      download(state.file.name, text, 'text/plain');
      toast(`${plural(changes.length, 'citation')} changed — downloaded`);
      return;
    } catch (err) {
      status(`The document could not be rebuilt: ${err.message}`, true);
    }
  }

  const base = stem(state.report?.path ?? 'document');
  const lines = changes.map(({ step, decision }) => {
    const citation = state.report.citations[step.citation];
    return `${placeOf(state.report, citation.block)}\n  was:  ${step.original}\n  now:  ${decision.text}\n`;
  });
  download(`${base}.corrections.txt`,
    `${plural(changes.length, 'citation')} to change in ${state.report.path}\n`
    + `\nThis format keeps no map from a paragraph's text back to the file, so the\n`
    + `corrections are listed rather than applied.\n\n${lines.join('\n')}`,
    'text/plain');
  toast(`${plural(changes.length, 'correction')} — downloaded as a list`);
}

// ── flow ──────────────────────────────────────────────────────────────────

async function boot() {
  wireEvents();
  try {
    const meta = await call('boot');
    state.catalog = meta.catalog;
    renderSettings($('#settings-body'), state.catalog, state.settings, onSettingsChanged, {
      extras: [verification.settingsGroup()],
    });
    renderConnectedSources();
    $('#about-meta').textContent = [
      `${meta.catalog.rules.length} rules`,
      ...meta.catalog.schemas.map((s) => s.edition).filter(Boolean),
    ].join(' · ');
    // Which recite this page is, so a finding that looks wrong can be traced to a commit.
    $('#about-build').textContent = `recite-web ${meta.build.app} · ${meta.build.recite}`;
    refreshChip();
    void verification.describe();
    void connect.probe().then(() => { renderCloudButton(); renderConnectedSources(); });
    // A probe that failed is not an answer, and the account layer did not keep it; ask
    // again when the network comes back rather than leaving the sources hidden.
    window.addEventListener('online', () => {
      void connect.probe().then(() => { renderCloudButton(); renderConnectedSources(); });
    });
    // Not awaited: the worker takes its messages in order, so a document dropped in the
    // meantime simply queues behind work it would have had to do anyway.
    void call('warm', lintConfig());
  } catch (err) {
    status(`The linter could not start: ${err.message}`, true);
  }
}

function runLint(name, bytes) {
  return call('lint', {
    bytes, filename: name, ...lintConfig(), lookups: state.lookups, provenance: state.file?.provenance ?? null,
  });
}

/**
 * A document arriving. A failure here is a failure to produce any report at all, so
 * there is nothing to keep: the page says why, and goes back to the intake screen.
 */
async function lintFile(name, bytes, provenance = null) {
  // A dropped file came from nowhere the page knows about; a document the picker opened
  // arrives with where it came from, and the entry to fetch it again.
  if (!provenance) state.remote = null;
  // A different file's citations are not this one's, so its answers go with it. Same
  // name, length and revision means the same file being re-linted, which keeps them; a
  // Refresh that brought a new revision does not, even at the same length.
  if (state.file?.name !== name || state.file?.bytes.length !== bytes.length
      || (state.file?.provenance?.revision ?? null) !== (provenance?.revision ?? null)) {
    state.lookups = [];
    // And what the last run said about them. Held apart from the answers because it is
    // about the run rather than the document, which is exactly why it has to be cleared
    // here too: left behind, a throttle from the last file printed its failure over the
    // next one's panel and held its retry under a countdown that belonged to a request
    // nobody had made for the document on screen.
    state.lastRun = null;
  }
  // In hand before the lint returns, not after: a setting changed while a long document
  // is still being read has to find a file to re-run over, or it is silently dropped.
  state.file = { name, bytes, provenance };
  status(`Reading ${name}…`);
  try {
    showResults(await runLint(name, bytes));
    status('');
  } catch (err) {
    forget();
    status(`${name} — ${err.message}`, true);
    show('intake');
  }
}

/**
 * The same file again, under settings that have just changed.
 *
 * A failure here is not the failure above and must not be treated as one. What is on
 * screen is still a true report of this file — of the settings it was checked under,
 * which are no longer the ones in the panel — so it stays, with a line saying so. The
 * alternative costs the reader their place and the file itself over a setting they can
 * put straight back.
 */
async function relintNow() {
  if (!state.file) return;
  const { name, bytes } = state.file;
  try {
    showResults(await runLint(name, bytes));
  } catch (err) {
    status(`Not re-checked: ${err.message}. This is the report from the last settings that worked.`, true);
  }
}

let relintTimer = null;
function relint() {
  if (!state.file) return;
  clearTimeout(relintTimer);
  relintTimer = setTimeout(() => void relintNow(), 120);
}

/**
 * Let the document go — here, and in the worker, which holds the parse of the last PDF
 * so that changing a setting does not read it again. Nothing in this tab goes anywhere
 * regardless, but keeping somebody's brief in memory after they have closed it is not
 * what this page promises either.
 */
function forget() {
  state.file = null;
  state.remote = null;
  state.report = null;
  state.lastRun = null;
  // The panel quotes the document — each row carries the citation as the file has it —
  // so a modal left open over the intake screen is the brief still on display after the
  // reader has closed it. `close` fires the teardown wired in `wireEvents`.
  $('#lookups-dialog').close();
  void call('forget');
}

function onSettingsChanged() {
  refreshChip();
  // The manual may have changed to one with no use for a lookup, or back; the switch in
  // Settings follows it whether or not a document is open to re-lint.
  void verification.describe();
  relint();
}

function refreshChip() {
  const id = state.settings.schema;
  $('#schema-chip-label').textContent = schemaLabel(id);
  $('#doctype-chip-label').textContent = state.settings.documentType;
  // The full title on the landing page, where there is room for it, and where naming the
  // manual is the point. It comes from the catalog so the edition cannot go stale.
  const manual = state.catalog?.schemas.find((s) => s.id === id);
  $('#intake-manual').textContent = manual ? manual.name : schemaLabel(id);
}

function showResults(report) {
  state.report = report;
  // The itinerary belongs to the report it was built from; a re-lint after a settings
  // change produces different findings at different offsets.
  if (walk.isOpen()) walk.stop();
  // The same argument one step gentler. The results panel belongs to its report too —
  // a re-lint gives different verdicts under different severities — but unlike the
  // walkthrough it holds nothing the reader typed, so it is rebuilt rather than closed
  // from under them. Unless the manual has just changed to one with no use for a
  // lookup, in which case it goes where its button goes: a panel left standing over a
  // feature the page no longer offers is the one state that is worse than either.
  const panel = $('#lookups-dialog');
  if (panel.open) {
    if (lookupApplies(state.catalog, report.schema)) void verification.showPanel();
    else panel.close();
  }
  offerWalkthrough(report);
  show('results');
  $('#summary-name').textContent = report.path;
  $('#summary-format').textContent = report.format;
  renderTallies($('#tallies'), report);
  renderSourceLine(report);

  const warnings = $('#read-warnings');
  warnings.hidden = report.readWarnings.length === 0;
  warnings.textContent = report.readWarnings.join(' · ');

  renderDocument($('#doc'), report, { describe: (i) => describeReference(report, i) });
  renderAuthorities($('#pane-authorities'), report, { onShow: selection.showAuthority });
  selection.reset();
  refreshFindings();
  void verification.offer();
}

function refreshFindings() {
  const root = $('#findings');
  const rendered = renderFindings(root, state.report, state.catalog, state.filter);
  state.visible = rendered.visible;
  state.reveal = rendered.reveal;

  const empty = $('#findings-empty');
  const nothing = state.visible.length === 0;
  empty.hidden = !nothing;
  if (nothing) {
    clear(empty);
    // Three different silences, and saying the wrong one is worse than saying nothing:
    // a document with no findings, a filter that hides them all, and a file that had no
    // text in it to read — which must never be reported as a document with nothing wrong.
    const unread = state.report.stats.blocks === 0;
    const clean = state.report.diagnostics.length === 0;
    empty.append(
      el('span', { class: 'clean-mark', text: clean && !unread ? '✓' : '·' }),
      el('b', {
        text: unread ? 'Nothing was read'
          : clean ? 'Nothing to report'
          : 'No findings match this filter',
      }),
      unread
        ? 'There is no text in this file — see above. Nothing has been checked.'
        : clean
          ? `${plural(state.report.stats.citations, 'citation')} checked against ${state.report.schemaName}. `
            + 'recite checks the form of a citation, not whether the authority says what you say it does.'
          : 'Widen the severity filter or clear the search.',
    );
  }
}

/** A filter control changed: show the list again from the top, with nothing selected. */
function refilter(patch) {
  Object.assign(state.filter, patch);
  state.current = -1;
  refreshFindings();
}

// ── input ─────────────────────────────────────────────────────────────────

async function acceptFile(file) {
  if (!file) return;
  if (file.size > MAX_BYTES) {
    status(`${file.name} is ${formatBytes(file.size)}; the limit is ${formatBytes(MAX_BYTES)}.`, true);
    return;
  }
  const bytes = new Uint8Array(await file.arrayBuffer());
  await lintFile(file.name, bytes);
}

function wireEvents() {
  const dropzone = $('#dropzone');
  const input = $('#file-input');

  dropzone.addEventListener('click', () => input.click());
  dropzone.addEventListener('keydown', (e) => {
    if (e.key === 'Enter' || e.key === ' ') { e.preventDefault(); input.click(); }
  });
  input.addEventListener('change', () => {
    void acceptFile(input.files[0]);
    input.value = '';
  });

  let dragDepth = 0;
  for (const [type, fn] of Object.entries({
    dragenter: () => { dragDepth += 1; dropzone.classList.add('is-dragging'); },
    dragleave: () => { dragDepth -= 1; if (dragDepth <= 0) dropzone.classList.remove('is-dragging'); },
    dragover: () => {},
    drop: (e) => {
      dragDepth = 0;
      dropzone.classList.remove('is-dragging');
      void acceptFile(e.dataTransfer?.files?.[0]);
    },
  })) {
    window.addEventListener(type, (e) => { e.preventDefault(); fn(e); });
  }

  $('#cloud-btn').addEventListener('click', () => void picker.open());

  $('#sample-btn').addEventListener('click', async () => {
    status('Fetching the sample…');
    try {
      const response = await fetch('/samples/sample-brief.docx');
      if (!response.ok) throw new Error(`HTTP ${response.status}`);
      await lintFile('sample-brief.docx', new Uint8Array(await response.arrayBuffer()));
    } catch (err) {
      status(`The sample could not be loaded: ${err.message}`, true);
    }
  });

  const pastePanel = $('#paste-panel');
  $('#paste-btn').addEventListener('click', (e) => {
    pastePanel.hidden = !pastePanel.hidden;
    e.currentTarget.setAttribute('aria-expanded', String(!pastePanel.hidden));
    if (!pastePanel.hidden) $('#paste-area').focus();
  });
  $('#paste-lint').addEventListener('click', () => {
    const text = $('#paste-area').value;
    if (text.trim() === '') { status('Nothing to check yet.', true); return; }
    void lintFile('pasted.txt', new TextEncoder().encode(text));
  });

  $('#new-file-btn').addEventListener('click', () => {
    forget();
    show('intake');
    status('');
  });

  // Findings and document, two views of one selection.
  $('#findings').addEventListener('click', (e) => {
    const card = e.target.closest('.finding');
    if (card && !e.target.closest('.why')) selection.select(Number(card.dataset.finding));
  });
  $('#findings').addEventListener('keydown', (e) => {
    const card = e.target.closest('.finding');
    if (card && (e.key === 'Enter' || e.key === ' ')) {
      e.preventDefault();
      selection.select(Number(card.dataset.finding));
    }
  });
  // The clean-citation marks are a reading aid, and a long brief is mostly clean
  // citations; somebody proof-reading the findings can turn the ticks off. Stored per
  // browser, like the other view preferences, and read back before the first render.
  const showClean = $('#show-clean');
  const applyClean = () => $('#doc').classList.toggle('hide-clean', !showClean.checked);
  try {
    if (localStorage.getItem('recite.showClean') === 'off') showClean.checked = false;
  } catch { /* private window, blocked storage: the default stands */ }
  applyClean();
  showClean.addEventListener('change', () => {
    applyClean();
    try {
      localStorage.setItem('recite.showClean', showClean.checked ? 'on' : 'off');
    } catch { /* nothing to do: the toggle still works for this visit */ }
  });

  $('#doc').addEventListener('click', (e) => {
    const mark = e.target.closest('mark.hit');
    if (mark) selection.select(Number(mark.dataset.finding), { scrollDocument: false });
  });

  // The two segmented controls: one button on at a time, and the list refiltered.
  for (const [key, attr] of [['severity', 'sev'], ['groupBy', 'group']]) {
    const buttons = $$(`.seg-btn[data-${attr}]`);
    for (const button of buttons) {
      button.addEventListener('click', () => {
        for (const other of buttons) other.classList.toggle('is-on', other === button);
        refilter({ [key]: button.dataset[attr] });
      });
    }
  }
  $('#finding-search').addEventListener('input', (e) => refilter({ query: e.target.value }));

  for (const tab of $$('.tab')) {
    tab.addEventListener('click', () => {
      for (const other of $$('.tab')) {
        const on = other === tab;
        other.classList.toggle('is-on', on);
        other.setAttribute('aria-selected', String(on));
      }
      $('#panes').dataset.tab = tab.dataset.tab;
      // Below 900px the panes take turns, so whichever one was behind the other could not
      // be scrolled when the selection was made. Take it to the selection now it is here.
      if (state.current >= 0) {
        const showing = tab.dataset.tab === 'document';
        const node = showing
          ? $(`mark.hit[data-findings~="${state.current}"]`)
          : $(`.finding[data-finding="${state.current}"]`);
        if (node) bringIntoView(node, { centre: showing });
      }
    });
  }
  $('#panes').dataset.tab = 'findings';

  // Settings.
  const drawer = $('#settings');
  const scrim = $('#scrim');
  const openSettings = () => {
    drawer.hidden = false;
    scrim.hidden = false;
    $('#settings-btn').setAttribute('aria-expanded', 'true');
    drawer.querySelector('input, select, button')?.focus();
  };
  const closeSettings = () => {
    drawer.hidden = true;
    scrim.hidden = true;
    $('#settings-btn').setAttribute('aria-expanded', 'false');
    $('#settings-btn').focus();
  };
  $('#settings-btn').addEventListener('click', () => (drawer.hidden ? openSettings() : closeSettings()));
  $('#schema-chip').addEventListener('click', openSettings);
  $('#settings-close').addEventListener('click', closeSettings);
  scrim.addEventListener('click', closeSettings);
  $('#settings-reset').addEventListener('click', () => {
    state.settings = freshState();
    // The permission to check against CourtListener goes with the rest: a reset that
    // left the page allowed to send something would not be a reset to the defaults.
    // The re-lint below covers the answers it drops.
    void verification.withdraw({ relinting: false });
    renderSettings($('#settings-body'), state.catalog, state.settings, onSettingsChanged, {
      extras: [verification.settingsGroup()],
    });
    renderConnectedSources();
    onSettingsChanged();
    toast('Settings reset');
  });
  $('#settings-copy-toml').addEventListener('click', () => {
    void copy(`${tomlOrDefault(state.settings, state.catalog)}\n`);
  });

  $('#about-btn').addEventListener('click', () => $('#about-dialog').showModal());
  $('#export-btn').addEventListener('click', () => $('#export-dialog').showModal());
  for (const button of $$('.export-choice')) {
    button.addEventListener('click', () => {
      exportReport(button.dataset.export, state);
      $('#export-dialog').close();
    });
  }

  $('#verify-btn').addEventListener('click', verification.press);
  // The countdown inside the panel is the only thing it leaves running.
  $('#lookups-dialog').addEventListener('close', () => {
    state.closeLookups?.();
    state.closeLookups = null;
  });

  $('#walk-btn').addEventListener('click', (e) => {
    // Checked here as well as on the button, so a press that gets through — a stale
    // `aria-disabled`, a keyboard activation, anything — cannot start a walkthrough
    // that has nowhere to put its answer. `toast` on press is what this button already
    // does when there is nothing to walk through.
    if (e.currentTarget.getAttribute('aria-disabled') === 'true') {
      toast(NO_WALKTHROUGH, { ms: 7000 });
      return;
    }
    if (walk.isOpen()) { walk.stop(); return; }
    // The walkthrough stands where the findings do, not where the table does.
    if ($('#panes').dataset.tab === 'authorities') $('.tab[data-tab="findings"]').click();
    if (!walk.start(state.report)) toast('Nothing to walk through');
  });

  // One handler, extended. A second listener would race this one for j/k and for
  // Escape, and the order the drawer is checked in is load-bearing.
  window.addEventListener('keydown', (e) => {
    // ⌘K / Ctrl+K opens the picker from anywhere — the results screen included, because
    // "check the other brief" is the second thing a reader does. Only where the
    // deployment has a source to open from; otherwise the key means nothing here.
    if ((e.metaKey || e.ctrlKey) && !e.altKey && e.key.toLowerCase() === 'k' && connect.sources().length) {
      e.preventDefault();
      if (!picker.isOpen()) void picker.open();
      return;
    }
    // A modal dialog answers Escape itself, and the keydown then reaches this handler
    // anyway. Without this the one Escape that dismissed the verification dialog also
    // tore down the walkthrough behind it, losing every decision in the run.
    if (document.querySelector('dialog[open]')) return;
    if (e.key === 'Escape' && !drawer.hidden) { closeSettings(); return; }
    if (e.key === 'Escape' && walk.isOpen()) { walk.stop(); return; }
    // Nothing below this line belongs to the settings drawer, and the drawer is over the
    // report with a scrim across it. Guarding on the drawer rather than on which element
    // has focus is the difference that lasts: the tag-name test below exempts the
    // controls a form happens to be made of, so the day the panel gained a `<summary>`
    // its arrow keys started scrolling the findings behind it instead of the rule list.
    if (!drawer.hidden) return;
    const typing = /^(INPUT|TEXTAREA|SELECT)$/.test(e.target.tagName);
    if (typing || e.metaKey || e.ctrlKey || e.altKey) return;
    if (!state.report) return;
    // Next and previous mean the same verb in both places, so they route to whichever
    // is in charge rather than fighting over the keys.
    if (e.key === 'j' || e.key === 'ArrowDown') { e.preventDefault(); walk.isOpen() ? walk.next() : selection.step(1); }
    else if (e.key === 'k' || e.key === 'ArrowUp') { e.preventDefault(); walk.isOpen() ? walk.previous() : selection.step(-1); }
    else if (e.key === '/') { e.preventDefault(); $('#finding-search').focus(); }
  });
}

boot();
