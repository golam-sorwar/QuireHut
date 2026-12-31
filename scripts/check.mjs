#!/usr/bin/env node
// The check while you work: `node scripts/check.mjs`. It compiles and lints what you changed and runs no tests.
//
//   node scripts/check.mjs [--push]
//
// --push also reads the code of the tests, so that a changed function cannot break them unnoticed.
// It prints one line for each step and only the first error of a step. The complete output stays in a file.
import { execFileSync, spawnSync } from 'node:child_process';
import { existsSync, mkdirSync, mkdtempSync, readFileSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { stripVTControlCharacters } from 'node:util';

const root = resolve(dirname(fileURLToPath(import.meta.url)), '..');
const page = join(root, 'apps/desktop');
const options = process.argv.slice(2);
if (options.some((o) => o !== '--push')) {
  console.error('Usage: node scripts/check.mjs [--push]');
  process.exit(1);
}
const push = options.includes('--push');

const git = (...args) => execFileSync('git', args, { cwd: root, encoding: 'utf8', stdio: ['ignore', 'pipe', 'ignore'] });
const list = (text) => text.split('\0').filter(Boolean);
let base = 'HEAD';
try {
  base = git('merge-base', 'HEAD', 'origin/main').trim();
} catch {
  // A copy without the main branch compares with its last commit.
}
const changed = [
  ...new Set([
    ...list(git('diff', '--name-only', '--diff-filter=d', '-z', base)),
    ...list(git('ls-files', '--others', '--exclude-standard', '-z')),
  ]),
];

const has = (library) => spawnSync('pkg-config', ['--exists', library]).status === 0;
const steps = [['Rules', 'node', ['scripts/rules.mjs'], root]];

if (changed.some((f) => /\.rs$|(^|\/)Cargo\.(toml|lock)$|^\.cargo\/|^apps\/desktop\/src-tauri\/.*\.json$/.test(f))) {
  // Lints differ between versions of Rust. Use the one that GitHub uses. Another version only reports what does not compile.
  const pinned = /rustup toolchain install (\d+\.\d+\.\d+)/.exec(
    readFileSync(join(root, '.github/workflows/ci.yml'), 'utf8'),
  )?.[1];
  const ready = pinned && spawnSync('rustup', ['which', '--toolchain', pinned, 'cargo-clippy']).status === 0;
  const rust = ready ? [`+${pinned}`] : [];
  if (pinned && !ready)
    console.log(
      `note  GitHub uses Rust ${pinned}. To get the same lints: rustup toolchain install ${pinned} --component clippy,rustfmt`,
    );
  steps.push(['Rust format', 'cargo', [...rust, 'fmt', '--check'], root]);
  // One set of features for the whole workspace, as in .cargo/config.toml. Checking a package alone compiles its libraries again.
  const lint = ['clippy', '--locked', '--workspace', '--message-format=short'];
  if (push) lint.push('--all-targets');
  if (has('libheif')) lint.push('--features', 'ff-worker/heif');
  if (process.platform === 'linux' && !has('webkit2gtk-4.1')) {
    lint.push('--exclude', 'quirehut-desktop');
    console.log('note  The window is left out, because WebKitGTK is not installed here.');
  }
  // The window is compiled with the built page. An empty folder is enough to read its code.
  mkdirSync(join(page, 'dist'), { recursive: true });
  steps.push(['Rust', 'cargo', [...rust, ...lint, ...(ready ? ['--', '-D', 'warnings'] : [])], root]);
}

const own = changed
  .filter((f) => /^apps\/desktop\/(src|tests)\/.*\.(ts|vue|css|html)$/.test(f))
  .map((f) => f.slice('apps/desktop/'.length));
if (
  own.length ||
  changed.some((f) => /^apps\/desktop\/(package\.json|pnpm-lock\.yaml|tsconfig\.json|vite\.config\.ts)$/.test(f))
) {
  if (existsSync(join(page, 'node_modules'))) {
    const tool = (name) => join(page, 'node_modules', name);
    if (own.length) steps.push(['Page format', 'node', [tool('prettier/bin/prettier.cjs'), '--check', ...own], page]);
    steps.push(['Page types', 'node', ['--max-old-space-size=4096', tool('vue-tsc/bin/vue-tsc.js'), '--noEmit'], page]);
  } else {
    console.error('The page needs its packages first: cd apps/desktop && pnpm install --frozen-lockfile');
    process.exit(1);
  }
}

for (const [name, command, args, cwd] of steps) {
  const began = Date.now();
  const run = spawnSync(command, args, { cwd, encoding: 'utf8', maxBuffer: 256 * 1024 * 1024 });
  const seconds = ((Date.now() - began) / 1000).toFixed(1);
  if (run.status === 0) {
    console.log(`ok    ${name}  ${seconds} s`);
    continue;
  }
  const all = stripVTControlCharacters(run.error ? run.error.message : `${run.stdout}${run.stderr}`);
  const log = join(mkdtempSync(join(tmpdir(), 'quirehut-check-')), 'output.txt');
  writeFileSync(log, all);
  const lines = all.split(/\r?\n/).filter((l) => l.trim());
  const first = Math.max(
    0,
    lines.findIndex((l) => /\berror(?:\[\w+\])?:|error TS\d|^Diff in |^\[warn\]|^- /.test(l)),
  );
  console.error(`FAIL  ${name}  ${seconds} s`);
  console.error(
    lines
      .slice(first, first + 12)
      .map((l) => l.slice(0, 300))
      .join('\n'),
  );
  console.error(`Everything: ${log}`);
  process.exit(1);
}
console.log(`Checked ${changed.length} changed file(s). No tests ran.`);
