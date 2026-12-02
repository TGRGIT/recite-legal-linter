import { describe, it } from 'node:test';
import assert from 'node:assert/strict';

import { noun, plural } from '../public/assets/dom.js';

describe('counting things in words', () => {
  it('adds an s, or takes the plural it is given', () => {
    assert.equal(plural(1, 'citation'), '1 citation');
    assert.equal(plural(0, 'citation'), '0 citations');
    assert.equal(plural(2, 'authority', 'authorities'), '2 authorities');
    assert.equal(noun(1, 'error'), 'error');
    assert.equal(noun(3, 'error'), 'errors');
  });
});
