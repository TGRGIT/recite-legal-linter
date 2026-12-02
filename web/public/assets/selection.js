/**
 * The current finding, and getting the page to it: the findings list and the document
 * are two views of one selection, and the table of authorities lights up a third thing
 * over the document.
 */

import { $, $$ } from './dom.js';

/**
 * The element that actually scrolls `node` — the pane on a wide screen, and the page
 * itself below 900px, where the panes stand at their full height and the window takes
 * the scrolling over.
 */
function scrollerOf(node) {
  for (let up = node.parentElement; up; up = up.parentElement) {
    const overflow = getComputedStyle(up).overflowY;
    if ((overflow === 'auto' || overflow === 'scroll') && up.scrollHeight > up.clientHeight) {
      return up;
    }
  }
  return document.scrollingElement;
}

/** Generation of the latest jump, so a settled correction from an older one is dropped. */
let settling = 0;

/**
 * Bring `node` into its scroller — centred, or only as far as it takes.
 *
 * Deliberately not `scrollIntoView`, and emphatically not with `behavior: 'smooth'`. The
 * document's blocks carry `content-visibility: auto`, so the ones nobody has scrolled to
 * have never been laid out and stand in at their `contain-intrinsic-size`, which for a
 * long brief is short of the truth by a third. A smooth scroll fixes its destination once,
 * from that estimate, and then spends the better part of a second travelling — and every
 * block it passes on the way is laid out for real as it goes, so the document grows
 * underneath the animation and the destination is no longer where the finding is. On an
 * 86-page PDF that is half a screen to several screens of error, which is to say the
 * citation is not on screen when the scrolling stops. Sometimes the animation is dropped
 * on the way and nothing moves at all.
 *
 * Jumping straight there is exact, measured over every finding in that PDF in both
 * directions: the browser resolves the position and scrolls in one go, and scroll
 * anchoring holds what has arrived on screen while the rest of the document settles
 * behind it.
 */
export function bringIntoView(node, { centre = false } = {}) {
  const move = () => {
    const box = node.getBoundingClientRect();
    // The narrow layout shows one pane at a time. An element in the pane behind the other
    // tab has no box at all, and scrolling to nowhere would throw away the reader's place.
    if (box.width === 0 && box.height === 0) return;

    const scroller = scrollerOf(node);
    const view = scroller === document.scrollingElement
      ? { top: 0, bottom: window.innerHeight, height: window.innerHeight }
      : scroller.getBoundingClientRect();

    let top;
    if (centre) top = (box.top + box.height / 2) - (view.top + view.height / 2);
    else if (box.top < view.top) top = box.top - view.top;
    // An element taller than the pane is aligned to its top rather than its bottom.
    else if (box.bottom > view.bottom) top = Math.min(box.bottom - view.bottom, box.top - view.top);
    else return;

    scroller.scrollBy({ top });
  };

  move();
  // A block being laid out for the first time as it arrives can want more room than was
  // held for it, which slides the finding down by the difference. One correction once the
  // page has settled puts it back — on a timer rather than a frame, for the reason the
  // document lays out on timers; and only if nothing else has been selected since.
  const pass = ++settling;
  setTimeout(() => { if (pass === settling) move(); }, 0);
}

/**
 * The selection over `state`: it reads `state.visible` and `state.reveal` (what the
 * findings list is showing, and how to page it forward) and owns `state.current`.
 */
export function createSelection(state) {
  /**
   * What is currently wearing `is-current`.
   *
   * Held rather than searched for. Clearing the highlight used to be two
   * `querySelectorAll` sweeps of the whole page, which on a brief with thousands of
   * marked citations is most of the cost of moving to the next finding — 9.5 ms a step
   * on a 3,000-citation document, against 4.4 ms on an 800-citation one, for work whose
   * answer was already known.
   */
  let highlighted = [];
  /** The citations lit up for the authority last picked in the table. */
  let traced = [];

  function select(index, { scrollDocument = true } = {}) {
    // No early return when the finding is already the current one: a reader who has
    // scrolled away and clicks the same card again is asking to be taken back to it.
    state.current = index;

    for (const node of highlighted) node.classList.remove('is-current');
    highlighted = [];
    if (index < 0) return;

    // The findings list is not always on screen — the walkthrough stands in its place,
    // and below 900px it may be the other tab — and paging a hidden list forward costs
    // the same as paging a visible one while helping nobody.
    const listVisible = $('#pane-findings')?.offsetParent !== null;
    if (listVisible) state.reveal(index);

    const card = listVisible ? $(`.finding[data-finding="${index}"]`) : null;
    if (card) {
      card.classList.add('is-current');
      highlighted.push(card);
      bringIntoView(card);
    }
    // `~=` matches one word of the space-separated list every mark carries, so a finding
    // that shares its run with a worse one is still found here.
    const marks = $$(`mark.hit[data-findings~="${index}"]`);
    for (const mark of marks) { mark.classList.add('is-current'); highlighted.push(mark); }
    if (scrollDocument && marks[0]) bringIntoView(marks[0], { centre: true });
  }

  /** Move to the next (`+1`) or previous (`-1`) visible finding, wrapping round. */
  function step(delta) {
    if (state.visible.length === 0) return;
    const order = state.visible.map((d) => d.index);
    const at = order.indexOf(state.current);
    const next = at === -1
      ? (delta > 0 ? 0 : order.length - 1)
      : (at + delta + order.length) % order.length;
    select(order[next]);
  }

  /**
   * Light up every place `entry` is cited — `Id.` and `supra` included — and take the
   * document to the one at `citation`.
   */
  function showAuthority(entry, citation) {
    for (const node of traced) node.classList.remove('is-traced', 'is-traced-here');
    traced = [];
    for (const a of entry.appearances) {
      for (const node of $$(`#doc .cit[data-cites~="${a.citation}"]`)) {
        node.classList.add('is-traced');
        if (a.citation === citation) node.classList.add('is-traced-here');
        traced.push(node);
      }
    }
    for (const button of $$('#pane-authorities .toa-place')) {
      button.classList.toggle('is-on', button.dataset.cite === String(citation));
    }
    // Below 900px the document is a tab of its own, and the citation has no box until it
    // is showing.
    if ($('#pane-document').offsetParent === null) $('.tab[data-tab="document"]').click();
    const here = $(`#doc .cit[data-cites~="${citation}"]`);
    if (here) bringIntoView(here, { centre: true });
  }

  /** Nothing selected — for a document or a findings list that has just been rebuilt. */
  function reset() {
    highlighted = [];
    traced = [];
    state.current = -1;
  }

  return { select, step, showAuthority, reset };
}
