import assert from 'node:assert/strict';
import subprocess from 'node:child_process';
import fs from 'node:fs';
import { syncBuiltinESMExports } from 'node:module';
import { join } from 'node:path';
import test from 'node:test';
import { checkBrowserBuild, detach } from '../../scripts/package.mjs';

const manifest = { linux: 'reader', macos: 'reader', windows: 'reader' };
const features = { 'browser-reader': true, 'browser-fixtures': false, 'project-preview': false };
const reader = { os: 'linux', mode: 'reader', features };
const program = join('A folder & (trial)', 'QuireHut');

function fixture(t, platform = 'linux') {
  const state = { manifest: JSON.stringify(manifest, null, 2), output: JSON.stringify(reader) };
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
    state.output = JSON.stringify({ ...reader, os }) + '\r\n';
    checkBrowserBuild(program);
    assert.equal(state.probe.mock.callCount(), 1);
    const [file, args, options] = state.probe.mock.calls[0].arguments;
    assert.equal(file, program);
    assert.deepEqual(args, ['--browser-build-info']);
    assert.equal(options.stdio[1], 'pipe');
    assert.ok(options.timeout > 0 && options.maxBuffer > 0);
    assert.ok(!options.shell);
    assert.equal(options.env.APPLE_CERTIFICATE, undefined);
    state.output = JSON.stringify({ ...reader, os: platform === 'linux' ? 'macos' : 'linux' });
    assert.throws(() => checkBrowserBuild(program), /Unexpected Browser build/);
  });
}

test('no system can approve practice tabs or an invalid manifest, even for a different system', (t) => {
  const state = fixture(t);
  for (const invalid of [
    { ...manifest, windows: 'fixtures' },
    { ...manifest, macos: undefined },
    { ...manifest, candidate: true },
  ]) {
    state.manifest = JSON.stringify(invalid);
    assert.throws(() => checkBrowserBuild(program), /no approved release mode/);
  }
  state.manifest = '{"linux":"live","linux":"reader","macos":"reader","windows":"reader"}';
  assert.throws(() => checkBrowserBuild(program), /no approved release mode/);
  state.manifest = '';
  assert.throws(() => checkBrowserBuild(program), SyntaxError);
  assert.equal(state.probe.mock.callCount(), 0);
});

test('the executable must match its manifest mode and cannot enable preview or fixtures', (t) => {
  const state = fixture(t);
  for (const [name, value] of [
    ['browser-reader', false],
    ['browser-reader', undefined],
    ['browser-reader', 'true'],
    ['browser-fixtures', true],
    ['browser-fixtures', undefined],
    ['project-preview', true],
    ['project-preview', undefined],
  ]) {
    state.output = JSON.stringify({ ...reader, features: { ...features, [name]: value } });
    assert.throws(() => checkBrowserBuild(program), /Unexpected Browser build/);
  }
  for (const mode of ['off', 'live', undefined]) {
    state.output = JSON.stringify({ ...reader, mode });
    assert.throws(() => checkBrowserBuild(program), /Unexpected Browser build/);
  }
  state.output = JSON.stringify(reader).replace('"mode":', '"mode":"live","mode":');
  assert.throws(() => checkBrowserBuild(program), /Unexpected Browser build/);
});

test('an absent or malformed report cannot pass as a valid build', (t) => {
  const state = fixture(t);
  for (const output of ['', 'not JSON', JSON.stringify(reader) + '\n{}']) {
    state.output = output;
    assert.throws(() => checkBrowserBuild(program), SyntaxError);
  }
});

test('a failed or oversized probe is refused even when it prints a passing report', (t) => {
  const { execFileSync } = subprocess;
  const state = fixture(t, process.platform);
  const os = { linux: 'linux', darwin: 'macos', win32: 'windows' }[process.platform];
  const report = JSON.stringify({ ...reader, os });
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

test('a disk image that is still in use is ejected a moment later, and other failures stop at once', () => {
  const tries = (refusals, status, attached = true) => {
    const seen = [];
    const call = (...asked) => {
      seen.push(asked);
      if (seen.length <= refusals) throw Object.assign(new Error('refused'), { status });
    };
    let failed = false;
    try {
      detach('/volume', call, () => {}, '/dev/disk5', () => attached);
    } catch {
      failed = true;
    }
    assert.deepEqual(seen[0], ['hdiutil', ['detach', '/volume']]);
    // The first try can take the volume away and still leave the disk.
    for (const again of seen.slice(1)) assert.deepEqual(again, ['hdiutil', ['detach', '/dev/disk5']]);
    return [seen.length, failed];
  };
  assert.deepEqual(tries(2, 16), [3, false]);
  assert.deepEqual(tries(99, 16), [13, true]);
  assert.deepEqual(tries(99, 1), [1, true]);
  assert.deepEqual(tries(99, 16, false), [1, false]);
  // Without the name of the disk, a missing folder is no proof that it was ejected.
  const refuse = () => {
    throw Object.assign(new Error('refused'), { status: 1 });
  };
  assert.throws(() => detach('/volume', refuse, () => {}, '/volume', () => false), { status: 1 });
});
