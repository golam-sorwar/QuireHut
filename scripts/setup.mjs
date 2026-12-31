#!/usr/bin/env node
// Downloads the pinned PDF engine and background model, and checks each against its recorded digest.
// Also turns on the check of commit messages.
//
//   node scripts/setup.mjs [--from <another checkout>]
//
// --from is for a new worktree. It links the engines of the other checkout instead of fetching them again, and takes
// over the libraries of others that were compiled there. Both work on the same disk and take almost no room.
//
//   node scripts/setup.mjs --pdfium mac-x64 <folder>
//
// Only fetches the PDF engine of another system, for the tests that scripts/platforms.mjs runs.
import { curl } from './download.mjs';
import { createHash } from 'node:crypto';
import { execFileSync } from 'node:child_process';
import {
  existsSync,
  mkdirSync,
  readdirSync,
  readFileSync,
  realpathSync,
  renameSync,
  rmSync,
  statfsSync,
  statSync,
  symlinkSync,
  writeFileSync,
} from 'node:fs';
import { basename, dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const root = join(dirname(fileURLToPath(import.meta.url)), '..');
const pins = JSON.parse(readFileSync(join(root, 'packaging/engines.json'), 'utf8'));
const digestOf = (file) => createHash('sha256').update(readFileSync(file)).digest('hex');

/** Leaves nothing behind unless the bytes are exactly the recorded ones. */
function download(url, to, digest) {
  const part = `${to}.part`;
  mkdirSync(dirname(to), { recursive: true });
  console.log(`Downloading ${url}`);
  curl(['-o', part, url]);
  const got = digestOf(part);
  if (got !== digest) {
    rmSync(part);
    throw new Error(`${url} does not match its recorded digest (got ${got}).`);
  }
  renameSync(part, to);
}

const here = `${{ darwin: 'mac', win32: 'win', linux: 'linux' }[process.platform]}-${process.env.FF_ARCH ?? process.arch}`;
function pdfium(name = here, out = join(root, 'vendor/pdfium')) {
  const digest = pins.pdfium.sha256[name];
  if (!digest) throw new Error(`No PDFium build is recorded for ${name}.`);
  const mark = join(out, '.digest');
  if (existsSync(mark) && readFileSync(mark, 'utf8') === digest) return;
  const archive = join(dirname(out), `pdfium-${name}.tgz`);
  const release = `chromium%2F${pins.pdfium.build}`;
  download(`https://github.com/bblanchon/pdfium-binaries/releases/download/${release}/pdfium-${name}.tgz`, archive, digest);
  rmSync(out, { recursive: true, force: true });
  mkdirSync(out, { recursive: true });
  // Relative names, since some versions of tar read D:\\ as the name of another computer.
  execFileSync('tar', ['-xzf', basename(archive), '-C', basename(out)], { cwd: dirname(out), stdio: 'inherit' });
  rmSync(archive);
  writeFileSync(mark, digest);
}

function background() {
  const { file, url, sha256 } = pins.background;
  const out = join(root, 'vendor/models', file);
  if (!existsSync(out) || digestOf(out) !== sha256) download(url, out, sha256);
}

/** Whether the engines in this folder were chosen by the same list. A folder without a checkout around it has no other list. */
function sameEngines(vendor) {
  const list = join(realpathSync(vendor), '../packaging/engines.json');
  return !existsSync(list) || readFileSync(list, 'utf8') === readFileSync(join(root, 'packaging/engines.json'), 'utf8');
}

/** The state of every finished library. Cargo empties its fingerprint when it starts one and fills it at the end. */
function finished(from, names) {
  const states = new Map();
  for (const name of names)
    for (const unit of readdirSync(join(from, name))) {
      const dir = join(from, name, unit, 'fingerprint');
      if (!existsSync(dir)) continue;
      const files = readdirSync(dir).map((file) => ({ file, ...statSync(join(dir, file)) }));
      if (files.length && files.every((f) => f.size))
        states.set(join(name, unit), files.map((f) => `${f.file} ${f.size} ${f.mtimeMs}`).join());
    }
  return states;
}

/** A clone shares its blocks on the disk until one side changes. A hard link would let two builds write to one file. */
function takeOver(other) {
  if (!existsSync(join(other, 'packaging/engines.json')) || realpathSync(other) === realpathSync(root))
    throw new Error(`${other} is not another checkout of QuireHut.`);
  if (!existsSync(join(root, 'vendor')) && existsSync(join(other, 'vendor')) && sameEngines(join(other, 'vendor'))) {
    symlinkSync(realpathSync(join(other, 'vendor')), join(root, 'vendor'), 'junction');
    console.log(`The engines are those of ${other}.`);
  }
  const from = join(other, 'target/debug/build');
  const to = join(root, 'target/debug/build');
  if (existsSync(to) || !existsSync(from)) return;
  // Cargo knows our own packages by their folder and would compile them again anyway.
  const names = readdirSync(from).filter((name) => !/^(ff-|quirehut)/.test(name));
  const part = join(root, 'target/libraries.part');
  rmSync(part, { recursive: true, force: true });
  mkdirSync(part, { recursive: true });
  const before = finished(from, names);
  try {
    // `cp -c` of a Mac copies in full where it cannot clone, and that would take gigabytes. 26 is APFS.
    const mac = process.platform === 'darwin';
    if (mac && (statSync(from).dev !== statSync(root).dev || statfsSync(root).type !== 26)) throw new Error('No clones');
    const how = mac ? ['-cRp'] : ['-a', '--reflink=always'];
    execFileSync('cp', [...how, ...names.map((name) => join(from, name)), part], { stdio: 'ignore' });
  } catch {
    rmSync(part, { recursive: true, force: true });
    console.log('This disk cannot share compiled libraries. The first build compiles them.');
    return;
  }
  // A build may be running there. What it was writing meanwhile is left out and compiled here.
  const after = finished(from, names);
  for (const name of names)
    for (const unit of readdirSync(join(part, name))) {
      const state = before.get(join(name, unit));
      if (!state || state !== after.get(join(name, unit))) rmSync(join(part, name, unit), { recursive: true });
    }
  mkdirSync(dirname(to), { recursive: true });
  renameSync(part, to);
  console.log(`Took over the compiled libraries of ${names.length} packages.`);
}

const [option, other, ...more] = process.argv.slice(2);
if (option === '--pdfium' && other && more.length === 1) {
  pdfium(other, resolve(more[0]));
  process.exit();
}
if (option !== undefined && (option !== '--from' || !other || more.length)) {
  console.error('Usage: node scripts/setup.mjs [--from <another checkout> | --pdfium <system> <folder>]');
  process.exit(1);
}
if (other) takeOver(resolve(other));
// Fetching another version through a link would replace the engines under the feet of the checkout that has them.
if (existsSync(join(root, 'vendor')) && !sameEngines(join(root, 'vendor'))) {
  console.error(
    'The engines here are a link to another checkout, which uses other versions. Remove the link "vendor" and try again.',
  );
  process.exit(1);
}
pdfium();
background();
console.log('The PDF engine and background model are ready.');

try {
  const git = (...a) => execFileSync('git', a, { cwd: root, encoding: 'utf8', stdio: 'pipe' });
  if (existsSync(join(root, '.git'))) git('config', 'core.hooksPath', '.githooks');
} catch (e) {
  console.log(`The commit check is off: ${e.message}`);
}
