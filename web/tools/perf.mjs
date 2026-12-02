/**
 * Measure the linter where it ships: inside a browser.
 *
 *   ./tools/wasm-perf.sh              # or `make perf`, which builds the modules first
 *   ./tools/wasm-perf.sh --json out.json
 *
 * Everything else that measures recite measures it on the host — `cargo bench`, and
 * `crates/recite-core/tests/performance.rs` — and the host is the one place the page's
 * numbers cannot come from. The same Rust compiled for wasm32 runs behind a different
 * backend and allocator, without SIMD, and hands every report across the boundary as a
 * JSON string that JavaScript parses again. A module that got twice as slow in the tab
 * would pass every check in the repository. This is the check that would notice.
 *
 * Two things are measured, both in headless Chromium through Playwright:
 *
 * 1. The module, directly, from a Worker (`perf-worker.js`): fetch, compile and
 *    instantiate; the cold first lint and the warm rebuild on a settings change; the
 *    interactive case; throughput; the scaling ratios the host suite guards; adversarial
 *    input; and the JSON boundary, which is the browser's own cost.
 * 2. The page, as a visitor uses it: load `index.html`, wait for the linter to be ready,
 *    press "Lint a sample brief", and read the figure the tallies show.
 *
 * The site is served from `web/public` by a small static server here — no wrangler, no
 * network — with `perf-worker.js` mounted at `/__perf/worker.js` for the run only.
 *
 * Budgets follow tests/performance.rs: far above what is measured, so that a loaded
 * machine does not fail them, and `RECITE_TIMING_SLACK` widens every absolute one. They
 * are set to catch the order-of-magnitude regression, not to bless a number.
 */

import { createServer } from 'node:http';
import { readFileSync, writeFileSync, existsSync, readdirSync } from 'node:fs';
import { createRequire } from 'node:module';
import { dirname, extname, join, normalize, resolve, sep } from 'node:path';
import { fileURLToPath } from 'node:url';

const HERE = dirname(fileURLToPath(import.meta.url));
const ROOT = resolve(HERE, '..', '..');
const PUBLIC = join(ROOT, 'web', 'public');
const TESTKIT = join(ROOT, 'crates', 'recite-testkit', 'src', 'lib.rs');

// ---------------------------------------------------------------------------
// Budgets
// ---------------------------------------------------------------------------

/**
 * How much slower than the machine these were calibrated on the one running them may
 * be. Multiplies every absolute budget in milliseconds and divides every throughput
 * floor; a ratio is already a ratio. The repository's CI sets the same variable for the
 * host suite.
 */
const SLACK = Math.max(1, Number(process.env.RECITE_TIMING_SLACK) || 1);

/**
 * One entry per row id. `ms` is a ceiling in milliseconds, `rate` a floor in MiB/s,
 * `ratio` a ceiling with no slack. A row with no entry is reported and not judged.
 *
 * Calibrated in headless Chromium on a shared cloud runner (a slow machine, so these
 * already carry some slack of their own), at roughly ten times what was measured — the
 * same margin the host suite keeps. Where the host suite has the same shape its number
 * is noted, so that the wasm-to-native gap is visible when either moves.
 */
const BUDGETS = {
  'module.compile': { ms: 500 },               // measured 7–45 ms; ~1 MB of code
  cold: { ms: 2500 },                          // measured ~250 ms; host budget 120 + 150
  warm: { ms: 5 },                             // measured 0.05 ms; host budget 2
  brief: { ms: 300 },                          // measured ~25 ms; host budget 60
  sample: { ms: 100 },                         // measured ~2 ms; DEPLOY.md says "about 20 ms"
  prose: { rate: 2.0 },                        // measured ~22 MiB/s; host floor 20
  dense: { rate: 0.2 },                        // measured ~2 MiB/s; host floor 2
  'scale.length': { ratio: 20 },               // measured ~8x; host 20
  'scale.paragraph': { ratio: 25 },            // measured ~14x; host 25
  'scale.structure': { ratio: 8 },             // measured ~1.5x; host 8
  'scale.findings': { ratio: 20 },             // measured ~8x, was 45x; host 20
  wide: { ms: 60_000 },                        // measured ~11 s; host budget 8 s
  'page.sample.cold': { ms: 2500 },            // measured ~200 ms: the first press, behind the warm-up
  'page.sample.warm': { ms: 750 },             // measured ~70 ms: every later document
};
for (const id of ['open-parens', 'section-symbols', 'volume-like', 'id-repeated', 'supra-with-distinct-unseen-names', 'mixed-noise']) {
  BUDGETS[`pathological.${id}`] = { ms: 6000 }; // measured 13–650 ms; host budget 800
}

// ---------------------------------------------------------------------------
// The corpus
// ---------------------------------------------------------------------------

/**
 * The templates behind `recite_testkit::synthetic_document`, read out of the Rust
 * source so the browser lints the same text the host suite does. A copy here would
 * drift; a parse fails loudly when the source changes shape.
 */
function templates() {
  const src = readFileSync(TESTKIT, 'utf8');
  const start = src.indexOf('pub fn synthetic_document');
  if (start < 0) throw new Error(`no synthetic_document in ${TESTKIT}`);
  const body = src.slice(start, src.indexOf('];', start));
  const found = [...body.matchAll(/"((?:[^"\\]|\\.)*)"/g)].map(([, s]) =>
    s.replace(/\\u\{([0-9a-fA-F]+)\}/g, (_, hex) => String.fromCodePoint(parseInt(hex, 16)))
      .replace(/\\(["\\])/g, '$1'));
  if (found.length < 4) throw new Error(`only ${found.length} templates read from synthetic_document`);
  return found;
}

// ---------------------------------------------------------------------------
// A static server for web/public
// ---------------------------------------------------------------------------

const TYPES = {
  '.html': 'text/html; charset=utf-8',
  '.js': 'text/javascript; charset=utf-8',
  '.mjs': 'text/javascript; charset=utf-8',
  '.css': 'text/css; charset=utf-8',
  '.wasm': 'application/wasm',
  '.svg': 'image/svg+xml',
  '.json': 'application/json',
  '.docx': 'application/vnd.openxmlformats-officedocument.wordprocessingml.document',
  '.pdf': 'application/pdf',
  '.txt': 'text/plain; charset=utf-8',
};

function serve() {
  const server = createServer((req, res) => {
    const url = new URL(req.url, 'http://localhost');
    let file;
    if (url.pathname === '/__perf/') {
      // An empty page on the site's origin for the module measurement, so that the
      // linter is not timed while the real page boots its own Worker beside it.
      res.writeHead(200, { 'content-type': 'text/html; charset=utf-8', 'cache-control': 'no-store' });
      res.end('<!doctype html><title>recite perf</title>');
      return;
    }
    if (url.pathname === '/__perf/worker.js') {
      file = join(HERE, 'perf-worker.js');
    } else {
      const path = normalize(decodeURIComponent(url.pathname)).replace(/^(\.\.[/\\])+/, '');
      file = join(PUBLIC, path === '/' || path === sep ? 'index.html' : path);
      if (!file.startsWith(PUBLIC + sep)) file = null;
    }
    let body;
    try {
      body = file && readFileSync(file);
    } catch {
      body = null;
    }
    if (!body) {
      res.writeHead(404, { 'content-type': 'text/plain' });
      res.end('not found');
      return;
    }
    res.writeHead(200, {
      'content-type': TYPES[extname(file)] ?? 'application/octet-stream',
      'content-length': body.length,
      'cache-control': 'no-store',
    });
    res.end(body);
  });
  return new Promise((ok) => {
    server.listen(0, '127.0.0.1', () => ok({ server, origin: `http://127.0.0.1:${server.address().port}` }));
  });
}

// ---------------------------------------------------------------------------
// Printing and judging
// ---------------------------------------------------------------------------

const fmt = {
  ms: (v) => (v < 1 ? `${v.toFixed(2)} ms` : v < 100 ? `${v.toFixed(1)} ms` : `${Math.round(v)} ms`),
  rate: (v) => `${v.toFixed(1)} MiB/s`,
  ratio: (v) => `${v.toFixed(2)}x`,
  bytes: (v) => `${(v / (1024 * 1024)).toFixed(1)} MiB`,
};

/** The budget as printed, and whether `row` is within it. */
function judge(row) {
  const b = BUDGETS[row.id];
  if (!b) return { shown: '', ok: true };
  if (b.ms !== undefined) {
    const limit = b.ms * SLACK;
    return { shown: `< ${fmt.ms(limit)}`, ok: row.value < limit };
  }
  if (b.rate !== undefined) {
    const floor = b.rate / SLACK;
    return { shown: `> ${fmt.rate(floor)}`, ok: row.value > floor };
  }
  return { shown: `< ${fmt.ratio(b.ratio)}`, ok: row.value < b.ratio };
}

const failures = [];
const rows = [];

function report(row) {
  rows.push(row);
  const { shown, ok } = judge(row);
  if (!ok) failures.push(`${row.label}: ${fmt[row.kind](row.value)}, budget ${shown}`);
  const value = fmt[row.kind](row.value);
  console.log(`${row.label.padEnd(46)} ${value.padStart(12)} ${shown.padStart(14)}${ok ? '' : '  OVER'}${row.note ? `   ${row.note}` : ''}`);
}

// ---------------------------------------------------------------------------
// The run
// ---------------------------------------------------------------------------

function findPlaywright() {
  const require = createRequire(import.meta.url);
  try {
    return require('playwright');
  } catch {
    throw new Error(
      'playwright is not installed. `npm install -g playwright && npx playwright install chromium`, ' +
      'or add it to web/ as a devDependency; tools/wasm-perf.sh looks in both places.',
    );
  }
}

/** The one hashed module the build left in web/public/pkg. */
function moduleFile() {
  const dir = join(PUBLIC, 'pkg');
  const found = existsSync(dir) ? readdirSync(dir).filter((f) => /^recite_bg\.[0-9a-f]+\.wasm$/.test(f)) : [];
  if (found.length !== 1) {
    throw new Error(`${dir} should hold exactly one recite_bg.<hash>.wasm (found ${found.length}); run ./web/build.sh`);
  }
  return found[0];
}

async function measureModule(browser, origin) {
  const page = await browser.newPage();
  const errors = [];
  page.on('pageerror', (e) => errors.push(String(e)));
  page.on('console', (m) => { if (m.type() === 'error') errors.push(m.text()); });
  await page.goto(`${origin}/__perf/`, { waitUntil: 'domcontentloaded' });

  // The page collects the Worker's rows and hands each back as it arrives, so that a
  // long measurement prints before the next one starts.
  await page.exposeFunction('perfRow', (row) => report(row));
  const sampleDocx = [...readFileSync(join(PUBLIC, 'samples', 'sample-brief.docx'))];
  const outcome = await page.evaluate(
    ({ templates, sampleDocx, wasmUrl, glueUrl }) => new Promise((done) => {
      const worker = new Worker('/__perf/worker.js', { type: 'module' });
      worker.onmessage = async ({ data }) => {
        if (data.row) await window.perfRow(data.row);
        else done(data);
      };
      worker.onerror = (e) => done({ error: e.message ?? 'the worker crashed' });
      worker.postMessage({ templates, sampleDocx: new Uint8Array(sampleDocx).buffer, wasmUrl, glueUrl });
    }),
    { templates: templates(), sampleDocx, wasmUrl: `/pkg/${moduleFile()}`, glueUrl: '/pkg/recite.js' },
  );
  await page.close();
  if (outcome.error) throw new Error(`the benchmark worker failed: ${outcome.error}`);
  if (errors.length) throw new Error(`the browser reported errors:\n  ${errors.join('\n  ')}`);
}

/**
 * The page as a visitor meets it. The figure in the tallies is `elapsedMs` from
 * `lint-worker.js`, the linter's own time; the wall-clock number around it is the press
 * to the report on screen, which adds the fetch of the sample, the trip to the Worker
 * and back, and rendering. The first press queues behind the warm-up the page starts at
 * boot; the second is what every later document costs.
 */
async function measurePage(browser, origin) {
  const page = await browser.newPage();
  const errors = [];
  page.on('pageerror', (e) => errors.push(String(e)));
  page.on('console', (m) => {
    // The Worker's `/api/*` are not served here, and the page treats a failed probe as
    // no answer rather than an error; the browser still logs the 404s.
    if (m.type() !== 'error') return;
    if (/\/api\//.test(m.location()?.url ?? '')) return;
    errors.push(`${m.text()} (${m.location()?.url ?? 'no url'})`);
  });
  await page.goto(`${origin}/`, { waitUntil: 'domcontentloaded' });

  await page.waitForFunction(() => (document.querySelector('#about-build')?.textContent ?? '').trim() !== '', null, { timeout: 60_000 });
  const ready = await page.evaluate(() => performance.now());
  report({ id: 'page.ready', label: 'page: linter ready after navigation', kind: 'ms', value: ready });

  const press = async (id, label) => {
    // Back to the intake screen, the way a visitor gets there after a report.
    if (await page.isVisible('#new-file-btn')) await page.click('#new-file-btn');
    await page.evaluate(() => { document.querySelector('#tallies').textContent = ''; });
    const t0 = Date.now();
    await page.click('#sample-btn');
    await page.waitForFunction(() => document.querySelector('#tallies dt')?.textContent === 'to check' || [...document.querySelectorAll('#tallies dt')].some((dt) => dt.textContent === 'to check'), null, { timeout: 120_000 });
    const wall = Date.now() - t0;
    const tallies = await page.evaluate(() => {
      const out = {};
      for (const dt of document.querySelectorAll('#tallies dt')) out[dt.textContent] = dt.previousElementSibling?.textContent;
      return out;
    });
    const shown = tallies['to check'] ?? '?';
    const checked = Object.entries(tallies).find(([k]) => /citations? checked/.test(k));
    report({ id, label, kind: 'ms', value: wall, note: `tallies show ${shown} to check, ${checked ? checked[1] : '?'} citations` });
    if (!checked || Number(checked[1]) === 0) failures.push(`${label}: the tallies report no citations checked`);
  };
  await press('page.sample.cold', 'page: sample brief, first press to report');
  await press('page.sample.warm', 'page: sample brief, second press to report');

  await page.close();
  if (errors.length) throw new Error(`the page reported errors:\n  ${errors.join('\n  ')}`);
}

async function main() {
  const args = process.argv.slice(2);
  const jsonOut = args.includes('--json') ? args[args.indexOf('--json') + 1] : null;
  if (args.includes('--json') && !jsonOut) throw new Error('--json needs a path');

  const { chromium } = findPlaywright();
  const { server, origin } = await serve();
  const browser = await chromium.launch();
  try {
    const version = browser.version();
    console.log(`headless Chromium ${version}, RECITE_TIMING_SLACK=${SLACK}\n`);
    console.log(`${'measure'.padEnd(46)} ${'browser'.padStart(12)} ${'budget'.padStart(14)}`);
    console.log(`${'-------'.padEnd(46)} ${'-------'.padStart(12)} ${'------'.padStart(14)}`);
    await measureModule(browser, origin);
    console.log();
    await measurePage(browser, origin);
    if (jsonOut) {
      writeFileSync(jsonOut, JSON.stringify({ chromium: version, slack: SLACK, rows }, null, 2));
      console.log(`\nwritten to ${jsonOut}`);
    }
  } finally {
    await browser.close();
    server.close();
  }

  if (failures.length) {
    console.error(`\n${failures.length} over budget:`);
    for (const f of failures) console.error(`  ${f}`);
    console.error(
      '\nA budget here is an order of magnitude above what was measured when it was set; ' +
      'crossing one is a regression to find, not a number to raise. `cargo bench` on the ' +
      'host is the next question, and if it is unchanged, the difference is in the ' +
      'browser build: `cargo tree -p recite-wasm` and the wasm-opt flags in ' +
      'crates/recite-wasm/Cargo.toml.',
    );
    process.exit(1);
  }
  console.log('\nwasm perf: ok');
}

main().catch((err) => {
  console.error(err.message ?? err);
  process.exit(1);
});
