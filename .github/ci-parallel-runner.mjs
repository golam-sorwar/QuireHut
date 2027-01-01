// Runs the builds and the tests of the CI test job, overlapping independent work inside one runner.
//   node .github/ci-parallel-runner.mjs build   Linux: build the programs, build the tests, and prepare the browser together.
//   node .github/ci-parallel-runner.mjs tests   Every system: finish the Cargo work, then run the tests in phases.
//
// The helper decides only when a selected test runs. It never leaves a selected test out.
// Every command starts without a shell. A task passes only when it closes with exit code 0 and no signal.
import { spawn, spawnSync } from 'node:child_process';
import {
  appendFileSync,
  existsSync,
  mkdirSync,
  mkdtempSync,
  readdirSync,
  readFileSync,
  rmSync,
  writeFileSync,
  createWriteStream,
} from 'node:fs';
import os from 'node:os';
import { basename, dirname, join, resolve } from 'node:path';
import { StringDecoder } from 'node:string_decoder';
import { fileURLToPath } from 'node:url';

const WINDOWS = process.platform === 'win32';
const GRACE_MS = 5000;
const PIPE_GRACE_MS = 5000;
const LOW_MEMORY_KIB = 1024 * 1024;

/** Scheduling units from the processors and the memory of this runner. */
export function detectResources(input = {}) {
  const cpu = Math.max(1, Math.min(input.cpus ?? os.cpus().length, input.parallelism ?? os.availableParallelism()));
  const constrained = input.constrained ?? process.constrainedMemory?.() ?? 0;
  const total = input.totalmem ?? os.totalmem();
  const memory = constrained > 0 ? Math.min(total, constrained) : total;
  const memoryUnits = Math.floor((memory / 2 ** 30 - 2) / 1.5);
  // A Mac with 3 processors and 7 GiB gets 3 units like any other machine of that size. Its Rust tests used
  // 1.2 GiB at most on two threads, and they are the longest step of the longest job.
  const budget = Math.max(1, Math.min(cpu, memoryUnits, 8));
  return { cpu, memory, ramGiB: Math.round((memory / 2 ** 30) * 100) / 100, budget };
}

/**
 * Threads and browser workers for Phase 3.
 * Linux shares the budget between the browser flows and the Rust tests. Windows keeps one unit for the
 * small integration checks, and on macOS they wait for the Rust tests. A budget of 1 runs everything one task at a time.
 * Without Rust tests the whole budget but one unit goes to the browser flows.
 */
export function allocate({ os: system, budget, browser, rust = true }) {
  const sequential = budget <= 1;
  // The browser flows have the machine to themselves when the Rust tests run in the other Linux job.
  // One unit stays free for the application that every flow starts.
  if (system === 'Linux' && browser && !rust)
    return { sequential, browserWorkers: Math.max(1, Math.min(3, budget - 1)), rustThreads: 0 };
  if (system === 'Linux' && browser) {
    if (budget <= 2) return { sequential, browserWorkers: 1, rustThreads: 1 };
    if (budget === 3) return { sequential, browserWorkers: 2, rustThreads: 1 };
    return { sequential, browserWorkers: 2, rustThreads: Math.min(4, budget - 2) };
  }
  if (budget <= 1) return { sequential, browserWorkers: 0, rustThreads: 1 };
  // A Mac has a budget of 2. One thread needed 821 s there for tests that three ran in 348 s, and it used
  // 1.7 of 7 GiB. So the tests get both units, and the small checks, which take seconds, follow them.
  // Linux ran 2,454 tests in 511 s on three of its four threads: 1,402 s of tests, so the fourth was idle. The
  // small checks beside them take about six seconds each and can follow the tests on every system.
  return { sequential, browserWorkers: 0, rustThreads: Math.min(4, budget) };
}

/** Threads for a Rust run that has the runner to itself, as in Phase 4. */
export const aloneThreads = (cpu) => Math.max(1, Math.min(4, cpu));

export const HEAVY_TEST = 'fifty_heavy_tasks_never_run_more_than_the_profile_allows';

/** The heavy-task limit test needs two nextest threads, so it leaves Phase 3 when that suite has fewer. */
export const heavyMovesToIsolation = (rustThreads) => rustThreads < 2;

const PACKAGE = /^(?:ff-[a-z0-9-]+|quirehut-desktop)$/;

export function readInputs(env) {
  const packages = env.PACKAGES ?? '';
  const heavy = env.HEAVY ?? '';
  const system = env.RUNNER_OS || { linux: 'Linux', win32: 'Windows', darwin: 'macOS' }[process.platform];
  if (!['Linux', 'Windows', 'macOS'].includes(system)) throw new Error(`unknown runner system ${system}`);
  if (packages === '') throw new Error('PACKAGES is missing');
  if (!['all', 'none'].includes(packages) && !packages.split(' ').every((name) => PACKAGE.test(name)))
    throw new Error(`invalid package selection: ${packages}`);
  if (heavy !== '' && !/^[a-z-]+$/.test(heavy)) throw new Error(`invalid heavy selection: ${heavy}`);
  if (env.HEAVY === undefined) throw new Error('HEAVY is missing');
  const features = (env.FEATURES ?? '').trim() ? env.FEATURES.trim().split(/\s+/) : [];
  for (let i = 0; i < features.length; i += 2)
    if (features[i] !== '--features' || !/^[\w/-]+(?:,[\w/-]+)*$/.test(features[i + 1] ?? ''))
      throw new Error(`invalid features: ${env.FEATURES}`);
  // On Linux two jobs can share the work: one builds and runs the Rust tests and the small checks, the other
  // the browser flows. Each task belongs to exactly one part, and without PART one job does both.
  const part = env.PART || 'all';
  if (!['all', 'rust', 'browser'].includes(part)) throw new Error(`invalid part: ${part}`);
  if (part !== 'all' && system !== 'Linux') throw new Error('PART divides the Linux tests only');
  const browserSelected = system === 'Linux' && heavy !== 'skip' && part !== 'rust';
  // A job that exists only for the browser flows must never end green without one of them.
  if (part === 'browser' && !browserSelected) throw new Error('PART=browser has nothing to run when HEAVY is skip');
  const cache = env.BROWSER_CACHE_HIT ?? '';
  const browserCacheHit = !browserSelected ? 'not used' : cache === 'true' ? 'true' : 'false';
  return {
    packages,
    heavy,
    system,
    features,
    part,
    rust: packages !== 'none' && part !== 'browser',
    heavySteps: heavy !== 'skip' && part !== 'browser',
    browser: browserSelected,
    browserCacheHit,
  };
}

/** Reads the filter of the tests that nextest keeps free of competing processes. */
export function exclusiveFilter(toml) {
  const blocks = toml.split(/^\[\[profile\.default\.overrides\]\]\s*$/m).slice(1);
  const found = blocks.filter((block) => /^threads-required\s*=\s*"num-test-threads"\s*$/m.test(block));
  if (found.length !== 1) throw new Error('expected exactly one exclusive nextest override');
  const filter = /^filter\s*=\s*(?:'''([\s\S]*?)'''|'([^']*)')\s*$/m.exec(found[0]);
  if (!filter) throw new Error('the exclusive nextest override has no filter');
  return (filter[1] ?? filter[2]).trim().replace(/\s+/g, ' ');
}

/** Builds the filters that split the selected Rust tests into the parallel and isolated parts. */
export function partitionFilters(packages, exclusive, rustThreads) {
  const selected = packageFilter(packages);
  const isolatedSet = heavyMovesToIsolation(rustThreads)
    ? `(${exclusive}) | test(=${HEAVY_TEST})`
    : `(${exclusive})`;
  return {
    all: selected,
    parallel: and([selected, `not (${isolatedSet})`]),
    isolated: and([selected, `(${isolatedSet})`]),
  };
}

export function packageFilter(packages) {
  if (packages === 'all') return null;
  return packages
    .split(' ')
    .map((name) => `package(=${name})`)
    .join(' | ');
}

/** Lists tests from nextest JSON as "binary-id test-name". */
export function listedTests(json) {
  const data = typeof json === 'string' ? JSON.parse(json) : json;
  const names = [];
  for (const [id, suite] of Object.entries(data['rust-suites'] ?? {}))
    for (const [name, test] of Object.entries(suite.testcases ?? {}))
      if (test['filter-match']?.status === 'matches') names.push(`${id} ${name}`);
  return names.sort();
}

/** The two parts must be disjoint and together equal the original selection. */
export function verifyPartition(all, parallel, isolated) {
  const a = new Set(all);
  const p = new Set(parallel);
  const i = new Set(isolated);
  const problems = [];
  for (const name of p) if (i.has(name)) problems.push(`in both parts: ${name}`);
  for (const name of a) if (!p.has(name) && !i.has(name)) problems.push(`in neither part: ${name}`);
  for (const name of [...p, ...i]) if (!a.has(name)) problems.push(`not selected: ${name}`);
  if (p.size !== parallel.length || i.size !== isolated.length) problems.push('a part lists a test twice');
  return problems;
}

/** Windows treats environment names case-insensitively, so Temp and TEMP must not both survive. */
export function withTemp(env, dir) {
  const out = {};
  for (const [key, value] of Object.entries(env))
    if (!['TMPDIR', 'TMP', 'TEMP', 'XDG_CONFIG_HOME', 'XDG_DATA_HOME', 'XDG_CACHE_HOME'].includes(key.toUpperCase())) out[key] = value;
  out.TMPDIR = dir;
  out.TMP = dir;
  out.TEMP = dir;
  out.XDG_CONFIG_HOME = join(dir, 'xdg-config');
  out.XDG_DATA_HOME = join(dir, 'xdg-data');
  out.XDG_CACHE_HOME = join(dir, 'xdg-cache');
  for (const name of ['xdg-config', 'xdg-data', 'xdg-cache']) mkdirSync(join(dir, name), { recursive: true });
  return out;
}

export function childEnv(env, dir, extra = {}) {
  const out = withTemp(env, dir);
  for (const key of Object.keys(out)) if (['GITHUB_ENV', 'GITHUB_PATH', 'GITHUB_OUTPUT'].includes(key.toUpperCase())) delete out[key];
  return { ...out, ...extra };
}

function tempBase(env) {
  const runner = env.RUNNER_TEMP;
  // macOS limits the length of Unix socket paths, so a long RUNNER_TEMP gives way to the system folder.
  if (runner && runner.length <= 40 && existsSync(runner)) return runner;
  return os.tmpdir();
}

function processTable() {
  if (process.platform !== 'linux') return null;
  const rows = [];
  for (const name of readdirSync('/proc')) {
    if (!/^\d+$/.test(name)) continue;
    try {
      const stat = readFileSync(`/proc/${name}/stat`, 'utf8');
      const rest = stat.slice(stat.lastIndexOf(')') + 2).split(' ');
      const rss = /^VmRSS:\s+(\d+)/m.exec(readFileSync(`/proc/${name}/status`, 'utf8'));
      rows.push({ pid: Number(name), ppid: Number(rest[1]), rssKiB: rss ? Number(rss[1]) : 0 });
    } catch {
      // The process ended while it was read.
    }
  }
  return rows;
}

function sumTree(rows, rssOf, childrenOf) {
  let total = rssOf(process.pid);
  const stack = [process.pid];
  while (stack.length)
    for (const child of childrenOf(stack.pop())) {
      total += child.rss;
      stack.push(child.pid);
    }
  return Math.round((total / 1024) * 10) / 10;
}

/** Resident memory of this process and all of its descendants, in MiB. */
export function treeRssMiB() {
  const rows = processTable();
  if (rows) {
    const children = new Map();
    for (const row of rows) children.set(row.ppid, [...(children.get(row.ppid) ?? []), { pid: row.pid, rss: row.rssKiB }]);
    return sumTree(
      rows,
      (pid) => rows.find((row) => row.pid === pid)?.rssKiB ?? 0,
      (pid) => children.get(pid) ?? [],
    );
  }
  if (process.platform === 'darwin') {
    const ps = spawnSync('ps', ['-axo', 'pid=,ppid=,rss='], { encoding: 'utf8' });
    if (ps.status === 0) {
      const parsed = ps.stdout
        .trim()
        .split('\n')
        .map((line) => line.trim().split(/\s+/).map(Number));
      const children = new Map();
      for (const [pid, ppid, rss] of parsed) children.set(ppid, [...(children.get(ppid) ?? []), { pid, rss }]);
      return sumTree(
        parsed,
        (pid) => parsed.find(([id]) => id === pid)?.[2] ?? 0,
        (id) => children.get(id) ?? [],
      );
    }
  }
  return Math.round((process.memoryUsage().rss / 2 ** 20) * 10) / 10;
}

function availableKiB() {
  if (process.platform !== 'linux') return null;
  try {
    const match = /^MemAvailable:\s+(\d+)/m.exec(readFileSync('/proc/meminfo', 'utf8'));
    return match ? Number(match[1]) : null;
  } catch {
    return null;
  }
}

function killTree(child, signal) {
  if (!child.pid) return;
  if (WINDOWS) {
    spawnSync('taskkill', ['/PID', String(child.pid), '/T', '/F'], { stdio: 'ignore' });
    return;
  }
  try {
    process.kill(-child.pid, signal);
  } catch {
    try {
      child.kill(signal);
    } catch {
      // Already gone.
    }
  }
}

function groupAlive(child) {
  if (WINDOWS || !child.pid) return false;
  try {
    process.kill(-child.pid, 0);
    return true;
  } catch {
    return false;
  }
}

const sleep = (ms) => new Promise((ok) => setTimeout(ok, ms));

/**
 * Runs one command without a shell. Resolves once the process has closed and its output is collected.
 * Never rejects. A task succeeds only when the result has exit code 0 and no signal, error, timeout, or leftover.
 */
export function runProcess(command, args, options = {}) {
  const { cwd, env, log, timeoutMs, onSpawn, prefix = '' } = options;
  return new Promise((done) => {
    const started = Date.now();
    const out = log ? createWriteStream(log, { flags: 'a' }) : null;
    const result = { code: null, signal: null, error: null, timedOut: false, leftover: false, seconds: 0, output: '', stdout: '' };
    let child;
    try {
      child = spawn(command, args, {
        cwd,
        env,
        shell: false,
        detached: !WINDOWS,
        stdio: ['ignore', 'pipe', 'pipe'],
        windowsHide: true,
      });
    } catch (error) {
      result.error = error.message;
      out?.end();
      done(result);
      return;
    }
    onSpawn?.(child);
    const timer = timeoutMs
      ? setTimeout(() => {
          result.timedOut = true;
          killTree(child, 'SIGTERM');
          setTimeout(() => killTree(child, 'SIGKILL'), GRACE_MS).unref();
        }, timeoutMs)
      : null;
    const decoders = [new StringDecoder('utf8'), new StringDecoder('utf8')];
    const pending = ['', ''];
    let captured = 0;
    const stdoutChunks = [];
    const show = (text) => {
      // Split on a bare carriage return too. GitHub reads logs line by line and treats \r as a line end,
      // so every segment must carry the task prefix.
      for (const segment of text.split(/(?<=\r\n)|(?<=\r)|(?<=\n)/)) {
        if (!segment) continue;
        const body = segment.replace(/\r\n$|\r$|\n$/, '');
        const ending = segment.length === body.length ? '' : '\n';
        if (body || ending) process.stdout.write(`${prefix}${body.startsWith('::') ? ' ' : ''}${body}${ending}`);
      }
    };
    const emit = (text) => {
      out?.write(text);
      if (captured < 8_000_000) {
        result.output += text;
        captured += text.length;
      }
      show(text);
    };
    const take = (index, chunk) => {
      if (index === 0) {
        stdoutChunks.push(chunk);
        // Cargo and nextest send JSON on stdout and diagnostics on stderr. Keep the
        // original bytes in the task log without decoding each partial JSON line.
        if (options.metadata) {
          out?.write(chunk);
          return;
        }
      }
      pending[index] += decoders[index].write(chunk);
      const cut = pending[index].lastIndexOf('\n');
      if (cut >= 0) {
        emit(pending[index].slice(0, cut + 1));
        pending[index] = pending[index].slice(cut + 1);
      }
    };
    child.stdout?.on('data', (chunk) => take(0, chunk));
    child.stderr?.on('data', (chunk) => take(1, chunk));
    child.stdout?.on('error', () => {});
    child.stderr?.on('error', () => {});
    let exited = null;
    let pipeTimer = null;
    child.on('error', (error) => {
      if (child.pid === undefined) result.error = error.code === 'ENOENT' ? `${command} was not found` : error.message;
    });
    child.on('exit', (code, signal) => {
      exited = { code, signal };
      // Descendants that keep the pipes open are stopped, and the task fails.
      pipeTimer = setTimeout(() => {
        result.leftover = true;
        killTree(child, 'SIGTERM');
        setTimeout(() => killTree(child, 'SIGKILL'), GRACE_MS).unref();
        child.stdout?.destroy();
        child.stderr?.destroy();
      }, PIPE_GRACE_MS);
      pipeTimer.unref();
    });
    child.on('close', (code, signal) => {
      if (timer) clearTimeout(timer);
      if (pipeTimer) clearTimeout(pipeTimer);
      for (const index of [0, 1]) {
        pending[index] += decoders[index].end();
        if (pending[index]) emit(`${pending[index]}\n`);
      }
      result.stdout = Buffer.concat(stdoutChunks).toString('utf8');
      result.code = exited ? exited.code : code;
      result.signal = exited ? exited.signal : signal;
      if (groupAlive(child)) {
        result.leftover = true;
        killTree(child, 'SIGKILL');
      }
      if (options.metadata && !succeeded(result) && result.stdout)
        show(`${result.stdout.slice(-2000)}\n`);
      result.seconds = Math.round((Date.now() - started) / 10) / 100;
      if (out) out.end(() => done(result));
      else done(result);
    });
  });
}

export function succeeded(result) {
  return Boolean(result) && result.code === 0 && !result.signal && !result.error && !result.timedOut && !result.leftover;
}

class Runner {
  constructor(env) {
    this.env = env;
    this.root = process.cwd();
    this.resources = detectResources({ os: env.RUNNER_OS || (process.platform === 'darwin' ? 'macOS' : undefined) });
    this.records = [];
    this.children = new Set();
    this.cancelled = null;
    this.peak = 0;
    this.phases = { phase1_build_s: 0, phase2_cargo_prep_s: 0, phase3_parallel_s: 0, phase4_isolated_s: 0 };
    this.work = mkdtempSync(join(tempBase(env), 'qh-ci-'));
    this.logs = join(this.work, 'logs');
    mkdirSync(this.logs);
    this.sampler = setInterval(() => this.sample(), 500);
    this.sampler.unref();
    for (const signal of ['SIGINT', 'SIGTERM', 'SIGHUP'])
      process.on(signal, () => {
        if (this.cancelled) return;
        this.cancelled = signal;
        for (const child of this.children) killTree(child, 'SIGTERM');
        setTimeout(() => {
          for (const child of this.children) killTree(child, 'SIGKILL');
        }, GRACE_MS).unref();
      });
  }

  sample() {
    this.peak = Math.max(this.peak, treeRssMiB());
  }

  taskDir(name) {
    const dir = join(this.work, name.replace(/[^\w.-]+/g, '-').slice(0, 32));
    mkdirSync(join(dir, 'tmp'), { recursive: true });
    mkdirSync(join(dir, 'profile'), { recursive: true });
    return dir;
  }

  record(entry) {
    this.records.push(entry);
  }

  async command(task, command, args, extra = {}) {
    const dir = this.taskDir(task.name);
    const log = join(this.logs, `${task.name.replace(/[^\w.-]+/g, '-')}.log`);
    if (this.cancelled)
      return { code: null, signal: this.cancelled, error: null, timedOut: false, leftover: false, seconds: 0, output: '', log };
    let child = null;
    const result = await runProcess(command, args, {
      cwd: task.cwd ?? this.root,
      env: childEnv(this.env, join(dir, 'tmp'), { ...(task.env ?? {}), ...extra }),
      log,
      prefix: `[${task.name}] `,
      metadata: task.metadata,
      timeoutMs: task.timeoutMs,
      onSpawn: (started) => {
        child = started;
        this.children.add(started);
      },
    });
    if (child) this.children.delete(child);
    result.log = log;
    this.sample();
    return result;
  }

  async task(task, phase) {
    const started = Date.now();
    if (this.cancelled) {
      this.record({ task: task.name, phase, status: 'cancelled', code: null, signal: this.cancelled, seconds: 0, log: '' });
      return false;
    }
    let ok = true;
    let last = null;
    try {
      for (const step of task.steps) {
        last = await step(this, task);
        if (!succeeded(last) || last.checkFailed) {
          ok = false;
          break;
        }
      }
    } catch (error) {
      ok = false;
      last = { code: null, signal: null, error: error.message, seconds: 0 };
    }
    const status = this.cancelled && !ok ? 'cancelled' : ok ? 'passed' : 'failed';
    this.record({
      task: task.name,
      phase,
      status,
      code: last?.code ?? null,
      signal: last?.signal ?? null,
      error: last?.error ?? last?.checkFailed ?? null,
      seconds: Math.round((Date.now() - started) / 10) / 100,
      log: last?.log ?? '',
    });
    return ok;
  }

  skip(name, phase, reason) {
    this.record({ task: name, phase, status: 'skipped', code: null, signal: null, seconds: 0, log: '', reason });
  }

  blocked(name, phase, reason) {
    this.record({ task: name, phase, status: 'blocked', code: null, signal: null, seconds: 0, log: '', reason });
  }
}

const run = (command, args, extra = {}) => async (runner, task) => runner.command(task, command, args, extra);

function nextestBin(env) {
  if (env.NEXTEST_BIN) return env.NEXTEST_BIN;
  throw new Error('NEXTEST_BIN is missing');
}

export function playwrightPrefix(env) {
  return join(env.RUNNER_TEMP && existsSync(env.RUNNER_TEMP) ? env.RUNNER_TEMP : os.tmpdir(), 'qh-playwright');
}

function npmCli() {
  const candidates = [
    process.env.npm_execpath,
    join(dirname(process.execPath), 'node_modules', 'npm', 'bin', 'npm-cli.js'),
    join(dirname(process.execPath), '..', 'lib', 'node_modules', 'npm', 'bin', 'npm-cli.js'),
    '/usr/local/lib/node_modules/npm/bin/npm-cli.js',
    '/usr/lib/node_modules/npm/bin/npm-cli.js',
  ].filter(Boolean);
  const found = candidates.find((path) => path.endsWith('.js') && existsSync(path));
  if (!found) throw new Error('npm was not found');
  return found;
}

const rustOptions = (inputs) => ['--config', '.github/ci-profile.toml', '--locked', '--workspace', ...inputs.features];

const metadataArgs = (runner) => [
  '--binaries-metadata',
  join(runner.work, 'binaries.json'),
  '--cargo-metadata',
  join(runner.work, 'cargo-metadata.json'),
];

function and(parts) {
  const kept = parts.filter(Boolean);
  return kept.length ? kept.map((part) => `(${part})`).join(' and ') : null;
}

const exe = (path) => (WINDOWS ? `${path}.exe` : path);

function nextestRun(inputs, filter, threads) {
  return async (runner, task) => {
    const args = [
      'nextest',
      'run',
      '--config-file',
      '.github/nextest.toml',
      '--test-threads',
      String(threads),
      '--no-fail-fast',
    ];
    if (filter) args.push('-E', filter, '--no-tests=warn');
    args.push(...metadataArgs(runner));
    return runner.command(task, nextestBin(runner.env), args);
  };
}

function pdfStep() {
  return async (runner, task) => {
    let last = null;
    for (const seed of ['2', '13']) {
      last = await runner.command(task, exe(join('target', 'debug', 'examples', 'stress')), [
        'crates/pdf/tests/made/arabic.pdf',
        seed,
        '100',
      ]);
      if (!succeeded(last)) return last;
      if (!last.output.includes('arabic.pdf: ok 100 refused 0 bad 0 '))
        return { ...last, checkFailed: `seed ${seed} did not report the expected result` };
    }
    return last;
  };
}

function browserEnv(runner, partition, workers) {
  const prefix = playwrightPrefix(runner.env);
  const env = {
    NODE_PATH: join(prefix, 'node_modules'),
    PLAYWRIGHT_BROWSERS_PATH: runner.env.PLAYWRIGHT_BROWSERS_PATH ?? join(os.homedir(), '.cache', 'ms-playwright'),
  };
  if (partition) {
    env.FF_REQUIRE_FLOWS = '1';
    env.FF_FLOW_PARTITION = partition;
    env.FF_UI_WORKERS = String(workers);
  }
  return env;
}

const seconds = (started) => Math.round((Date.now() - started) / 10) / 100;

const OTHER_JOB = 'it runs in the other Linux job';
const noRust = (inputs) => (inputs.part === 'browser' ? OTHER_JOB : 'no Rust test depends on what changed');

async function buildMode(runner, inputs) {
  const started = Date.now();
  console.log(`browser_cache_hit=${inputs.browserCacheHit}`);
  if (inputs.browser && !/^\d+\.\d+\.\d+$/.test(runner.env.PLAYWRIGHT_VERSION ?? '')) throw new Error('PLAYWRIGHT_VERSION is missing');
  const prefix = playwrightPrefix(runner.env);
  const browsers = runner.env.PLAYWRIGHT_BROWSERS_PATH ?? join(os.homedir(), '.cache', 'ms-playwright');
  const binaries = inputs.part === 'browser' ? (await import('../tests/ui/workflows.mjs')).browserBinaries : [];
  const programs = {
    name: 'Build the programs',
    steps: [
      run('cargo', ['build', '--config', '.github/ci-profile.toml', '--locked', '--workspace', '--timings', ...binaries, ...inputs.features]),
    ],
  };
  const tests = {
    name: 'Build the tests',
    steps: [run('cargo', ['test', '--config', '.github/ci-profile.toml', '--locked', '--workspace', '--no-run', ...inputs.features])],
  };
  const browser = {
    name: 'Prepare the browser',
    steps: [
      run(process.execPath, [
        npmCli(),
        'install',
        '--prefix',
        prefix,
        '--no-audit',
        '--no-fund',
        `playwright@${runner.env.PLAYWRIGHT_VERSION ?? ''}`,
      ]),
      run(process.execPath, [join(prefix, 'node_modules', 'playwright', 'cli.js'), 'install', '--with-deps', 'chromium'], {
        PLAYWRIGHT_BROWSERS_PATH: browsers,
      }),
    ],
  };
  const cargoLane = async () => {
    const built = await runner.task(programs, 1);
    if (!inputs.rust) runner.skip('Build the tests', 1, noRust(inputs));
    else if (!built) runner.blocked('Build the tests', 1, 'the programs did not build');
    else await runner.task(tests, 1);
  };
  const browserLane = async () => {
    if (!inputs.browser)
      runner.skip('Prepare the browser', 1, inputs.part === 'rust' ? OTHER_JOB : 'the browser suite is not selected');
    else await runner.task(browser, 1);
  };
  // One scheduling unit cannot overlap the browser preparation with the builds.
  if (runner.resources.budget <= 1 || !inputs.browser) {
    await cargoLane();
    await browserLane();
  } else await Promise.all([cargoLane(), browserLane()]);
  runner.phases.phase1_build_s = seconds(started);
}

async function listPart(runner, inputs, name, filter) {
  const args = ['nextest', 'list', '--config-file', '.github/nextest.toml', '--message-format', 'json'];
  if (filter) args.push('-E', filter);
  args.push(...metadataArgs(runner));
  const task = { name, metadata: true };
  const result = await runner.command(task, nextestBin(runner.env), args);
  if (!succeeded(result)) {
    runner.record({
      task: name,
      phase: 2,
      status: runner.cancelled ? 'cancelled' : 'failed',
      code: result.code,
      signal: result.signal,
      error: result.error,
      seconds: result.seconds,
      log: result.log,
    });
    return null;
  }
  try {
    return listedTests(result.stdout);
  } catch (error) {
    runner.record({ task: name, phase: 2, status: 'failed', code: 1, signal: null, error: error.message, seconds: result.seconds, log: result.log });
    return null;
  }
}

async function partition(runner, inputs, exclusive, allocation) {
  const heavyIsolated = heavyMovesToIsolation(allocation.rustThreads);
  const filters = partitionFilters(inputs.packages, exclusive, allocation.rustThreads);
  const lists = {};
  for (const [part, filter] of Object.entries(filters)) {
    lists[part] = await listPart(runner, inputs, `List ${part} Rust tests`, filter);
    if (!lists[part]) return false;
  }
  const problems = verifyPartition(lists.all, lists.parallel, lists.isolated);
  runner.record({
    task: 'Verify the Rust test partition',
    phase: 2,
    status: problems.length ? 'failed' : 'passed',
    code: problems.length ? 1 : 0,
    signal: null,
    error: problems.join('; ') || null,
    seconds: 0,
    log: '',
  });
  for (const problem of problems) console.error(`partition: ${problem}`);
  if (problems.length) return false;
  runner.filters = filters;
  runner.lists = lists;
  console.log(
    `rust tests selected=${lists.all.length} parallel=${lists.parallel.length} isolated=${lists.isolated.length} heavy_task_test=${heavyIsolated ? 'phase 4' : 'phase 3'}`,
  );
  return true;
}

async function testsMode(runner, inputs) {
  const { budget, cpu } = runner.resources;
  const allocation = allocate({ os: inputs.system, budget, browser: inputs.browser, rust: inputs.part !== 'browser' });
  console.log(
    `detected_cpu=${cpu} detected_ram_gib=${runner.resources.ramGiB} budget=${budget} rust_threads=${allocation.rustThreads} browser_workers=${allocation.browserWorkers} browser_cache_hit=${inputs.browserCacheHit}`,
  );

  let started = Date.now();
  let prepared = true;
  if (!inputs.rust) {
    runner.skip('Doctests', 2, noRust(inputs));
    runner.skip('Capture nextest metadata', 2, noRust(inputs));
  } else {
    // Doctests still run when the metadata capture fails, as the earlier step ran them after a failed nextest run.
    await runner.task(
      {
        name: 'Doctests',
        steps: [
          run('cargo', [
            'test',
            '--config',
            '.github/ci-profile.toml',
            '--locked',
            '--workspace',
            ...inputs.features,
            '--doc',
            '--no-fail-fast',
          ]),
        ],
      },
      2,
    );
    prepared = await runner.task(
      {
        name: 'Capture nextest metadata',
        metadata: true,
        steps: [
          async (r, task) => {
            const result = await r.command(task, nextestBin(r.env), [
              'nextest',
              'list',
              ...rustOptions(inputs),
              '--config-file',
              '.github/nextest.toml',
              '--list-type',
              'binaries-only',
              '--message-format',
              'json',
            ]);
            if (succeeded(result)) writeFileSync(join(r.work, 'binaries.json'), result.stdout);
            return result;
          },
          async (r, task) => {
            const result = await r.command(task, 'cargo', ['metadata', '--format-version', '1', '--locked']);
            if (succeeded(result)) writeFileSync(join(r.work, 'cargo-metadata.json'), result.stdout);
            return result;
          },
        ],
      },
      2,
    );
    if (prepared) {
      const exclusive = exclusiveFilter(readFileSync('.github/nextest.toml', 'utf8'));
      prepared = await partition(runner, inputs, exclusive, allocation);
    }
  }
  runner.phases.phase2_cargo_prep_s = seconds(started);

  const plan = planTasks(runner, inputs, allocation, prepared);
  runner.plan = plan;
  started = Date.now();
  await runParallel(runner, plan.parallel, allocation, budget);
  runner.phases.phase3_parallel_s = seconds(started);
  started = Date.now();
  for (const task of plan.isolated) {
    if (runner.cancelled)
      runner.record({ task: task.name, phase: 4, status: 'cancelled', code: null, signal: runner.cancelled, seconds: 0, log: '' });
    else if (task.blocked) runner.blocked(task.name, 4, task.blocked);
    else if (task.skip) runner.skip(task.name, 4, task.skip);
    else await runner.task(task, 4);
  }
  runner.phases.phase4_isolated_s = seconds(started);
}

export function planTasks(runner, inputs, allocation, prepared) {
  const parallel = [];
  const isolated = [];
  const rustBlocked = inputs.rust && !prepared ? 'the Rust tests could not be prepared' : null;
  const lists = runner.lists;

  if (inputs.rust) {
    const threads = allocation.sequential ? aloneThreads(runner.resources.cpu) : allocation.rustThreads;
    parallel.push({
      name: 'Rust tests',
      weight: allocation.sequential ? 1 : Math.max(1, allocation.rustThreads),
      blocked: rustBlocked,
      skip: lists && lists.parallel.length === 0 ? 'no parallel Rust test is selected' : null,
      steps: [nextestRun(inputs, runner.filters?.parallel ?? packageFilter(inputs.packages), threads)],
    });
  }
  if (inputs.browser)
    parallel.push({
      name: 'Browser workflows',
      weight: allocation.sequential ? 1 : allocation.browserWorkers,
      steps: [run(process.execPath, ['tests/ui/run.mjs'], browserEnv(runner, 'functional', allocation.browserWorkers || 1))],
    });
  if (inputs.rust && inputs.heavySteps)
    parallel.push({ name: 'Mixed-direction PDF rotations and extraction', weight: 1, steps: [pdfStep()] });
  if (inputs.heavySteps)
    parallel.push({
      name: 'Interrupted batch recovery and masked CLI exports',
      weight: 1,
      steps: [run('python3', ['tests/fixtures/check_cli.py'])],
    });
  if (inputs.system === 'macOS')
    parallel.push({ name: 'Atomic Mac installation and upgrade', weight: 1, steps: [run('bash', ['tests/fixtures/check_mac_install.sh'])] });

  if (inputs.rust)
    isolated.push({
      name: 'Exclusive Rust tests',
      blocked: rustBlocked,
      skip: lists && lists.isolated.length === 0 ? 'no exclusive Rust test is selected' : null,
      steps: [nextestRun(inputs, runner.filters?.isolated ?? null, aloneThreads(runner.resources.cpu))],
    });
  if (inputs.browser) {
    isolated.push({
      name: 'Studio browser workflow',
      steps: [run(process.execPath, ['tests/ui/run.mjs'], browserEnv(runner, 'studio', 1))],
    });
    isolated.push({
      name: 'Scrolling measurement',
      steps: [run(process.execPath, ['tests/ui/scrolling.mjs'], browserEnv(runner, '', 1))],
    });
  }
  if (inputs.system === 'macOS') {
    isolated.push({
      name: 'Viewer memory and restart after 600 open and close cycles',
      steps: [run(process.execPath, ['scripts/measure.mjs', '--long'], { FF_PROFILE: 'debug' })],
    });
    isolated.push({
      name: 'Reopen eight OCR exports from a known receipt',
      steps: [run('python3', ['tests/fixtures/check_ocr.py', '/System/Library/Fonts/Supplemental/Arial.ttf'])],
    });
  }
  if (inputs.system === 'Linux' && inputs.part !== 'browser') isolated.push({ name: 'Notices check', steps: [run(process.execPath, ['scripts/notices.mjs', '--check'])] });
  return { parallel, isolated };
}

/**
 * Runs Phase 3 tasks with a concurrency limit.
 *
 * Forward progress: when nothing is running, the next queued task always starts, even if memory is low
 * or the task weighs more than the budget. When tasks are running and every queued task is deferred,
 * the scheduler waits for a running task to finish before it looks again, so it never spins.
 */
export async function runParallel(runner, tasks, allocation, budget, hooks = {}) {
  const lowMemory =
    hooks.lowMemory ??
    (() => {
      if (process.platform !== 'linux') return false;
      const available = availableKiB();
      return available !== null && available < LOW_MEMORY_KIB;
    });
  const pending = [...tasks];
  const running = new Set();
  let used = 0;
  const limit = allocation.sequential ? 1 : budget;
  const launch = (task) => {
    used += task.weight;
    const promise = (async () => {
      if (task.blocked) runner.blocked(task.name, 3, task.blocked);
      else if (task.skip) runner.skip(task.name, 3, task.skip);
      else await runner.task(task, 3);
    })()
      .catch((error) => {
        runner.record({ task: task.name, phase: 3, status: 'failed', code: 1, signal: null, error: error.message, seconds: 0, log: '' });
      })
      .finally(() => {
        used -= task.weight;
        running.delete(promise);
      });
    running.add(promise);
  };
  while (pending.length || running.size) {
    if (runner.cancelled) {
      for (const task of pending.splice(0))
        runner.record({ task: task.name, phase: 3, status: 'cancelled', code: null, signal: runner.cancelled, seconds: 0, log: '' });
      if (running.size) await Promise.race([...running]);
      continue;
    }
    let startedAny = false;
    for (let i = 0; i < pending.length; ) {
      const task = pending[i];
      if (running.size === 0) {
        // Nothing is running, so the next task starts alone and the queue always moves forward.
        pending.splice(i, 1);
        launch(task);
        startedAny = true;
        if (allocation.sequential) break;
        continue;
      }
      const fits = used + task.weight <= limit;
      if (!fits || lowMemory()) {
        i++;
        continue;
      }
      pending.splice(i, 1);
      launch(task);
      startedAny = true;
    }
    if (running.size) {
      // Either the budget is full or admission is deferred. Wait for a running task to finish.
      await Promise.race([...running]);
    } else if (!pending.length) break;
    else if (!startedAny) {
      // Unreachable while the rule above starts a task whenever nothing runs. Kept so a future change cannot spin.
      launch(pending.shift());
    }
  }
}

function report(runner, entry) {
  if (entry.status === 'skipped' || entry.status === 'blocked') return;
  try {
    const file = join(runner.env.RUNNER_TEMP || os.tmpdir(), 'ci-report.jsonl');
    appendFileSync(
      file,
      `${JSON.stringify({ label: entry.task, seconds: entry.seconds, exit: entry.status === 'passed' ? 0 : (entry.code ?? 1), signal: entry.signal, cargo: null })}\n`,
    );
  } catch {
    // Measuring never decides the result.
  }
}

function finish(runner, inputs, expected) {
  runner.sample();
  clearInterval(runner.sampler);
  const names = runner.records.map((record) => record.task);
  const problems = [];
  for (const name of expected) {
    const count = names.filter((n) => n === name).length;
    if (count !== 1) problems.push(`${name} was recorded ${count} times`);
  }
  for (const record of runner.records) if (!['passed', 'skipped'].includes(record.status)) problems.push(`${record.task}: ${record.status}`);
  if (runner.cancelled) problems.push(`stopped by ${runner.cancelled}`);

  const cell = (value) => String(value ?? '').replace(/[|\r\n]+/g, ' ');
  const rows = [
    '| Task | Phase | Status | Exit | Signal | Seconds | Log |',
    '| --- | ---: | --- | ---: | --- | ---: | --- |',
    ...runner.records.map(
      (r) =>
        `| ${cell(r.task)} | ${r.phase} | ${cell(r.status)}${r.reason ? ` (${cell(r.reason)})` : ''}${r.error ? ` (${cell(r.error)})` : ''} | ${r.code ?? ''} | ${r.signal ?? ''} | ${r.seconds} | ${r.log ? basename(r.log) : ''} |`,
    ),
  ];
  console.log(rows.join('\n'));
  // One machine-readable line per task, so recovery can tell which task of a combined step failed.
  for (const r of runner.records)
    console.log(
      `parallel-ci-status phase=${r.phase} task=${JSON.stringify(r.task)} status=${r.status} exit=${Number.isInteger(r.code) ? r.code : ''} signal=${r.signal ?? ''}`,
    );
  for (const record of runner.records) report(runner, record);

  const telemetry = {
    ...runner.phases,
    detected_cpu: runner.resources.cpu,
    detected_ram_gib: runner.resources.ramGiB,
    budget: runner.resources.budget,
    browser_cache_hit: inputs.browserCacheHit,
    peak_rss_mib: runner.peak,
  };
  console.log(`parallel-ci-telemetry ${JSON.stringify(telemetry)}`);
  if (runner.env.GITHUB_STEP_SUMMARY) {
    try {
      appendFileSync(
        runner.env.GITHUB_STEP_SUMMARY,
        `\n### In-runner parallel execution\n\n${rows.join('\n')}\n\n\`\`\`json\n${JSON.stringify(telemetry, null, 2)}\n\`\`\`\n`,
      );
    } catch {
      // The summary never decides the result.
    }
  }
  for (const problem of problems) console.error(`parallel CI: ${problem}`);
  if (!problems.length) {
    try {
      rmSync(runner.work, { recursive: true, force: true, maxRetries: 5, retryDelay: 200 });
    } catch (error) {
      console.error(`parallel CI: cleanup failed: ${error.message}`);
    }
  } else console.error(`parallel CI: logs are in ${runner.logs}`);
  process.exitCode = problems.length ? 1 : 0;
}

async function main() {
  const mode = process.argv[2];
  if (mode !== 'build' && mode !== 'tests') {
    console.error('Usage: ci-parallel-runner.mjs build|tests');
    process.exitCode = 2;
    return;
  }
  let inputs;
  let runner;
  try {
    inputs = readInputs(process.env);
    runner = new Runner(process.env);
  } catch (error) {
    console.error(`parallel CI: ${error.message}`);
    process.exitCode = 1;
    return;
  }
  let expected = [];
  try {
    if (mode === 'build') {
      if (inputs.system !== 'Linux') throw new Error('the combined build runs on Linux only');
      await buildMode(runner, inputs);
      expected = ['Build the programs', 'Build the tests', 'Prepare the browser'];
    } else {
      await testsMode(runner, inputs);
      expected = [...runner.plan.parallel, ...runner.plan.isolated].map((task) => task.name);
    }
  } catch (error) {
    console.error(`parallel CI: ${error.stack ?? error.message}`);
    runner.record({ task: 'Parallel runner', phase: 0, status: 'failed', code: 1, signal: null, error: error.message, seconds: 0, log: '' });
  }
  const alive = () => [...runner.children].some((child) => child.exitCode === null && child.signalCode === null);
  while (alive()) await sleep(100);
  finish(runner, inputs, expected);
}

const invoked = process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url);
if (invoked) await main();
