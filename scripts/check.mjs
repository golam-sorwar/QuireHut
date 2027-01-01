#!/usr/bin/env node
// The check while you work: `node scripts/check.mjs`. It compiles and lints what you changed and runs no tests.
//
//   node scripts/check.mjs [--tests | --all] [--base HEAD]
//
// --tests  also reads the code of the tests, and runs those nearest to the change, as scripts/affected.mjs names them.
// --all    everything for the end of a job, for the whole repository, with the lints for the other systems that this
//          computer can compile for. Browser workflows run last.
// --base   compares with another commit than the one where this branch left main. HEAD is what is not committed.
//
// It prints one line for each step and only the first error of a step. The complete output stays in a file.
import { spawn, spawnSync } from 'node:child_process';
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { parseArgs, stripVTControlCharacters } from 'node:util';
import { affected, changedFiles, hasHeif, hasNextest, machine, WEBSITE } from './affected.mjs';
import { systems, systemsOf } from './platforms.mjs';
import { browserBinaries } from '../tests/ui/workflows.mjs';

const root = resolve(dirname(fileURLToPath(import.meta.url)), '..');
const page = join(root, 'apps/desktop');
const flag = { type: 'boolean', default: false };
let values;
try {
  ({ values } = parseArgs({ options: { tests: flag, all: flag, base: { type: 'string' } } }));
  if (values.tests && values.all) throw new Error('Choose one of them.');
} catch (e) {
  console.error(`${e.message}\nUsage: node scripts/check.mjs [--tests | --all] [--base HEAD]`);
  process.exit(1);
}
const { all, tests } = values;
// The queue starts this program again, and a note is said once.
const say = (text) => process.env.QHEAVY_SAID || console.log(`note  ${text}`);
const { files: changed, note } = changedFiles(root, values.base);
if (note) say(note);

const has = (library) => spawnSync('pkg-config', ['--exists', library]).status === 0;
/** An agent in the cloud often has no library for the window. Everything else can still be checked. */
const windowless = process.platform === 'linux' && !has('webkit2gtk-4.1') ? ['--exclude', 'quirehut-desktop'] : [];
const touched = (pattern) => all || changed.some((f) => pattern.test(f));
const tool = (name) => join(page, 'node_modules', name);
/** Quick steps start together. The slow ones of a group do too, where there is memory for it. */
const quick = [['Rules', 'node', ['scripts/rules.mjs'], root]];
const slow = [];
const later = [];

if (touched(/^(AGENTS|CLAUDE|GEMINI|CONTRIBUTING)\.md$|^\.(agents|claude)\/|^\.github\/copilot/))
  quick.push(['Agent guide', 'node', ['scripts/check-agent-docs.mjs'], root]);

if (touched(/\.rs$|(^|\/)Cargo\.(toml|lock)$|^\.cargo\/|^apps\/desktop\/src-tauri\/.*\.json$/)) {
  // Lints differ between versions of Rust. Use the one that GitHub uses. Another version only reports what does not compile.
  const pinned = /rustup toolchain install (\d+\.\d+\.\d+)/.exec(
    readFileSync(join(root, '.github/workflows/ci.yml'), 'utf8'),
  )?.[1];
  const said = (command, args) => spawnSync(command, args, { cwd: root, encoding: 'utf8' }).stdout ?? '';
  const same = pinned && said('rustc', ['--version']).startsWith(`rustc ${pinned} `);
  const ready = same || (pinned && spawnSync('rustup', ['which', '--toolchain', pinned, 'cargo-clippy']).status === 0);
  const rust = ready && !same ? [`+${pinned}`] : [];
  if (pinned && !ready)
    say(`GitHub uses Rust ${pinned}. To get the same lints: rustup toolchain install ${pinned} --component clippy,rustfmt`);
  quick.push(['Rust format', 'cargo', [...rust, 'fmt', '--check'], root]);
  // One set of features for the whole workspace, as in .cargo/config.toml. Checking a package alone compiles its libraries again.
  const lint = ['clippy', '--locked', '--workspace', '--message-format=short'];
  if (tests || all) lint.push('--all-targets');
  if (hasHeif()) lint.push('--features', 'ff-worker/heif');
  else say('The code for HEIC pictures is left out, because libheif is not installed here.');
  lint.push(...windowless);
  if (windowless.length) say('The window is left out, because WebKitGTK is not installed here.');
  // The window is compiled with the built page. An empty folder is enough to read its code.
  mkdirSync(join(page, 'dist'), { recursive: true });
  slow.push(['Rust', 'cargo', [...rust, ...lint, ...(ready ? ['--', '-D', 'warnings'] : [])], root]);
  // On Linux the ordinary checks replace the container. Both Linux and macOS ship the live Browser.
  if (all && !windowless.length && ['linux', 'darwin'].includes(process.platform)) {
    const preview = ['--features', 'quirehut-desktop/project-preview'];
    later.push(
      ['Browser lint', 'cargo', [...rust, ...lint, ...preview, ...(ready ? ['--', '-D', 'warnings'] : [])], root],
      [
        'Browser security tests',
        'cargo',
        [...rust, 'test', '--locked', '--workspace', '--bin', 'QuireHut', ...(hasHeif() ? ['--features', 'ff-worker/heif'] : []), ...preview, 'browser::'],
        root,
      ],
    );
  }
}

const own = changed
  .filter((f) => /^apps\/desktop\/(src|tests)\/.*\.(ts|vue|css|html)$/.test(f) && existsSync(join(root, f)))
  .map((f) => f.slice('apps/desktop/'.length));
if (
  touched(
    /^apps\/desktop\/((src|tests)\/.*\.(ts|vue|css|html|json)|package\.json|pnpm-lock\.yaml|tsconfig\.json|vite\.config\.ts)$/,
  )
) {
  if (!existsSync(join(page, 'node_modules'))) {
    console.error('The page needs its packages first: cd apps/desktop && pnpm install --frozen-lockfile');
    process.exit(1);
  }
  const styled = all ? ['src', 'tests'] : own;
  if (styled.length) quick.push(['Page format', 'node', [tool('prettier/bin/prettier.cjs'), '--check', ...styled], page]);
  // What was read before is kept beside the packages, so an unchanged file is not read again.
  const kept = ['--incremental', '--tsBuildInfoFile', 'node_modules/.cache/types.tsbuildinfo'];
  const types = ['--max-old-space-size=4096', tool('vue-tsc/bin/vue-tsc.js'), '--noEmit', ...(all ? [] : kept)];
  slow.push(['Page types', 'node', types, page]);
}

// Reading the code of another system takes minutes the first time, so it waits for the end of the job.
const others = [];
if (all) {
  for (const [id, { name, slow, ready, lint }] of Object.entries(systems)) {
    if (!lint) continue;
    const missing = slow ? 'too slow here' : ready();
    if (missing) say(`${name} is not read as a whole: ${missing}`);
    else others.push(id);
  }
} else if (systemsOf(changed).length)
  say('This code differs between systems. Before the job ends: node scripts/platforms.mjs lint --changed');

if (all) {
  if (changed.some((f) => f.startsWith('docs/'))) say(WEBSITE);
  quick.push(['Notices', 'node', ['scripts/notices.mjs', '--check'], root]);
  later.push(
    ['Lints for other systems', 'node', ['scripts/platform-clippy.mjs', '--other-systems'], root],
    ...others.map((id) => [
      `Lints for ${systems[id].name}, whole workspace`,
      'node',
      ['scripts/platforms.mjs', 'lint', id],
      root,
    ]),
    ['Scripts', 'node', ['--test', '.github/*.test.mjs', 'tests/fixtures/*.test.mjs'], root],
    ['Page build', 'node', [tool('vite/bin/vite.js'), 'build'], page],
    process.platform === 'win32'
      ? ['Build and tests', 'cmd', ['/c', 'scripts\\test.cmd'], root]
      : ['Build and tests', 'sh', ['scripts/test.sh'], root],
    ['Browser workflows', 'node', ['tests/ui/run.mjs'], root],
  );
} else if (tests) {
  const { light, heavy, notes, flows } = affected(root, changed, { nextest: hasNextest(), heif: hasHeif() });
  const again = /^(cargo fmt|pnpm exec prettier|pnpm exec vue-tsc|node scripts\/rules)/;
  // Windows starts no "pnpm" without a shell, so the program behind it is started itself.
  const direct = (run) =>
    run.slice(0, 3).join(' ') === 'pnpm exec vitest' ? ['node', tool('vitest/vitest.mjs'), ...run.slice(3)] : run;
  const named = ({ run, cwd }) => {
    const [program, ...args] = direct(run);
    return [`Tests: ${run.join(' ').slice(0, 90)}`, program, args, join(root, cwd ?? '')];
  };
  const other = ({ run }) => !again.test(run.join(' '));
  // Tests of scripts wait for no build.
  slow.push(...light.filter(other).map(named));
  later.push(...heavy.filter(other).map(named));
  // A workflow drives the programs and the page that were built last.
  if (flows.length)
    later.push(
      [
        'Programs',
        'cargo',
        ['build', '--locked', '--workspace', ...windowless, ...browserBinaries, ...(hasHeif() ? ['--features', 'ff-worker/heif'] : [])],
        root,
      ],
      ['Page build', 'node', [tool('vite/bin/vite.js'), 'build'], page],
      ['Workflows', 'node', ['tests/ui/run.mjs', ...flows], root],
    );
  for (const n of notes.filter((n) => !n.startsWith('After cargo all'))) say(n);
}

// One heavy job at a time for every checkout and agent, where memory is short. The queue starts this program again.
if (slow.length + later.length && machine.shared && !process.env.QHEAVY_HELD) {
  const { status } = spawnSync('bash', [join(root, 'scripts/heavy'), process.execPath, ...process.argv.slice(1)], {
    stdio: 'inherit',
    env: { ...process.env, QHEAVY_SAID: '1' },
  });
  process.exit(status ?? 1);
}

const logs = mkdtempSync(join(tmpdir(), 'quirehut-check-'));
const env = { ...process.env, FF_UI_WORKERS: process.env.FF_UI_WORKERS || String(machine.workers) };
// While someone works, a part of the random edits is enough. The complete run and CI make all 500.
if (!all) env.P1_SEQS ??= '100';
let failed = 0;
function step([name, command, args, cwd], index) {
  const began = Date.now();
  return new Promise((done) => {
    const parts = [];
    const child = spawn(command, args, { cwd, env, stdio: ['ignore', 'pipe', 'pipe'] });
    child.stdout.on('data', (b) => parts.push(b));
    child.stderr.on('data', (b) => parts.push(b));
    child.on('error', (e) => parts.push(Buffer.from(`error: ${e.message}\n`)));
    child.on('close', (code) => {
      const seconds = ((Date.now() - began) / 1000).toFixed(1);
      if (code === 0) {
        console.log(`ok    ${name}  ${seconds} s`);
        return done();
      }
      failed++;
      const text = stripVTControlCharacters(Buffer.concat(parts).toString());
      const log = join(logs, `${index}-${name.replace(/\W+/g, '-').slice(0, 40)}.txt`);
      writeFileSync(log, text);
      const lines = text.split(/\r?\n/).filter((l) => l.trim());
      const at = lines.findIndex((l) =>
        /\berror(?:\[\w+\])?:|error TS\d|^Diff in |^\[warn\]|^- |panicked at|^\s*(FAIL|✖|not ok)\b/.test(l),
      );
      // Without a line that looks like an error, the end says most.
      const shown = at < 0 ? lines.slice(-12) : lines.slice(at, at + 12);
      console.error(`FAIL  ${name}  ${seconds} s\n${shown.map((l) => l.slice(0, 300)).join('\n')}\nEverything: ${log}`);
      done();
    });
  });
}
async function run(steps, together) {
  if (failed) return;
  if (together) await Promise.all(steps.map(step));
  else for (const s of steps) if (!failed) await step(s, steps.indexOf(s));
}

await run(quick, true);
await run(slow, !machine.small);
await run(later, false);
if (failed) process.exit(1);
rmSync(logs, { recursive: true, force: true });
console.log(
  all
    ? 'The complete local checks passed. Code for other systems was only read. scripts/platforms.mjs test runs what it can.'
    : `Checked ${changed.length} changed file(s). ${tests ? 'The nearest tests ran, not the complete set, with 100 instead of 500 random edits.' : 'No tests ran.'}`,
);
