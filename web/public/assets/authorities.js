/**
 * The table of authorities: every authority the document cites, grouped and
 * alphabetised the way `recite --toa` prints it, with every place it is cited.
 *
 * Those places include the `Id.` and `supra` that stand for it. The linter traces each
 * one back to its authority — an `Id.` to whatever the citation before it stands for, a
 * `supra` to the earlier source it names — and says so on the citation itself, as
 * `authority: [section, entry]`. Where it cannot say (an `Id.` after a string citation,
 * which could mean any of its members), the citation carries nothing, and nothing here
 * guesses on its behalf.
 */

import { el, clear, plural } from './dom.js';
import { placeOf } from './render.js';

/** How each form is named beside a place in the list. */
const FORM_LABEL = {
  full: 'full',
  short: 'short form',
  id: 'Id.',
  supra: 'supra',
};

const LEVEL_LABEL = {
  mandatory: 'Mandatory',
  conditional: 'Conditional',
  persuasive: 'Persuasive',
};

/** The entry a citation stands for, or `null` where the linter could not say. */
export function entryOf(report, citation) {
  const at = citation?.authority;
  if (!at) return null;
  return report.authorities?.sections?.[at[0]]?.entries?.[at[1]] ?? null;
}

/**
 * What the citation at `index` says when pointed at in the document: for an `Id.` or
 * a `supra`, the authority it stands for; for a short form, the authority it repeats. A
 * full citation is its own authority and says nothing.
 */
export function describeReference(report, index) {
  const entry = entryOf(report, report.citations[index]);
  if (!entry) return null;
  const form = entry.appearances.find((a) => a.citation === index)?.form;
  if (form === 'id') return `Id. — refers to ${entry.citation}`;
  if (form === 'supra') return `supra — refers to ${entry.citation}`;
  if (form === 'short') return `Short form of ${entry.citation}`;
  return null;
}

/** "cited 3 times · 2 Id. · 1 supra" — what an entry's appearances add up to. */
export function tally(entry) {
  const n = { full: 0, short: 0, id: 0, supra: 0 };
  for (const a of entry.appearances) if (a.form in n) n[a.form] += 1;
  const parts = [];
  const cited = n.full + n.short;
  parts.push(`cited ${plural(cited, 'time')}`);
  if (n.short) parts.push(plural(n.short, 'short form'));
  if (n.id) parts.push(`${n.id} Id.`);
  if (n.supra) parts.push(`${n.supra} supra`);
  return parts.join(' · ');
}

/**
 * Draw the table into `root`.
 *
 * `onShow(entry, citationIndex)` is called when somebody asks to see an authority in
 * the document — the whole entry, or one appearance of it. Parallel reporters are not
 * listed as places of their own: they sit in the same citation as the full one before
 * them, and a second chip for the same spot would read as a second citation.
 */
export function renderAuthorities(root, report, { onShow = () => {} } = {}) {
  clear(root);
  const toa = report.authorities;
  const sections = (toa?.sections ?? []).filter((s) => s.entries.length > 0);
  const total = sections.reduce((n, s) => n + s.entries.length, 0);

  root.appendChild(el('header', { class: 'toa-head' }, [
    el('h3', { text: 'Table of authorities' }),
    el('p', { class: 'toa-sub' }, total === 0
      ? 'No authorities found in this document.'
      : plural(total, 'authority', 'authorities')
        // `N.D. Cal.` already ends the sentence.
        + (toa.forum ? `, graded against ${toa.forum}` : '').replace(/\.$/, '')
        + '. Pick a place to see it in the document; Id. and supra are listed '
        + 'under the authority they refer to.'),
  ]));

  for (const section of sections) {
    const list = el('ol', { class: 'toa-entries' });
    for (const entry of section.entries) list.appendChild(renderEntry(entry, report, onShow));
    root.appendChild(el('section', { class: 'toa-section' }, [
      el('h4', {}, [section.title, el('span', { class: 'count', text: String(section.entries.length) })]),
      list,
    ]));
  }
}

function renderEntry(entry, report, onShow) {
  const places = entry.appearances.filter((a) => a.form !== 'parallel');
  const first = places[0]?.citation;
  return el('li', { class: 'toa-entry' }, [
    el('div', { class: 'toa-entry-head' }, [
      el('button', {
        type: 'button',
        class: 'toa-cite',
        text: entry.citation,
        title: 'Show every citation of this authority in the document',
        onclick: () => { if (first !== undefined) onShow(entry, first); },
      }),
      entry.level && LEVEL_LABEL[entry.level]
        ? el('span', {
            class: `toa-level toa-level-${entry.level}`,
            text: LEVEL_LABEL[entry.level],
            title: entry.reason ?? '',
          })
        : null,
    ]),
    el('p', { class: 'toa-tally', text: tally(entry) }),
    entry.chain?.length ? renderChain(entry.chain) : null,
    places.length
      ? el('ul', { class: 'toa-places', 'aria-label': 'Where it is cited' }, places.map((a) => {
          const where = placeOf(report, report.citations[a.citation]?.block);
          return el('li', {}, el('button', {
            type: 'button',
            class: `toa-place toa-form-${a.form}`,
            dataset: { cite: String(a.citation) },
            onclick: () => onShow(entry, a.citation),
          }, [
            el('span', { class: 'toa-where', text: where }),
            el('span', { class: 'toa-form', text: FORM_LABEL[a.form] ?? a.form }),
          ]));
        }))
      : null,
  ]);
}

/**
 * The mark drawn beside a court in a chain: the circuit's number or name, `US` for the
 * Supreme Court, or the capitals of the court's abbreviation.
 *
 * Generated rather than a seal. A court's seal is its own insignia, and putting one
 * beside a claim recite makes about that court's authority would read as the court
 * vouching for it; nor could the page fetch one, because its content security policy
 * permits no origin but its own. The monogram says which court and nothing more.
 */
export function emblem(abbrev) {
  if (abbrev === 'U.S.') return 'US';
  const numbered = /^(\d+)(?:st|nd|rd|d|th) Cir\.$/.exec(abbrev);
  if (numbered) return numbered[1];
  // `D.C. Cir.` and `Fed. Cir.`: the part before "Cir." is what tells them apart.
  const named = /^(.+?) Cir\.$/.exec(abbrev);
  if (named) return named[1].replace(/[^A-Za-z]/g, '').slice(0, 3);
  const capitals = abbrev.replace(/[^A-Z]/g, '');
  return (capitals || abbrev).slice(0, 3);
}

const ROLE_LABEL = { cited: 'decided the case', via: '', forum: 'your court', own: 'your court' };

/**
 * The line of courts that makes an authority mandatory, from the one that decided it
 * down to the forum — what "Mandatory" is claiming, laid out so it can be checked.
 */
export function renderChain(chain) {
  const items = [];
  chain.forEach((link, i) => {
    items.push(el('li', { class: `toa-link toa-link-${link.role}` }, [
      el('span', {
        class: `court-emblem${emblem(link.court).length > 2 ? ' court-emblem-long' : ''}`,
        'aria-hidden': 'true',
        text: emblem(link.court),
      }),
      el('span', { class: 'toa-link-body' }, [
        el('b', { text: link.court }),
        el('span', { class: 'toa-link-name', text: link.name }),
      ]),
      ROLE_LABEL[link.role]
        ? el('span', { class: 'toa-link-role', text: ROLE_LABEL[link.role] })
        : null,
    ]));
    if (link.overNext && i < chain.length - 1) {
      items.push(el('li', { class: 'toa-edge', text: link.overNext }));
    }
  });
  if (chain.length === 1 && chain[0].role === 'own') {
    items.push(el('li', { class: 'toa-edge toa-edge-own', text: 'bound by its own prior decisions' }));
  }
  return el('details', { class: 'toa-chain', open: true }, [
    el('summary', { text: 'Why it is mandatory' }),
    el('ol', { 'aria-label': 'Chain of authority, from the deciding court to yours' }, items),
  ]);
}
