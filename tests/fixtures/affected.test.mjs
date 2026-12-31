import { test } from 'node:test';
import { deepEqual, ok } from 'node:assert/strict';
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import { affected } from '../../scripts/affected.mjs';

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

test('a page file runs its nearest tests, and a script the tests that name its path', (t) => {
  const tests = repository(t);
  deepEqual(tests('apps/desktop/src/lib/low.ts'), ['pnpm exec vitest run tests/low.test.ts']);
  deepEqual(tests('apps/desktop/src/View.vue'), ['pnpm exec vitest run tests/view.test.ts']);
  deepEqual(tests('scripts/tool'), ['node --test tests/fixtures/tool.test.mjs']);
  ok(!tests('tests/fixtures/plain.test.mjs').join().includes('tool.test'));
});

test('ff-worker gets the heif feature only, nextest keeps doctests, and --flows runs browser workflows', (t) => {
  const root = mkdtempSync(join(tmpdir(), 'affected-opts-'));
  t.after(() => rmSync(root, { recursive: true, force: true }));
  const files = {
    'Cargo.toml': '[workspace]\nmembers = ["crates/a", "crates/worker"]\n',
    'crates/a/Cargo.toml': '[package]\nname = "ff-a"\n',
    'crates/a/src/lib.rs': '#[test]\nfn a() {}\n',
    'crates/worker/Cargo.toml': '[package]\nname = "ff-worker"\n',
    'crates/worker/src/lib.rs': '#[test]\nfn w() {}\n',
    'tests/ui/flows/sample.mjs': 'export default async function sample() {}\n',
  };
  for (const [file, text] of Object.entries(files)) {
    mkdirSync(join(root, dirname(file)), { recursive: true });
    writeFileSync(join(root, file), text);
  }
  const cmds = (changed, opts) => affected(root, changed, { small: false, ...opts }).heavy.map((s) => s.run.join(' '));
  deepEqual(cmds(['crates/a/src/lib.rs'], { nextest: false }), ['cargo test --locked -p ff-a --lib']);
  deepEqual(cmds(['crates/worker/src/lib.rs'], { nextest: false }), [
    'cargo test --locked -p ff-worker --features ff-worker/heif --lib',
  ]);
  deepEqual(cmds(['crates/worker/src/lib.rs'], { nextest: true }), [
    'cargo nextest run --config-file .github/nextest.toml --locked -p ff-worker --features ff-worker/heif --lib',
    'cargo test --locked -p ff-worker --features ff-worker/heif --doc',
  ]);
  deepEqual(cmds(['crates/a/src/lib.rs'], { nextest: true }), [
    'cargo nextest run --config-file .github/nextest.toml --locked -p ff-a --lib',
    'cargo test --locked -p ff-a --doc',
  ]);
  deepEqual(cmds(['tests/ui/flows/sample.mjs'], { flows: false }), []);
  deepEqual(cmds(['tests/ui/flows/sample.mjs'], { flows: true }), ['node tests/ui/run.mjs sample']);
});
