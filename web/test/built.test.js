/**
 * The check wrangler runs before a deploy: are the WebAssembly modules in `public/pkg/`?
 *
 * They are built, not committed, and a deploy without them leaves a site whose every
 * page loads and whose linter never does. These build the directory the check reads, in
 * each state a real one has been in.
 */
import { test, describe } from 'node:test';
import assert from 'node:assert/strict';
import { execFileSync, spawnSync } from 'node:child_process';
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

import { unbuilt } from '../tools/built.mjs';

const WEB = resolve(dirname(fileURLToPath(import.meta.url)), '..');
const SCRIPT = join(WEB, 'tools', 'built.mjs');

/** A `public/` with the modules as `build.sh` leaves them, less whatever `without` names. */
function tree({ without = [], unhashed = [] } = {}) {
  const dir = mkdtempSync(join(tmpdir(), 'recite-built-'));
  const files = {
    'pkg/recite.js': "new URL('recite_bg.0123456789ab.wasm', import.meta.url)",
    'pkg/recite_bg.0123456789ab.wasm': '',
    'pkg/pdf/recite_pdf.js': "new URL('recite_pdf_bg.ba9876543210.wasm', import.meta.url)",
    'pkg/pdf/recite_pdf_bg.ba9876543210.wasm': '',
  };
  for (const name of unhashed) files[name] = files[name].replace(/\.[0-9a-f]{12}\.wasm/, '.wasm');
  for (const [name, text] of Object.entries(files)) {
    if (without.includes(name)) continue;
    mkdirSync(dirname(join(dir, name)), { recursive: true });
    writeFileSync(join(dir, name), text);
  }
  return dir;
}

function run(dir, env = {}) {
  return spawnSync(process.execPath, [SCRIPT, dir], {
    encoding: 'utf8',
    env: { ...process.env, RECITE_WEB_UNBUILT: '', ...env },
  });
}

describe('the modules are built before a deploy', () => {
  test('a built tree passes', (t) => {
    const dir = tree();
    t.after(() => rmSync(dir, { recursive: true }));
    assert.deepEqual(unbuilt(dir), []);
    assert.equal(run(dir).status, 0);
  });

  test('a checkout nothing was built in fails, and says how to build', (t) => {
    const dir = mkdtempSync(join(tmpdir(), 'recite-built-'));
    t.after(() => rmSync(dir, { recursive: true }));
    assert.deepEqual(unbuilt(dir), ['the linter: no pkg/recite.js', 'the PDF reader: no pkg/pdf/recite_pdf.js']);
    const { status, stderr } = run(dir);
    assert.equal(status, 1);
    assert.match(stderr, /not built/);
    assert.match(stderr, /make wasm/);
  });

  test('the PDF reader is asked for too: the sample brief never loads it', (t) => {
    const dir = tree({ without: ['pkg/pdf/recite_pdf.js', 'pkg/pdf/recite_pdf_bg.ba9876543210.wasm'] });
    t.after(() => rmSync(dir, { recursive: true }));
    assert.deepEqual(unbuilt(dir), ['the PDF reader: no pkg/pdf/recite_pdf.js']);
    assert.equal(run(dir).status, 1);
  });

  test('glue code naming a binary that is not there fails', (t) => {
    const dir = tree({ without: ['pkg/recite_bg.0123456789ab.wasm'] });
    t.after(() => rmSync(dir, { recursive: true }));
    assert.deepEqual(unbuilt(dir), ['the linter: pkg/recite.js names recite_bg.0123456789ab.wasm, which is not there']);
  });

  test("wasm-pack's own output, unhashed, is not a build", (t) => {
    const dir = tree({ unhashed: ['pkg/recite.js'] });
    t.after(() => rmSync(dir, { recursive: true }));
    assert.equal(unbuilt(dir).length, 1);
    assert.match(unbuilt(dir)[0], /names no hashed binary/);
  });

  test('RECITE_WEB_UNBUILT=allow lets a dry run through, and still says so', (t) => {
    const dir = mkdtempSync(join(tmpdir(), 'recite-built-'));
    t.after(() => rmSync(dir, { recursive: true }));
    const { status, stderr } = run(dir, { RECITE_WEB_UNBUILT: 'allow' });
    assert.equal(status, 0);
    assert.match(stderr, /not built/);
  });

  test('wrangler.toml runs it, so a bare `wrangler deploy` is covered', () => {
    const config = readFileSync(join(WEB, 'wrangler.toml'), 'utf8');
    assert.match(config, /^\[build\]\ncommand = "node tools\/built\.mjs"$/m);
    // And the command works from where wrangler runs it.
    execFileSync(process.execPath, ['--check', 'tools/built.mjs'], { cwd: WEB });
  });
});
