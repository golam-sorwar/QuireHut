import assert from 'node:assert/strict';
import subprocess from 'node:child_process';
import fs from 'node:fs';
import { syncBuiltinESMExports } from 'node:module';
import { join } from 'node:path';
import test from 'node:test';
import { checkBrowserBuild } from '../../scripts/package.mjs';

const manifest = { linux: 'off', macos: 'off', windows: 'off' };
const features = { 'browser-reader': false, 'browser-fixtures': false, 'project-preview': false };
const off = { os: 'linux', mode: 'off', features };
const program = join('A folder & (trial)', 'QuireHut');

function fixture(t, platform = 'linux') {
  const state = { manifest: JSON.stringify(manifest, null, 2), output: JSON.stringify(off) };
  t.mock.property(process, 'platform', platform);
  t.mock.method(fs, 'readFileSync', (path) => {
    assert.equal(path, join(import.meta.dirname, '../../packaging/browser.json'));
    return state.manifest;
  });
  state.probe = t.mock.method(subprocess, 'execFileSync', () => state.output);
  syncBuiltinESMExports();
  t.after(() => {
    t.mock.restoreAll();
    syncBuiltinESMExports();
  });
  return state;
}

for (const [platform, os] of Object.entries({ linux: 'linux', darwin: 'macos', win32: 'windows' })) {
  test(`the ${platform} package asks its own executable for the ${os} build`, (t) => {
    const state = fixture(t, platform);
    state.output = JSON.stringify({ ...off, os }) + '\r\n';
    checkBrowserBuild(program);
    assert.equal(state.probe.mock.callCount(), 1);
    const [file, args, options] = state.probe.mock.calls[0].arguments;
    assert.equal(file, program);
    assert.deepEqual(args, ['--browser-build-info']);
    assert.equal(options.stdio[1], 'pipe');
    assert.ok(options.timeout > 0 && options.maxBuffer > 0);
    assert.ok(!options.shell);
    assert.equal(options.env.APPLE_CERTIFICATE, undefined);
    state.output = JSON.stringify({ ...off, os: platform === 'linux' ? 'macos' : 'linux' });
    assert.throws(() => checkBrowserBuild(program), /Unexpected Browser build/);
  });
}

test('no system can approve a trial by changing the manifest, even for a different system', (t) => {
  const state = fixture(t);
  for (const invalid of [
    { ...manifest, linux: 'reader' },
    { ...manifest, windows: 'live' },
    { ...manifest, macos: undefined },
    { ...manifest, candidate: true },
  ]) {
    state.manifest = JSON.stringify(invalid);
    assert.throws(() => checkBrowserBuild(program), /no approved release mode/);
  }
  state.manifest = '{"linux":"live","linux":"off","macos":"off","windows":"off"}';
  assert.throws(() => checkBrowserBuild(program), /no approved release mode/);
  state.manifest = '';
  assert.throws(() => checkBrowserBuild(program), SyntaxError);
  assert.equal(state.probe.mock.callCount(), 0);
});

test('the executable cannot hide a trial feature behind an off mode or omit a flag', (t) => {
  const state = fixture(t);
  for (const name of Object.keys(features)) {
    for (const value of [true, undefined, 'false']) {
      state.output = JSON.stringify({ ...off, features: { ...features, [name]: value } });
      assert.throws(() => checkBrowserBuild(program), /Unexpected Browser build/);
    }
  }
  for (const mode of ['reader', 'live', undefined]) {
    state.output = JSON.stringify({ ...off, mode });
    assert.throws(() => checkBrowserBuild(program), /Unexpected Browser build/);
  }
  state.output = JSON.stringify(off).replace('"mode":', '"mode":"reader","mode":');
  assert.throws(() => checkBrowserBuild(program), /Unexpected Browser build/);
});

test('an absent or malformed report cannot pass as an off build', (t) => {
  const state = fixture(t);
  for (const output of ['', 'not JSON', JSON.stringify(off) + '\n{}']) {
    state.output = output;
    assert.throws(() => checkBrowserBuild(program), SyntaxError);
  }
});

test('a failed or oversized probe is refused even when it prints a passing report', (t) => {
  const { execFileSync } = subprocess;
  const state = fixture(t, process.platform);
  const os = { linux: 'linux', darwin: 'macos', win32: 'windows' }[process.platform];
  const report = JSON.stringify({ ...off, os });
  let status = 0;
  let padding = 0;
  state.probe.mock.mockImplementation((file, args, options) => {
    const code = `process.stdout.write(process.argv[1] + ' '.repeat(${padding})); process.exitCode = ${status};`;
    return execFileSync(process.execPath, ['-e', code, report], options);
  });
  checkBrowserBuild(program);
  status = 1;
  assert.throws(() => checkBrowserBuild(program), { status: 1 });
  status = 0;
  padding = 8192;
  assert.throws(() => checkBrowserBuild(program), { code: 'ENOBUFS' });
});
