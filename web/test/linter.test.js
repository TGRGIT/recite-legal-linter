/**
 * The page's channel to the worker, and what it says when the worker dies.
 *
 * A worker that threw has a message. A worker whose module never arrived has none: the
 * browser fires a bare `error` event, and the page once passed that on as "unknown
 * error" on a site that had been deployed without its WebAssembly modules.
 */
import { test, describe, beforeEach, afterEach } from 'node:test';
import assert from 'node:assert/strict';

import { createLinter, NOT_LOADED } from '../public/assets/linter.js';

class FakeWorker {
  static last = null;

  constructor(url, options) {
    this.url = url;
    this.options = options;
    this.posted = [];
    FakeWorker.last = this;
  }

  postMessage(message) { this.posted.push(message); }
}

describe('the linter channel', () => {
  let real;
  beforeEach(() => { real = globalThis.Worker; globalThis.Worker = FakeWorker; });
  afterEach(() => { globalThis.Worker = real; });

  test('a call resolves with the reply that carries its id', async () => {
    const call = createLinter({ onCrash: assert.fail });
    const worker = FakeWorker.last;
    assert.equal(worker.url, '/assets/lint-worker.js');
    assert.deepEqual(worker.options, { type: 'module' });

    const first = call('lint', { text: 'a' });
    const second = call('lint', { text: 'b' });
    worker.onmessage({ data: { id: worker.posted[1].id, result: 'second' } });
    worker.onmessage({ data: { id: worker.posted[0].id, error: 'no' } });
    assert.equal(await second, 'second');
    await assert.rejects(first, /^Error: no$/);
  });

  test('a worker that threw reports what it threw', () => {
    const crashes = [];
    createLinter({ onCrash: (m) => crashes.push(m) });
    FakeWorker.last.onerror({ message: 'Uncaught RangeError: out of memory' });
    assert.deepEqual(crashes, ['Uncaught RangeError: out of memory']);
  });

  test('a worker that never loaded says so, not "unknown error"', () => {
    const crashes = [];
    createLinter({ onCrash: (m) => crashes.push(m) });
    FakeWorker.last.onerror({});              // what a failed module fetch fires
    FakeWorker.last.onerror({ message: '' });
    assert.deepEqual(crashes, [NOT_LOADED, NOT_LOADED]);
    assert.match(NOT_LOADED, /could not be loaded/);
    assert.match(NOT_LOADED, /deployed without it/);
  });
});
