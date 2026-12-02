#!/usr/bin/env bash
# Run the compiled WebAssembly, once, and check that it answers.
#
# Everything else in this repository tests the linter on the host. That catches a great
# deal and it cannot catch the failure this project is actually shaped around: a call
# that compiles for wasm32-unknown-unknown and panics when made. `Instant::now()`,
# `SystemTime::now()`, `std::fs::*`, `std::env::var` and `std::thread::sleep` all compile
# for that target. Nothing goes red. The page dies in the visitor's tab with
# `unreachable executed` and no stack.
#
# clippy.toml is the first line against that, and tools/check-boundary.sh the second, but
# both are lists of known-bad calls and a list is only ever as good as its last update.
# This is the one check that would notice a new one: it builds the real module for the
# real target and calls it.
#
# The `nodejs` target rather than `web`, because the `web` glue wants `fetch` and
# `import.meta.url`. It is the same Rust and the same wasm; only the glue differs.
set -euo pipefail
cd "$(dirname "$0")/.."

command -v wasm-pack >/dev/null || { echo "wasm-pack is not installed" >&2; exit 1; }
command -v node >/dev/null || { echo "node is not installed" >&2; exit 1; }

# Anything given on the command line goes to wasm-pack. CI passes `--no-opt`: the
# question here is whether a call panics, and wasm-opt does not change the answer, so
# the minute it takes is spent once, on the modules the page actually ships.
out="target/wasm-smoke"
rm -rf "$out"
wasm-pack build crates/recite-wasm --release --target nodejs \
  --out-dir "$PWD/$out" --out-name recite "$@" >/dev/null

cat > "$out/smoke.cjs" <<'JS'
const m = require('./recite.js');

let failures = 0;
const check = (name, fn) => {
  try {
    fn();
    console.log(`  ok   ${name}`);
  } catch (e) {
    console.log(`  FAIL ${name}\n       ${e && e.message ? e.message : e}`);
    failures += 1;
  }
};
const eq = (a, b, what) => {
  if (a !== b) throw new Error(`${what}: expected ${JSON.stringify(b)}, got ${JSON.stringify(a)}`);
};

const YEAR = 2026;
const enc = new TextEncoder();

// A rule that reads the year. If anything in the linter reached for a clock instead of
// taking `Host`, this is where the module would die rather than answer.
check('lints a document and reads the year it was given', () => {
  const bad = 'Doe v. Roe, 400 F.3rd 100 (7th Cir. 2005).';
  const r = JSON.parse(m.lint(enc.encode(bad), 'brief.txt', '', YEAR, '[]'));
  const rules = r.diagnostics.map((d) => d.rule);
  if (!rules.includes('reporter-ordinal-form')) {
    throw new Error(`expected reporter-ordinal-form, got ${JSON.stringify(rules)}`);
  }
  eq(r.stats.citations, 1, 'citations');
  eq(r.schema, 'alwd', 'schema');
});

check('a correct citation produces nothing', () => {
  const r = JSON.parse(
    m.lint(enc.encode('Roe v. Wade, 410 U.S. 113, 164 (1973).'), 'b.txt', '', YEAR, '[]'),
  );
  eq(r.diagnostics.length, 0, 'findings on a correct citation');
});

// The .docx reader: zip and XML, both of which are dependencies that have to build and
// run for this target.
check('reads a .docx', () => {
  const docx = require('fs').readFileSync(`${__dirname}/../../web/public/samples/sample-brief.docx`);
  const r = JSON.parse(m.lint(docx, 'sample-brief.docx', '', YEAR, '[]'));
  eq(r.format, 'docx', 'format');
  if (r.blocks.length < 5) throw new Error(`only ${r.blocks.length} blocks read from the sample`);
  if (r.diagnostics.length === 0) throw new Error('the sample brief is supposed to have findings');
});

// Offsets on the wire are UTF-16, and the conversion is the thing between a writer and a
// mangled citation. A section symbol is two bytes and one code unit.
check('spans are UTF-16 code units', () => {
  const text = '42 U.S.C. §§1983 says so. Doe v. Roe, 400 F.3rd 100 (7th Cir. 2005).';
  const r = JSON.parse(m.lint(enc.encode(text), 'b.txt', '', YEAR, '[]'));
  const f = r.diagnostics.find((d) => d.rule === 'reporter-ordinal-form');
  if (!f) throw new Error(`no reporter finding: ${JSON.stringify(r.diagnostics.map((d) => d.rule))}`);
  eq(r.blocks[0].text.slice(f.start, f.end), f.snippet, 'the span does not select its own snippet');
});

check('the catalog and the build stamp come back', () => {
  const c = JSON.parse(m.catalog());
  if (!Array.isArray(c.rules) || c.rules.length < 50) throw new Error('the catalog is short');
  const b = JSON.parse(m.build_info());
  if (!b.recite) throw new Error('no build stamp');
});

// The half of a CourtListener lookup that runs in the page. `lookup_plan` builds the
// request; `lookup_cites` reads an answer back. Neither opens a connection, and this is
// where a transport sneaking into the core would surface.
check('plans a lookup without opening anything', () => {
  const p = JSON.parse(m.lookup_plan('[{"volume":410,"reporter":"U.S.","page":113}]'));
  eq(p.citations, 1, 'citations planned');
  eq(p.requests[0].text, '410 U.S. 113\n\n', 'request text');
});

// A correction's edits are relative to the citation; `rewrite` wants them relative to the
// block, which is what rebuildEdits in public/assets/walkthrough.js adds before it calls. The prose in front of
// the citation is what makes that translation visible: with the citation at offset zero
// the two coordinate systems agree and this would pass by accident.
check('rewrites a document from its corrections', () => {
  const text = 'As the court held in Doe v. Roe, 400 F.3rd 100 (7th Cir. 2005), the claim fails.';
  const r = JSON.parse(m.lint(enc.encode(text), 'b.txt', '', YEAR, '[]'));
  const edits = r.corrections.flatMap((c) => {
    const cite = r.citations[c.citation];
    return c.edits.map((e) => ({
      block: cite.block, start: cite.start + e.start, end: cite.start + e.end, text: e.replacement,
    }));
  });
  const out = m.rewrite(enc.encode(text), 'b.txt', JSON.stringify(edits));
  if (!out.includes('in Doe v. Roe, 400 F.3d 100 (7th Cir. 2005),')) {
    throw new Error(`rewrite did not land where the citation is: ${out}`);
  }
});

console.log(failures === 0 ? '\nwasm smoke: ok' : `\nwasm smoke: ${failures} failed`);
process.exit(failures === 0 ? 0 : 1);
JS

node "$out/smoke.cjs"
