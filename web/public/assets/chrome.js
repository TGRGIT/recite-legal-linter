/**
 * The page's chrome: which screen is showing, the status line, and the toast.
 */

import { $ } from './dom.js';

export function show(which) {
  $('#intake').hidden = which !== 'intake';
  $('#results').hidden = which !== 'results';
}

/**
 * The status line — and, once it is off screen, the toast instead.
 *
 * `#intake-status` lives in the intake view, which `show('results')` hides. Everything
 * reported after a report is on screen was therefore being written somewhere nobody
 * could see it: a rebuild that did not happen, a lookup CourtListener refused. Both of
 * those are the one thing a failure must not be, which is silent.
 */
export function status(message, isError = false) {
  const node = $('#intake-status');
  node.textContent = message;
  node.classList.toggle('is-error', isError);
  if (message && $('#intake').hidden) toast(message, { error: isError });
}

let toastTimer = null;
export function toast(message, { error = false, ms = error ? 7000 : 2200 } = {}) {
  const node = $('#toast');
  node.textContent = message;
  node.classList.toggle('is-error', error);
  node.hidden = false;
  clearTimeout(toastTimer);
  // Long enough to read a sentence explaining what to do next, rather than the beat a
  // confirmation needs. An error gets the longer one by default because it is almost
  // always the former; `ms` is for the message that is a sentence and not an error.
  toastTimer = setTimeout(() => { node.hidden = true; }, ms);
}

export function formatBytes(n) {
  if (n < 1024) return `${n} B`;
  if (n < 1024 * 1024) return `${Math.round(n / 1024)} KB`;
  return `${(n / 1024 / 1024).toFixed(1)} MB`;
}
