#!/usr/bin/env node
// Shows what builds keep on the disk, and deletes what is out of date after a person has seen the list.
//
//   node scripts/caches.mjs                    everything that belongs to this checkout, and what of it is out of date
//   node scripts/caches.mjs clean              the same list of what would go. Deletes nothing
//   node scripts/caches.mjs clean --yes        deletes it
//   node scripts/caches.mjs clean --all [--yes]    every build for other systems too, also those in use. The next one starts anew
//
// Out of date means: incremental results that no build touched for two weeks, or that builds for other systems do not
// use, and volumes and images of Docker that this checkout has replaced, or whose checkout is certainly gone.
// The ordinary build and its libraries stay. What belongs to another checkout, or to nobody that is known, is only named.
import { spawnSync } from 'node:child_process';
import { existsSync, lstatSync, readdirSync, realpathSync, rmSync, statfsSync, statSync } from 'node:fs';
import { dirname, isAbsolute, join, relative, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { imageMark, ownVolumes } from './platforms.mjs';

const root = resolve(dirname(fileURLToPath(import.meta.url)), '..');
const DAYS = 14;
const day = 24 * 3600 * 1000;
/** What a command says, or nothing at all when it failed. That is never the same as an empty list. */
const read = (command, args) => {
  const { status, stdout } = spawnSync(command, args, { cwd: root, encoding: 'utf8' });
  return status === 0 ? stdout : undefined;
};
const folders = (dir) => (existsSync(dir) ? readdirSync(dir, { withFileTypes: true }).filter((f) => f.isDirectory()) : []);
/** Bytes on the disk, for all folders in one pass. A file that a build deletes meanwhile does not spoil the rest. */
function sizes(dirs) {
  const found = new Map();
  for (let at = 0; at < dirs.length; at += 500)
    for (const line of (spawnSync('du', ['-sk', ...dirs.slice(at, at + 500)], { encoding: 'utf8' }).stdout ?? '').split('\n')) {
      const [kilobytes, dir] = line.split('\t');
      if (dir) found.set(dir, Number(kilobytes) * 1024);
    }
  return found;
}
const bytesOf = (text) => {
  const [, n, unit] = /^([\d.]+)\s*([kMGT]?)B$/.exec(text) ?? [];
  return n ? Number(n) * 1000 ** ' kMGT'.indexOf(unit || ' ') : 0;
};
const gb = (bytes) => (bytes === undefined ? '? GB' : `${(bytes / 1e9).toFixed(1)} GB`);

/**
 * The incremental results in a build folder that can go. Every build of a crate writes a new one into its folder, so
 * the date of the folder is the last time it was of use.
 */
export function staleIncremental(target, now = Date.now()) {
  const found = [];
  const look = (dir, unused) => {
    for (const { name } of folders(dir)) {
      const at = join(dir, name);
      if (name !== 'incremental') {
        // Builds lie at <profile>, or at <system>/<profile>.
        if (relative(target, at).split(/[\\/]/).length < 4 && name !== 'build' && name !== 'deps') look(at, unused);
      } else if (unused) found.push({ at, why: 'builds for other systems do not use it' });
      else
        for (const crate of folders(at))
          if (now - statSync(join(at, crate.name)).mtimeMs > DAYS * day)
            found.push({ at: join(at, crate.name), why: `not used for ${DAYS} days` });
    }
  };
  for (const { name } of folders(target)) {
    const at = join(target, name);
    if (name === 'platform-clippy') look(at, true);
    else if (name === 'incremental') continue;
    else look(at, false);
  }
  return found;
}

/**
 * Which Docker objects can go. `here` is this checkout, `gone` says of a path that its checkout no longer exists, and
 * `current` are the marks of the images that some checkout asks for. Without them no image goes. Any other name belongs to somebody else.
 */
export function staleDocker({ volumes, images }, { here, mine, gone, current }) {
  const found = [];
  for (const { name, bytes, of } of volumes) {
    const [, kind] = /^quirehut-(build|packages|target|modules)-(?:arm64|amd64)-[0-9a-f]{10}$/.exec(name) ?? [];
    if (!kind) continue;
    if (!mine.test(name) && of && of !== here && gone(of)) found.push({ volume: name, bytes, why: 'its checkout is gone' });
  }
  for (const { name, bytes, of } of images) {
    const [, mark] = /^quirehut-linux:(?:arm64|amd64)-([0-9a-f]{12})$/.exec(name) ?? [];
    if (!mark || !current || current.includes(mark)) continue;
    if (of === here) found.push({ image: name, bytes, why: 'replaced by a newer one' });
    else if (of && gone(of)) found.push({ image: name, bytes, why: 'its checkout is gone' });
  }
  return found;
}
/** Only when the folder around it is there with something in it. Otherwise its disk may just not be connected. */
export function isGone(dir) {
  const around = dirname(dir);
  // A disk of its own that is not connected leaves no trace here.
  if (!isAbsolute(dir) || /^\/(Volumes|mnt|media(\/[^/]+)?|run\/media\/[^/]+)$/.test(around)) return false;
  try {
    return !lstatSync(dir, { throwIfNoEntry: false }) && readdirSync(around).length > 0;
  } catch {
    return false;
  }
}
/** What every checkout asks for, or nothing when one of them cannot be read. */
function imagesInUse() {
  const list = read('git', ['worktree', 'list', '--porcelain']);
  if (!list) return;
  try {
    return [...list.matchAll(/^worktree (.+)$/gm)].flatMap(([, dir]) => {
      // An older branch has no Linux machine, but a folder that is missing may come back with its disk.
      if (!existsSync(join(dir, 'scripts')) && !isGone(dir)) throw new Error(dir);
      return existsSync(join(dir, 'scripts/linux.Dockerfile')) ? imageMark(dir) : [];
    });
  } catch {
    return;
  }
}

function docker() {
  const list = (what, format) =>
    read('docker', ['system', 'df', '-v', '--format', `{{range .${what}}}{{println ${format}}}{{end}}`]);
  const [volumes, images] = [list('Volumes', '.Name .Size'), list('Images', '.Repository .Tag .UniqueSize')];
  if (volumes === undefined || images === undefined) return;
  const label = '{{index .Config.Labels "quirehut.checkout"}}';
  return {
    volumes: [...volumes.matchAll(/^(quirehut-\S+) (\S+)$/gm)].map(([, name, size]) => ({
      name,
      bytes: bytesOf(size),
      of: read('docker', ['volume', 'inspect', '--format', '{{index .Labels "quirehut.checkout"}}', name])?.trim(),
    })),
    // Images share layers. Only what belongs to one alone comes free with it.
    images: [...images.matchAll(/^(quirehut-\S+) (\S+) (\S+)$/gm)].map(([, repository, tag, size]) => ({
      name: `${repository}:${tag}`,
      bytes: bytesOf(size),
      of: read('docker', ['image', 'inspect', '--format', label, `${repository}:${tag}`])?.trim(),
    })),
  };
}

// Takes the locks that Cargo itself takes, without waiting, and keeps them until the program it starts has ended.
const HOLD = `$^F = 1000; my $n = shift; my @held;
for (splice(@ARGV, 0, $n)) { open(my $lock, "+<", $_) or next; flock($lock, LOCK_EX | LOCK_NB) or exit 75; push @held, $lock }
exec @ARGV or exit 76`;
/** Starts this program again when no build runs in `target`, and lets none start until it has finished. */
function alone(target, words) {
  const locks = [target, ...folders(target).map(({ name }) => join(target, name))]
    .flatMap((dir) => [dir, ...folders(dir).map(({ name }) => join(dir, name))])
    .flatMap((dir) => ['.cargo-lock', '.cargo-build-lock', '.cargo-artifact-lock'].map((name) => join(dir, name)))
    .filter((file) => existsSync(file));
  const start = ['perl', '-MFcntl=:flock', '-e', HOLD, `${new Set(locks).size}`, ...new Set(locks)];
  const again = [...start, process.execPath, fileURLToPath(import.meta.url), ...words];
  if (!process.env.QHEAVY_HELD) again.unshift('bash', join(root, 'scripts/heavy'));
  const env = { ...process.env, QUIREHUT_BUILDS_HELD: '1' };
  const { status } = spawnSync(again[0], again.slice(1), { stdio: 'inherit', env });
  if (status === 75) console.error('A build is running in this checkout. Nothing was deleted.');
  return status ?? 1;
}

function main(words) {
  const [task, ...options] = words;
  const all = options.includes('--all');
  const yes = options.includes('--yes');
  if ((task && task !== 'clean') || options.some((o) => !['--all', '--yes'].includes(o))) {
    console.error('Usage: node scripts/caches.mjs [clean [--all] [--yes]]');
    return 1;
  }
  const target = join(root, 'target');
  // Never through a link, which could lead to the builds of another checkout.
  if (lstatSync(target, { throwIfNoEntry: false })?.isSymbolicLink()) {
    console.error('"target" is a link here. Nothing was looked at.');
    return 1;
  }
  if (yes && process.platform === 'win32') {
    if (/^"?(cargo|rustc)\.exe/im.test(read('tasklist', ['/fo', 'csv', '/nh']) ?? 'cargo.exe')) {
      console.error('A build is running. Nothing was deleted.');
      return 1;
    }
  } else if (yes && !process.env.QUIREHUT_BUILDS_HELD) return alone(target, words);

  // A trial package is put together after Cargo has let go of its lock.
  if (
    yes &&
    all &&
    process.platform !== 'win32' &&
    /scripts\/package\.mjs/.test(read('ps', ['-axo', 'args=']) ?? 'scripts/package.mjs')
  ) {
    console.error('A package is being made. Nothing was deleted.');
    return 1;
  }

  const here = realpathSync.native(root);
  const checkouts = [...(read('git', ['worktree', 'list', '--porcelain']) ?? '').matchAll(/^worktree (.+)$/gm)]
    .map(([, dir]) => dir)
    .filter((dir) => existsSync(dir));
  const found = docker();
  const go = staleIncremental(target).map(({ at, why }) => ({ dir: at, why }));
  if (found) go.push(...staleDocker(found, { here, mine: ownVolumes, gone: isGone, current: imagesInUse() }));
  else console.log('Docker does not answer, so what it keeps is not in this list.\n');
  if (all) {
    const crossed = join(target, 'platform-clippy');
    const rest = go.filter(({ dir }) => !dir?.startsWith(crossed));
    go.splice(0, go.length, ...rest);
    for (const name of ['platform-clippy', 'packages-linux', 'trial'])
      if (existsSync(join(target, name))) go.push({ dir: join(target, name), why: 'asked for' });
    for (const { name, bytes } of found?.volumes ?? [])
      if (ownVolumes.test(name)) go.push({ volume: name, bytes, why: 'asked for' });
  }
  const kept = folders(target).map(({ name }) => join(target, name));
  const size = sizes([...kept, ...go.flatMap(({ dir }) => dir ?? [])]);
  for (const item of go) if (item.dir) item.bytes = size.get(item.dir);

  if (!task) {
    console.log('This checkout:');
    for (const dir of kept.sort((a, b) => (size.get(b) ?? 0) - (size.get(a) ?? 0)))
      if (!(size.get(dir) < 1e7)) console.log(`  ${gb(size.get(dir)).padStart(8)}  ${relative(root, dir)}`);
    const ours = [...(found?.volumes ?? []), ...(found?.images ?? [])];
    if (ours.length) console.log('Docker:');
    for (const { name, bytes, of } of ours.sort((a, b) => b.bytes - a.bytes))
      console.log(`  ${gb(bytes).padStart(8)}  ${name}${of && of !== here ? ` (made by ${relative(root, of)})` : ''}`);
    const others = checkouts.filter((dir) => realpathSync.native(dir) !== here && existsSync(join(dir, 'target')));
    if (others.length) console.log('Other checkouts with builds of their own, which this command never touches:');
    for (const dir of others) {
      const used = Math.max(
        ...[join(dir, 'target'), join(dir, 'target/debug')].filter(existsSync).map((d) => statSync(d).mtimeMs),
      );
      console.log(`  last changed ${new Date(used).toISOString().slice(0, 10)}  ${relative(root, dir)}`);
    }
    console.log('');
  }
  const total = go.reduce((sum, { bytes }) => sum + (bytes ?? 0), 0);
  if (!go.length) {
    console.log('Nothing is out of date.');
    return 0;
  }
  // Many small folders of one reason are one line.
  const groups = new Map();
  for (const { dir, volume, image, why, bytes } of go) {
    const name = dir ? relative(root, why.startsWith('not used') ? dirname(dir) : dir) : (volume ?? image);
    const group = groups.get(`${name} ${why}`) ?? { name, why, bytes: 0, count: 0 };
    groups.set(`${name} ${why}`, { ...group, bytes: group.bytes + (bytes ?? NaN), count: group.count + 1 });
  }
  console.log(yes ? 'Deleting:' : 'Out of date:');
  for (const { name, why, bytes, count } of groups.values())
    console.log(
      `  ${gb(Number.isNaN(bytes) ? undefined : bytes).padStart(8)}  ${name}${count > 1 ? ` (${count} parts)` : ''}: ${why}`,
    );
  if (!yes) {
    console.log(
      `\n${gb(total)} could come free. Nothing was deleted. To delete it: node scripts/caches.mjs clean${all ? ' --all' : ''} --yes`,
    );
    return 0;
  }
  const free = () => {
    const { bavail, bsize } = statfsSync(root);
    return bavail * bsize;
  };
  const before = free();
  let failed = 0;
  for (const { dir, volume, image } of go) {
    if (dir) rmSync(dir, { recursive: true, force: true });
    else if (spawnSync('docker', volume ? ['volume', 'rm', volume] : ['image', 'rm', image], { stdio: 'ignore' }).status) {
      failed++;
      console.error(`Still in use: ${volume ?? image}`);
    }
  }
  console.log(`\nDone. This disk has ${gb(Math.max(0, free() - before))} more room. Docker may give its part back later.`);
  return failed ? 1 : 0;
}
if (import.meta.main) process.exitCode = main(process.argv.slice(2));
