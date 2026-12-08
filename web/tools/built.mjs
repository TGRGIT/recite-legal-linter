#!/usr/bin/env node
/**
 * Are the WebAssembly modules there to be served?
 *
 *   node tools/built.mjs [PUBLIC_DIR]      (default: public/, beside this directory)
 *
 * `wrangler.toml` runs this before wrangler bundles the Worker: before every `wrangler
 * deploy`, and under `wrangler dev` at its start and again on each change in `src/`. The
 * modules in `public/pkg/` are built by `web/build.sh` and are not committed, and
 * wrangler uploads whatever `public/` holds. Without them the deploy succeeds, every
 * page loads, and the linter never does: the page's worker imports `/pkg/recite.js`,
 * gets a 404, and dies with an error that has no message in it. That reached the live
 * site once, from a `wrangler deploy` in a checkout nothing had been built in.
 *
 * What it asks of each module is what the page asks: the glue code, and the hashed
 * binary the glue code names. It does not ask whether the build is current — the About
 * dialog names the commit a module was built from.
 *
 * A deploy is refused. `wrangler dev` is only told: a dev server whose build command
 * fails stops answering until the next change in `src/`, and `build.sh` removes the old
 * binary minutes before it writes the new one, so refusing there would hang the server
 * through every rebuild. Wrangler names its subcommand in `WRANGLER_COMMAND`.
 *
 * `RECITE_WEB_UNBUILT=allow` lets an unbuilt tree through, for `wrangler deploy
 * --dry-run` where the question is the configuration and nothing is uploaded. The check
 * cannot tell a dry run from a real one, so set it on that command and nowhere else.
 */
import { existsSync, readFileSync, realpathSync, statSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

/** Each module the page loads: its directory under `public/`, and its name. */
const MODULES = [
  { dir: 'pkg', name: 'recite', what: 'the linter' },
  { dir: 'pkg/pdf', name: 'recite_pdf', what: 'the PDF reader' },
];

/**
 * What is missing from `publicDir`, one line each; empty when both modules can be served.
 */
export function unbuilt(publicDir) {
  const problems = [];
  for (const { dir, name, what } of MODULES) {
    const glue = join(publicDir, dir, `${name}.js`);
    if (!existsSync(glue)) {
      problems.push(`${what}: no ${dir}/${name}.js`);
      continue;
    }
    // `build.sh` stamps the binary's hash into its name and rewrites the one reference
    // to it. A glue file still naming `<name>_bg.wasm` is wasm-pack's own output, which
    // the Worker would serve without `immutable`.
    const named = readFileSync(glue, 'utf8').match(new RegExp(`${name}_bg\\.[0-9a-f]{8,}\\.wasm`));
    if (!named) {
      problems.push(`${what}: ${dir}/${name}.js names no hashed binary (built by wasm-pack alone, not web/build.sh)`);
    } else if (!existsSync(join(publicDir, dir, named[0]))) {
      problems.push(`${what}: ${dir}/${name}.js names ${named[0]}, which is not there`);
    } else if (statSync(join(publicDir, dir, named[0])).size === 0) {
      problems.push(`${what}: ${dir}/${named[0]} is empty`);
    }
  }
  return problems;
}

function main() {
  const here = dirname(fileURLToPath(import.meta.url));
  const publicDir = resolve(process.argv[2] ?? join(here, '..', 'public'));
  const problems = unbuilt(publicDir);
  if (problems.length === 0) return 0;

  const list = problems.map((p) => `  ${p}`).join('\n');
  if (process.env.RECITE_WEB_UNBUILT === 'allow') {
    console.error(`recite-web: the WebAssembly modules are not built (RECITE_WEB_UNBUILT=allow, so going on):\n${list}`);
    return 0;
  }
  if (process.env.WRANGLER_COMMAND === 'dev') {
    console.error(
      `recite-web: the WebAssembly modules are not built, so the page here cannot lint:\n${list}\n`
      + 'Build them with `make wasm` at the repository root, or `./build.sh` here; a deploy in this state is refused.',
    );
    return 0;
  }
  console.error(
    `recite-web: the WebAssembly modules are not built, and a site deployed without them cannot lint:\n${list}\n`
    + 'Build them first: `make wasm` at the repository root, or `./build.sh` here.',
  );
  return 1;
}

/** Whether this file is the program, not an import: `argv[1]` need not be a path at all. */
function isEntryPoint() {
  try {
    return realpathSync(process.argv[1]) === realpathSync(fileURLToPath(import.meta.url));
  } catch {
    return false;
  }
}

if (isEntryPoint()) process.exitCode = main();
