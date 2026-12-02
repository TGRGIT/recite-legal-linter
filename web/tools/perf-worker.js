/**
 * The browser benchmark, in the place it measures: a module Worker in a real browser,
 * which is where the shipped page runs the linter (`public/assets/lint-worker.js`).
 *
 * `crates/recite-core/tests/performance.rs` guards the same shapes on the host, and the
 * host is the one place its numbers cannot be the page's: a different compiler backend,
 * a different allocator, no SIMD, and a JSON report serialised in Rust and parsed again
 * in JavaScript on every call. This file mirrors that suite — the same synthetic
 * documents, the same ratios — inside Chromium, so that a regression the visitor would
 * feel is measured where the visitor is.
 *
 * It is served by `perf.mjs` at `/__perf/worker.js` for the duration of a run, and is not
 * part of the site. It receives one message — the corpus templates, the sample brief's
 * bytes and the module's URL — and posts one `{ row }` per measurement, then `{ done }`.
 */

const YEAR = 2026;
const enc = new TextEncoder();

/** A row of the report. `kind` decides how `perf.mjs` prints and budgets it. */
function post(row) {
  self.postMessage({ row });
}

/**
 * Run `f` once to warm up, then `runs` times, and keep the fastest. The minimum is the
 * least noisy statistic on a machine that may be doing something else — the same choice
 * `best_of` makes in the host suite.
 */
function bestOf(runs, f) {
  f();
  let best = Infinity;
  let out;
  for (let i = 0; i < runs; i += 1) {
    const t = performance.now();
    out = f();
    best = Math.min(best, performance.now() - t);
  }
  return { ms: best, out };
}

const mibPerSec = (bytes, ms) => bytes / (ms / 1000) / (1024 * 1024);

/** `recite_testkit::synthetic_document`, from the same templates, read out of its source. */
function synthetic(templates, paragraphs) {
  const out = [];
  for (let i = 0; i < paragraphs; i += 1) out.push(templates[i % templates.length], '\n\n');
  return out.join('');
}

/** `prose` in tests/performance.rs: paragraphs that cite nothing. */
function prose(paragraphs) {
  return (
    'The parties dispute whether the agreement required notice before the termination ' +
    'took effect, and the record does not resolve the question.\n\n'
  ).repeat(paragraphs);
}

async function run({ templates, sampleDocx, wasmUrl, glueUrl }) {
  // ── the module itself: what it costs to arrive ────────────────────────────
  //
  // Three numbers the page's own `init()` folds into one. Fetched here as bytes rather
  // than streamed, so that compiling is separated from downloading; the local server
  // serves the file uncompressed, so `fetch` is a floor and not the visitor's transfer.
  let t = performance.now();
  const response = await fetch(wasmUrl);
  const wasmBytes = new Uint8Array(await response.arrayBuffer());
  post({ id: 'module.fetch', label: 'module: fetch from the local server', kind: 'ms', value: performance.now() - t, note: `${wasmBytes.length} bytes` });

  t = performance.now();
  const compiled = await WebAssembly.compile(wasmBytes);
  post({ id: 'module.compile', label: 'module: compile', kind: 'ms', value: performance.now() - t });

  const glue = await import(glueUrl);
  t = performance.now();
  const exports = await glue.default({ module_or_path: compiled });
  post({ id: 'module.instantiate', label: 'module: instantiate', kind: 'ms', value: performance.now() - t });

  const { lint, catalog, build_info, lookup_plan } = glue;

  // ── boot: what the page asks for once ────────────────────────────────────
  t = performance.now();
  const cat = JSON.parse(catalog());
  const build = JSON.parse(build_info());
  post({ id: 'boot', label: 'boot: catalog and build stamp', kind: 'ms', value: performance.now() - t, note: `${cat.rules.length} rules, ${build.recite}` });

  // ── fixed costs ──────────────────────────────────────────────────────────
  //
  // The first lint pays for parsing the embedded tables and compiling the reporter
  // alternation — `cold_construction_is_bounded` on the host. The page hides it behind
  // the `warm` message while the visitor is choosing a file, which is why it is worth
  // knowing how long that has to take.
  const empty = new Uint8Array();
  t = performance.now();
  lint(empty, 'warm.txt', '', YEAR, '[]');
  post({ id: 'cold', label: 'first lint: tables and patterns, cold', kind: 'ms', value: performance.now() - t });

  // A settings change hands over a different TOML and the linter is rebuilt from the
  // cached tables and patterns — `building_a_linter_is_free_after_the_first`. Two
  // configurations, alternated, so that no call hits the one-entry cache; twenty to a
  // sample, because one rebuild is below the clock's resolution in a Worker, and the
  // figure is the mean of the fastest sample.
  const changed = '[severity]\n"reporter-ordinal-form" = "warning"';
  const REBUILDS = 20;
  const warm = bestOf(5, () => {
    for (let i = 0; i < REBUILDS; i += 1) lint(empty, 'warm.txt', i % 2 ? changed : '', YEAR, '[]');
  });
  post({ id: 'warm', label: 'settings change: rebuild, warm', kind: 'ms', value: warm.ms / REBUILDS, note: `mean of ${REBUILDS}` });
  lint(empty, 'warm.txt', '', YEAR, '[]'); // leave the default configuration compiled

  // ── the interactive case ─────────────────────────────────────────────────
  const brief = enc.encode(synthetic(templates, 400)); // ~37 KB, a long brief
  const briefRun = bestOf(5, () => JSON.parse(lint(brief, 'brief.txt', '', YEAR, '[]')));
  post({
    id: 'brief', label: 'brief-sized document, 400 paragraphs', kind: 'ms', value: briefRun.ms,
    note: `${brief.length} bytes, ${briefRun.out.stats.citations} citations, ${briefRun.out.diagnostics.length} findings`,
  });

  const docx = new Uint8Array(sampleDocx);
  const sample = bestOf(5, () => JSON.parse(lint(docx, 'sample-brief.docx', '', YEAR, '[]')));
  post({
    id: 'sample', label: 'the sample brief (.docx)', kind: 'ms', value: sample.ms,
    note: `${sample.out.blocks.length} blocks, ${sample.out.stats.citations} citations, ${sample.out.diagnostics.length} findings`,
  });

  // ── throughput ───────────────────────────────────────────────────────────
  const proseText = prose(20_000);
  const proseBytes = enc.encode(proseText);
  const proseRun = bestOf(3, () => lint(proseBytes, 'prose.txt', '', YEAR, '[]'));
  post({ id: 'prose', label: 'prose without citations, 20,000 paragraphs', kind: 'rate', value: mibPerSec(proseBytes.length, proseRun.ms), note: `${proseBytes.length} bytes in ${proseRun.ms.toFixed(0)} ms` });

  const dense = enc.encode(synthetic(templates, 10_000));
  const denseRun = bestOf(3, () => lint(dense, 'dense.txt', '', YEAR, '[]'));
  const denseReport = JSON.parse(denseRun.out);
  post({
    id: 'dense', label: 'citation-dense text, 10,000 paragraphs', kind: 'rate', value: mibPerSec(dense.length, denseRun.ms),
    note: `${dense.length} bytes, ${denseReport.stats.citations} citations, ${denseReport.diagnostics.length} findings in ${denseRun.ms.toFixed(0)} ms`,
  });

  // ── the boundary ─────────────────────────────────────────────────────────
  //
  // What the browser pays that the host does not: the report is written as JSON in Rust,
  // handed across as a string, and parsed again in JavaScript. Measured on the dense
  // document, where the report is largest relative to the text.
  const parse = bestOf(3, () => JSON.parse(denseRun.out));
  post({ id: 'json', label: 'the report as JSON: parse in JavaScript', kind: 'ms', value: parse.ms, note: `${denseRun.out.length} characters for ${dense.length} bytes of text` });

  // ── scaling ──────────────────────────────────────────────────────────────
  //
  // Ratios, which hold on any machine because both halves slow down together. The
  // second is the regression test for a real quadratic bug: every citation re-scanned
  // its paragraph from the start to find the clause boundary.
  const small = enc.encode(synthetic(templates, 1_000));
  const large = enc.encode(synthetic(templates, 8_000));
  const ds = bestOf(5, () => lint(small, 's.txt', '', YEAR, '[]')).ms;
  const dl = bestOf(5, () => lint(large, 'l.txt', '', YEAR, '[]')).ms;
  post({ id: 'scale.length', label: '8x the paragraphs', kind: 'ratio', value: dl / ds, note: `${ds.toFixed(1)} ms → ${dl.toFixed(1)} ms` });

  const one = enc.encode(synthetic(templates, 500).replaceAll('\n\n', ' '));
  const eight = enc.encode(synthetic(templates, 4_000).replaceAll('\n\n', ' '));
  const d1 = bestOf(5, () => lint(one, 'one.txt', '', YEAR, '[]')).ms;
  const d8 = bestOf(5, () => lint(eight, 'eight.txt', '', YEAR, '[]')).ms;
  post({ id: 'scale.paragraph', label: '8x the citations in one paragraph', kind: 'ratio', value: d8 / d1, note: `${d1.toFixed(1)} ms → ${d8.toFixed(1)} ms` });

  const split = enc.encode(synthetic(templates, 2_000));
  const joined = enc.encode(synthetic(templates, 2_000).replaceAll('\n\n', ' '));
  const a = bestOf(5, () => lint(split, 'split.txt', '', YEAR, '[]')).ms;
  const b = bestOf(5, () => lint(joined, 'joined.txt', '', YEAR, '[]')).ms;
  post({ id: 'scale.structure', label: 'the same text as one paragraph', kind: 'ratio', value: b / a, note: `${a.toFixed(1)} ms split, ${b.toFixed(1)} ms joined` });

  // Every line carries a finding, and every finding maps its offset back to a line.
  const line = 'Roe v. Wade, 410 U.S. 113, 98 (1973).\n';
  const wrappedSmall = enc.encode(line.repeat(5_000));
  const wrappedLarge = enc.encode(line.repeat(40_000));
  const ws = bestOf(3, () => lint(wrappedSmall, 'w.txt', '', YEAR, '[]')).ms;
  const wl = bestOf(3, () => lint(wrappedLarge, 'w.txt', '', YEAR, '[]'));
  const wrappedReport = JSON.parse(wl.out);
  post({
    id: 'scale.findings', label: '8x the wrapped lines, a finding on each', kind: 'ratio', value: wl.ms / ws,
    note: `${wrappedReport.diagnostics.length} findings; ${ws.toFixed(1)} ms → ${wl.ms.toFixed(1)} ms`,
  });

  // ── adversarial input ────────────────────────────────────────────────────
  const cases = [
    ['open parens', '('.repeat(200_000)],
    ['section symbols', '§'.repeat(200_000)],
    ['volume-like', '410 U.S. '.repeat(20_000)],
    ['id repeated', 'Id. '.repeat(50_000)],
    ['supra with distinct unseen names', Array.from({ length: 6_000 }, (_, i) => `Name${i}zz, supra, at 1. `).join('')],
    ['mixed noise', '(,.;§"*-'.repeat(25_000)],
  ];
  for (const [name, text] of cases) {
    const bytes = enc.encode(text);
    const d = bestOf(1, () => lint(bytes, 'bad.txt', '', YEAR, '[]')).ms;
    post({ id: `pathological.${name.replaceAll(' ', '-')}`, label: `pathological: ${name}`, kind: 'ms', value: d, note: `${bytes.length} bytes` });
  }

  // ── a very wide document ─────────────────────────────────────────────────
  const wide = enc.encode('Roe v. Wade, 410 U.S. 113, 164 (1973).\n\n'.repeat(200_000));
  const wideRun = bestOf(1, () => lint(wide, 'wide.txt', '', YEAR, '[]'));
  post({ id: 'wide', label: '200,000 short paragraphs', kind: 'ms', value: wideRun.ms, note: `${wide.length} bytes, ${JSON.parse(wideRun.out).stats.citations} citations` });

  // ── the lookup half that runs in the page ────────────────────────────────
  const keys = JSON.stringify(Array.from({ length: 300 }, (_, i) => ({ volume: 100 + i, reporter: 'F.3d', page: 1 + i })));
  const plan = bestOf(5, () => JSON.parse(lookup_plan(keys)));
  post({ id: 'lookup.plan', label: 'lookup plan for 300 citations', kind: 'ms', value: plan.ms, note: `${plan.out.requests.length} requests` });

  // ── memory ───────────────────────────────────────────────────────────────
  //
  // Linear memory only grows, so this is the high-water mark of everything above: what
  // the tab holds after the largest document this run has seen.
  const memory = exports?.memory?.buffer?.byteLength;
  if (typeof memory === 'number') {
    post({ id: 'memory', label: 'linear memory, high-water mark', kind: 'bytes', value: memory });
  }
}

self.onmessage = async ({ data }) => {
  try {
    await run(data);
    self.postMessage({ done: true });
  } catch (err) {
    self.postMessage({ error: String(err?.stack ?? err) });
  }
};
