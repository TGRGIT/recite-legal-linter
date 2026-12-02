/**
 * Checking citations against CourtListener, as the page offers it: the button, the
 * confirmation dialog, the run, and the panel that shows what came back.
 *
 * The transport and the consent are `verify.js`; this is the flow around them, and it
 * reads and writes the page's `state` — the report, the answers held for the open file,
 * and what the last run said.
 */

import { $, el, plural } from './dom.js';
import { toast, status } from './chrome.js';
import {
  createVerifier, checkedIn, consent, mergeExchanges, unanswered, offering, isAllowed, setAllowed,
  lookupApplies, ALLOW_KEY,
} from './verify.js';
import { renderLookups } from './lookups.js';
import { safeStorage } from './connect.js';

/**
 * `call` reaches the linter; `lintConfig()` is the configuration a lint is run under;
 * `relint(file)` lints `{ name, bytes }` again so the answers become findings.
 *
 * `storage` is where the writer's standing permission is kept; the page's own storage
 * unless a test hands one in.
 */
export function createVerification({ state, call, lintConfig, relint, storage = safeStorage() }) {
  const verifier = createVerifier({ call });

  /**
   * The writer's standing answer: may this page check citations against CourtListener?
   *
   * Read from storage every time it is asked rather than held, so there is one copy of
   * the bit and nothing to keep in step with it. The switch in Settings is a view of it,
   * and the button over the findings is offered from it.
   */
  const allowed = () => isAllowed(storage);

  /** The switch in Settings, and the group it stands in. Held so the others can reach them. */
  let allowBox = null;
  let group = null;

  // The same browser in another tab turning the switch — `storage` fires in every tab
  // but the one that wrote. "Remembered in this browser" has to mean the browser, not
  // the tab, or a permission withdrawn in one place would still be sending from another.
  if (typeof window !== 'undefined') {
    window.addEventListener('storage', (e) => {
      if (e.key === null || e.key === ALLOW_KEY) void sync();
    });
  }

  /**
   * Make the About dialog describe this deployment rather than a generic one.
   *
   * Two sentences in it are the page's actual privacy disclosure, and which one is true
   * depends on whether a CourtListener key is bound: without one nothing is checked
   * against a database and no endpoint accepts anything, with one both change. Leaving
   * the no-key wording in place on a deployment that has a key is the kind of false
   * statement that matters, so it is chosen from the same probe the control is gated on.
   */
  async function describe() {
    const on = await verifier.probe();
    $('#about-lookup').hidden = !on;
    $('#about-no-lookup').hidden = on;
    placeSwitch(on);
  }

  /**
   * Whether the switch is on the page at all: only where the button could follow it.
   *
   * Gated on the deployment, as the button is and for the same reason — a switch on a
   * deployment with no key is a claim that the page talks to something — and on the
   * manual in force, because the switch promises a button and under the McGill Guide
   * no button can come. Asked again whenever the settings change, since the manual is
   * chosen on the same panel.
   */
  function placeSwitch(present) {
    if (group) group.hidden = !(present && lookupApplies(state.catalog, state.settings.schema));
  }

  /**
   * The group in Settings that holds the switch. Off by default; turning it on opens a
   * dialog that says what would be sent, to whom, and when, and the switch stays off
   * unless the answer is Allow. Turning it off needs no dialog: the safe direction
   * never does.
   *
   * Rendered once and handed to the settings panel, which keeps it through a re-render
   * — the panel draws the manual's controls from its own model, and this is not one of
   * them: it is a permission this browser holds, not a line in `recite.toml`, and a
   * project's configuration copied out of the panel must not carry it.
   */
  function settingsGroup() {
    if (group) return group;
    allowBox = el('input', {
      type: 'checkbox', id: 'lookup-allow', checked: allowed(),
      onchange: () => { void toggled(allowBox.checked); },
    });
    group = el('div', { class: 'set-group', hidden: true }, [
      el('h3', { text: 'Checking against CourtListener' }),
      el('label', { class: 'set-toggle', for: 'lookup-allow' }, [
        allowBox,
        el('span', { text: 'Allow this page to check citations against CourtListener' }),
      ]),
      el('p', {
        class: 'set-help',
        text: 'Off, nothing is sent and the check is not offered. On, a button appears '
            + 'over the findings; pressing it shows the exact lines that would go — the '
            + 'volume, reporter and page of each citation, never the document — and '
            + 'nothing is sent until you confirm them. Remembered in this browser.',
      }),
    ]);
    return group;
  }

  async function toggled(on) {
    if (!on) {
      await withdraw();
      return;
    }
    if (!(await consent($('#lookup-allow-dialog'), 'allow'))) {
      // Cancel or Escape: the switch goes back to where it was.
      allowBox.checked = false;
      return;
    }
    const kept = setAllowed(storage, true);
    await offer();
    // The copy says the choice is remembered, and in a private window it is not: the
    // store fell back to memory, which lasts as long as the page does. Say so rather
    // than let the next visit look like a switch that did not hold.
    if (!kept) toast('Allowed for this visit only — this browser is not keeping site data', { ms: 6000 });
  }

  /**
   * Withdraw the permission, and with it what it brought.
   *
   * The answers already in hand were obtained under a permission that no longer holds,
   * and the findings they produce would stand in the report with no panel behind them —
   * the button that opens it goes with the permission. So they go too, and the document
   * is re-linted when there were any and it is still open. A settings reset calls this
   * with `relinting: false`, because every setting has just changed and the caller is
   * about to re-lint anyway.
   */
  async function withdraw({ relinting = true } = {}) {
    setAllowed(storage, false);
    if (allowBox) allowBox.checked = false;
    const had = state.lookups.length > 0;
    state.lookups = [];
    state.lastRun = null;
    const panel = $('#lookups-dialog');
    if (panel.open) panel.close();
    if (relinting && had && state.file) await relint(state.file);
    else await offer();
  }

  /** Storage changed under us, in another tab: the switch and the button follow it. */
  async function sync() {
    if (allowed()) {
      if (allowBox) allowBox.checked = true;
      await offer();
    } else {
      await withdraw();
    }
  }

  /**
   * Offer verification, or do not offer it at all.
   *
   * Four of the five things that make this optional meet here. The build has no HTTP
   * client in it; the deployment answers `available: false` with no key configured, and
   * then the control stays hidden; the writer has to allow the check in Settings and
   * then press the control; and pressing it opens a dialog showing the literal text
   * before anything is sent. The fifth is in the relay, which refuses anything that is
   * not a citation.
   *
   * And one thing that is not about consent at all: the manual in force may have no use
   * for a database. `lookupApplies` is the question — see its doc comment — and under
   * the McGill Guide the answer is no, so the control is not there to press. All of it
   * is asked in `offering`, in one place, so the button and its label cannot disagree.
   */
  async function offer() {
    const button = $('#verify-btn');
    const present = await verifier.probe();
    const offered = offering(state.report, state.catalog, { present, allowed: allowed() });
    if (!offered) {
      button.hidden = true;
      return;
    }
    const { count, checked } = offered;
    button.hidden = false;
    // The size of what is about to happen belongs on the button, not in the dialog.
    button.textContent = checked
      ? `Checked ${checked} of ${count}`
      : `Check ${plural(count, 'citation')}`;
    // Two verbs on one control, and a reader has to be able to tell which one it is
    // without pressing it — a button that might send something is not a button you press
    // to find out. With nothing checked it sends, after the dialog. With something
    // checked it opens the answers and sends nothing, and says so.
    button.setAttribute('aria-haspopup', checked ? 'dialog' : 'false');
    button.title = checked ? 'What CourtListener said — nothing is sent' : '';
    button.disabled = false;
  }

  /**
   * What CourtListener said, in full.
   *
   * Built from `state.report` every time it opens rather than held, because the report
   * is replaced by every re-lint — a settings change, a second lookup — and a panel
   * built from an older one would be showing verdicts against citations and offsets
   * that no longer exist. Nothing in it is state: close it and the only thing lost is a
   * countdown.
   *
   * The citation forms come over on their own call rather than riding in the report,
   * because they are a presentation of the database's answer and not a finding about
   * the document: a sixty-citation brief re-lints on every settings change, and this is
   * asked for when somebody opens the panel.
   */
  async function showPanel() {
    const dialog = $('#lookups-dialog');
    let cites = {};
    try {
      cites = await call('lookupCites', { ...lintConfig(), lookups: state.lookups });
    } catch (err) {
      // The answers are still worth showing without the assembled citations; the rows
      // simply lose one line each. A panel that refuses to open because a convenience
      // failed would be the same mistake as a lookup that stops a lint.
      status(`The citation forms could not be assembled: ${err.message}`, true);
    }
    // When the throttle said to wait, and whether that moment has passed. A 429 is the
    // one failure that expires on its own: "check the rest in 35 seconds" is a true
    // sentence for 35 seconds and a false one afterwards, and the panel reopened an
    // hour later was still printing it beside a retry button the countdown had long
    // since released. Every other failure is reported until a later run replaces it.
    const retryAt = state.lastRun?.retryAfter
      ? state.lastRun.at + state.lastRun.retryAfter * 1000
      : null;
    const expired = retryAt !== null && retryAt <= Date.now();

    // A rebuild over an open panel, so whatever the last one left running stops first.
    state.closeLookups?.();
    state.closeLookups = renderLookups($('#lookups-body'), {
      report: state.report,
      cites,
      waiting: unanswered(state.report),
      failure: expired ? null : (state.lastRun?.failed ?? null),
      retryAt: expired ? null : retryAt,
      // Back through the same confirmation dialog as the first press, showing the same
      // literal text. One dialog open at a time.
      onRetry: () => { dialog.close(); void run(); },
    });
    if (!dialog.open) dialog.showModal();
  }

  async function run() {
    const button = $('#verify-btn');
    // The switch is the standing answer, and a run reads it as well as the button does:
    // the panel's retry and anything else that reaches here goes no further without it.
    if (!allowed()) {
      toast('Checking against CourtListener is off — allow it in Settings first');
      return;
    }
    // The file this run belongs to. A lookup is several seconds of network, and the
    // reader can drop a new document into the page or clear it while it is in flight;
    // `state.file` is replaced wholesale on load, so holding the object is enough to
    // notice. Without this the run finished against whoever was loaded at the end,
    // attaching one document's verdicts to another — or throwing on `state.file.name`
    // when the answer was that there is no document at all.
    const ranFor = state.file;
    const plan = await verifier.plan(state.report);
    if (!plan.requests?.length) { toast('Nothing to check'); return; }

    const requests = plan.requests.length;
    $('#verify-lede').textContent =
      `${plural(plan.citations, 'citation')}, in ${plural(requests, 'request')}, to courtlistener.com.`;
    $('#verify-payload').textContent = plan.requests.map((r) => r.text).join('\n');

    if (!(await consent($('#verify-dialog')))) return;

    button.disabled = true;
    button.textContent = requests === 1 ? 'Checking…' : `Checking 0/${requests}…`;
    const { exchanges, failed, retryAfter } = await verifier.run(plan, ({ done, total }) => {
      if (total > 1) button.textContent = `Checking ${done}/${total}…`;
    });

    if (state.file !== ranFor || !allowed()) {
      // They moved on, or thought better of it. The answers belong to a document that
      // is no longer open, and re-linting here would staple them to whatever is; or
      // the switch went off while the requests were in flight — the drawer is not
      // modal — and answers kept past that would be answers the writer had just said
      // they did not want. Either way, dropped.
      button.disabled = false;
      await offer();
      return;
    }

    // A partial run is still worth keeping: whatever came back is an answer, and the run
    // that failed halfway has already said so. The answers are held against the file
    // rather than the report, because the report is about to be replaced by one that
    // has them in it — a lookup produces findings, so the way to show them is to lint
    // again.
    //
    // Merged, not replaced. A run that stops on a throttle leaves the citations it did
    // reach answered, and the obvious second press — which the throttle message invites
    // — would otherwise discard them and ask for everything again. An exchange is
    // replaced only by a later one covering the same citations, so a fresh answer still
    // wins.
    state.lookups = mergeExchanges(state.lookups, exchanges);
    // Held for the panel. The toast that says this now is gone in a few seconds, and
    // the reader who presses "Checked 12 of 40" a minute later is asking exactly this
    // question. Recorded on every completed run, success included, so a failure does
    // not outlive the run it belonged to. After the guard above, deliberately: a run
    // whose document was replaced mid-flight has nothing to say about the one now open.
    state.lastRun = { failed, retryAfter, at: Date.now() };
    if (exchanges.length) await relint(ranFor);
    else await offer();

    if (failed) status(failed, true);
    else toast(`${plural(checkedIn(state.report), 'citation')} checked`);

    // The answers arrive as something to read rather than as a count on a button. Not
    // asserted: the re-lint above can fail and clear the report, and there is nothing
    // to show about a document that is no longer open.
    if (state.report) await showPanel();
  }

  /** The button: send, or — once something has been checked — open the answers. */
  function press() {
    if (checkedIn(state.report)) void showPanel();
    else void run();
  }

  return { describe, offer, showPanel, run, press, settingsGroup, withdraw };
}
