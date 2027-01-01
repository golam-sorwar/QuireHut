import { test } from 'node:test';
import { execFileSync } from 'node:child_process';
import { deepEqual, match, ok } from 'node:assert/strict';
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import { affected, changedFiles, WEBSITE } from '../../scripts/affected.mjs';

function repository(t) {
  const root = mkdtempSync(join(tmpdir(), 'affected-'));
  t.after(() => rmSync(root, { recursive: true, force: true }));
  const files = {
    'Cargo.toml': '[workspace]\nmembers = ["crates/a"]\n',
    'crates/a/Cargo.toml': '[package]\nname = "ff-a"\n',
    'crates/a/src/lib.rs': 'pub mod words;\nmod quiet;\n#[path = "odd_name.rs"]\nmod odd;\n',
    'crates/a/src/words.rs': 'mod picture;\n#[cfg(test)]\nmod tests;\npub fn count_words() {}\n',
    'crates/a/src/words/picture.rs': 'fn inner() {}\n',
    'crates/a/src/words/tests.rs': '#[test]\nfn counts() {}\n',
    'crates/a/src/odd_name.rs': '#[test]\nfn odd() {}\n',
    'crates/a/src/quiet.rs': 'fn nothing() {}\n',
    'crates/a/tests/counting.rs': 'use ff_a::words::count_words;\nconst PAGE: &str = "tests/made/page.pdf";\n',
    'crates/a/tests/other.rs': 'fn main() {}\n',
    'crates/a/tests/made/page.pdf': '',
    'apps/desktop/src/lib/low.ts': '',
    'apps/desktop/src/View.vue': "import { low } from '@/lib/low';",
    'apps/desktop/tests/low.test.ts': "import { low } from '@/lib/low';",
    'apps/desktop/tests/view.test.ts': "import View from '@/View.vue';",
    'scripts/tool': '',
    'tests/fixtures/tool.test.mjs': "new URL('../../scripts/tool', import.meta.url)",
    'tests/fixtures/plain.test.mjs': '// a tool in a sentence',
  };
  for (const [file, text] of Object.entries(files)) {
    mkdirSync(join(root, dirname(file)), { recursive: true });
    writeFileSync(join(root, file), text);
  }
  return (...changed) => {
    const { light, heavy } = affected(root, changed, { small: false });
    return [...light, ...heavy].map((s) => s.run.join(' ')).filter((run) => /test|vitest/.test(run));
  };
}

test('a Rust file runs the tests of its module and the suites that use it', (t) => {
  const tests = repository(t);
  const cargo = 'cargo test --locked -p ff-a';
  deepEqual(tests('crates/a/src/words.rs'), [`${cargo} --lib -- words::`, `${cargo} --test counting`]);
  // A file without tests of its own goes to the module around it, and one with another name keeps its module.
  deepEqual(tests('crates/a/src/words/picture.rs'), [`${cargo} --lib -- words::`]);
  deepEqual(tests('crates/a/src/odd_name.rs'), [`${cargo} --lib -- odd::`]);
  deepEqual(tests('crates/a/tests/made/page.pdf'), [`${cargo} --test counting`]);
});

test('what cannot be narrowed runs the whole package, never nothing', (t) => {
  const tests = repository(t);
  for (const file of ['crates/a/src/gone.rs', 'crates/a/Cargo.toml', 'crates/a/build.rs'])
    deepEqual(tests(file), ['cargo test --locked -p ff-a'], file);
  deepEqual(tests('crates/a/src/quiet.rs'), ['cargo test --locked -p ff-a --lib']);
});

test('a file that no check uses is named, and the website is not taken for checked', (t) => {
  const root = mkdtempSync(join(tmpdir(), 'alone '));
  t.after(() => rmSync(root, { recursive: true, force: true }));
  mkdirSync(join(root, 'tests/fixtures'), { recursive: true });
  writeFileSync(join(root, 'tests/fixtures/tool.test.mjs'), "'../../scripts/tool.mjs'");
  writeFileSync(join(root, 'Cargo.toml'), '[workspace]\nmembers = []\n');
  const notes = (...files) => affected(root, files, { small: false }).notes;
  deepEqual(notes('scripts/tool.mjs', 'README.md', 'tests/ui/flows/open.mjs').filter((n) => n.startsWith('No check')), []);
  deepEqual(notes('scripts/tool.mjs', 'tests/ui/app.mjs', 'rustfmt.toml'), [
    'No check here uses tests/ui/app.mjs, rustfmt.toml. Try what it does.',
  ]);
  deepEqual(notes('docs/.vitepress/config.mjs', 'docs/help.md'), [WEBSITE]);
});

test('a page file runs its nearest tests, and a script the tests that name its path', (t) => {
  const tests = repository(t);
  deepEqual(tests('apps/desktop/src/lib/low.ts'), ['pnpm exec vitest run tests/low.test.ts']);
  deepEqual(tests('apps/desktop/src/View.vue'), ['pnpm exec vitest run tests/view.test.ts']);
  deepEqual(tests('scripts/tool'), ['node --test tests/fixtures/tool.test.mjs']);
  ok(!tests('tests/fixtures/plain.test.mjs').join().includes('tool.test'));
});

test('one nextest run names the programs at the top, so that libraries keep their features', (t) => {
  const root = mkdtempSync(join(tmpdir(), 'affected-next-'));
  t.after(() => rmSync(root, { recursive: true, force: true }));
  const files = {
    'Cargo.toml': '[workspace]\nmembers = ["crates/low", "crates/pdf", "crates/worker", "crates/cli"]\n',
    'crates/low/Cargo.toml': '[package]\nname = "ff-low"\n',
    'crates/low/src/lib.rs': '#[test]\nfn a() {}\n',
    'crates/pdf/Cargo.toml': '[package]\nname = "ff-pdf"\n[dependencies]\nff-low = { path = "../low" }\n',
    'crates/pdf/src/lib.rs': '#[test]\nfn b() {}\n',
    'crates/pdf/tests/pages.rs': '#[test]\nfn c() {}\n',
    'crates/worker/Cargo.toml': '[package]\nname = "ff-worker"\n[dependencies]\nff-pdf = { path = "../pdf" }\n',
    'crates/worker/src/lib.rs': '#[test]\nfn d() {}\n',
    'crates/cli/Cargo.toml': '[package]\nname = "ff-cli"\n[dependencies]\nff-low = { path = "../low" }\n',
    'crates/cli/src/main.rs': 'fn main() {}\n',
  };
  for (const [file, text] of Object.entries(files)) {
    mkdirSync(join(root, dirname(file)), { recursive: true });
    writeFileSync(join(root, file), text);
  }
  const run = (changed, more) => {
    const { heavy } = affected(root, changed, { small: false, nextest: true, ...more });
    return heavy.map((s) => s.run.slice(s.run.indexOf('--locked') + 1).join(' '));
  };
  const top = '-p ff-worker -p ff-cli --features ff-worker/heif';
  deepEqual(run(['crates/pdf/tests/pages.rs']), [`-p ff-pdf ${top} --test pages --no-tests=pass -E (package(=ff-pdf) & (binary(=pages)))`]);
  deepEqual(run(['crates/low/src/lib.rs']), ['-p ff-low --lib --no-tests=pass -E (package(=ff-low) & kind(lib))']);
  // What cannot be narrowed still runs every target of the package.
  match(run(['crates/pdf/build.rs'])[0], /--lib --test pages .*kind\(lib\)\) \| .*binary\(=pages\)/);
  ok(!run(['crates/pdf/src/lib.rs'], { heif: false })[0].includes('heif'));
});

test('every kind of change counts, also where the history ends early', (t) => {
  const root = mkdtempSync(join(tmpdir(), 'affected-git-'));
  t.after(() => rmSync(root, { recursive: true, force: true }));
  const git = (...args) =>
    execFileSync('git', ['-c', 'user.name=T', '-c', 'user.email=t@example.test', '-c', 'commit.gpgsign=false', ...args], {
      cwd: root,
      encoding: 'utf8',
      stdio: ['ignore', 'pipe', 'ignore'],
    });
  const put = (name, text = name) => writeFileSync(join(root, name), text);
  git('init', '-q', '-b', 'main');
  for (const name of ['same', 'edited', 'staged', 'gone', 'old name']) put(name, `${name}\n`.repeat(20));
  git('add', '.');
  git('commit', '-qm', 'one');
  git('checkout', '-qb', 'work/x');
  put('committed');
  git('add', '.');
  git('commit', '-qm', 'two');
  put('edited');
  put('staged');
  git('add', 'staged');
  rmSync(join(root, 'gone'));
  git('mv', 'old name', 'new näme');
  put('untracked');
  const now = ['edited', 'gone', 'new näme', 'old name', 'staged', 'untracked'];
  deepEqual(changedFiles(root), { files: ['committed', ...now], note: '' });
  deepEqual(changedFiles(root, 'HEAD').files, now);
  // Without a common commit the other side itself is compared, and the person is told.
  git('checkout', '-q', '--orphan', 'apart');
  git('commit', '-qm', 'three');
  const apart = changedFiles(root);
  ok(['committed', 'edited', 'gone', 'untracked'].every((f) => apart.files.includes(f)), apart.files.join());
  match(apart.note, /history here does not reach/);
  git('branch', '-D', 'main');
  deepEqual(changedFiles(root).files, ['edited', 'gone', 'untracked']);
  match(changedFiles(root).note, /no main branch/);
});
