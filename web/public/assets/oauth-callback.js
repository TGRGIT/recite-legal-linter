/**
 * The far end of a sign-in: the popup, once the provider has sent it back here.
 *
 * Reads `code` and `state` (or `error`) from the URL, posts them to the page over the
 * channel it is listening on, scrubs the code out of this window's history, and closes.
 * The code is single-use, minutes-long and useless without the verifier the opening page
 * holds in memory and the secret the Worker holds, but there is still no reason to leave
 * it in a URL bar.
 */

import { CHANNEL } from './connect.js';

const params = new URLSearchParams(location.search || location.hash.replace(/^#/, ''));
const message = {
  type: CHANNEL,
  code: params.get('code') ?? undefined,
  state: params.get('state') ?? undefined,
  error: params.get('error') ?? undefined,
  error_description: params.get('error_description') ?? undefined,
};

const status = document.getElementById('callback-status');
try {
  const ch = new BroadcastChannel(CHANNEL);
  ch.postMessage(message);
  ch.close();
  history.replaceState(null, '', '/oauth/callback');
  // A fixed sentence, never the URL's own words: anyone can open this page with any
  // `error_description` they like, and it would read as recite speaking. The page that
  // started the sign-in gets the provider's description over the channel, and shows it
  // only once the `state` matches.
  status.textContent = !message.error
    ? 'Signed in. You can close this window.'
    : message.error === 'access_denied'
      ? 'The sign-in was cancelled. You can close this window.'
      : 'The sign-in was not completed. You can close this window and try again from recite.';
  if (!message.error) setTimeout(() => window.close(), 150);
} catch {
  status.textContent = 'This browser could not hand the sign-in back to recite. Close this window and try again.';
}
