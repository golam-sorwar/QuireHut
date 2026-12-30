import { deepStrictEqual, ok, strictEqual } from 'node:assert';
import { execFileSync, spawnSync } from 'node:child_process';
import { chmodSync, mkdirSync, mkdtempSync, rmSync, symlinkSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { test } from 'node:test';
import { selectPackages } from './ci-packages.mjs';
import { selectTargets } from './ci-targets.mjs';

const scope = (paths, env = {}) =>
  execFileSync(process.execPath, ['.github/ci-scope.mjs'], {
    input: paths.join('\0') + '\0',
    encoding: 'utf8',
    env: { ...process.env, CI_DIFF_UNSAFE: 'false', ...env },
  });
const targets = (output) => output.split('\n').filter((line) => /^(os_targets|heavy)=/.test(line)).join(' ');

test('frontend routes run their tests on Linux after the Ubuntu preflight', () => {
  strictEqual(targets(scope(['apps/desktop/src/App.vue'])), 'os_targets=linux heavy=run');
  strictEqual(targets(scope(['apps/desktop/tests/home.test.ts'])), 'os_targets=linux heavy=run');
});

test('an unchecked diff, the ci:full label and more than 40 files keep every system', () => {
  strictEqual(targets(scope(['apps/desktop/src/App.vue'], { CI_DIFF_UNSAFE: '' })), 'os_targets=all heavy=run');
  strictEqual(targets(scope(['apps/desktop/src/App.vue'], { CI_DIFF_UNSAFE: 'true' })), 'os_targets=all heavy=run');
  strictEqual(targets(scope(['apps/desktop/src/App.vue'], { CI_FULL: 'true' })), 'os_targets=all heavy=run');
  const many = Array.from({ length: 41 }, (_, i) => `apps/desktop/src/view${i}.vue`);
  strictEqual(targets(scope(many)), 'os_targets=all heavy=run');
});

test('shared crate sources, platform-bound crates and their dependents keep every system', () => {
  for (const file of [
    'crates/core/src/ops.rs',
    'crates/resize/src/lib.rs',
    'crates/translate/src/lib.rs',
    'crates/broker/src/store.rs',
    'crates/cli/src/main.rs',
    'crates/cli/tests/data.rs',
    'crates/harness/src/main.rs',
    'crates/jobs/src/notes.rs',
  ])
    strictEqual(targets(scope([file])), 'os_targets=all heavy=run', file);
});

test('documentation, workflow and unknown paths keep every system', () => {
  for (const file of ['docs/index.md', 'README.md', '.github/workflows/ci.yml', 'scripts/setup.mjs', 'Cargo.lock'])
    strictEqual(targets(scope([file])), 'os_targets=all heavy=run', file);
  strictEqual(targets(scope([])), 'os_targets=all heavy=run');
});

// A small repository shows the narrow cases that the real workspace does not currently contain.
function fixture(t) {
  const dir = mkdtempSync(join(tmpdir(), 'targets-'));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  const git = (...args) => execFileSync('git', args, { cwd: dir, encoding: 'utf8', stdio: ['ignore', 'pipe', 'pipe'] }).trim();
  git('init', '-q', '-b', 'main');
  const write = (file, text) => {
    mkdirSync(join(dir, file, '..'), { recursive: true });
    writeFileSync(join(dir, file), text);
  };
  write('Cargo.toml', '[workspace]\nresolver = "2"\nmembers = ["crates/leaf", "crates/shared", "crates/user"]\n');
  for (const [name, deps] of [['leaf', ''], ['shared', ''], ['user', 'shared']])
    write(
      `crates/${name}/Cargo.toml`,
      `[package]\nname = "ff-${name}"\nversion = "0.1.0"\nedition = "2021"\n${deps ? `[dependencies]\nff-${deps} = { path = "../${deps}" }\n` : ''}`,
    );
  write('crates/leaf/src/lib.rs', 'pub fn a() -> u8 { 1 }\n');
  write('crates/leaf/tests/it.rs', '#[test]\nfn t() {}\n');
  write('crates/shared/src/lib.rs', 'pub fn b() -> u8 { 2 }\n');
  write('crates/shared/tests/it.rs', '#[test]\nfn t() {}\n');
  write('crates/user/src/lib.rs', 'pub fn c() -> u8 { ff_shared::b() }\n');
  write('docs/index.md', 'docs\n');
  execFileSync('cargo', ['generate-lockfile', '--offline'], { cwd: dir, stdio: 'ignore' });
  git('add', '-A');
  git('-c', 'user.name=T', '-c', 'user.email=t@example.invalid', 'commit', '-qm', 'base');
  return { dir, git, write };
}

const fixtureTargets = (output) => output.split(' ').filter((part) => /^(os_targets|heavy)=/.test(part)).join(' ');
// The scope script reads the checkout it belongs to, so the fixture calls the selection directly.
const select = (dir, paths, options = {}) => {
  const packages = selectPackages(paths, dir) || 'none';
  const chosenTargets = selectTargets(paths, { route: 'full', app: true, packages }, dir, options);
  return `packages=${packages} os_targets=${chosenTargets.os_targets} heavy=${chosenTargets.heavy}`;
};

test('a leaf crate and the tests of a shared platform-free crate run on Linux alone', (t) => {
  const { dir } = fixture(t);
  strictEqual(fixtureTargets(select(dir, ['crates/leaf/src/lib.rs'])), 'os_targets=linux heavy=skip');
  strictEqual(fixtureTargets(select(dir, ['crates/leaf/tests/it.rs'])), 'os_targets=linux heavy=skip');
  strictEqual(fixtureTargets(select(dir, ['crates/shared/tests/it.rs'])), 'os_targets=linux heavy=skip');
  // The sources of a shared crate stay on every system.
  strictEqual(fixtureTargets(select(dir, ['crates/shared/src/lib.rs'])), 'os_targets=all heavy=run');
});

test('platform code anywhere in the reached crates keeps every system', (t) => {
  const { dir, write } = fixture(t);
  write('crates/leaf/src/lib.rs', 'pub fn a() -> bool { cfg!(unix) }\n');
  strictEqual(fixtureTargets(select(dir, ['crates/leaf/src/lib.rs'])), 'os_targets=all heavy=run');
  write('crates/leaf/src/lib.rs', 'pub fn a() -> u8 { 1 }\n');
  write('crates/leaf/src/simd.rs', '#[cfg(target_arch = "x86_64")]\npub fn s() {}\n');
  strictEqual(fixtureTargets(select(dir, ['crates/leaf/tests/it.rs'])), 'os_targets=all heavy=run');
  write('crates/shared/src/lib.rs', '#[cfg(windows)]\npub fn w() {}\n');
  strictEqual(fixtureTargets(select(dir, ['crates/shared/tests/it.rs'])), 'os_targets=all heavy=run');
});

test('a dependent that is platform-bound keeps every system for the crate it depends on', (t) => {
  const { dir, write } = fixture(t);
  // user depends on shared, so a change in shared reaches user.
  write('crates/user/src/lib.rs', '#[cfg(target_os = "macos")]\npub fn m() {}\n');
  strictEqual(fixtureTargets(select(dir, ['crates/shared/tests/it.rs'])), 'os_targets=all heavy=run');
});

test('mixed changes with files outside the crates keep every system', (t) => {
  const { dir } = fixture(t);
  strictEqual(fixtureTargets(select(dir, ['crates/leaf/src/lib.rs', 'docs/index.md'])), 'os_targets=linux heavy=skip');
  const { dir: other } = fixture(t);
  writeFileSync(join(other, 'notes.txt'), 'x');
  strictEqual(fixtureTargets(select(other, ['crates/leaf/src/lib.rs', 'notes.txt'])), 'os_targets=all heavy=run');
});

test('the scope job marks deletions, mode changes, symbolic links and submodules as unsafe', (t) => {
  const dir = mkdtempSync(join(tmpdir(), 'raw diff '));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  const env = {
    ...process.env,
    GIT_AUTHOR_NAME: 'T',
    GIT_AUTHOR_EMAIL: 't@example.invalid',
    GIT_COMMITTER_NAME: 'T',
    GIT_COMMITTER_EMAIL: 't@example.invalid',
  };
  const git = (...args) => execFileSync('git', args, { cwd: dir, env, encoding: 'utf8' }).trim();
  git('init', '-q', '-b', 'main');
  writeFileSync(join(dir, 'a.txt'), 'a');
  writeFileSync(join(dir, 'b.txt'), 'b');
  git('add', '-A');
  git('commit', '-qm', 'base');
  const workflow = execFileSync('sed', ['-n', '/Only plain changes of regular files/,/export CI_DIFF_UNSAFE CI_FULL/p', '.github/workflows/ci.yml'], {
    encoding: 'utf8',
  })
    .split('\n')
    .map((line) => line.replace(/^ {12}/, ''))
    .join('\n');
  const unsafe = (base) =>
    execFileSync('bash', ['-c', `set -euo pipefail\nBASE=${base}\n${workflow}\necho "$CI_DIFF_UNSAFE"`], {
      cwd: dir,
      env: { ...env, RUNNER_TEMP: dir },
      encoding: 'utf8',
    }).trim();
  const commit = (change) => {
    change();
    git('add', '-A');
    git('commit', '-qm', 'change');
    return git('rev-parse', 'HEAD~1');
  };
  let base = commit(() => writeFileSync(join(dir, 'a.txt'), 'changed'));
  strictEqual(unsafe(base), 'false');
  base = commit(() => writeFileSync(join(dir, 'c.txt'), 'new'));
  strictEqual(unsafe(base), 'false');
  base = commit(() => chmodSync(join(dir, 'a.txt'), 0o755));
  strictEqual(unsafe(base), 'true');
  base = commit(() => rmSync(join(dir, 'b.txt')));
  strictEqual(unsafe(base), 'true');
  base = commit(() => symlinkSync('a.txt', join(dir, 'link')));
  strictEqual(unsafe(base), 'true');
  ok(workflow.includes('--no-renames --raw -z'));
});

test('the test matrix, the builds and the heavy steps read the scope outputs and fail closed', () => {
  const workflow = execFileSync('cat', ['.github/workflows/ci.yml'], { encoding: 'utf8' });
  ok(workflow.includes("(needs.scope.outputs.route == 'frontend' || needs.scope.outputs.os_targets == 'linux')"));
  ok(workflow.includes('os_targets=all\\nheavy=run'));
  // Default builds keep the workspace feature graph. Only the separate preview check selects one package.
  deepStrictEqual(
    [...workflow.matchAll(/cargo (?:build|test) --config \.github\/ci-profile\.toml --locked [^\n]+/g)].map((m) => m[0]),
    [
      'cargo build --config .github/ci-profile.toml --locked --workspace --timings $FEATURES',
      'cargo test --config .github/ci-profile.toml --locked --workspace --no-run $FEATURES',
      'cargo test --config .github/ci-profile.toml --locked -p quirehut-desktop --features quirehut-desktop/project-preview browser::',
    ],
  );
});
