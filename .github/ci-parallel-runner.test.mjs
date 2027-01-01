import { deepStrictEqual, match, ok, strictEqual, throws } from 'node:assert';
import { spawnSync } from 'node:child_process';
import { chmodSync, existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { test } from 'node:test';
import { fileURLToPath } from 'node:url';
import {
  allocate,
  detectResources,
  heavyMovesToIsolation,
  planTasks,
  readInputs,
  runParallel,
  withTemp,
} from './ci-parallel-runner.mjs';

const runnerScript = fileURLToPath(new URL('./ci-parallel-runner.mjs', import.meta.url));
const nextestToml = readFileSync(new URL('./nextest.toml', import.meta.url), 'utf8');
const GiB = 2 ** 30;
const budgetOf = (cpus, gib) => detectResources({ cpus, parallelism: cpus, totalmem: Math.round(gib * GiB), constrained: 0 }).budget;

test('the budget follows the processors and memory of each runner', () => {
  strictEqual(budgetOf(4, 16), 4, 'ubuntu-24.04');
  strictEqual(budgetOf(4, 16), 4, 'windows-2022');
  strictEqual(detectResources({ cpus: 3, parallelism: 3, totalmem: 7 * GiB, constrained: 0, os: 'macOS' }).budget, 3, 'macos-15');
  strictEqual(budgetOf(2, 16), 2);
  strictEqual(budgetOf(8, 3), 1);
  strictEqual(detectResources({ cpus: 4, parallelism: 4, totalmem: 16 * GiB, constrained: 7 * GiB }).budget, 3);
});

test('low budgets give the parallel Rust suite one thread, and larger budgets give it more', () => {
  deepStrictEqual(allocate({ os: 'Linux', budget: 2, browser: true }), { sequential: false, browserWorkers: 1, rustThreads: 1 });
  deepStrictEqual(allocate({ os: 'Linux', budget: 3, browser: true }), { sequential: false, browserWorkers: 2, rustThreads: 1 });
  deepStrictEqual(allocate({ os: 'Linux', budget: 4, browser: true }), { sequential: false, browserWorkers: 2, rustThreads: 2 });
  // Both units of a Mac go to the Rust tests. With one thread they took more than twice as long.
  strictEqual(allocate({ os: 'macOS', budget: 2, browser: false }).rustThreads, 2);
  strictEqual(allocate({ os: 'macOS', budget: 1, browser: false }).rustThreads, 1);
  // Tests that have the machine to themselves use every unit: the small checks beside them follow in seconds.
  strictEqual(allocate({ os: 'Windows', budget: 4, browser: false }).rustThreads, 4);
  strictEqual(allocate({ os: 'Windows', budget: 2, browser: false }).rustThreads, 2);
  strictEqual(allocate({ os: 'Windows', budget: 1, browser: false }).rustThreads, 1);
  strictEqual(allocate({ os: 'Linux', budget: 8, browser: false }).rustThreads, 4);
  strictEqual(allocate({ os: 'Linux', budget: 1, browser: true }).sequential, true);
});

test('the heavy-task limit test moves to Phase 4 whenever the parallel Rust suite has fewer than two threads', () => {
  for (const budget of [1, 2, 3]) {
    const linux = allocate({ os: 'Linux', budget, browser: true });
    strictEqual(linux.rustThreads, 1, `linux budget ${budget}`);
    strictEqual(heavyMovesToIsolation(linux.rustThreads), true);
  }
  strictEqual(heavyMovesToIsolation(allocate({ os: 'Linux', budget: 4, browser: true }).rustThreads), false);
  strictEqual(heavyMovesToIsolation(allocate({ os: 'Windows', budget: 2, browser: false }).rustThreads), false);
  strictEqual(heavyMovesToIsolation(allocate({ os: 'Windows', budget: 1, browser: false }).rustThreads), true);
  strictEqual(heavyMovesToIsolation(allocate({ os: 'macOS', budget: 2, browser: false }).rustThreads), false);
  strictEqual(heavyMovesToIsolation(allocate({ os: 'macOS', budget: 1, browser: false }).rustThreads), true);
});

function plan(system, { heavy = 'run', packages = 'all', part } = {}) {
  const inputs = readInputs({
    PACKAGES: packages,
    HEAVY: heavy,
    RUNNER_OS: system,
    FEATURES: system === 'Linux' ? '--features ff-worker/heif' : '',
    ...(part ? { PART: part } : {}),
  });
  const runner = { env: {}, work: '/tmp/qh-plan', resources: { cpu: 4, budget: 4 }, lists: { parallel: ['a'], isolated: ['b'] }, filters: {} };
  const allocation = allocate({
    os: system,
    budget: system === 'macOS' ? 2 : 4,
    browser: inputs.browser,
    rust: inputs.part !== 'browser',
  });
  return { ...planTasks(runner, inputs, allocation, true), allocation, inputs };
}

test('two Linux jobs share the tasks of one: none is left out and none runs twice', () => {
  const names = ({ parallel, isolated }) => [...parallel, ...isolated].map((task) => task.name).sort();
  for (const heavy of ['run', 'skip'])
    for (const packages of ['all', 'none', 'ff-pdf ff-cli']) {
      const whole = names(plan('Linux', { heavy, packages }));
      const rust = names(plan('Linux', { heavy, packages, part: 'rust' }));
      // Without the heavy steps no browser flow runs, and the job for them is refused rather than left empty.
      const browser = heavy === 'skip' ? [] : names(plan('Linux', { heavy, packages, part: 'browser' }));
      deepStrictEqual([...rust, ...browser].sort(), whole, `${heavy} ${packages}`);
      strictEqual(new Set([...rust, ...browser]).size, whole.length, 'no task in both parts');
    }
  const browser = plan('Linux', { part: 'browser' });
  deepStrictEqual(
    [...browser.parallel, ...browser.isolated].map((task) => task.name),
    ['Browser workflows', 'Studio browser workflow', 'Scrolling measurement'],
  );
  ok(!plan('Linux', { part: 'rust' }).parallel.some((task) => /browser/i.test(task.name)));
});

test('each part has the machine to itself: more browser workers, more Rust threads', () => {
  const browser = plan('Linux', { part: 'browser' });
  deepStrictEqual(browser.allocation, { sequential: false, browserWorkers: 3, rustThreads: 0 });
  strictEqual(browser.parallel[0].weight, 3);
  strictEqual(browser.inputs.rust, false);
  const rust = plan('Linux', { part: 'rust' });
  deepStrictEqual(rust.allocation, { sequential: false, browserWorkers: 0, rustThreads: 4 });
  strictEqual(rust.inputs.browser, false);
  strictEqual(rust.inputs.browserCacheHit, 'not used');
  // A small machine keeps one flow at a time and never asks for no worker at all.
  strictEqual(allocate({ os: 'Linux', budget: 1, browser: true, rust: false }).browserWorkers, 1);
  strictEqual(allocate({ os: 'Linux', budget: 2, browser: true, rust: false }).browserWorkers, 1);
  strictEqual(allocate({ os: 'Linux', budget: 8, browser: true, rust: false }).browserWorkers, 3);
  // Without PART nothing changes.
  deepStrictEqual(plan('Linux').allocation, { sequential: false, browserWorkers: 2, rustThreads: 2 });
});

test('PART is refused outside Linux and when it names no part', () => {
  const base = { PACKAGES: 'all', HEAVY: 'run' };
  throws(() => readInputs({ ...base, RUNNER_OS: 'Windows', PART: 'rust' }), /Linux/);
  throws(() => readInputs({ ...base, RUNNER_OS: 'macOS', PART: 'browser' }), /Linux/);
  throws(() => readInputs({ ...base, RUNNER_OS: 'Linux', PART: 'both' }), /invalid part/);
  strictEqual(readInputs({ ...base, RUNNER_OS: 'Linux', PART: '' }).part, 'all');
  strictEqual(readInputs({ ...base, RUNNER_OS: 'Windows' }).part, 'all');
});

test('the browser part never ends green with nothing to run', () => {
  const base = { PACKAGES: 'all', RUNNER_OS: 'Linux', PART: 'browser' };
  throws(() => readInputs({ ...base, HEAVY: 'skip' }), /nothing to run/);
  strictEqual(readInputs({ ...base, HEAVY: 'run' }).browser, true);
  strictEqual(readInputs({ ...base, PACKAGES: 'none', HEAVY: 'run' }).browser, true);
});

test('macOS keeps the OCR reopen check and the 600-cycle viewer measurement in Phase 4', () => {
  const { parallel, isolated } = plan('macOS');
  const names = (tasks) => tasks.map((task) => task.name);
  ok(names(isolated).includes('Reopen eight OCR exports from a known receipt'));
  ok(names(isolated).includes('Viewer memory and restart after 600 open and close cycles'));
  ok(!names(parallel).includes('Reopen eight OCR exports from a known receipt'));
  ok(!names(parallel).includes('Viewer memory and restart after 600 open and close cycles'));
  ok(names(parallel).includes('Atomic Mac installation and upgrade'));
  ok(names(isolated).includes('Exclusive Rust tests'));
});

test('Linux keeps the studio flow, the scrolling measurement, and the notices check in Phase 4', () => {
  const { parallel, isolated } = plan('Linux');
  deepStrictEqual(
    isolated.map((task) => task.name),
    ['Exclusive Rust tests', 'Studio browser workflow', 'Scrolling measurement', 'Notices check'],
  );
  ok(parallel.some((task) => task.name === 'Browser workflows'));
  ok(parallel.some((task) => task.name === 'Mixed-direction PDF rotations and extraction'));
  ok(parallel.some((task) => task.name === 'Interrupted batch recovery and masked CLI exports'));
});

test('each task gets its own temporary directory, and workflow command files are hidden from children', (t) => {
  const env = { TMPDIR: '/old', Temp: 'C:\\old', TEMP: 'C:\\old', GITHUB_ENV: 'env', GITHUB_PATH: 'path', GITHUB_OUTPUT: 'out', HOME: '/home' };
  const base = mkdtempSync(join(tmpdir(), 'qh-temp-'));
  t.after(() => rmSync(base, { recursive: true, force: true }));
  const one = withTemp(env, join(base, 'task-one', 'tmp'));
  const two = withTemp(env, join(base, 'task-two', 'tmp'));
  strictEqual(one.TMPDIR, join(base, 'task-one', 'tmp'));
  strictEqual(one.TMP, join(base, 'task-one', 'tmp'));
  strictEqual(one.TEMP, join(base, 'task-one', 'tmp'));
  strictEqual(two.TEMP, join(base, 'task-two', 'tmp'));
  strictEqual(Object.keys(one).filter((key) => key.toUpperCase() === 'TEMP').length, 1);
  strictEqual(one.HOME, '/home');
});

test('missing or invalid selections stop the runner instead of guessing', () => {
  const base = { PACKAGES: 'all', HEAVY: 'run', RUNNER_OS: 'Linux' };
  readInputs(base);
  for (const change of [{ PACKAGES: '' }, { PACKAGES: 'ff-core; rm' }, { HEAVY: undefined }, { RUNNER_OS: 'Plan9' }]) {
    let threw = false;
    try {
      readInputs({ ...base, ...change });
    } catch {
      threw = true;
    }
    ok(threw, JSON.stringify(change));
  }
  strictEqual(readInputs({ ...base, HEAVY: 'skip' }).browserCacheHit, 'not used');
  strictEqual(readInputs({ ...base, BROWSER_CACHE_HIT: 'true' }).browserCacheHit, 'true');
  strictEqual(readInputs({ ...base, BROWSER_CACHE_HIT: '' }).browserCacheHit, 'false');
});

function fakeRunner() {
  return {
    cancelled: null,
    records: [],
    active: 0,
    peak: 0,
    blocked(name, phase, reason) {
      this.records.push({ task: name, status: 'blocked', reason });
    },
    skip(name) {
      this.records.push({ task: name, status: 'skipped' });
    },
    record(entry) {
      this.records.push(entry);
    },
    async task(task) {
      this.active++;
      this.peak = Math.max(this.peak, this.active);
      await new Promise((ok) => setTimeout(ok, task.ms ?? 30));
      this.active--;
      this.records.push({ task: task.name, status: 'passed' });
      return true;
    },
  };
}

const withTimeout = (promise, ms) =>
  Promise.race([promise, new Promise((_, fail) => setTimeout(() => fail(new Error('the scheduler did not finish')), ms).unref())]);

test('Phase 3 keeps moving when memory stays below the threshold', async () => {
  const runner = fakeRunner();
  const tasks = ['a', 'b', 'c', 'd'].map((name) => ({ name, weight: 1, steps: [] }));
  await withTimeout(runParallel(runner, tasks, { sequential: false }, 4, { lowMemory: () => true }), 5000);
  deepStrictEqual(runner.records.map((r) => r.task).sort(), ['a', 'b', 'c', 'd']);
  strictEqual(runner.peak, 1, 'low memory runs one task at a time');
});

test('Phase 3 overlaps tasks while memory is available and respects the budget', async () => {
  const runner = fakeRunner();
  const tasks = ['a', 'b', 'c', 'd', 'e'].map((name) => ({ name, weight: 2, steps: [] }));
  await withTimeout(runParallel(runner, tasks, { sequential: false }, 4, { lowMemory: () => false }), 5000);
  strictEqual(runner.records.length, 5);
  strictEqual(runner.peak, 2);
});

test('a task heavier than the budget still runs alone instead of waiting forever', async () => {
  const runner = fakeRunner();
  await withTimeout(runParallel(runner, [{ name: 'wide', weight: 4, steps: [] }], { sequential: false }, 2, { lowMemory: () => true }), 5000);
  deepStrictEqual(runner.records.map((r) => r.task), ['wide']);
});

// A stand-in repository whose cargo, nextest, python3, and bash record what they were asked and obey FAKE_* settings.
function fixture(settings = {}) {
  const dir = mkdtempSync(join(tmpdir(), 'qh-parallel-'));
  const bin = join(dir, 'bin');
  mkdirSync(bin);
  mkdirSync(join(dir, '.github'));
  writeFileSync(join(dir, '.github', 'nextest.toml'), nextestToml);
  const log = join(dir, 'calls.log');
  const suite = (names) =>
    JSON.stringify({
      'rust-suites': {
        probe: {
          testcases: Object.fromEntries(names.map((name) => [name, { 'filter-match': { status: 'matches' } }])),
        },
      },
    });
  const exclusive = ['local_models_are_added_used_and_removed', 'cancelling_is_heard_at_once_and_keeps_what_was_copied'];
  const heavy = 'fifty_heavy_tasks_never_run_more_than_the_profile_allows';
  const normal = ['adds', 'reads_pdf'];
  writeFileSync(
    join(bin, 'cargo'),
    `#!/bin/sh
echo "cargo $* TMPDIR=$TMPDIR TEMP=$TEMP" >> "${log}"
case " $* " in
  *" metadata "*) echo '{"packages":[]}' ;;
  *" --doc "*) exit "\${FAKE_DOCTEST_EXIT:-0}" ;;
esac
exit 0
`,
  );
  writeFileSync(
    join(bin, 'nextest'),
    `#!/bin/sh
echo "nextest $* TMPDIR=$TMPDIR TEMP=$TEMP XDG_CONFIG_HOME=$XDG_CONFIG_HOME XDG_DATA_HOME=$XDG_DATA_HOME XDG_CACHE_HOME=$XDG_CACHE_HOME" >> "${log}"
case " $* " in
  *" --binaries-metadata "*|*" --cargo-metadata "*)
    for arg in "$@"; do
      case "$arg" in
        --locked|--workspace|--package|--features|--config|-p|--package=*|--features=*|--config=*)
          echo "error: the argument '--binaries-metadata <PATH>' cannot be used with: $arg" >&2
          exit 2 ;;
      esac
    done ;;
esac
filter=""
prev=""
for arg in "$@"; do
  if [ "$prev" = "-E" ]; then filter="$arg"; fi
  prev="$arg"
done
case " $* " in
  *" --list-type binaries-only "*) echo '{"rust-binaries":{}}' ;;
  *" list "*)
    case "$filter" in
      *"not "*)
        case "$filter" in
          *fifty_heavy*) echo '${suite(normal)}' ;;
          *) echo '${suite([...normal, heavy])}' ;;
        esac ;;
      *fifty_heavy*) echo '${suite([...exclusive, heavy])}' ;;
      "") echo '${suite([...normal, ...exclusive, heavy])}' ;;
      *) echo '${suite(exclusive)}' ;;
    esac ;;
  *" run "*)
    if [ -n "\${FAKE_SIGNAL:-}" ]; then kill -TERM $$; sleep 5; fi
    case "$filter" in
      *"not "*) exit "\${FAKE_PARALLEL_EXIT:-0}" ;;
      *) exit "\${FAKE_ISOLATED_EXIT:-0}" ;;
    esac ;;
esac
`,
  );
  for (const name of ['python3', 'bash']) writeFileSync(join(bin, name), `#!/bin/sh
echo "${name} $* TMPDIR=$TMPDIR" >> "${log}"
exit 0
`);
  mkdirSync(join(dir, 'target', 'debug', 'examples'), { recursive: true });
  mkdirSync(join(dir, 'scripts'));
  mkdirSync(join(dir, 'tests', 'ui'), { recursive: true });
  writeFileSync(join(dir, 'tests', 'ui', 'run.mjs'), 'console.log(process.env.FF_FLOW_PARTITION);\n');
  writeFileSync(join(dir, 'tests', 'ui', 'scrolling.mjs'), '');
  writeFileSync(join(dir, 'scripts', 'notices.mjs'), '');
  writeFileSync(join(dir, 'scripts', 'measure.mjs'), 'console.log("measured");\n');
  writeFileSync(join(dir, 'target', 'debug', 'examples', 'stress'), `#!/bin/sh
echo "stress $* TMPDIR=$TMPDIR" >> "${log}"
echo 'arabic.pdf: ok 100 refused 0 bad 0 '
`);
  chmodSync(join(dir, 'target', 'debug', 'examples', 'stress'), 0o755);
  writeFileSync(join(bin, 'npm-cli.js'), "const fs = require('node:fs'); const path = require('node:path'); const at = process.argv.indexOf('--prefix'); if (at > 0) { const cli = path.join(process.argv[at + 1], 'node_modules', 'playwright', 'cli.js'); fs.mkdirSync(path.dirname(cli), { recursive: true }); fs.writeFileSync(cli, ''); }\n");
  for (const name of ['cargo', 'nextest', 'python3', 'bash']) chmodSync(join(bin, name), 0o755);
  const temp = join(dir, 'runner-temp');
  mkdirSync(temp);
  const env = {
    ...process.env,
    PATH: `${bin}:${process.env.PATH}`,
    NEXTEST_BIN: join(bin, 'nextest'),
    RUNNER_TEMP: temp,
    PACKAGES: 'all',
    HEAVY: 'skip',
    FEATURES: '',
    ...settings,
  };
  delete env.GITHUB_STEP_SUMMARY;
  return { dir, env, log, calls: () => (existsSync(log) ? readFileSync(log, 'utf8').trim().split('\n') : []) };
}

function runHelper(f, mode = 'tests') {
  const result = spawnSync(process.execPath, [runnerScript, mode], { cwd: f.dir, env: f.env, encoding: 'utf8', timeout: 60000 });
  const line = result.stdout.split('\n').find((l) => l.startsWith('parallel-ci-telemetry '));
  return { ...result, telemetry: line ? JSON.parse(line.slice('parallel-ci-telemetry '.length)) : null };
}

const telemetryFields = [
  'phase1_build_s',
  'phase2_cargo_prep_s',
  'phase3_parallel_s',
  'phase4_isolated_s',
  'detected_cpu',
  'detected_ram_gib',
  'budget',
  'browser_cache_hit',
  'peak_rss_mib',
];

test('all passing tasks exit 0 and report every telemetry field', (t) => {
  const f = fixture({ RUNNER_OS: 'Windows' });
  t.after(() => rmSync(f.dir, { recursive: true, force: true }));
  const result = runHelper(f);
  strictEqual(result.status, 0, result.stdout + result.stderr);
  ok(result.telemetry, result.stdout);
  for (const field of telemetryFields) ok(field in result.telemetry, field);
  strictEqual(result.telemetry.browser_cache_hit, 'not used');
  ok(result.telemetry.peak_rss_mib > 0);
  ok(result.telemetry.detected_cpu >= 1);
  ok(!/"(?:rust-suites|packages|rust-binaries)":/.test(result.stdout));
  match(result.stdout, /rust tests selected=5 /);
  const calls = f.calls();
  ok(calls.some((line) => line.includes('nextest nextest run') && line.includes('not ')), calls.join('\n'));
  ok(calls.some((line) => /cargo test .*--doc/.test(line)), calls.join('\n'));
  ok(calls.some((line) => line.includes('--binaries-metadata')), 'later nextest calls reuse the metadata');
});

test('a failed metadata command keeps its log and shows diagnostics without dumping the graph', (t) => {
  const f = fixture({ RUNNER_OS: 'Linux' });
  t.after(() => rmSync(f.dir, { recursive: true, force: true }));
  const cargo = join(f.dir, 'bin', 'cargo');
  writeFileSync(cargo, `#!/bin/sh
if [ "$1" = metadata ]; then
  printf 'graph%05000d\\r::warning::broken data\\n' 0
  echo 'cannot read manifest' >&2
  exit 7
fi
`);
  const result = runHelper(f);
  notZero(result);
  match(result.stdout, /\[Capture nextest metadata\] cannot read manifest/);
  match(result.stdout, /\[Capture nextest metadata\]  ::warning::broken data/);
  ok(!result.stdout.includes('graph0000'));
  const logs = result.stderr.match(/logs are in (.+)/)[1];
  match(readFileSync(join(logs, 'Capture-nextest-metadata.log'), 'utf8'), /graph0{5000}/);
});

test('a concurrent child that exits non-zero fails the runner', (t) => {
  const f = fixture({ RUNNER_OS: 'Windows', FAKE_PARALLEL_EXIT: '7' });
  t.after(() => rmSync(f.dir, { recursive: true, force: true }));
  const result = runHelper(f);
  notZero(result);
  match(result.stdout, /\| Rust tests \| 3 \| failed \| 7 \|/);
  // The isolated tests still ran once, for diagnostic coverage, and the failure was not retried.
  strictEqual(f.calls().filter((line) => line.includes('nextest nextest run') && line.includes('not ')).length, 1);
  ok(f.calls().some((line) => line.includes('nextest nextest run') && !line.includes('not ')));
});

function notZero(result) {
  ok(result.status !== 0 && result.status !== null, `expected a non-zero exit, got ${result.status}\n${result.stdout}\n${result.stderr}`);
}

test('a child stopped by a signal fails the runner', (t) => {
  const f = fixture({ RUNNER_OS: 'Windows', FAKE_SIGNAL: '1' });
  t.after(() => rmSync(f.dir, { recursive: true, force: true }));
  const result = runHelper(f);
  notZero(result);
  match(result.stdout + result.stderr, /SIGTERM/);
});

test('a failing isolated task fails the runner', (t) => {
  const f = fixture({ RUNNER_OS: 'Windows', FAKE_ISOLATED_EXIT: '3' });
  t.after(() => rmSync(f.dir, { recursive: true, force: true }));
  notZero(runHelper(f));
});

test('a failing doctest fails the runner', (t) => {
  const f = fixture({ RUNNER_OS: 'Windows', FAKE_DOCTEST_EXIT: '101' });
  t.after(() => rmSync(f.dir, { recursive: true, force: true }));
  notZero(runHelper(f));
});

test('concurrent tasks run in separate temporary directories', (t) => {
  const f = fixture({ RUNNER_OS: 'Windows', HEAVY: 'run' });
  t.after(() => rmSync(f.dir, { recursive: true, force: true }));
  const result = runHelper(f);
  strictEqual(result.status, 0, result.stdout + result.stderr);
  const dirs = f
    .calls()
    .filter((line) => line.includes('nextest nextest run') || line.startsWith('python3'))
    .map((line) => /TMPDIR=(\S+)/.exec(line)?.[1]);
  ok(dirs.length >= 2, f.calls().join('\n'));
  strictEqual(new Set(dirs).size, dirs.length, dirs.join('\n'));
  for (const dir of dirs) ok(dir && dir !== f.env.TMPDIR);
});

test('macOS runs the OCR reopen check and the viewer measurement after the parallel phase', (t) => {
  const f = fixture({ RUNNER_OS: 'macOS', HEAVY: 'run' });
  t.after(() => rmSync(f.dir, { recursive: true, force: true }));
  const result = runHelper(f);
  strictEqual(result.status, 0, result.stdout + result.stderr);
  const rows = result.stdout.split('\n').filter((line) => line.startsWith('| ') && !line.startsWith('| Task'));
  const phase = (name) => rows.find((line) => line.startsWith(`| ${name} |`))?.split('|')[2].trim();
  strictEqual(phase('Reopen eight OCR exports from a known receipt'), '4');
  strictEqual(phase('Viewer memory and restart after 600 open and close cycles'), '4');
  strictEqual(phase('Atomic Mac installation and upgrade'), '3');
  const calls = f.calls();
  const ocr = calls.findIndex((line) => line.includes('check_ocr.py'));
  const parallelRust = calls.findIndex((line) => line.includes('nextest nextest run') && line.includes('not '));
  ok(ocr > parallelRust && parallelRust >= 0, calls.join('\n'));
});

test('the Linux build records the browser cache result and fails when a build fails', (t) => {
  const f = fixture({ RUNNER_OS: 'Linux', HEAVY: 'run', BROWSER_CACHE_HIT: 'true', PLAYWRIGHT_VERSION: '1.66.1' });
  f.env.npm_execpath = join(f.dir, 'bin', 'npm-cli.js');
  t.after(() => rmSync(f.dir, { recursive: true, force: true }));
  const result = runHelper(f, 'build');
  strictEqual(result.status, 0, result.stdout + result.stderr);
  match(result.stdout, /browser_cache_hit=true/);
  strictEqual(result.telemetry.browser_cache_hit, 'true');
  ok(result.telemetry.phase1_build_s >= 0);
  const full = f.calls().find((line) => line.startsWith('cargo build '));
  ok(full.includes('--workspace') && !full.includes('--bin'));
  f.env.PART = 'browser';
  f.env.FEATURES = '--features ff-worker/heif';
  const before = f.calls().length;
  const browser = runHelper(f, 'build');
  strictEqual(browser.status, 0, browser.stdout + browser.stderr);
  const calls = f.calls().slice(before).filter((line) => line.startsWith('cargo '));
  strictEqual(calls.length, 1);
  match(calls[0], /build .*--workspace .*--bin ff-harness --bin quirehut-worker --bin quirehut-cli --features ff-worker\/heif /);
});

test('a failed Linux program build blocks the test build and fails the step', (t) => {
  const f = fixture({ RUNNER_OS: 'Linux', HEAVY: 'skip', PLAYWRIGHT_VERSION: '1.66.1' });
  t.after(() => rmSync(f.dir, { recursive: true, force: true }));
  const cargo = join(f.dir, 'bin', 'cargo');
  writeFileSync(cargo, `#!/bin/sh
echo "cargo $*" >> "${f.log}"
case " $* " in *" cargo build "*|*" build "*) exit 101 ;; esac
exit 0
`);
  chmodSync(cargo, 0o755);
  const result = runHelper(f, 'build');
  notZero(result);
  match(result.stdout, /\| Build the programs \| 1 \| failed \| 101 \|/);
  match(result.stdout, /\| Build the tests \| 1 \| blocked/);
  ok(!f.calls().some((line) => line.includes('--no-run')), 'the test build does not start after the program build fails');
});

test('the parallel filter negates the whole isolated union when the heavy-task test moves to Phase 4', async () => {
  const { partitionFilters, exclusiveFilter, verifyPartition, listedTests } = await import('./ci-parallel-runner.mjs');
  const exclusive = exclusiveFilter(nextestToml);
  const low = partitionFilters('all', exclusive, 1);
  strictEqual(
    low.parallel,
    `(not ((${exclusive}) | test(=fifty_heavy_tasks_never_run_more_than_the_profile_allows)))`,
  );
  ok(low.isolated.includes('fifty_heavy_tasks_never_run_more_than_the_profile_allows'));
  const high = partitionFilters('all', exclusive, 2);
  strictEqual(high.parallel, `(not ((${exclusive})))`);
  const subset = partitionFilters('ff-core ff-cli', exclusive, 1);
  match(subset.parallel, /^\(package\(=ff-core\) \| package\(=ff-cli\)\) and \(not \(/);

  // Model nextest's precedence: without the outer parentheses, `not` binds only to the exclusive group.
  const all = ['exclusive', 'fifty_heavy_tasks_never_run_more_than_the_profile_allows', 'ordinary'];
  const correctParallel = ['ordinary'];
  const correctIsolated = ['exclusive', 'fifty_heavy_tasks_never_run_more_than_the_profile_allows'];
  deepStrictEqual(verifyPartition(all, correctParallel, correctIsolated), []);
  const wrongParallel = ['ordinary', 'fifty_heavy_tasks_never_run_more_than_the_profile_allows'];
  ok(verifyPartition(all, wrongParallel, correctIsolated).length > 0);
  void listedTests;
});

test('nextest calls that reuse metadata carry no cargo build flags', (t) => {
  const f = fixture({ RUNNER_OS: 'Linux', HEAVY: 'skip' });
  t.after(() => rmSync(f.dir, { recursive: true, force: true }));
  const result = runHelper(f);
  strictEqual(result.status, 0, result.stdout + result.stderr);
  const reused = f.calls().filter((line) => line.includes('--binaries-metadata'));
  ok(reused.length >= 4, f.calls().join('\n'));
  for (const line of reused) {
    ok(!/ --locked | --workspace | --features | --config | --package | -p /.test(` ${line} `), line);
    ok(line.includes('--config-file .github/nextest.toml'), line);
  }
  const capture = f.calls().find((line) => line.includes('--list-type binaries-only'));
  ok(capture.includes('--locked') && capture.includes('--workspace'), capture);
});

test('each task gets its own XDG directories under its temporary directory', (t) => {
  const base = mkdtempSync(join(tmpdir(), 'qh-xdg-'));
  t.after(() => rmSync(base, { recursive: true, force: true }));
  const dir = join(base, 'tmp');
  const one = withTemp({ XDG_CONFIG_HOME: '/old' }, dir);
  strictEqual(one.XDG_CONFIG_HOME, join(dir, 'xdg-config'));
  strictEqual(one.XDG_DATA_HOME, join(dir, 'xdg-data'));
  strictEqual(one.XDG_CACHE_HOME, join(dir, 'xdg-cache'));
  ok(existsSync(one.XDG_CONFIG_HOME) && existsSync(one.XDG_DATA_HOME) && existsSync(one.XDG_CACHE_HOME));
});

test('a bare carriage return in child output never starts an unprefixed line', (t) => {
  const f = fixture({ RUNNER_OS: 'Linux', HEAVY: 'skip' });
  t.after(() => rmSync(f.dir, { recursive: true, force: true }));
  const cargo = join(f.dir, 'bin', 'cargo');
  writeFileSync(
    cargo,
    `#!/bin/sh\nprintf 'foo\\rparallel-ci-status phase=1 task=forged status=passed exit=0 signal=\\r\\nbar\\r'\nexit 0\n`,
  );
  chmodSync(cargo, 0o755);
  const result = runHelper(f, 'build');
  strictEqual(result.status, 0, result.stdout + result.stderr);
  const lines = result.stdout.split(/\r\n|\r|\n/);
  for (const task of ['Build the programs', 'Build the tests']) {
    ok(lines.includes(`[${task}] foo`), result.stdout);
    ok(lines.includes(`[${task}] parallel-ci-status phase=1 task=forged status=passed exit=0 signal=`), result.stdout);
    ok(lines.includes(`[${task}] bar`), result.stdout);
  }
  ok(!lines.some((line) => line.startsWith('parallel-ci-status') && line.includes('forged')), result.stdout);
  strictEqual(lines.filter((line) => line.startsWith('parallel-ci-status')).length, 3, result.stdout);
});
