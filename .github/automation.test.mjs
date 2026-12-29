import assert from 'node:assert/strict';
import { test } from 'node:test';
import { checkRelease, requireActive } from './automation.mjs';

test('only a live response for the requested workflow permits a write', () => {
  const path = '.github/workflows/owner-merge.yml';
  requireActive('owner-merge', { path, state: 'active' });
  for (const data of [null, {}, { path }, { state: 'active' }, { path: path + '.old', state: 'active' },
    ...['deleted', 'disabled_manually', 'disabled_inactivity', 'active ', true].map((state) => ({ path, state }))])
    assert.throws(() => requireActive('owner-merge', data));
});

test('release writes read the live switches each time and a failed lookup stops the write', () => {
  const calls = [];
  let disabled;
  const get = (path) => {
    calls.push(path);
    return { path: path.replace('actions/', '.github/'), state: disabled === path ? 'disabled_manually' : 'active' };
  };
  const controller = 'actions/workflows/prepare-release.yml';
  const release = 'actions/workflows/release.yml';
  checkRelease('10', get);
  disabled = controller;
  assert.throws(() => checkRelease('10', get));
  checkRelease('', get);
  disabled = release;
  assert.throws(() => checkRelease('10', get));
  assert.throws(() => checkRelease('', get));
  assert.deepEqual(calls, [controller, release, controller, release, controller, release, release]);
  assert.throws(() => checkRelease('10', () => { throw new Error('offline'); }), /offline/);
});
