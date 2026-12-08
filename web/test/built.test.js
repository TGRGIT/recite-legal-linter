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
function tree({ without = [], unhashed = [], empty = [] } = {}) {
  const dir = mkdtempSync(join(tmpdir(), 'recite-built-'));
  const files = {
    'pkg/recite.js': "new URL('recite_bg.0123456789ab.wasm', import.meta.url)",
    'pkg/recite_bg.0123456789ab.wasm': '\0asm',
    'pkg/pdf/recite_pdf.js': "new URL('recite_pdf_bg.ba9876543210.wasm', import.meta.url)",
    'pkg/pdf/recite_pdf_bg.ba9876543210.wasm': '\0asm',
  };
  for (const name of unhashed) files[name] = files[name].replace(/\.[0-9a-f]{12}\.wasm/, '.wasm');
  for (const name of empty) files[name] = '';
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
    env: { ...process.env, RECITE_WEB_UNBUILT: '', WRANGLER_COMMAND: 'deploy', ...env },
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

  test('a binary that a failed build left empty fails', (t) => {
    const dir = tree({ empty: ['pkg/pdf/recite_pdf_bg.ba9876543210.wasm'] });
    t.after(() => rmSync(dir, { recursive: true }));
    assert.deepEqual(unbuilt(dir), ['the PDF reader: pkg/pdf/recite_pdf_bg.ba9876543210.wasm is empty']);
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

  // A dev server whose build command fails stops answering until the next change in
  // src/, and build.sh removes the old binary minutes before it writes the new one.
  test('`wrangler dev` is told and not stopped; anything else is refused', (t) => {
    const dir = mkdtempSync(join(tmpdir(), 'recite-built-'));
    t.after(() => rmSync(dir, { recursive: true }));
    const dev = run(dir, { WRANGLER_COMMAND: 'dev' });
    assert.equal(dev.status, 0);
    assert.match(dev.stderr, /not built/);
    assert.match(dev.stderr, /make wasm/);
    assert.equal(run(dir, { WRANGLER_COMMAND: 'versions upload' }).status, 1);
    assert.equal(run(dir, { WRANGLER_COMMAND: '' }).status, 1);
  });

  test('wrangler.toml runs it, so a bare `wrangler deploy` is covered', () => {
    const config = readFileSync(join(WEB, 'wrangler.toml'), 'utf8');
    assert.match(config, /^\[build\]\ncommand = "node tools\/built\.mjs"$/m);
    // The command as wrangler runs it, from web/ and with no directory named: it finds
    // public/ by itself, and says the same of it as the function does.
    const { status } = spawnSync(process.execPath, ['tools/built.mjs'], {
      cwd: WEB,
      env: { ...process.env, RECITE_WEB_UNBUILT: '', WRANGLER_COMMAND: 'deploy' },
    });
    assert.equal(status, unbuilt(join(WEB, 'public')).length === 0 ? 0 : 1);
  });

  test('importing it is safe whatever the program was started with', () => {
    // `process.argv[1]` is not always a file: an unexpanded glob under `node --test`, an
    // argument after `node -e`. The module must not ask the filesystem about it and throw.
    execFileSync(process.execPath, ['--input-type=module', '-e', `await import(${JSON.stringify(SCRIPT)})`, 'no-such-file*']);
  });
});
