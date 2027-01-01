import { test } from 'node:test';
import { execFileSync, spawnSync } from 'node:child_process';
import { deepEqual, equal, match, notEqual, ok, throws } from 'node:assert/strict';
import { cpSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, symlinkSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { filesNow, linuxRecipe, systemsOf } from '../../scripts/platforms.mjs';

test('the Linux machine takes its versions and packages from the workflow', () => {
  const { RUST, NODE, PNPM, NEXTEST, PACKAGES } = linuxRecipe();
  for (const version of [RUST, NODE, PNPM, NEXTEST]) match(version, /^\d+(\.\d+)*$/);
  for (const name of ['libwebkit2gtk-4.1-dev', 'libheif-dev']) ok(PACKAGES.split(' ').includes(name), name);
  // A workflow that is written in another way must not leave a version out quietly.
  throws(() => linuxRecipe('jobs: {}'), /ci\.yml no longer has/);
});

test('only code that names a system asks for a check on it', () => {
  const files = {
    'crates/a/src/plain.rs': 'fn windows() {}\n// unix and windows differ\n',
    'crates/a/src/own.rs': 'fn a() {}\n#[cfg(windows)]\nfn b() {}\n',
    'crates/a/src/lib.rs': '#[cfg(windows)]\nmod engine;\npub mod battery;\nmod plain;\n',
    'crates/a/src/engine.rs': 'mod parts;\n',
    'crates/a/src/engine/parts.rs': 'fn c() {}\n',
    'crates/a/src/battery/mod.rs': '#[cfg(target_os = "linux")]\n#[path = "deep.rs"]\nmod deep;\nmod shared;\n',
    'crates/a/src/battery/deep.rs': 'fn d() {}\n',
    'crates/a/src/battery/shared.rs': 'fn e() {}\n',
    'crates/a/src/wide.rs': 'if cfg!(target_arch = "aarch64") {}\n',
    'crates/a/src/multi.rs': '#[cfg_attr(\n    target_env = "msvc",\n    path = "other.rs"\n)] mod other;\n',
    'crates/a/src/multi/other.rs': 'fn a() {}\n',
    'crates/a/src/live.rs': '#[cfg(feature = "project-preview")]\nfn open() {}\n',
  };
  const of = (...names) => systemsOf(names, (file) => files[file] ?? '');
  deepEqual(of('crates/a/src/plain.rs', 'docs/help.md', 'apps/desktop/src/App.vue', 'crates/a/src/deleted.rs'), []);
  deepEqual(of('crates/a/src/own.rs'), ['windows', 'linux']);
  // A file of one system often says so only where it is declared, or further up.
  for (const name of ['engine', 'engine/parts', 'battery/deep', 'multi', 'multi/other'])
    deepEqual(of(`crates/a/src/${name}.rs`), ['windows', 'linux'], name);
  deepEqual(of('crates/a/src/battery/shared.rs'), []);
  deepEqual(of('crates/a/src/live.rs'), ['linux']);
  const all = ['windows', 'mac-intel', 'mac', 'linux', 'linux-amd64'];
  for (const name of ['crates/a/src/wide.rs', 'Cargo.lock', 'crates/a/Cargo.toml', '.cargo/config.toml'])
    deepEqual(of(name), all, name);
  deepEqual(of('apps/desktop/src-tauri/tauri.windows.conf.json'), ['windows']);
});

test('a result counts only for exactly the same files, and looking for that changes nothing', (t) => {
  const root = mkdtempSync(join(tmpdir(), 'files now '));
  t.after(() => rmSync(root, { recursive: true, force: true }));
  const git = (...args) => execFileSync('git', args, { cwd: root, encoding: 'utf8' });
  git('init', '-q');
  writeFileSync(join(root, '.gitignore'), 'target\n');
  writeFileSync(join(root, 'a.rs'), 'fn a() {}\n');
  git('add', '.');
  const objects = () => readdirSync(join(root, '.git/objects'), { recursive: true }).length;
  const [first, count, status] = [filesNow(root), objects(), git('status', '--porcelain')];
  mkdirSync(join(root, 'target'));
  writeFileSync(join(root, 'target/built'), '');
  equal(filesNow(root), first);
  writeFileSync(join(root, 'a.rs'), 'fn b() {}\n');
  const edited = filesNow(root);
  notEqual(edited, first);
  writeFileSync(join(root, 'new.rs'), '');
  notEqual(filesNow(root), edited);
  rmSync(join(root, 'new.rs'));
  writeFileSync(join(root, 'a.rs'), 'fn a() {}\n');
  equal(filesNow(root), first);
  equal(objects(), count);
  equal(git('status', '--porcelain'), status);
});

test('an unknown system or task is refused before anything starts', () => {
  for (const words of [['lint', 'solaris'], ['publish'], ['run', 'linux'], ['run']]) {
    const { status, stderr } = spawnSync(process.execPath, ['scripts/platforms.mjs', ...words], { encoding: 'utf8' });
    equal(status, 1, words.join(' '));
    match(stderr, /^Usage: node scripts\/platforms\.mjs/);
  }
});

test('setting up never replaces engines that belong to another checkout', (t) => {
  const work = mkdtempSync(join(tmpdir(), 'linked engines '));
  t.after(() => rmSync(work, { recursive: true, force: true }));
  const [first, second] = ['first', 'second'].map((name) => join(work, name));
  const mark = join(first, 'vendor/pdfium/.digest');
  mkdirSync(join(first, 'vendor/pdfium'), { recursive: true });
  writeFileSync(mark, 'theirs');
  for (const root of [first, second]) {
    cpSync('packaging/engines.json', join(root, 'packaging/engines.json'));
    for (const name of ['setup', 'download']) cpSync(`scripts/${name}.mjs`, join(root, `scripts/${name}.mjs`));
  }
  writeFileSync(
    join(second, 'packaging/engines.json'),
    readFileSync('packaging/engines.json', 'utf8').replace(/"build": \d+/, '"build": 1'),
  );
  symlinkSync(join(first, 'vendor'), join(second, 'vendor'), 'junction');
  const { status, stderr } = spawnSync(process.execPath, [join(second, 'scripts/setup.mjs')], { encoding: 'utf8' });
  equal(status, 1);
  match(stderr, /link to another checkout/);
  equal(readFileSync(mark, 'utf8'), 'theirs');
});
