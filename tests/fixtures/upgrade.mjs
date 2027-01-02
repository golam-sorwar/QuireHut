import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { lstatSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, realpathSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';

// Pin the published lists. An earlier installer will run with installation privileges.
export const manifests = {
  '0.4.0': '026a10084d5b17004cca921168cb23a7680ecd667d296c0f9999b6009f355e33',
  '1.0.0': '5f7beab8072f1a0ee931194859a3639071b377355b61c11526f75a2bdabb9aee',
  '1.3.2': 'e61229aa7e00999fc1ea1098a12c1fdc4fc9817f92a5c79826461c1a78f32177',
  '1.4.0': 'a551d251f6feeca41f887f48e12977776c5e449e3d85e29d4bdb15e248b7b97b',
};

export async function verifyInstaller(name, data, sums, expected) {
  assert.equal(createHash('sha256').update(sums).digest('hex'), expected, 'The published checksum list changed');
  const rows = sums.toString().split(/\r?\n/).filter((line) => line.slice(66) === name);
  const hash = createHash('sha256');
  for await (const chunk of data) hash.update(chunk);
  assert.deepEqual(rows, [`${hash.digest('hex')}  ${name}`], `${name} is not the published file`);
}

export function checkProfile(kept, current, previous, history) {
  for (const [key, value] of Object.entries(kept)) assert.deepEqual(current[key], value, `The update lost the setting ${key}`);
  for (const item of previous) {
    const matches = history.filter((entry) => entry.id === item.id);
    assert.deepEqual(matches, [item], 'The update changed an existing history entry');
  }
}

function browserFile(path) {
  const stat = lstatSync(path, { bigint: true });
  assert.ok(stat.isFile() && stat.size <= 4096n, `Unexpected Browser fixture: ${path}`);
  return { bytes: readFileSync(path), modified: stat.mtimeNs, id: stat.ino };
}

// 1.0.0 had no feature registry. Model an explicitly enabled trial alongside its real visits.
export function seedBrowserUpgrade(config, version, state = 'ready') {
  const features = join(config, 'features');
  const browser = join(config, 'browser');
  const choices = {
    schema: 1,
    version: state === 'ready' ? `${version}+browser-opt-in` : version,
    browser: state,
    'writing-assistant': 'ready',
    'sample-guide': 'removed',
  };
  const registry = Buffer.from(JSON.stringify(choices).padEnd(512));
  assert.equal(registry.length, 512);
  const url = 'https://example.org/guide';
  const profile = '1'.repeat(32);
  const examples = {
    'bookmarks-v1.txt': `${url}\n`,
    'session-v1.json': JSON.stringify({ tabs: [{ url, title: 'example.org', pinned: true, suspended: true }], active: 0 }),
    'resources-v1.json': JSON.stringify({ policy: 'balanced', budget: 0, favorites: true, recent: false, reopen: true }),
    'profiles-v1.json': JSON.stringify({ version: 1, profiles: [{ id: profile, name: 'Work', colour: 'green' }] }),
    'groups-v1.json': JSON.stringify({ version: 1, groups: [{ profile, name: 'Reference', colour: 'green', tabs: [url] }] }),
    'tabs-v1.json': JSON.stringify({ version: 1, side: true, width: 280 }),
    'site-prefs.json': JSON.stringify({ alwaysExternal: [], darkened: ['example.org'] }),
    'draft.json': JSON.stringify({ version: 1, revision: 2, transferId: 'a'.repeat(32), text: 'Unfinished trial draft' }),
  };
  mkdirSync(features);
  mkdirSync(browser);
  writeFileSync(join(features, 'registry'), registry, { flag: 'wx' });
  const files = {};
  for (const [name, text] of Object.entries(examples)) {
    const path = join(browser, name);
    writeFileSync(path, text, { flag: 'wx' });
    files[name] = browserFile(path);
  }
  return { registry, files };
}

// These checks cover the state left on disk, not reads or network activity.
export function checkBrowserFiles(config, previous) {
  const browser = join(config, 'browser');
  const absent = (path) =>
    assert.equal(lstatSync(path, { throwIfNoEntry: false }), undefined, `Unexpected Browser storage: ${path}`);
  absent(join(config, 'browser.lock'));
  if (!previous) return absent(browser);
  assert.ok(lstatSync(browser).isDirectory(), 'The Browser folder was replaced');
  assert.deepEqual(readdirSync(browser).sort(), Object.keys(previous.files).sort(), 'The Browser file list changed');
  for (const [name, original] of Object.entries(previous.files)) {
    assert.deepEqual(browserFile(join(browser, name)), original, `Browser file changed: ${name}`);
  }
  const registry = browserFile(join(config, 'features', 'registry'));
  assert.ok(registry.bytes.equals(previous.registry), 'Browser or Writing preferences changed');
}

// Browser that is off must refuse to start, in a new profile and in one with saved pages. Each has a folder
// of its own: in the upgraded profile Browser is on, so the same call would open a real window there.
export function checkBrowserLaunch(executable, version) {
  for (const seeded of [false, true]) {
    const config = realpathSync(mkdtempSync(join(tmpdir(), 'quirehut-browser-off-')));
    try {
      const previous = seeded ? seedBrowserUpgrade(config, version, 'disabled') : undefined;
      const { PATH, SystemRoot, TEMP, TMP, TMPDIR } = process.env;
      const output = execFileSync(executable, ['--offline-browser'], {
        env: {
          PATH,
          SystemRoot,
          TEMP,
          TMP,
          TMPDIR,
          APPIMAGE_EXTRACT_AND_RUN: '1',
          QUIREHUT_BROWSER_HOME: join(config, 'browser'),
        },
        input: 'quirehut-browser-v1\n',
        encoding: 'utf8',
        windowsHide: true,
        timeout: 30000,
        killSignal: 'SIGKILL',
        maxBuffer: 4096,
      });
      assert.equal(output, '', 'Browser answered although it is off');
      checkBrowserFiles(config, previous);
    } finally {
      rmSync(config, { recursive: true, force: true });
    }
  }
}
