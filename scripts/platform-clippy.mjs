#!/usr/bin/env node
// Runs Clippy for the other systems before CI does, as far as this machine can.
//
//   node scripts/platform-clippy.mjs [--target-dir <folder>] [--other-systems]
//
// --other-systems leaves out the whole workspace on this system and reads only the portable crates for the
// others. It is for a caller that has just run the same Clippy on this system, as the lint job of CI has.
//
// Clippy reads the code of one target at a time, so a lint in code that only macOS or Windows compiles is
// invisible on Linux. The standard library of another system is enough to read a crate written in Rust alone.
// These crates build for macOS and Windows here without the SDK or the C libraries of that system:
//   ff-core, ff-resize, ff-translate, ff-export, ff-jobs
// The others compile C libraries (libdeflate, SQLite, libwebp, mozjpeg) or Objective-C. Those need the compiler and
// headers of that system, which scripts/platforms.mjs uses where they are installed.
// A pass here does not replace the Clippy steps of the ci workflow, which read every crate on each system.
import { spawnSync } from 'node:child_process';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const root = resolve(dirname(fileURLToPath(import.meta.url)), '..');

// Cargo can take the artifacts of another checkout for its own when both use one folder. Every checkout therefore
// has a folder of its own, unless the person names another one here.
const options = process.argv.slice(2);
let targetDir = join(root, 'target', 'platform-clippy');
let othersOnly = false;
const usage = () => {
  console.error('Usage: node scripts/platform-clippy.mjs [--target-dir <folder>] [--other-systems]');
  process.exit(1);
};
const given = new Set();
while (options.length) {
  const option = options.shift();
  if (given.has(option)) usage();
  given.add(option);
  if (option === '--other-systems') othersOnly = true;
  else if (option === '--target-dir' && options[0]?.trim() && !options[0].startsWith('--')) targetDir = resolve(options.shift());
  else usage();
}
const env = { ...process.env };
for (const key of Object.keys(env)) {
  const name = process.platform === 'win32' ? key.toUpperCase() : key;
  if (name !== 'CARGO_TARGET_DIR' && name !== 'CARGO_BUILD_TARGET_DIR' && name !== 'CARGO_BUILD_BUILD_DIR') continue;
  if (env[key] && resolve(root, env[key]) !== targetDir)
    console.error(`Ignoring ${key}=${env[key]}. Use --target-dir <folder> to choose another folder.`);
  delete env[key];
}
env.CARGO_TARGET_DIR = targetDir;
// Nobody works in this folder, so the results for the next small change would only take room.
env.CARGO_INCREMENTAL = '0';
const portable = ['ff-core', 'ff-resize', 'ff-translate', 'ff-export', 'ff-jobs'];
// The systems that CI lints: Linux and Windows in the lint job, the Mac in its test job.
const systems = [
  { name: 'Linux', target: 'x86_64-unknown-linux-gnu' },
  { name: 'macOS on Apple silicon', target: 'aarch64-apple-darwin' },
  { name: 'macOS on Intel', target: 'x86_64-apple-darwin' },
  { name: 'Windows', target: 'x86_64-pc-windows-msvc' },
];

const capture = (command, args) => spawnSync(command, args, { cwd: root, encoding: 'utf8' });
const host = /^host: (\S+)$/m.exec(capture('rustc', ['-vV']).stdout ?? '')?.[1];
if (!host) {
  console.error('rustc does not say which system it runs on.');
  process.exit(1);
}
// Every host reads its whole workspace, also when it is none of the systems below.
if (!systems.some(({ target }) => target === host)) systems.unshift({ name: 'This system', target: host });
const installed = new Set(
  (capture('rustup', ['target', 'list', '--installed']).stdout ?? '').split('\n').map((line) => line.trim()),
);

const failed = [];
const missing = [];
for (const { name, target } of systems) {
  const native = target === host;
  if (native && othersOnly) {
    console.log(`${name} (${target}): left to the caller, which reads the whole workspace on this system.`);
    continue;
  }
  if (!native && !installed.has(target)) {
    missing.push(target);
    console.log(`${name} (${target}): skipped, the standard library is not installed. Run: rustup target add ${target}`);
    continue;
  }
  // On its own system every crate is read, with the features that cargo check-all uses on Linux.
  const scope = native
    ? ['--workspace', ...(target.includes('linux') ? ['--features', 'ff-worker/heif'] : [])]
    : portable.flatMap((crate) => ['-p', crate]);
  const args = [
    'clippy',
    '--locked',
    '--target-dir',
    targetDir,
    ...scope,
    '--all-targets',
    '--target',
    target,
    '--',
    '-D',
    'warnings',
  ];
  console.log(`\n${name} (${target}): cargo ${args.join(' ')}`);
  const result = spawnSync('cargo', args, { cwd: root, stdio: 'inherit', env });
  if (result.status !== 0) failed.push(`${name} (${target})`);
}

console.log('');
if (missing.length) console.log(`Not checked: ${missing.join(', ')}.`);
if (failed.length) {
  console.error(`Clippy failed for ${failed.join(', ')}.`);
  process.exit(1);
}
if (missing.length) {
  console.error('Some systems were not checked.');
  process.exit(1);
}
console.log('Clippy found nothing to refuse. Crates with C or Objective-C libraries are still read by CI on each system.');
