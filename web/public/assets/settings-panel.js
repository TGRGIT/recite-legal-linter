/**
 * The settings panel: the controls that edit the model in `settings.js`.
 *
 * Everything the panel writes goes through that model, and everything it shows is read
 * back from it — the overrides list, the rule list and the TOML are three readings of one
 * state rather than three copies of it.
 */

import { el, clear } from './dom.js';
import {
  DEFAULTS, applies, effectiveSeverity, isOverridden, overrides, ruleOf, tomlOrDefault,
  forumGroups, schemaLabel,
} from './settings.js';

/** Permitted ranges, mirroring `validate_options` in the linter. */
const RANGES = {
  series_year_tolerance: [0, 50],
  us_volume_year_tolerance: [0, 100],
  official_reporter_lag_years: [0, 100],
  id_max_block_gap: [1, 1000],
  block_quote_word_threshold: [1, 1000],
  quotation_min_words_for_pincite: [1, 1000],
};

const OPTION_LABELS = {
  series_year_tolerance: ['Reporter series tolerance',
    'Years of slack before a series looks wrong for the year of decision. Reporters publish behind the courts.'],
  us_volume_year_tolerance: ['U.S. Reports volume tolerance',
    'How far a U.S. Reports volume may sit from the year the term suggests.'],
  official_reporter_lag_years: ['Official reporter lag',
    'How long after a decision the U.S. Reports citation is assumed to exist, before an S. Ct. cite is questioned.'],
  id_max_block_gap: ['Id. reach',
    'How many paragraphs or footnotes Id. may reach back before it is called stale.'],
  block_quote_word_threshold: ['Block quotation threshold',
    'Word count at which a quotation must be set as a block.'],
  quotation_min_words_for_pincite: ['Quotation pincite threshold',
    'Shortest quotation that must carry a page number.'],
};

const DOCX_PARTS = [
  ['include_footnotes', 'Footnotes'],
  ['include_endnotes', 'Endnotes'],
  ['include_tables', 'Tables'],
  ['include_headers', 'Headers'],
  ['include_footers', 'Footers'],
  ['include_comments', 'Comments'],
];

/** The three severities: the word each wears in the narrow control, and its real name. */
const SEVERITIES = [
  ['error', 'err', 'error'],
  ['warning', 'warn', 'warning'],
  ['off', 'off', 'off'],
];

/** How many rules the manual `id` states — the number on its card. */
function statedCount(catalog, id) {
  return catalog.rules.filter((rule) => applies(rule, id)).length;
}

/**
 * "7th ed." out of "ALWD Guide to Legal Citation (7th ed.)".
 *
 * The catalog's `edition` is a full title carrying its edition, which is what the About
 * dialog wants and four times too long for the corner of a card. The trailing
 * parenthetical is the part that distinguishes one printing from another; a schema whose
 * edition is not written that way keeps the whole string rather than losing it.
 */
function editionShort(schema) {
  const edition = schema.edition ?? '';
  const open = edition.lastIndexOf('(');
  if (open === -1 || !edition.endsWith(')')) return edition;
  const inner = edition.slice(open + 1, -1);
  return inner.includes('ed.') ? inner : edition;
}

/**
 * `extras` are groups the page owns rather than the model: what a browser has allowed
 * this page to do, which is not a setting a `recite.toml` carries. They stand after the
 * forum, with the other things the page does beyond reading the manual, and survive a
 * re-render because the caller keeps the nodes.
 */
export function renderSettings(root, catalog, state, onChange, { extras = [] } = {}) {
  clear(root);

  const manualSet = renderManualPicker(catalog, state, () => change({ manualChanged: true }));
  const overridesPanel = renderOverrides(catalog, state, () => {
    /* Only the ones this panel lists as in force. An override the manual in force has no
       use for is deliberately kept — `isOverridden` says why — and clearing it here would
       throw away a setting nobody can see to have chosen. */
    for (const [id] of overrides(state, catalog)) delete state.severity[id];
    ruleGroup.resync();
    change();
    /* The panel is about to hide itself, and the button that was pressed is inside it.
       Hand focus on rather than letting it fall to the body behind the scrim. */
    if (overridesPanel.contains(document.activeElement)) root.querySelector('.rules-search')?.focus();
  });
  const ruleGroup = renderRuleList(catalog, state, () => change());
  const tomlOut = el('pre', { class: 'toml-out' });

  /* Changing the manual changes which rules exist and what they default to, so the rule
     list has to be told. Everything else still moves the overrides panel and the TOML,
     because both of them are readings of the whole state rather than of one control. */
  const change = ({ manualChanged = false } = {}) => {
    if (manualChanged) ruleGroup.resync();
    overridesPanel.refresh();
    tomlOut.textContent = tomlOrDefault(state, catalog);
    onChange();
  };

  const radios = (name, value, choices, set) =>
    el('div', { class: 'radio-set' }, choices.map(([id, label]) =>
      el('label', {}, [
        el('input', {
          type: 'radio', name, value: id, checked: value === id,
          onchange: () => { set(id); change(); },
        }),
        label,
      ])));

  root.append(
    /* The manual first, and named as what is in force rather than as a preference: it
       decides which rules exist below it, so every other group on this panel is read
       against whatever this one says. */
    el('div', { class: 'set-group' }, [
      el('h3', { text: 'Manual in force' }),
      manualSet,
      el('p', { class: 'set-help', text: MANUAL_HELP }),
    ]),

    el('div', { class: 'set-group' }, [
      el('h3', { text: 'Document type' }),
      radios('doctype', state.documentType, [
        ['practice', 'Practice'], ['academic', 'Academic'], ['court', 'Court filing'],
      ], (v) => { state.documentType = v; }),
      el('p', {
        class: 'set-help',
        text: 'A court filing may close up reporter abbreviations (F.Supp.3d); an '
            + 'academic footnote sets a full citation’s case name in ordinary type. '
            + 'The wrong setting makes the spacing and typeface rules fire on every citation.',
      }),
    ]),

    el('div', { class: 'set-group' }, [
      el('h3', {}, el('label', { for: 'forum-court', text: 'Court the document is going to' })),
      forumPicker(catalog, state, change),
      el('p', {
        class: 'set-help',
        text: 'Grades each authority as mandatory, conditional or persuasive in that court, '
            + 'and shows the line of courts behind every mandatory one in the table of '
            + 'authorities. It also turns on a warning for each persuasive authority. '
            + 'The analysis is American, so under McGill it is kept but not used.',
      }),
    ]),

    ...extras,

    /* What has been changed, before the list it was changed in. Eighty-two rows under
       ALWD is a place to lose three decisions, and the decisions are the part worth
       seeing. */
    overridesPanel,

    ruleGroup,

    el('div', { class: 'set-group' }, [
      el('h3', { text: 'Reading .docx' }),
      el('div', { class: 'set-row' }, [
        el('span', { class: 'set-label', text: 'Parts to read' }),
        el('div', { class: 'check-set' }, DOCX_PARTS.map(([key, label]) =>
          el('label', {}, [
            el('input', {
              type: 'checkbox', checked: state.docx[key],
              onchange: (e) => { state.docx[key] = e.target.checked; change(); },
            }),
            label,
          ]))),
        el('p', {
          class: 'set-help',
          text: 'Headers, footers and comments are off by default because they repeat, '
              + 'and a running header would report the same citation on every page.',
        }),
      ]),
      el('div', { class: 'set-row' }, [
        el('span', { class: 'set-label', text: 'Tracked changes' }),
        radios('tracked', state.docx.tracked_changes,
          [['accept', 'Read as accepted'], ['reject', 'Read as rejected']],
          (v) => { state.docx.tracked_changes = v; }),
      ]),
    ]),

    el('div', { class: 'set-group' }, [
      el('h3', { text: 'Thresholds' }),
      ...Object.keys(OPTION_LABELS).map((key) => {
        const [label, help] = OPTION_LABELS[key];
        const [lo, hi] = RANGES[key];
        return el('div', { class: 'set-row' }, [
          el('label', { class: 'set-label', for: `opt-${key}`, text: label }),
          el('div', { class: 'num-row' }, [
            el('input', {
              type: 'number', id: `opt-${key}`, min: lo, max: hi,
              value: state.options[key],
              onchange: (e) => {
                const n = Number.parseInt(e.target.value, 10);
                state.options[key] = Number.isFinite(n)
                  ? Math.min(hi, Math.max(lo, n))
                  : DEFAULTS.options[key];
                e.target.value = state.options[key];
                change();
              },
            }),
            el('span', { class: 'set-help', text: help }),
          ]),
        ]);
      }),
      el('div', { class: 'set-row' }, [
        el('label', {}, [
          el('input', {
            type: 'checkbox', checked: state.options.require_citation_context,
            onchange: (e) => { state.options.require_citation_context = e.target.checked; change(); },
          }),
          ' Only report unknown reporters in citation context',
        ]),
        el('p', {
          class: 'set-help',
          text: 'On, an unrecognised reporter is reported only where a case name or a '
              + 'year parenthetical makes it a citation. Off finds more, and misfires in prose.',
        }),
      ]),
    ]),

    el('div', { class: 'set-group' }, [
      el('h3', { text: 'As a config file' }),
      el('p', {
        class: 'set-help',
        text: 'Drop this in beside your briefs and the command-line linter reads the same settings.',
      }),
      tomlOut,
    ]),
  );

  overridesPanel.refresh();
  tomlOut.textContent = tomlOrDefault(state, catalog);
}

function forumPicker(catalog, state, change) {
  const courts = catalog.courts ?? [];
  return el('select', {
    id: 'forum-court',
    class: 'forum-select',
    onchange: (e) => { state.forum = e.target.value; change(); },
  }, [
    el('option', { value: '', text: 'None — do not grade authorities', selected: !state.forum }),
    ...forumGroups(courts).map(([label, list]) => el('optgroup', { label }, list.map((c) =>
      el('option', {
        value: c.abbrev,
        text: `${c.abbrev} — ${c.name}`,
        selected: c.abbrev === state.forum,
      })))),
  ]);
}

/**
 * The manuals, as cards carrying what choosing one costs: how many rules it states, and
 * which printing those numbers belong to.
 *
 * One radio group, in the linter's own order, with no node moved and nothing reordered
 * when the choice changes — the card in force widens onto a line of its own by
 * stylesheet alone (`:has(input:checked)`), so what the eye reads and what the arrow
 * keys walk stay the same sequence.
 */
function renderManualPicker(catalog, state, change) {
  const card = (manual) => el('label', { class: 'manual-card' }, [
    el('input', {
      type: 'radio', name: 'schema', value: manual.id,
      checked: state.schema === manual.id,
      onchange: () => { state.schema = manual.id; change(); },
    }),
    el('span', { class: 'manual-name', text: schemaLabel(manual.id) }),
    el('span', { class: 'manual-count' }, [
      `${statedCount(catalog, manual.id)}`,
      el('span', { class: 'manual-count-word', text: ' rules' }),
    ]),
    el('span', { class: 'manual-edition', text: editionShort(manual) }),
  ]);

  return el('div', {
    class: 'manual-set',
    role: 'radiogroup',
    'aria-label': 'Citation manual',
  }, catalog.schemas.map(card));
}

/** What choosing a manual decides — which is more than a set of rule numbers. */
const MANUAL_HELP =
  'Which manual’s rule numbers are reported, which defaults apply, and which '
  + 'rules exist at all — the manuals do not state the same ones. They disagree '
  + 'about a handful, not about most citations, though the Canadian and American '
  + 'traditions differ more than the American ones differ from each other.';

/**
 * The overrides, surfaced.
 *
 * Every rule whose severity is moved off what the manual in force gives it, with where
 * it was moved from. Overrides the manual in force has no use for are not listed — there
 * is nothing to show a reader about a rule this manual does not state — but they are
 * counted in a line at the foot, because a panel that exists to say what has been changed
 * must not answer "nothing" while it is holding five of them.
 */
function renderOverrides(catalog, state, onResetAll) {
  const count = el('span', { class: 'overrides-count' });
  const list = el('div', { class: 'overrides-list' });
  const held = el('p', { class: 'overrides-held' });
  const node = el('div', { class: 'overrides', hidden: true }, [
    el('div', { class: 'overrides-head' }, [
      count,
      el('button', {
        type: 'button', class: 'overrides-reset',
        'aria-label': 'Reset all rule overrides', text: 'reset all', onclick: onResetAll,
      }),
    ]),
    list,
    held,
  ]);

  node.refresh = () => {
    const entries = overrides(state, catalog);
    const asleep = Object.keys(state.severity).length - entries.length;

    node.hidden = entries.length === 0 && asleep === 0;
    if (node.hidden) return;

    const manual = schemaLabel(state.schema);
    if (entries.length === 0) count.textContent = `Nothing differs from the ${manual} defaults`;
    else if (entries.length === 1) count.textContent = `1 rule differs from the ${manual} defaults`;
    else count.textContent = `${entries.length} rules differ from the ${manual} defaults`;

    clear(list);
    list.append(...entries.map(([id, severity]) => el('div', { class: 'overrides-row' }, [
      el('code', { text: id }),
      el('span', {
        class: 'overrides-move',
        text: `${ruleOf(catalog, id).severity[state.schema]} → ${severity}`,
      }),
    ])));

    /* "more" only when something was listed above it to be more than. */
    const more = entries.length === 0 ? '' : 'more ';
    held.hidden = asleep === 0;
    held.textContent = asleep === 1
      ? `1 ${more}is held for a manual that reads it differently.`
      : `${asleep} ${more}are held for manuals that read them differently.`;
  };

  return node;
}

function renderRuleList(catalog, state, change) {
  const areas = new Map();
  for (const rule of catalog.rules) {
    if (!areas.has(rule.area)) areas.set(rule.area, []);
    areas.get(rule.area).push(rule);
  }

  const list = el('div', { class: 'rule-list' });
  const empty = el('p', { class: 'rules-empty', hidden: true });
  const sections = [];
  const everyRow = [];

  for (const [area, rules] of areas) {
    const tally = el('span', { class: 'rule-area-tally' });
    const changed = el('span', { class: 'rule-area-changed' });
    const section = el('details', { class: 'rule-area' },
      el('summary', { class: 'rule-area-head' }, [
        el('span', { class: 'rule-area-name', text: area }),
        tally,
        changed,
      ]));
    const body = el('div', { class: 'rule-area-body' });
    const mine = [];

    for (const rule of rules) {
      const current = effectiveSeverity(rule, state);
      const inputs = [];

      /* A radio group rather than a select: three severities is few enough to show all
         of them, and what a rule is set to is then readable without opening anything —
         which is the point of a list this long. The painted word is an abbreviation to
         fit the column; the accessible name is the severity's real name, because "err"
         is not a word and a screen reader has only the name. */
      const chips = SEVERITIES.map(([severity, painted, spoken]) => {
        const input = el('input', {
          type: 'radio', name: `sev-${rule.id}`, value: severity,
          'aria-label': spoken,
          checked: current === severity,
          onchange: () => {
            if (severity === rule.severity[state.schema]) delete state.severity[rule.id];
            else state.severity[rule.id] = severity;
            mark();
            change();
          },
        });
        inputs.push(input);
        return el('label', { class: `is-${severity}` }, [input, painted]);
      });

      const row = el('div', {
        class: `rule-row${isOverridden(rule, state) ? ' is-changed' : ''}`,
      }, [
        el('div', { class: 'rule-row-main' }, [
          el('code', { class: 'rule-row-id', text: rule.id }),
          el('span', { class: 'rule-row-title', text: rule.title }),
        ]),
        el('div', {
          class: 'sev-set', role: 'radiogroup',
          'aria-label': `Severity for ${rule.id}: ${rule.title}`,
        }, chips),
      ]);

      const mark = () => {
        row.classList.toggle('is-changed', isOverridden(rule, state));
        refreshTallies();
      };

      const record = { row, inputs, rule, haystack: `${rule.id} ${rule.title} ${rule.topic}`.toLowerCase() };
      mine.push(record);
      everyRow.push(record);
      body.append(row);
    }

    section.append(body);
    list.append(section);
    sections.push({ section, tally, changed, rows: mine });
  }

  let query = '';
  const search = el('input', {
    type: 'search', class: 'rules-search', placeholder: 'Search rules…', spellcheck: 'false',
    oninput: (e) => { query = e.target.value.trim().toLowerCase(); refresh({ searched: true }); },
  });

  const stated = el('span', { class: 'rules-stated' });

  /* A topic's number is the rules it states, and the count beside it is how many of those
     have been moved — both of the manual in force, not of the search. A tally that
     counted hits would change its meaning under a query and quietly contradict the
     overrides panel a few pixels above it. What the search decides is only whether the
     topic is shown at all. */
  const refreshTallies = () => {
    let showing = 0;
    for (const { section, tally, changed, rows } of sections) {
      let here = 0;
      let moved = 0;
      let visible = 0;
      for (const { rule, row } of rows) {
        if (!applies(rule, state.schema)) continue;
        here += 1;
        if (isOverridden(rule, state)) moved += 1;
        if (!row.hidden) visible += 1;
      }
      tally.textContent = `${here}`;
      changed.textContent = moved ? `· ${moved} changed` : '';
      changed.hidden = moved === 0;
      section.hidden = visible === 0;
      showing += visible;
    }
    /* With nothing showing, the bordered list is two hairlines around an empty box.
       Say so instead. */
    list.hidden = showing === 0;
    empty.hidden = showing !== 0;
    if (showing === 0) {
      empty.textContent = query === ''
        ? `The ${schemaLabel(state.schema)} states none of these rules.`
        : `No rule matches “${query}”.`;
    }
  };

  /* Two reasons a row is not shown, and they are not the same reason. The search hides a
     rule that is still there; a manual that does not state a rule leaves nothing to set,
     so the count in the heading is the manual's rule count and not the catalog's. */
  const refresh = ({ searched = false } = {}) => {
    let count = 0;
    for (const { row, rule, haystack } of everyRow) {
      const exists = applies(rule, state.schema);
      if (exists) count += 1;
      row.hidden = !exists || (query !== '' && !haystack.includes(query));
    }
    refreshTallies();
    /* Only the search box owns whether a topic is open. A hit inside a closed topic is a
       hit nobody can see, so a search opens what it found and clearing the box closes
       them again — but a manual switch or a reset must leave the reader where they were
       rather than folding away the topic they are working in. */
    if (searched) {
      for (const { section } of sections) section.open = query !== '' && !section.hidden;
    }
    stated.textContent = `${count} stated by ${schemaLabel(state.schema)}`;
  };

  const group = el('div', { class: 'set-group' }, [
    el('div', { class: 'set-head' }, [el('h3', { text: 'Rules' }), stated]),
    search,
    list,
    empty,
  ]);

  /**
   * Every control back in step with `state`, without rebuilding the list.
   *
   * Switching manual moves the defaults under rules with no explicit override, changes
   * which rules there are to move, and can make a held override stop being a difference.
   */
  group.resync = () => {
    for (const { inputs, rule, row } of everyRow) {
      const severity = effectiveSeverity(rule, state);
      for (const input of inputs) input.checked = input.value === severity;
      row.classList.toggle('is-changed', isOverridden(rule, state));
    }
    refresh();
  };

  refresh();
  return group;
}
