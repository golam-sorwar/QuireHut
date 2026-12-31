import { test } from 'node:test';
import { deepEqual, equal, ok, rejects, throws } from 'node:assert/strict';
import subprocess from 'node:child_process';
import { createHash } from 'node:crypto';
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, utimesSync, writeFileSync } from 'node:fs';
import { syncBuiltinESMExports } from 'node:module';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import {
  checkBrowserFiles,
  checkBrowserLaunch,
  checkProfile,
  manifests,
  seedBrowserUpgrade,
  verifyInstaller,
} from './upgrade.mjs';

const digest = (data) => createHash('sha256').update(data).digest('hex');
test('only the exact previous installer from the pinned checksum list can run', async () => {
  const file = 'QuireHut-linux-x64.deb';
  const data = Buffer.from('synthetic package');
  const line = `${digest(data)}  ${file}\n`;
  await verifyInstaller(file, [data.subarray(0, 3), data.subarray(3)], line, digest(line));
  for (const manifest of Object.values(manifests)) await rejects(verifyInstaller(file, [data], line, manifest));
  for (const sums of [line + line, line.trim() + '.sig\n', line.replace('  ', ' ')])
    await rejects(verifyInstaller(file, [data], sums, digest(sums)));
  await rejects(verifyInstaller(file, [data.subarray(0, -1)], line, digest(line)));
});

test('new settings and visits can be added without losing old settings or history', () => {
  const settings = { theme: 'dark', keepRecents: true };
  const entry = { id: 'one', path: 'example.pdf', at: 100, what: 'opened' };
  const another = { ...entry, path: 'another.pdf', id: 'two' };
  checkProfile(settings, { ...settings, motion: 'system' }, [entry], [another, entry]);
  for (const changed of [{}, { ...settings, keepRecents: false }])
    throws(() => checkProfile(settings, changed, [entry], [entry]));
  for (const changed of [[], [entry, entry], [{ ...entry, at: 0 }], [{ ...entry, id: 'other' }]])
    throws(() => checkProfile(settings, settings, [entry], changed));
});

function profile(t) {
  const config = mkdtempSync(join(tmpdir(), 'upgrade & (trial) '));
  t.after(() => rmSync(config, { recursive: true, force: true }));
  return config;
}

test('the Browser upgrade keeps explicit consent, active Writing and every prior file', (t) => {
  const config = profile(t);
  const previous = seedBrowserUpgrade(config, '1.3.3');
  const registry = join(config, 'features', 'registry');
  const header = readFileSync(registry);
  equal(header.length, 512);
  const choices = JSON.parse(header);
  deepEqual(choices, {
    schema: 1,
    version: '1.3.3+browser-opt-in',
    browser: 'ready',
    'writing-assistant': 'ready',
    'sample-guide': 'removed',
  });
  const check = () => checkBrowserFiles(config, previous);
  check();
  for (const change of [{ version: '1.3.3' }, { browser: 'disabled' }, { 'writing-assistant': 'setup' }]) {
    writeFileSync(registry, JSON.stringify({ ...choices, ...change }).padEnd(512));
    throws(check, /preferences changed/);
  }
  writeFileSync(registry, header);
  const extra = join(config, 'browser', 'draft.lock');
  writeFileSync(extra, '');
  throws(check, /file list changed/);
  rmSync(extra);
  const draft = join(config, 'browser', 'draft.json');
  utimesSync(draft, 1, 1);
  throws(check, /Browser file changed/);
  writeFileSync(draft, 'changed');
  throws(check, /Browser file changed/);
  rmSync(draft);
  throws(check, /file list changed/);
});

test('Browser that is off must exit silently on a valid handshake without creating storage', (t) => {
  const program = join(tmpdir(), 'QuireHut');
  const seen = [];
  let act = () => '';
  t.mock.method(subprocess, 'execFileSync', (file, args, options) => {
    const browser = options.env.QUIREHUT_BROWSER_HOME;
    const config = dirname(browser);
    const registry = join(config, 'features', 'registry');
    seen.push({ file, args, options, config, choices: existsSync(registry) && JSON.parse(readFileSync(registry, 'utf8')) });
    return act(browser, config, registry);
  });
  syncBuiltinESMExports();
  t.after(() => {
    t.mock.restoreAll();
    syncBuiltinESMExports();
  });
  const run = () => checkBrowserLaunch(program, '1.5.0');
  run();
  equal(seen.length, 2, 'a new profile and one with saved pages');
  equal(seen[0].choices, false);
  // The program corrects a record of another version, so this one has to be exact.
  equal(seen[1].choices.version, '1.5.0');
  equal(seen[1].choices.browser, 'disabled');
  for (const { file, args, options, config } of seen) {
    equal(file, program);
    deepEqual(args, ['--offline-browser']);
    equal(options.input, 'quirehut-browser-v1\n');
    equal(options.env.APPIMAGE_EXTRACT_AND_RUN, '1');
    ok(!options.shell && options.timeout > 0 && options.maxBuffer > 0);
    ok(!existsSync(config), 'the trial profile was left behind');
  }
  act = () => 'ready\n';
  throws(run, /although it is off/);
  act = (browser) => (mkdirSync(browser, { recursive: true }), '');
  throws(run, /Unexpected Browser storage/);
  act = (_, config) => (writeFileSync(join(config, 'browser.lock'), ''), '');
  throws(run, /Unexpected Browser storage/);
  act = (_, _config, registry) => (existsSync(registry) && writeFileSync(registry, 'changed'), '');
  throws(run, /preferences changed/);
  for (const { config } of seen) ok(!existsSync(config), 'a failed check left its profile behind');
});
