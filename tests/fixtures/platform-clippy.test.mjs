import { deepStrictEqual, match, ok, strictEqual } from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { delimiter, join } from 'node:path';
import { test } from 'node:test';

const others = ['aarch64-apple-darwin', 'x86_64-apple-darwin', 'x86_64-pc-windows-msvc'];
const portable = ['ff-core', 'ff-resize', 'ff-translate', 'ff-export', 'ff-jobs'];

/**
 * Runs the script with stand-ins for rustc, rustup and cargo, and returns what cargo was asked to do.
 * Nothing compiles: the question is only which systems are read and with which arguments.
 */
function run(t, options = [], { host = 'x86_64-unknown-linux-gnu', installed = others, failing = '' } = {}) {
  const dir = mkdtempSync(join(tmpdir(), 'platform clippy '));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  const calls = join(dir, 'calls');
  writeFileSync(calls, '');
  const tool = (name, body) => writeFileSync(join(dir, name), `#!/bin/sh\n${body}\n`, { mode: 0o700 });
  tool('rustc', `echo "rustc 1.101.0"; echo "host: ${host}"`);
  tool('rustup', `printf '%s\\n' ${[host, ...installed].join(' ')}`);
  tool('cargo', `echo "$*" >> "${calls}"\ncase "$*" in *"--target ${failing || 'nothing'} "*) exit 101;; esac`);
  const result = spawnSync(process.execPath, ['scripts/platform-clippy.mjs', ...options], {
    env: { ...process.env, PATH: dir + delimiter + process.env.PATH, CARGO_TARGET_DIR: '' },
    encoding: 'utf8',
  });
  const passes = readFileSync(calls, 'utf8').split('\n').filter(Boolean);
  return { ...result, passes, targets: passes.map((line) => / --target (\S+) /.exec(line)?.[1]) };
}

test('without an option this system gets its whole workspace and the others their portable crates', (t) => {
  const { status, passes, targets, stdout } = run(t);
  strictEqual(status, 0);
  deepStrictEqual(targets, ['x86_64-unknown-linux-gnu', ...others]);
  match(
    passes[0],
    /^clippy --locked --target-dir \S+platform-clippy --workspace --features ff-worker\/heif --all-targets --target /,
  );
  for (const line of passes.slice(1)) {
    ok(line.includes(portable.map((crate) => `-p ${crate}`).join(' ')), line);
    ok(!line.includes('--workspace'), line);
  }
  // Every pass refuses a warning, reads the tests and examples too, and never changes the lockfile.
  for (const line of passes) match(line, /^clippy --locked .* --all-targets --target \S+ -- -D warnings$/);
  match(stdout, /Clippy found nothing to refuse/);
});

test('--other-systems leaves out only the workspace of this system', (t) => {
  const all = run(t);
  const { status, passes, targets, stdout } = run(t, ['--other-systems']);
  strictEqual(status, 0);
  deepStrictEqual(targets, others);
  // The three other passes are word for word the ones of a run without the option.
  deepStrictEqual(passes, all.passes.slice(1));
  match(stdout, /Linux \(x86_64-unknown-linux-gnu\): left to the caller/);
  // On another system that system is left out, and Linux is read as one of the others.
  const mac = run(t, ['--other-systems'], {
    host: 'aarch64-apple-darwin',
    installed: ['x86_64-unknown-linux-gnu', ...others.slice(1)],
  });
  strictEqual(mac.status, 0);
  deepStrictEqual(mac.targets, ['x86_64-unknown-linux-gnu', 'x86_64-apple-darwin', 'x86_64-pc-windows-msvc']);
  for (const line of mac.passes) ok(!line.includes('--workspace'), line);
});

test('a missing standard library or a failed pass fails the check with or without the option', (t) => {
  for (const options of [[], ['--other-systems']]) {
    const missing = run(t, options, { installed: others.slice(0, 2) });
    strictEqual(missing.status, 1, options.join(' '));
    match(missing.stdout, /Not checked: x86_64-pc-windows-msvc\./);
    ok(!missing.targets.includes('x86_64-pc-windows-msvc'));
    const failed = run(t, options, { failing: 'x86_64-apple-darwin' });
    strictEqual(failed.status, 1, options.join(' '));
    match(failed.stderr, /Clippy failed for macOS on Intel \(x86_64-apple-darwin\)\./);
    // The systems after the failed one are still read, so one run shows every refusal.
    ok(failed.targets.includes('x86_64-pc-windows-msvc'));
  }
});

test('the options can be combined, and anything else is refused before Cargo starts', (t) => {
  for (const options of [
    ['--other-systems', '--target-dir', 'elsewhere'],
    ['--target-dir', 'elsewhere', '--other-systems'],
  ]) {
    const { status, passes, targets } = run(t, options);
    strictEqual(status, 0, options.join(' '));
    deepStrictEqual(targets, others);
    for (const line of passes) match(line, / --target-dir \S+\/elsewhere /);
  }
  const whole = run(t, ['--target-dir', 'elsewhere']);
  strictEqual(whole.status, 0);
  strictEqual(whole.targets.length, 4);
  for (const options of [
    ['--others'],
    ['--other-systems', '--other-systems'],
    ['--target-dir'],
    ['--target-dir', '--other-systems'],
    ['--target-dir', ' '],
    ['--target-dir', 'a', '--target-dir', 'b'],
    ['elsewhere'],
  ]) {
    const { status, passes, stderr } = run(t, options);
    strictEqual(status, 1, options.join(' '));
    deepStrictEqual(passes, []);
    match(stderr, /^Usage: node scripts\/platform-clippy\.mjs \[--target-dir <folder>\] \[--other-systems\]\n$/);
  }
});
