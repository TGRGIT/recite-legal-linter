/**
 * The settings model.
 *
 * The single source of truth is a `recite.toml` fragment: the panel edits a plain object,
 * `toToml` renders it, and that string is what the linter is handed. Only values that
 * differ from recite's own defaults are written, so what you can copy into a repository
 * is the shortest configuration that produces what you are looking at — and so a
 * round-trip through the panel never invents settings nobody chose.
 *
 * Plain state and no DOM. The panel that edits it is `settings-panel.js`.
 */

export const DEFAULTS = Object.freeze({
  schema: 'alwd',
  documentType: 'practice',
  docx: Object.freeze({
    include_footnotes: true,
    include_endnotes: true,
    include_tables: true,
    include_headers: false,
    include_footers: false,
    include_comments: false,
    tracked_changes: 'accept',
  }),
  options: Object.freeze({
    series_year_tolerance: 1,
    us_volume_year_tolerance: 6,
    official_reporter_lag_years: 3,
    id_max_block_gap: 5,
    block_quote_word_threshold: 50,
    quotation_min_words_for_pincite: 5,
    require_citation_context: true,
  }),
});

/**
 * Short names for the manuals, for places a full title will not fit.
 *
 * The catalog sends the manual's real title — "Canadian Guide to Uniform Legal Citation
 * (9th ed.)" — which is right in the About dialog and far too long on a chip or in front
 * of a rule number. A schema with no entry here falls back to its own id, so a fifth
 * manual appears in the picker the day recite gains it rather than the day this list is
 * updated.
 */
const SCHEMA_LABELS = Object.freeze({
  alwd: 'ALWD',
  bluebook: 'Bluebook',
  indigo: 'Indigo',
  mcgill: 'McGill',
});

export function schemaLabel(id) {
  return SCHEMA_LABELS[id] ?? id;
}

export function freshState() {
  return {
    schema: DEFAULTS.schema,
    documentType: DEFAULTS.documentType,
    docx: { ...DEFAULTS.docx },
    options: { ...DEFAULTS.options },
    severity: {},
    // The court the document is going to, as the court table abbreviates it; empty for
    // none. Naming one grades every authority mandatory or persuasive against it.
    forum: '',
  };
}

/**
 * Does the manual in force grade authorities against a forum at all?
 *
 * The analysis is American, and McGill does not state it. There the setting is held but
 * not written — the same treatment an override gets under a manual that has no use for
 * it — so that going back to an American manual brings it back.
 */
export function forumApplies(catalog, schema) {
  return applies(catalog ? ruleOf(catalog, 'authority-persuasive') : undefined, schema);
}

export function isDefault(state, catalog) {
  return toToml(state, catalog) === '';
}

/** Render `state` as the shortest TOML that produces it. */
export function toToml(state, catalog) {
  const out = [];

  const general = [];
  if (state.schema !== DEFAULTS.schema) general.push(`schema = "${state.schema}"`);
  if (state.documentType !== DEFAULTS.documentType) {
    general.push(`document_type = "${state.documentType}"`);
  }
  if (general.length) out.push('[general]', ...general, '');

  if (state.forum && forumApplies(catalog, state.schema)) {
    out.push('[authority]', `court = ${JSON.stringify(state.forum)}`, '');
  }

  const docx = Object.entries(state.docx)
    .filter(([key, value]) => DEFAULTS.docx[key] !== value)
    .map(([key, value]) => `${key} = ${typeof value === 'string' ? `"${value}"` : value}`);
  if (docx.length) out.push('[docx]', ...docx, '');

  const options = Object.entries(state.options)
    .filter(([key, value]) => DEFAULTS.options[key] !== value)
    .map(([key, value]) => `${key} = ${value}`);
  if (options.length) out.push('[options]', ...options, '');

  // An override this manual has no use for is held here but not written: recite rejects
  // a line enabling a rule the manual does not state, as a configuration error rather
  // than a line to ignore, and a line setting a rule to the severity the manual already
  // gives it is a line that does nothing. The panel keeps both so that going back to the
  // manual they were chosen under restores them. `overrides` is the one reading of which
  // are real, shared with the panel, so the count on screen cannot disagree with what is
  // written.
  const severity = overrides(state, catalog);
  if (severity.length) {
    out.push('[severity]', ...severity.map(([id, sev]) => `"${id}" = "${sev}"`), '');
  }

  return out.join('\n').trimEnd();
}

/** The TOML, or the one line that says there is none — for a `<pre>` or a file. */
export function tomlOrDefault(state, catalog) {
  return toToml(state, catalog) || '# every setting is at its default';
}

/**
 * The severity overrides that are real under the manual in force, as sorted
 * `[id, severity]` pairs. `isOverridden` says what real means.
 */
export function overrides(state, catalog) {
  return Object.entries(state.severity)
    .filter(([id]) => isOverridden(ruleOf(catalog, id), state))
    .sort(([a], [b]) => a.localeCompare(b));
}

/**
 * Does `schema`'s manual state this rule at all?
 *
 * Not every manual states every rule, and a rule outside a manual's list does not exist
 * under it: it cannot fire, and recite refuses a configuration that tries to switch it
 * on. `Id.` is not a Canadian citation form and `ibid` is not an American one.
 */
export function applies(rule, schema) {
  return rule !== undefined && rule.severity[schema] !== undefined;
}

/** Severity a rule has under `state`: the override, or what the manual in force gives it. */
export function effectiveSeverity(rule, state) {
  return state.severity[rule.id] ?? rule.severity[state.schema];
}

/**
 * Is this rule's severity actually moved off what the manual in force gives it?
 *
 * Two things can make a held override not an override. The manual may not state the rule
 * at all, and then there is nothing to move. Or the manual may already give the rule the
 * very severity that was chosen under a different one — ALWD has `usc-date-parenthetical`
 * off and the Bluebook has it at warning, so setting it to warning under ALWD and then
 * switching says nothing the Bluebook was not already saying.
 *
 * Both are held rather than deleted, for the reason `toToml` gives: they become real
 * again under the manual that states them differently. But neither is a difference
 * *here*, and a panel or a configuration file that counts them is claiming a change
 * nobody made.
 */
export function isOverridden(rule, state) {
  // `applies` is first because it is the one that tolerates an id the catalog has never
  // heard of; reading `rule.id` before it would throw on exactly that.
  if (!applies(rule, state.schema)) return false;
  const chosen = state.severity[rule.id];
  return chosen !== undefined && chosen !== rule.severity[state.schema];
}

/**
 * Rules by id. The catalog travels as an array and this is asked a few times per lint;
 * the index hangs off the catalog itself, so it cannot outlive the one it was built for.
 */
const indices = new WeakMap();
export function ruleOf(catalog, id) {
  let index = indices.get(catalog);
  if (!index) {
    index = new Map(catalog.rules.map((r) => [r.id, r]));
    indices.set(catalog, index);
  }
  return index.get(id);
}

// ── the forum ─────────────────────────────────────────────────────────────

/** How the court table's classes are headed in the forum picker, in the order shown. */
const FEDERAL_GROUPS = [
  ['scotus', 'Supreme Court'],
  ['circuit', 'Federal courts of appeals'],
  ['district', 'Federal district courts'],
  ['bankruptcy', 'Bankruptcy courts'],
  ['specialized', 'Specialised federal courts'],
];

/** State and territory names by the court table's code, for the picker's headings. */
const PLACES = {
  al: 'Alabama', ak: 'Alaska', az: 'Arizona', ar: 'Arkansas', ca: 'California',
  co: 'Colorado', ct: 'Connecticut', de: 'Delaware', dc: 'District of Columbia',
  fl: 'Florida', ga: 'Georgia', hi: 'Hawaii', id: 'Idaho', il: 'Illinois', in: 'Indiana',
  ia: 'Iowa', ks: 'Kansas', ky: 'Kentucky', la: 'Louisiana', me: 'Maine', md: 'Maryland',
  ma: 'Massachusetts', mi: 'Michigan', mn: 'Minnesota', ms: 'Mississippi', mo: 'Missouri',
  mt: 'Montana', ne: 'Nebraska', nv: 'Nevada', nh: 'New Hampshire', nj: 'New Jersey',
  nm: 'New Mexico', ny: 'New York', nc: 'North Carolina', nd: 'North Dakota', oh: 'Ohio',
  ok: 'Oklahoma', or: 'Oregon', pa: 'Pennsylvania', ri: 'Rhode Island',
  sc: 'South Carolina', sd: 'South Dakota', tn: 'Tennessee', tx: 'Texas', ut: 'Utah',
  vt: 'Vermont', va: 'Virginia', wa: 'Washington', wv: 'West Virginia', wi: 'Wisconsin',
  wy: 'Wyoming', pr: 'Puerto Rico', gu: 'Guam', vi: 'the Virgin Islands',
  mp: 'the Northern Mariana Islands', as: 'American Samoa',
};

/**
 * The courts `[authority] court` accepts, grouped for a `<select>`: the federal courts
 * by kind, then each state's courts under the state's name. Only the courts the linter
 * sent, because a court it would refuse is a configuration error and the next lint
 * would fail.
 */
export function forumGroups(courts) {
  const groups = FEDERAL_GROUPS
    .map(([cls, label]) => [label, courts.filter((c) => c.class === cls)]);
  const federal = new Set(FEDERAL_GROUPS.map(([cls]) => cls));
  const byPlace = new Map();
  for (const c of courts.filter((c) => !federal.has(c.class))) {
    const label = `State courts — ${PLACES[c.place] ?? (c.place ?? 'other').toUpperCase()}`;
    if (!byPlace.has(label)) byPlace.set(label, []);
    byPlace.get(label).push(c);
  }
  const states = [...byPlace.entries()].sort(([a], [b]) => a.localeCompare(b));
  return [...groups, ...states].filter(([, list]) => list.length > 0);
}
