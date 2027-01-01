import { test } from 'node:test';
import { spawn, spawnSync } from 'node:child_process';
import { once } from 'node:events';
import { deepEqual, equal, match, ok } from 'node:assert/strict';
import { chmodSync, cpSync, existsSync, mkdirSync, mkdtempSync, rmSync, symlinkSync, utimesSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { delimiter, dirname, join, relative } from 'node:path';
import { isGone, staleDocker, staleIncremental } from '../../scripts/caches.mjs';

const old = new Date(Date.now() - 20 * 24 * 3600 * 1000);
/** A checkout with an old and a new result, a library, and one result of a build for another system. */
function checkout(t) {
  const root = mkdtempSync(join(tmpdir(), 'caches of '));
  t.after(() => rmSync(root, { recursive: true, force: true }));
  for (const file of [
    'debug/incremental/old-1/a',
    'debug/incremental/new-1/a',
    'debug/build/incremental/a',
    'x86_64-apple-darwin/debug/incremental/old-2/a',
    'platform-clippy/x86_64-pc-windows-msvc/debug/incremental/new-2/a',
    'platform-clippy/x86_64-pc-windows-msvc/debug/build/a',
  ]) {
    mkdirSync(dirname(join(root, 'target', file)), { recursive: true });
    writeFileSync(join(root, 'target', file), 'x');
  }
  for (const dir of ['debug/incremental/old-1', 'x86_64-apple-darwin/debug/incremental/old-2'])
    utimesSync(join(root, 'target', dir), old, old);
  return root;
}
const stale = [
  'debug/incremental/old-1',
  'platform-clippy/x86_64-pc-windows-msvc/debug/incremental',
  'x86_64-apple-darwin/debug/incremental/old-2',
];

test('only incremental results that no build uses are out of date', (t) => {
  const target = join(checkout(t), 'target');
  deepEqual(
    staleIncremental(target)
      .map(({ at }) => relative(target, at).replaceAll('\\', '/'))
      .sort(),
    stale,
  );
  deepEqual(staleIncremental(join(target, 'missing')), []);
});

test('only volumes and images that are certainly of no use can go', () => {
  const [here, mark, other] = ['/work/here', '0123456789', 'abcdefabcd'];
  const list = (names) => Object.entries(names).map(([name, of]) => ({ name, of, bytes: 1 }));
  const stale = (names, gone, current = ['aaaaaaaaaaaa']) =>
    staleDocker(
      { volumes: list(names.volumes), images: list(names.images) },
      { here, mine: new RegExp(`^quirehut-(build|packages)-(arm64|amd64)-${mark}$`), gone, current },
    ).map(({ volume, image }) => volume ?? image);
  const names = {
    volumes: {
      'quirehut-cargo': '',
      'quirehut-pnpm-arm64': '',
      'quirehut-my-notes': '/work/gone',
      [`quirehut-build-arm64-${mark}`]: here,
      [`quirehut-build-amd64-${other}`]: '/work/gone',
      [`quirehut-packages-amd64-${other}`]: '/work/there',
      // Made before volumes had a label, so nobody knows whose it is.
      [`quirehut-build-arm64-${other}`]: '',
    },
    images: {
      'quirehut-linux:arm64-aaaaaaaaaaaa': here,
      'quirehut-linux:arm64-bbbbbbbbbbbb': here,
      'quirehut-linux:arm64-cccccccccccc': '/work/there',
      'quirehut-linux:arm64-dddddddddddd': '/work/gone',
      'quirehut-linux:arm64-eeeeeeeeeeee': '',
      'quirehut-linux:try': here,
    },
  };
  deepEqual(
    stale(names, (dir) => dir === '/work/gone'),
    [`quirehut-build-amd64-${other}`, 'quirehut-linux:arm64-bbbbbbbbbbbb', 'quirehut-linux:arm64-dddddddddddd'],
  );
  // When one checkout cannot be read, nobody knows which images are in use.
  deepEqual(
    stale(names, () => false, null),
    [],
  );
});

test('a checkout on a disk that is not connected is not gone', (t) => {
  const root = mkdtempSync(join(tmpdir(), 'gone '));
  t.after(() => rmSync(root, { recursive: true, force: true }));
  equal(isGone(root), false);
  equal(isGone(join(root, 'deleted')), false, 'an empty folder may be where a disk belongs');
  writeFileSync(join(root, 'other'), '');
  equal(isGone(join(root, 'deleted')), true);
  for (const dir of [join(root, 'disk/checkout'), '/Volumes/disk', '/mnt/disk', 'deleted']) equal(isGone(dir), false, dir);
});

test('nothing is deleted without --yes, through a link, or while a build runs', async (t) => {
  const root = checkout(t);
  for (const file of ['scripts', '.github/workflows/ci.yml', '.github/workflows/release.yml', 'apps/desktop/package.json'])
    cpSync(file, join(root, file), { recursive: true });
  spawnSync('git', ['init', '-q'], { cwd: root });
  // A stand-in that always fails keeps the real volumes of this computer out of the test.
  const bin = join(root, 'bin');
  mkdirSync(bin);
  writeFileSync(join(bin, 'docker'), '#!/bin/sh\nexit 1\n');
  chmodSync(join(bin, 'docker'), 0o755);
  const env = { ...process.env, QHEAVY_HELD: '1', PATH: `${bin}${delimiter}${process.env.PATH}` };
  const run = (...words) =>
    spawnSync(process.execPath, [join(root, 'scripts/caches.mjs'), ...words], { cwd: root, encoding: 'utf8', env });
  const there = () => stale.filter((dir) => existsSync(join(root, 'target', dir)));
  for (const words of [[], ['clean'], ['clean', '--all']]) {
    const { status, stdout, stderr } = run(...words);
    equal(status, 0, stderr);
    match(stdout, /Nothing was deleted/);
    deepEqual(there(), stale);
  }
  for (const words of [['--yes'], ['clean', '--force'], ['clean', 'target']]) equal(run(...words).status, 1, words.join(' '));
  deepEqual(there(), stale);

  const linked = mkdtempSync(join(tmpdir(), 'linked caches '));
  t.after(() => rmSync(linked, { recursive: true, force: true }));
  cpSync(join(root, 'scripts'), join(linked, 'scripts'), { recursive: true });
  symlinkSync(join(root, 'target'), join(linked, 'target'), 'junction');
  const refused = spawnSync(process.execPath, [join(linked, 'scripts/caches.mjs'), 'clean', '--yes'], { encoding: 'utf8', env });
  equal(refused.status, 1);
  match(refused.stderr, /is a link/);
  deepEqual(there(), stale);

  if (process.platform === 'win32') return;
  const lock = join(root, 'target/debug/.cargo-lock');
  writeFileSync(lock, '');
  const hold = 'open(my $f, "+<", shift); flock($f, LOCK_EX); $| = 1; print "held"; <STDIN>';
  const build = spawn('perl', ['-MFcntl=:flock', '-e', hold, lock]);
  await once(build.stdout, 'data');
  const busy = run('clean', '--yes');
  build.stdin.end('\n');
  await once(build, 'close');
  equal(busy.status, 75);
  match(busy.stderr, /A build is running/);
  deepEqual(there(), stale);

  equal(run('clean', '--yes').status, 0);
  deepEqual(there(), []);
  for (const dir of ['debug/incremental/new-1', 'debug/build', 'platform-clippy/x86_64-pc-windows-msvc/debug/build'])
    ok(existsSync(join(root, 'target', dir)), dir);
});
