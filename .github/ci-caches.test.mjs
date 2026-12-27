import { deepStrictEqual, doesNotMatch, match, rejects, strictEqual } from 'node:assert';
import { spawnSync } from 'node:child_process';
import { chmodSync, existsSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { delimiter, join } from 'node:path';
import { test } from 'node:test';
import { readCaches, replaced } from './ci-caches.mjs';

const now = Date.parse('2026-12-28T12:00:00Z');
const minute = 60_000;
const ago = (minutes) => new Date(now - minutes * minute).toISOString();
const profile = 'ed905ee380eec3703966';
const prefix = `v0-rust-ci-test-windows-2022-base-${profile}-Windows_NT-x64-577086e9`;
let next = 1;
const entry = (key, minutes, more = {}) => ({
  id: next++,
  key,
  ref: 'refs/heads/main',
  version: 'a'.repeat(64),
  size_in_bytes: 1000,
  created_at: ago(minutes),
  last_accessed_at: ago(minutes),
  ...more,
});
const ids = (entries) => entries.map((e) => e.id);

/** Answers like GitHub: pages of at most 100 entries with the number of all of them. */
const pages = (entries, change = (page) => page) => {
  const asked = [];
  const get = async (path) => {
    asked.push(path);
    const query = new URL(path, 'https://example.test/').searchParams;
    const [size, page] = [Number(query.get('per_page')), Number(query.get('page'))];
    return change({ total_count: entries.length, actions_caches: entries.slice((page - 1) * size, page * size) }, page);
  };
  return { asked, get };
};

test('an older entry goes once a newer one with the same prefix is on main', () => {
  const old = entry(`${prefix}-c37131eb`, 900);
  const older = entry(`${prefix}-11111111`, 2000);
  const fresh = entry(`${prefix}-65478ec9`, 5);
  deepStrictEqual(ids(replaced([old, fresh, older], now)).sort(), [old.id, older.id].sort());
});

test('the only entry of a prefix stays, however old it is', () => {
  const eight = [
    `v0-rust-ci-test-macos-15-base-${profile}-Darwin-arm64-5d293c24-65478ec9`,
    `v0-rust-ci-test-windows-2022-base-${profile}-Windows_NT-x64-577086e9-65478ec9`,
    `v0-rust-ci-test-ubuntu-24.04-heif-${profile}-Linux-x64-5e93f767-65478ec9`,
    `v0-rust-ci-lint-windows-2022-base-${profile}-Windows_NT-x64-577086e9-65478ec9`,
    'v0-rust-linux-x64-build-Linux-x64-e24c7776-65478ec9',
    'v0-rust-windows-x64-build-windows-Windows_NT-x64-30b89c02-65478ec9',
    'v0-rust-macos-apple-silicon-build-Darwin-arm64-ee4b2055-65478ec9',
    'v0-rust-macos-intel-build-Darwin-x64-7b150cba-65478ec9',
  ].map((key, i) => entry(key, 9000 + i));
  deepStrictEqual(replaced(eight, now), []);
  // A newer entry for one of them replaces that one alone.
  const fresh = entry(eight[1].key.replace('65478ec9', '0123abcd'), 5);
  deepStrictEqual(ids(replaced([...eight, fresh], now)), [eight[1].id]);
});

test('another prefix, system, branch or layout is never touched', () => {
  const fresh = entry(`${prefix}-65478ec9`, 5);
  for (const other of [
    entry(`${prefix.replace('577086e9', '99999999')}-c37131eb`, 900),
    entry(`${prefix.replace(profile, '0'.repeat(20))}-c37131eb`, 900),
    entry(`${prefix.replace('windows-2022', 'windows-2025')}-c37131eb`, 900),
    entry(`${prefix.replace('Windows_NT-x64', 'Windows_NT-arm64')}-c37131eb`, 900),
    entry(`${prefix.replace('Windows_NT-x64', 'Linux-x64')}-c37131eb`, 900),
    entry(`${prefix}-extra-c37131eb`, 900),
    entry(`${prefix}-c37131eb`, 900, { ref: 'refs/pull/7/merge' }),
    entry(`${prefix}-c37131eb`, 900, { ref: 'refs/heads/work/other' }),
    entry(`${prefix}-c37131eb`, 900, { version: 'b'.repeat(64) }),
  ])
    deepStrictEqual(replaced([other, fresh], now), [], other.key);
  // A newer entry elsewhere does not make the one on main old.
  const main = entry(`${prefix}-c37131eb`, 900);
  deepStrictEqual(replaced([main, entry(`${prefix}-65478ec9`, 5, { ref: 'refs/pull/7/merge' })], now), []);
});

test('lint and test entries are never mixed', () => {
  const lint = prefix.replace('ci-test', 'ci-lint');
  deepStrictEqual(replaced([entry(`${lint}-c37131eb`, 900), entry(`${prefix}-65478ec9`, 5)], now), []);
  deepStrictEqual(replaced([entry(`${prefix}-c37131eb`, 900), entry(`${lint}-65478ec9`, 5)], now), []);
});

test('only Rust entries are cleaned, never an engine or a package store', () => {
  const hash = (c) => c.repeat(64);
  for (const start of [
    'media-linux-x64-',
    'ocr-windows-2022-',
    'model-data-',
    'node-cache-Linux-x64-pnpm-',
    'nextest-',
    'v0-rust-',
  ])
    deepStrictEqual(replaced([entry(start + hash('a'), 900), entry(start + hash('b'), 5)], now), [], start);
});

test('an entry that a run has just read stays for now, and two of the same moment both stay', () => {
  const busy = entry(`${prefix}-c37131eb`, 900, { last_accessed_at: ago(3) });
  const fresh = entry(`${prefix}-65478ec9`, 5);
  deepStrictEqual(replaced([busy, fresh], now), []);
  deepStrictEqual(ids(replaced([busy, fresh], now + 20 * minute)), [busy.id]);
  deepStrictEqual(replaced([entry(`${prefix}-c37131eb`, 60), entry(`${prefix}-65478ec9`, 60)], now), []);
});

test('more than 100 entries are read, in an order that does not change meanwhile', async () => {
  const many = Array.from({ length: 230 }, (_, i) => entry(`other-${i}`, 900));
  const { get, asked } = pages(many);
  strictEqual((await readCaches(get)).length, 230);
  strictEqual(asked.length, 3);
  for (const path of asked) match(path, /per_page=100&sort=created_at&direction=asc&page=\d$/);
});

test('an incomplete or damaged answer is refused', async () => {
  const many = Array.from({ length: 130 }, (_, i) => entry(`other-${i}`, 900));
  const broken = (more) => (page) => ({
    ...page,
    actions_caches: [{ ...page.actions_caches[0], ...more }, ...page.actions_caches.slice(1)],
  });
  for (const change of [
    (page, n) => (n === 2 ? { ...page, actions_caches: [] } : page),
    (page, n) => (n === 2 ? { ...page, actions_caches: page.actions_caches.slice(1) } : page),
    (page, n) => (n === 2 ? { ...page, total_count: 129 } : page),
    (page) => ({ ...page, actions_caches: many.slice(0, 65) }),
    (page) => ({ actions_caches: page.actions_caches }),
    (page) => ({ total_count: page.total_count }),
    (page) => ({ ...page, total_count: 1e9 }),
    () => null,
    broken({ id: '7' }),
    broken({ ref: undefined }),
    broken({ version: '' }),
    broken({ created_at: 'soon' }),
    broken({ last_accessed_at: null }),
    broken({ size_in_bytes: -1 }),
  ])
    await rejects(readCaches(pages(many, change).get), /list of caches/);
});

/** Runs the program with a stand-in for gh that keeps what it is asked. */
function program(t, answer, more = {}) {
  const dir = mkdtempSync(join(tmpdir(), 'caches & '));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  writeFileSync(join(dir, 'answer.json'), typeof answer === 'string' ? answer : JSON.stringify(answer));
  writeFileSync(
    join(dir, 'gh'),
    `#!/bin/sh
echo "$*" >> "$ASKED"
case "$*" in
  *DELETE*) [ -z "$REFUSE" ] || { echo "secret detail" >&2; exit 1; } ;;
  *) cat "$ANSWER" ;;
esac
`,
  );
  chmodSync(join(dir, 'gh'), 0o700);
  const env = {
    ...process.env,
    PATH: dir + delimiter + process.env.PATH,
    ANSWER: join(dir, 'answer.json'),
    ASKED: join(dir, 'asked'),
    GITHUB_REPOSITORY: 'golam-sorwar/QuireHut',
    GITHUB_REF: 'refs/heads/main',
    GITHUB_EVENT_NAME: 'workflow_dispatch',
    GITHUB_STEP_SUMMARY: join(dir, 'summary'),
    ...more,
  };
  const result = spawnSync(process.execPath, ['.github/ci-caches.mjs'], { env, encoding: 'utf8' });
  const read = (name) => (existsSync(join(dir, name)) ? readFileSync(join(dir, name), 'utf8') : '');
  return { status: result.status, said: result.stdout + result.stderr, asked: read('asked'), summary: read('summary') };
}
const old = (minutes) => new Date(Date.now() - minutes * minute).toISOString();
const live = (key, minutes, size = 1e9) =>
  entry(key, 0, { created_at: old(minutes), last_accessed_at: old(minutes), size_in_bytes: size });

test('the replaced entry is deleted by its number and the summary shows what is found and missing', (t) => {
  const before = live(`${prefix}-c37131eb`, 900, 2e9);
  const list = [before, live(`${prefix}-65478ec9`, 5, 3e9), live('media-linux-x64-1', 50, 5e8), live('something', 50, 1e8)];
  const expected = { EXPECTED_RUST: `${prefix}-\nmedia-linux-x64-1\n\n`, EXPECTED_OCR: '  ocr-windows-2022-9  ' };
  const { status, asked, summary, said } = program(t, { total_count: 4, actions_caches: list }, expected);
  strictEqual(status, 0);
  deepStrictEqual(asked.match(/.*DELETE.*/g), [`api --method DELETE repos/golam-sorwar/QuireHut/actions/caches/${before.id}`]);
  match(summary, /1 replaced Rust entry was deleted/);
  match(summary, /\| found \| 3\.00 GB \| v0-rust-ci-test-windows-2022/);
  match(summary, /\| found \| 0\.50 GB \| media-linux-x64-1 \|/);
  match(summary, /\| missing \| – \| ocr-windows-2022-9 \|/);
  match(summary, /3 entries, 3\.60 GB/);
  doesNotMatch(said + summary, /::notice::/);
});

test('a notice appears above 8.5 GB and not at it', (t) => {
  const list = (size) => ({ total_count: 1, actions_caches: [live(`${prefix}-65478ec9`, 5, size)] });
  doesNotMatch(program(t, list(8.5e9)).said, /::notice::/);
  const { said, summary } = program(t, list(8.5e9 + 1));
  match(said, /::notice::.*8\.50 GB/);
  match(summary, /limit of 10 GB/);
});

test('nothing is deleted without a complete list, and that never fails the run', (t) => {
  const two = [live(`${prefix}-c37131eb`, 900), live(`${prefix}-65478ec9`, 5)];
  for (const answer of [{ total_count: 3, actions_caches: two }, { message: 'Not Found' }, 'no JSON', '']) {
    const { status, asked, said } = program(t, answer);
    strictEqual(status, 0);
    doesNotMatch(asked, /DELETE/);
    match(said, /::warning::/);
  }
});

test('a refused deletion is a warning without its details', (t) => {
  const list = { total_count: 2, actions_caches: [live(`${prefix}-c37131eb`, 900), live(`${prefix}-65478ec9`, 5)] };
  const { status, said, summary } = program(t, list, { REFUSE: '1' });
  strictEqual(status, 0);
  match(said, /::warning::/);
  doesNotMatch(said, /secret detail/);
  match(summary, /2 entries, 2\.00 GB/);
});

test('a run outside main does not even ask', (t) => {
  for (const more of [
    { GITHUB_REF: 'refs/pull/7/merge', GITHUB_EVENT_NAME: 'pull_request' },
    { GITHUB_REF: 'refs/heads/work/other' },
    { GITHUB_EVENT_NAME: 'pull_request' },
    { GITHUB_REPOSITORY: 'someone/QuireHut' },
  ]) {
    const { status, asked } = program(t, { total_count: 0, actions_caches: [] }, more);
    strictEqual(status, 0);
    strictEqual(asked, '');
  }
});
