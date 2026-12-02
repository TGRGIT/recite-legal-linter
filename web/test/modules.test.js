/**
 * The page's modules, checked against each other without a browser.
 *
 * `app.js` is the one file no other test loads: it reaches for `document` at import
 * time, so the unit tests import the modules underneath it instead. That leaves a gap
 * exactly the width of a bad import — a name used in `app.js` but never imported
 * resolves to nothing and throws only when the code path runs, in a browser, in front
 * of somebody. It happened: `mergeExchanges` moved into `verify.js` and `app.js` kept
 * calling it without importing it, which killed the whole verification run while every
 * unit test stayed green.
 *
 * These read the source rather than executing it, so `app.js` is covered too.
 */
import { test, describe } from 'node:test';
import assert from 'node:assert/strict';
import { readdirSync, readFileSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const ASSETS = resolve(dirname(fileURLToPath(import.meta.url)), '..', 'public', 'assets');
const modules = readdirSync(ASSETS).filter((f) => f.endsWith('.js'));
const source = new Map(modules.map((f) => [f, readFileSync(join(ASSETS, f), 'utf8')]));

/** The names a module sells: `export function x`, `export const x`, `export { x, y }`. */
function exportsOf(text) {
  const names = new Set();
  for (const m of text.matchAll(/^export\s+(?:async\s+)?(?:function|const|let|var|class)\s+([A-Za-z_$][\w$]*)/gm)) {
    names.add(m[1]);
  }
  for (const m of text.matchAll(/^export\s*\{([^}]*)\}/gm)) {
    for (const part of m[1].split(',')) {
      const name = part.trim().split(/\s+as\s+/).pop().trim();
      if (name) names.add(name);
    }
  }
  return names;
}

/**
 * Does the text reference this name as a free variable?
 *
 * `\b` is no use here: `$` and `$$` are identifiers in this codebase but not word
 * characters, so a word boundary next to one never matches. Two other things have to
 * be excluded or every module looks broken — a property access (`node.append(…)` is
 * not the `append` a sibling exports) and template interpolation (the `$` in
 * `${name}` is syntax, not our `$` helper).
 */
function mentions(text, name) {
  const esc = name.replace(/[$]/g, '\\$&');
  const notInterpolation = name === '$' ? '(?!\\{)' : '';
  // A spread (`...forumGroups(x)`) is not a property access, though it ends in a dot.
  const code = text.replace(/\.\.\./g, ' ');
  return new RegExp(`(?<![A-Za-z0-9_$.])${esc}${notInterpolation}(?![A-Za-z0-9_$])`).test(code);
}

/** What a module asks of its siblings: `import { a, b } from './x.js'`. */
function importsOf(text) {
  const wanted = [];
  for (const m of text.matchAll(/import\s*\{([^}]*)\}\s*from\s*['"]\.\/([^'"]+)['"]/g)) {
    const from = m[2];
    for (const part of m[1].split(',')) {
      const name = part.trim().split(/\s+as\s+/)[0].trim();
      if (name) wanted.push({ name, from });
    }
  }
  return wanted;
}

const stripImports = (text) => text.replace(/^import[\s\S]*?from\s*['"][^'"]+['"];?$/gm, '');

/**
 * The code with its prose and its literals blanked out.
 *
 * Both are full of words that look like identifiers and are not: a comment that says
 * "in one place" is not a reference to `place`, and neither is the text of an error
 * message. Scanning them finds imports that are not missing.
 *
 * This walks the characters rather than matching a pattern. A regular expression
 * cannot do it — a template literal can contain `${…}` holding real code, so any
 * pattern that treats the whole literal as opaque either stops at the first `${` and
 * then mistakes a closing backtick for an opening one, or swallows the expressions
 * with it. The scanner keeps what is inside `${…}` and blanks the rest.
 */
function codeOnly(text) {
  const src = stripImports(text);
  let out = '';
  let i = 0;
  const depth = []; // Open `${` nestings, so the matching `}` returns us to the template.
  while (i < src.length) {
    const c = src[i];
    const next = src[i + 1];
    if (c === '/' && next === '*') {
      const end = src.indexOf('*/', i + 2);
      i = end === -1 ? src.length : end + 2;
      out += ' ';
    } else if (c === '/' && next === '/') {
      const end = src.indexOf('\n', i);
      i = end === -1 ? src.length : end;
      out += ' ';
    } else if (c === "'" || c === '"') {
      i += 1;
      while (i < src.length && src[i] !== c) i += src[i] === '\\' ? 2 : 1;
      i += 1;
      out += '""';
    } else if (c === '`') {
      i += 1;
      while (i < src.length) {
        if (src[i] === '\\') { i += 2; continue; }
        if (src[i] === '`') { i += 1; break; }
        if (src[i] === '$' && src[i + 1] === '{') { depth.push('`'); i += 2; out += ' ( '; break; }
        i += 1;
      }
      out += ' ';
    } else if (c === '}' && depth.length) {
      depth.pop();
      i += 1;
      out += ' ) ';
      // Back inside the template that the `${…}` interrupted.
      while (i < src.length) {
        if (src[i] === '\\') { i += 2; continue; }
        if (src[i] === '`') { i += 1; break; }
        if (src[i] === '$' && src[i + 1] === '{') { depth.push('`'); i += 2; out += ' ( '; break; }
        i += 1;
      }
    } else {
      out += c;
      i += 1;
    }
  }
  return out;
}

/**
 * Every name the module binds itself, so a shared name is not mistaken for a gap.
 *
 * Parameters count. `new Promise((resolve) => …)` binds `resolve` as surely as a
 * `const` does, and `walkthrough.js` happens to export a `resolve` of its own.
 */
function declaredIn(text) {
  const names = new Set();
  const code = codeOnly(text);
  for (const m of code.matchAll(/(?:^|[\s;{}(])(?:function|const|let|var|class)\s+([A-Za-z_$][\w$]*)/g)) {
    names.add(m[1]);
  }
  // Parameter lists: `(a, b) =>`, `function f(a, b)`, and destructured forms.
  for (const m of code.matchAll(/(?:function\s*[A-Za-z_$][\w$]*\s*|function\s*|(?=\())\(([^()]*)\)\s*(?:=>|\{)/g)) {
    for (const part of m[1].matchAll(/[A-Za-z_$][\w$]*/g)) names.add(part[0]);
  }
  // `const { a, b: c } = …`: destructured declarations, as parameters are counted above.
  for (const m of code.matchAll(/(?:const|let|var)\s*\{([^{}]*)\}\s*=/g)) {
    for (const part of m[1].matchAll(/[A-Za-z_$][\w$]*/g)) names.add(part[0]);
  }
  // `x => …`, a single parameter with no parentheses.
  for (const m of code.matchAll(/(?:^|[\s(,])([A-Za-z_$][\w$]*)\s*=>/g)) names.add(m[1]);
  return names;
}

describe('the page\'s modules agree with each other', () => {
  for (const file of modules) {
    test(`${file} imports only names its siblings export`, () => {
      for (const { name, from } of importsOf(source.get(file))) {
        const target = source.get(from);
        if (!target) continue; // ./pkg/recite.js and friends are build output, not ours.
        assert.ok(
          exportsOf(target).has(name),
          `${file} imports { ${name} } from './${from}', which does not export it`,
        );
      }
    });
  }

  // The mistake that actually shipped, and the one the first test cannot see: a name
  // that lives in a sibling module, is called here, and was never imported. Full scope
  // analysis would need a parser; this asks the narrow version of the question that
  // covers the real case — the module names one of a sibling's exports, does not
  // declare anything by that name itself, and does not import it either.
  for (const file of modules) {
    test(`${file} imports every sibling export it calls`, () => {
      const text = source.get(file);
      const body = codeOnly(text);
      const brought = new Set(importsOf(text).map((i) => i.name));
      const own = declaredIn(text);
      for (const [other, otherText] of source) {
        if (other === file) continue;
        for (const name of exportsOf(otherText)) {
          if (brought.has(name) || own.has(name)) continue;
          assert.ok(
            !mentions(body, name),
            `${file} uses ${name} but does not import it — './${other}' exports it`,
          );
        }
      }
    });
  }

  test('nothing is imported and then left unused', () => {
    for (const file of modules) {
      const body = codeOnly(source.get(file));
      for (const { name } of importsOf(source.get(file))) {
        assert.ok(mentions(body, name), `${file} imports { ${name} } and never uses it`);
      }
    }
  });
});
