import { deepStrictEqual, match, notStrictEqual, ok, strictEqual } from 'node:assert';
import { execFileSync, spawnSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { delimiter, join } from 'node:path';
import { test } from 'node:test';
import { pathToFileURL } from 'node:url';
import { readWorkspace } from './ci-packages.mjs';
import { priorGreenCi } from './ci-preserve.mjs';

const workflow = readFileSync('.github/workflows/ci.yml', 'utf8');
const parallel = readFileSync('.github/ci-parallel-runner.mjs', 'utf8');
test('the cache includes the ff dependency and excludes every workspace package', () => {
  const block = workflow.match(/cache-directories: \|\n((?: +!?target\/.*\n)+)/)[1];
  const [include, ...exclude] = block.trim().split(/\s+/);
  strictEqual(include, 'target/debug/build/*');
  const excluded = (name) =>
    exclude.some((pattern) => {
      ok(pattern.startsWith('!target/debug/build/'));
      const suffix = pattern.slice('!target/debug/build/'.length);
      return suffix.endsWith('*') ? name.startsWith(suffix.slice(0, -1)) : name === suffix;
    });
  strictEqual(excluded('ff'), false);
  for (const { name } of readWorkspace(process.cwd())) ok(excluded(name), name);
});

test('restored dependencies never bring outputs of the workspace into a build', (t) => {
  const cwd = mkdtempSync(join(tmpdir(), 'restored-cache-'));
  t.after(() => rmSync(cwd, { recursive: true, force: true }));
  const env = { ...process.env, RUNNER_TEMP: cwd, GITHUB_OUTPUT: join(cwd, 'output') };
  const step = workflow.split('        id: found\n        run: |\n')[1].split('\n      - ')[0];
  const probe = () => execFileSync('bash', ['-euc', step], { cwd, env });
  probe();
  const root = join(cwd, 'target/debug/build');
  const packages = readWorkspace(process.cwd()).map((p) => p.name);
  for (const name of ['ff', 'image', ...packages]) mkdirSync(join(root, name), { recursive: true });
  probe();
  strictEqual(readFileSync(env.GITHUB_OUTPUT, 'utf8'), 'libraries=false\nlibraries=true\n');
  for (const name of packages) ok(!existsSync(join(root, name)), name);
  for (const name of ['ff', 'image']) ok(existsSync(join(root, name)), name);
});

/** The jobs of a workflow by name, with the steps that an alias repeats written out. */
function jobsOf(source) {
  const anchors = new Map(
    [...source.matchAll(/^      - &([\w-]+)\n((?: {8}.*\n|\n)+)/gm)].map(([, name, step]) => [name, `      - &${name}\n${step}`]),
  );
  const parts = source.split('\njobs:\n')[1].split(/^  ([\w-]+):\n/m);
  const jobs = {};
  for (let i = 1; i < parts.length; i += 2)
    jobs[parts[i]] = parts[i + 1].replace(/^      - \*([\w-]+)\n/gm, (_, name) => anchors.get(name));
  return jobs;
}
const stepsOf = (job) => (job.split(/^    steps:\n/m)[1] ?? '').split(/^(?=      - )/m);
/** The value of a key, also when it is folded over several lines. */
const valueOf = (step, key) =>
  step
    .match(new RegExp(`^( +(?:- )?)${key}: (?:>-\\n((?:\\1 +.*\\n)+)|(.*)\\n)`, 'm'))
    ?.slice(2)
    .find(Boolean)
    ?.trim();

/** The expression as GitHub reads it. Everything a step could have found counts as missing, which is when it saves. */
function allows(expression, github) {
  const text = expression.replace(/^\$\{\{|\}\}$/g, '').replace(/steps\.[\w.-]+/g, "''");
  return Boolean(
    new Function('github', 'runner', 'matrix', 'needs', 'inputs', 'cancelled', `return (${text})`)(
      github,
      { os: 'Linux' },
      { media: 'linux-x64' },
      { scope: { outputs: { packages: 'all', route: 'full' } } },
      {},
      () => false,
    ),
  );
}
const owner = { repository: 'golam-sorwar/QuireHut', repository_owner: 'golam-sorwar', actor: 'golam-sorwar' };
const onMain = { ...owner, event_name: 'workflow_dispatch', ref: 'refs/heads/main', job: 'test' };
const elsewhere = [
  { ...owner, event_name: 'pull_request', ref: 'refs/pull/7/merge', event: { pull_request: { number: 7 } } },
  { ...owner, event_name: 'pull_request', ref: 'refs/pull/7/merge', actor: 'someone', event: { pull_request: { number: 7 } } },
  { ...owner, event_name: 'workflow_dispatch', ref: 'refs/heads/work/other' },
].map((github) => ({ ...github, job: 'test' }));

/** The systems of the lint and test jobs in a full run. */
const systems = {
  'lint-linux': ['ubuntu-24.04'],
  'lint-windows': ['windows-2022'],
  test: ['ubuntu-24.04', 'macos-15', 'windows-2022'],
};
const systemOf = (os) => ({ ubuntu: 'Linux', macos: 'macOS', windows: 'Windows' })[os.split('-')[0]];

test('every job that builds Rust restores its libraries, only main saves them, and Linux lint does too', () => {
  const jobs = jobsOf(workflow);
  const building = Object.keys(jobs).filter((name) => /cargo (?:build|clippy|test) /.test(jobs[name]));
  deepStrictEqual(building, Object.keys(systems));
  const shared = new Set();
  for (const name of building) {
    const listed = [
      ...[...jobs[name].matchAll(/(?<!fallback_)\bos"?: ?"?((?:ubuntu|macos|windows)-[\w.-]+)/g)].map((m) => m[1]),
      ...[...jobs[name].matchAll(/^    runs-on: ((?:ubuntu|macos|windows)-[\w.-]+)$/gm)].map((m) => m[1]),
    ];
    deepStrictEqual([...new Set(listed)].sort(), [...systems[name]].sort());
    const steps = stepsOf(jobs[name]);
    // One step restores at once and saves at the end of the job.
    const caches = steps.filter((step) => /uses: Swatinem\/rust-cache@[0-9a-f]{40} /.test(step));
    strictEqual(caches.length, 1, name);
    ok(steps.indexOf(caches[0]) < steps.findIndex((step) => /cargo (?:build|clippy|test) /.test(step)), name);
    ok(!caches[0].includes('lookup-only'));
    const save = valueOf(caches[0], 'save-if');
    // The lints end first. If they saved as well, their few libraries would take the key from those of the tests.
    strictEqual(allows(save, { ...onMain, job: name }), name === 'test', name);
    for (const github of elsewhere) ok(!allows(save, { ...github, job: name }), `${name} ${github.ref}`);
    strictEqual(valueOf(caches[0], 'if'), undefined, name);
    shared.add(valueOf(caches[0], 'shared-key'));
  }
  // The key names the system, the runtime image, the features and the linkers, so an entry never serves another combination.
  deepStrictEqual(
    [...shared],
    [
      "ci-test-ubuntu-24.04-${{ env.ImageOS || 'ubuntu-24.04' }}-heif-${{ hashFiles('.github/ci-profile.toml') }}",
      "ci-test-windows-2022-${{ env.ImageOS || 'windows-2022' }}-base-${{ hashFiles('.github/ci-profile.toml') }}",
      "ci-test-${{ matrix.os }}-${{ env.ImageOS || matrix.os }}-${{ matrix.os == 'ubuntu-24.04' && 'heif' || 'base' }}-${{ hashFiles('.github/ci-profile.toml') }}",
    ],
  );
  // Only then do both jobs of a system compile with the same features.
  match(jobs['lint-linux'], /--features ff-worker\/heif/);
  ok(!/--features/.test(jobs['lint-windows'].split('    steps:\n')[0]));
  match(jobs.test, /FEATURES: \$\{\{ matrix\.heif && '--features ff-worker\/heif' \|\| '' \}\}/);
  match(jobs.test, /"os":"windows-2022","fallback_os":"windows-2022","heif":false/);
  ok(!/"os":"ubuntu-24\.04","fallback_os":"ubuntu-24\.04","heif":false/.test(jobs.test));
  // The table of stored entries looks for the same names.
  const listed = jobs['caches-tests'].split('EXPECTED_RUST: |\n')[1];
  for (const os of systems.test)
    for (const image of os === 'ubuntu-24.04'
      ? ['ubuntu24', 'ubuntu26']
      : os === 'windows-2022'
        ? ['win22', 'win25']
        : ['macos15', 'macos26'])
      ok(
        listed.includes(
          `v0-rust-ci-test-${os}-${image}-${os === 'ubuntu-24.04' ? 'heif' : 'base'}-\${{ hashFiles('.github/ci-profile.toml') }}-\n`,
        ),
        `${os} ${image}`,
      );
});

test('changed settings of the workspace still find the last Rust entry and lead to a new one', () => {
  const jobs = jobsOf(workflow);
  for (const name of Object.keys(systems)) {
    const steps = stepsOf(jobs[name]);
    const at = steps.findIndex((step) => step.includes('Swatinem/rust-cache@'));
    // The action adds every file of this name below the root to the last part of the key and to nothing else. Without
    // an exact match it takes the newest entry with the same parts before it.
    strictEqual(valueOf(steps[at - 1], 'SETTINGS'), '${{ needs.scope.outputs.profile }}', name);
    strictEqual(
      valueOf(steps[at - 1], 'run'),
      'mkdir -p target/settings/.cargo && echo "# $SETTINGS" > target/settings/.cargo/config.toml',
    );
    ok(!steps[at].includes('outputs.profile'), name);
    // Libraries of our own that an older entry might hold are moved away before anything compiles.
    match(steps[at + 1], /^        id: found\n/m);
  }
});

test('one Mac runs the complete lints before it builds and tests', () => {
  const { 'lint-linux': lint, 'lint-windows': windows, test: tests, ...others } = jobsOf(workflow);
  strictEqual(valueOf(lint, 'runs-on'), 'ubuntu-24.04');
  strictEqual(valueOf(windows, 'runs-on'), 'windows-2022');
  for (const job of ['scope', 'preflight', 'result', 'caches']) ok(!/runs-on: macos/.test(others[job]), job);
  const steps = stepsOf(tests);
  const command = (step) =>
    step.match(/^        run: (node .*cargo clippy .+)$/m)?.[1].replace(/ --features ff-worker\/heif/, '');
  const at = steps.findIndex(command);
  const clippy = steps[at];
  strictEqual(command(clippy), command(stepsOf(lint).find(command)));
  strictEqual(command(clippy), command(stepsOf(windows).find(command)));
  match(
    command(clippy),
    / -- cargo clippy --config \.github\/ci-profile\.toml --locked --workspace --all-targets -- -D warnings$/,
  );
  ok(!/continue-on-error/.test(clippy));
  // Before the build and the tests, which take most of an hour on the Mac. A lint that fails stops the job there,
  // and nothing that follows forgives it.
  strictEqual(steps.filter(command).length, 1);
  match(clippy, /^      - name: Clippy\n/);
  ok(steps.findIndex((step) => /^      - name: Build the programs\n/.test(step)) > at);
  strictEqual(valueOf(clippy, 'if'), "runner.os == 'macOS' && needs.scope.outputs.route == 'full'");
  const before = (pattern) => {
    const index = steps.findIndex((step) => pattern.test(step));
    ok(index > at, String(pattern));
  };
  before(/cargo build /);
  before(/cargo test .*--no-run/);
  before(/ci-parallel-runner\.mjs tests/);
  match(parallel, /'nextest',\n\s+'run',/);
  match(parallel, /'--doc',\n\s+'--no-fail-fast'/);
  // The page that the Rust build reads is there by then.
  ok(steps.findIndex((step) => step.includes('test -s apps/desktop/dist/index.html')) < at);
  ok(steps.findIndex((step) => step.includes('pnpm build')) < at);

  const runs = (step, { os = 'macOS', route = 'full' } = {}) =>
    new Function('runner', 'needs', `return ${valueOf(step, 'if')}`)({ os }, { scope: { outputs: { route } } });
  strictEqual(runs(clippy), true);
  for (const more of [{ os: 'Linux' }, { os: 'Windows' }, { route: 'mac' }])
    strictEqual(runs(clippy, more), false, JSON.stringify(more));
  match(tests, /id: programs\n(?:        if: runner\.os != 'Linux'\n)?        run: node .* cargo build /);

  // Its libraries go where the entry of the tests is taken from, so that the next run finds both.
  ok(!/CARGO_TARGET_DIR|--target-dir/.test(tests));
  match(tests, /cache-directories: \|\n +target\/debug\/build\/\*\n/);
  match(
    tests,
    /rustup toolchain install 1\.100\.1 --profile minimal \$\{\{ runner\.os == 'macOS' && '--component clippy' \|\| '' \}\}/,
  );
});

test('a failed lint on the Mac makes CI result fail', (t) => {
  const jobs = jobsOf(workflow);
  const clippy = stepsOf(jobs.test).find((step) => step.includes('cargo clippy'));
  // The command of the step passes on what Cargo says.
  const dir = mkdtempSync(join(tmpdir(), 'mac lints & '));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  const exit = (status) => {
    writeFileSync(join(dir, 'cargo'), `#!/bin/sh\n[ "$1" = clippy ] || exit 99\nexit ${status}\n`, { mode: 0o700 });
    const env = { ...process.env, PATH: dir + delimiter + process.env.PATH, RUNNER_TEMP: dir };
    return spawnSync('bash', ['-e', '-o', 'pipefail', '-c', valueOf(clippy, 'run')], { env }).status;
  };
  strictEqual(exit(0), 0);
  strictEqual(exit(101), 101);
  // Neither the step nor the job forgives a failure, so the job fails.
  ok(!/continue-on-error/.test(jobs.test));
  // The job "CI result" always runs, waits for that job and reads its result.
  strictEqual(valueOf(jobs.result, 'name'), 'CI result');
  strictEqual(valueOf(jobs.result, 'if'), 'always()');
  match(valueOf(jobs.result, 'needs'), /\btest\b/);
  match(jobs.result, /CHECKS: \$\{\{ toJSON\(needs\) \}\}/);
  ok(!/continue-on-error/.test(stepsOf(jobs.result).find((step) => step.includes('jq -e --arg event'))));
  const outputs = { app: 'true', site: 'true', route: 'full', packages: 'all' };
  const needs = { scope: { result: 'success', outputs }, frontend: { result: 'skipped' } };
  for (const job of ['website', 'preflight', 'lint-linux', 'lint-windows', 'test']) needs[job] = { result: 'success' };
  for (const event of ['pull_request', 'workflow_dispatch']) {
    ok(passed(needs, event));
    ok(!passed({ ...needs, test: { result: 'failure' } }, event));
  }
});

test('Mac and Windows install the checkers while Cargo builds, and no test starts without them', () => {
  const steps = stepsOf(jobsOf(workflow).test);
  const at = (text) => {
    const found = steps.flatMap((step, i) => (step.includes(text) ? [i] : []));
    strictEqual(found.length, 1, text);
    return found[0];
  };
  const build = at('cargo build ');
  const behind = steps.filter((step) => /^        background:/m.test(step));
  deepStrictEqual(
    behind.map((step) => [valueOf(step, 'if'), valueOf(step, 'background')]),
    [
      ["runner.os == 'macOS'", 'true'],
      ["runner.os == 'Windows'", 'true'],
    ],
  );
  for (const step of behind) {
    ok(steps.indexOf(step) < build);
    // A failure is reported where the job waits. Changes to the search path would only arrive there, in another order.
    ok(!/continue-on-error|GITHUB_PATH|GITHUB_ENV/.test(step));
    ok(!/\bnasm\b|pkgconf/.test(step));
  }
  const first = at('- name: Compiler tools\n');
  ok(first < steps.indexOf(behind[0]));
  match(steps[first], /brew install nasm pkgconf\n/);
  match(steps[first], /choco install -y nasm\n/);
  // Everything after this line may use the checkers. Nothing between them and this line does.
  const wait = at('        wait-all:\n');
  ok(at('cargo test --config .github/ci-profile.toml --locked --workspace --no-run') < wait);
  ok(!/continue-on-error|^        if:/m.test(steps[wait]));
  const checks = steps.flatMap((step, i) => (/fixtures\n|run: &fixtures/.test(step) ? [i] : []));
  deepStrictEqual(
    checks.map((i) => valueOf(steps[i], 'if')),
    ["runner.os == 'Linux'", "runner.os != 'Linux'"],
  );
  ok(checks[0] < build && checks[1] === wait + 1);
  ok(wait < at('ci-parallel-runner.mjs tests'));
});

test('a failed engine build leaves its log with the run', () => {
  const steps = stepsOf(jobsOf(workflow).test);
  const keep = steps[steps.findIndex((step) => step.includes('run: node scripts/ffmpeg.mjs ')) + 1];
  strictEqual(valueOf(keep, 'if'), 'failure()');
  match(keep, /uses: actions\/upload-artifact@cf430e030ddbb5b0abf93d22962f4752f3646cd9 # v7\.0\.2\n/);
  match(keep, /path: vendor\/logs\/\n/);
  // An earlier step can fail as well, and then there is no log.
  match(keep, /if-no-files-found: ignore\n/);
  match(keep, /retention-days: 7\n/);
  // A second attempt must not fail because the first one left a file of the same name.
  match(keep, /name: engine-log-\$\{\{ matrix\.os \}\}-\$\{\{ github\.run_attempt \}\}\n/);
});

test('every test of the packages runs in CI, and packaging also on Windows and Mac', () => {
  match(jobsOf(workflow).scope, /^          node --test \.github\/\*\.test\.mjs tests\/fixtures\/\*\.test\.mjs$/m);
  const desktop = stepsOf(jobsOf(workflow).test).find((step) => step.includes('- name: Check platform-specific desktop'));
  strictEqual(valueOf(desktop, 'if'), "runner.os != 'Linux'");
  // The shell stops at the first failure, because the job names bash.
  match(desktop, /run: \|\n          pnpm test\n          cd \.\.\/\.\. && node --test tests\/fixtures\/packaging\.test\.mjs\n/);
  match(jobsOf(workflow).test, /^    defaults:\n      run:\n        shell: bash\n/m);
});

test('scope checks use the default compiler and keep the pinned compiler for builds', (t) => {
  const step = stepsOf(jobsOf(workflow).scope).find((s) => s.startsWith('      - name: Repository rules and routing tests\n'));
  ok(step);
  const script = step
    .split('        run: |\n')[1]
    .split('\n')
    .map((line) => line.replace(/^          /, ''))
    .join('\n');
  const dir = mkdtempSync(join(tmpdir(), 'scope compiler '));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  const log = join(dir, 'calls');
  writeFileSync(
    join(dir, 'node'),
    '#!/bin/bash\nprintf "%s|%s\\n" "${RUSTUP_TOOLCHAIN+set}" "$*" >> "$SCOPE_LOG"\n',
    { mode: 0o755 },
  );
  const result = spawnSync('bash', ['--noprofile', '--norc', '-e', '-o', 'pipefail', '-c', script], {
    cwd: dir,
    encoding: 'utf8',
    env: { ...process.env, PATH: dir + delimiter + process.env.PATH, RUSTUP_TOOLCHAIN: '1.100.1', SCOPE_LOG: log },
  });
  strictEqual(result.status, 0, result.stderr);
  deepStrictEqual(readFileSync(log, 'utf8').trim().split('\n'), [
    '|scripts/rules.mjs',
    '|scripts/check-agent-docs.mjs',
    '|--test .github/*.test.mjs tests/fixtures/*.test.mjs',
  ]);
  match(workflow.split('\njobs:\n')[0], /^env:\n(?:(?: .*)?\n)*?  RUSTUP_TOOLCHAIN: 1\.100\.1\n/m);
  ok(!/RUSTUP_TOOLCHAIN/.test(workflow.replace(step, '').split('\njobs:\n')[1]));
});

test('nothing in a pull request can save a cache', () => {
  for (const file of ['ci', 'site']) {
    const source = readFileSync(`.github/workflows/${file}.yml`, 'utf8');
    let saving = 0;
    for (const step of Object.values(jobsOf(source)).flatMap(stepsOf)) {
      const action = step.match(/uses: ([\w./-]+)@/)?.[1] ?? '';
      // The plain action restores and saves. Only its two halves let a run do one without the other.
      ok(action !== 'actions/cache', step);
      let save;
      if (action === 'actions/cache/save') save = valueOf(step, 'if');
      else if (action === 'Swatinem/rust-cache') save = valueOf(step, 'save-if');
      else if (action === 'actions/setup-node') {
        save = valueOf(step, 'cache');
        // Without this the action could choose a cache of its own.
        strictEqual(valueOf(step, 'package-manager-cache'), 'false', step);
      } else {
        if (/^(?:actions|pnpm)\/(?:action-)?setup/.test(action)) ok(!/\bcache:/.test(step), step);
        continue;
      }
      saving += 1;
      ok(save && allows(save, onMain), step);
      for (const github of elsewhere) ok(!allows(save, github), step);
    }
    ok(saving > 0, file);
  }
});

test('the entries that only a release needs are read in every run on main, under the keys of the release', () => {
  const release = readFileSync('.github/workflows/release.yml', 'utf8');
  const jobs = jobsOf(workflow);
  const plain = (text) => text.replace(/^ +/gm, '').trim();
  // The same program gives both workflows the parts of the keys.
  const pins = (source) => plain(source.split('node <<\'NODE\' >> "$GITHUB_OUTPUT"\n')[1].split(/^ +NODE$/m)[0]);
  strictEqual(pins(workflow), pins(release));
  const hashes = (text) => [...text.matchAll(/hashFiles\([^)]*\)/g)].map(([call]) => call);
  const known = new Set(hashes(release));
  const read = [...stepsOf(jobs['lint-linux']), ...stepsOf(jobs['lint-windows']), ...stepsOf(jobs.test)].filter((step) => step.includes('actions/cache/restore@'));
  const named = new Map([...workflow.matchAll(/: &([\w-]+) (.+)$/gm)].map(([, name, key]) => [name, key]));
  const keys = read
    .map((step) => step.match(/\bkey: (?:&[\w-]+ )?(?:\*([\w-]+)|(.+))/))
    .map(([, name, key]) => named.get(name) ?? key);
  for (const [start, names] of [
    ['media-', ['windows-x64', 'macos-intel']],
    ['ocr-', ['ubuntu-24.04', 'macos-15', 'macos-15-intel', 'windows-2022']],
    ['mac-tools-', ['macos-15-intel']],
    ['model-data-', ['']],
  ])
    for (const name of names) {
      const key = keys.find((k) => k.startsWith(start + name + (name ? '-' : '${{')));
      ok(key, start + name);
      for (const call of hashes(key)) ok(known.has(call), call);
    }
  // The systems that run the tests read their own media engine there.
  ok(keys.some((k) => k.startsWith('media-${{ matrix.media }}-')));
  // They are read beside the tests, which must not see their files and which take longest. Clippy is over by then,
  // and a warning in it changes nothing. A Windows entry has another version, so only a Windows machine finds it.
  const steps = [...stepsOf(jobs['lint-linux']), ...stepsOf(jobs['lint-windows'])];
  const kept = steps.filter((step) => step.includes('actions/cache/restore@') && !step.includes('/var/cache/apt/'));
  strictEqual(kept.length, 16);
  for (const job of [jobs['lint-linux'], jobs['lint-windows']]) {
    const own = stepsOf(job);
    const clippy = own.findIndex((step) => step.includes('cargo clippy'));
    for (const step of own.filter((step) => step.includes('actions/cache/restore@') && !step.includes('/var/cache/apt/'))) ok(own.indexOf(step) > clippy);
  }
  for (const step of kept) {
    const system = /ocr-windows/.test(step) ? 'Windows' : 'Linux';
    strictEqual(valueOf(step, 'if'), `runner.os == '${system}' && github.ref == 'refs/heads/main' && !cancelled()`);
  }
});

test('CI reads and lists every engine under the key and the path with which the release stores it', () => {
  const text = (name) => readFileSync(`.github/workflows/${name}.yml`, 'utf8');
  /** The value of one input of a step: a word, a block of lines, or an alias for either. */
  const input = (source, step, name) => {
    const found = step.match(new RegExp(`\\b${name}: (?:&[\\w-]+ )?(.+)((?:\\n {12}.+)*)`));
    if (!found) return '';
    const [, first, block] = found;
    if (first.startsWith('*')) return input(source, source.split(`: &${first.slice(1)} `)[1].replace(/^/, `${name}: `), name);
    return first === '|' ? block.replace(/^ +/gm, '').trim() : first.replace(/ \}$/, '');
  };
  const describe = (source, step, key) =>
    [
      input(source, step, 'path').replace('${{ runner.temp }}', '/Users/runner/work/_temp'),
      /enableCrossOsArchive: true/.test(step),
      key,
    ]
      .join(' | ')
      .replaceAll('steps.pins.outputs.', 'needs.scope.outputs.');
  const release = text('release');
  // More than one job can name the same machine.
  const pairs = new Map([...release.matchAll(/\{ os: ([\w.-]+), fallback_os: [\w.-]+, name: ([\w-]+) \}/g)].map(([, os, name]) => [name, os]));
  const machines = [...pairs].map(([name, os]) => ({ os, name }));
  deepStrictEqual(machines.map(({ name }) => name).sort(), ['linux-x64', 'macos-apple-silicon', 'macos-intel', 'windows-x64']);
  const stored = new Set();
  // Jobs share one list of steps there, so the text is taken apart as a whole.
  const steps = release.split(/^(?=      - )/m);
  for (const step of steps.filter((step) => /uses: actions\/cache(?:\/save)?@/.test(step))) {
    let key = input(release, step, 'key');
    const id = key.match(/steps\.(\w+)\.outputs\.cache-primary-key/)?.[1];
    if (id)
      key = input(
        release,
        steps.find((s) => s.includes(`id: ${id}\n`) && s.includes('actions/cache/restore@')),
        'key',
      );
    for (const { os, name } of machines) {
      // The Windows media engine is built on Linux, so its entry carries the Linux image.
      const image = key.includes('media-windows-x64') || (key.includes('media-${{ matrix.name }}') && name === 'windows-x64')
        ? 'ubuntu24'
        : { 'ubuntu-24.04': 'ubuntu24', 'macos-15': 'macos15', 'macos-15-intel': 'macos15', 'windows-2022': 'win22' }[os];
      const resolved = key
        .replace('${{ matrix.os }}', os)
        .replace('${{ matrix.name }}', name)
        .replace("${{ env.ImageOS || 'ubuntu-24.04' }}", 'ubuntu24')
        .replace('${{ env.ImageOS || matrix.os }}', image);
      stored.add(describe(release, step, resolved));
    }
  }
  const reading = Object.values(jobsOf(workflow))
    .flatMap(stepsOf)
    .filter((step) => /actions\/cache\/restore@/.test(step))
    .map((step) => [step, input(workflow, step, 'key')])
    .filter(([, key]) => /^(?:media|ocr|model-data|mac-tools)-/.test(key))
    .flatMap(([step, key]) =>
      key.includes('matrix.media')
        ? [
            ['linux-x64', 'ubuntu24'],
            ['macos-apple-silicon', 'macos15'],
          ].map(([name, image]) => [
            step,
            key.replace('${{ matrix.media }}', name).replace('${{ env.ImageOS || matrix.os }}', image),
          ])
        : [[step, key]],
    );
  strictEqual(reading.length, 10);
  for (const [step, key] of reading) {
    ok(stored.has(describe(workflow, step, key)), key);
    // The first run after an engine changed finds none. That is reported and is no error.
    ok(!step.includes('fail-on-cache-miss'));
  }
  // The other way round. Only the Intel Mac lacks tools that have to be built.
  const read = new Set(reading.map(([step, key]) => describe(workflow, step, key)));
  for (const entry of stored) if (!entry.includes('| mac-tools-')) ok(read.has(entry), entry);

  const listed = jobsOf(workflow)['caches-tests'];
  const table = [...listed.matchAll(/^ {10}(EXPECTED_(?!RUST)\w+): /gm)].map(([line, name]) =>
    input(workflow, listed.slice(listed.indexOf(line)), name),
  );
  const listedKeys = table.flatMap((value) => value.split('\n').map((line) => line.trim()).filter(Boolean));
  const readKeys = reading.map(([, key]) => key);
  for (const key of readKeys) ok(listedKeys.includes(key), key);
  for (const key of listedKeys) {
    if (key.includes('macos26')) {
      ok(readKeys.includes(key.replaceAll('macos26', 'macos15')), key);
      continue;
    }
    ok(readKeys.includes(key), key);
  }
  for (const image of ['macos26']) {
    ok(listedKeys.some((key) => key.startsWith('media-macos-apple-silicon-' + image + '-')), image);
    ok(listedKeys.some((key) => key.startsWith('media-macos-intel-' + image + '-')), image);
    ok(listedKeys.some((key) => key.startsWith('ocr-macos-15-' + image + '-')), image);
    ok(listedKeys.some((key) => key.startsWith('ocr-macos-15-intel-' + image + '-')), image);
    ok(listedKeys.some((key) => key.startsWith('mac-tools-macos-15-intel-' + image + '-')), image);
  }
  // The Rust action names an entry after its key and the job, or after the shared key alone.
  const rust = workflow.split('EXPECTED_RUST: |\n')[1].split(/^ {10}\w/m)[0];
  for (const [job, name] of [
    ['build', 'linux-x64'],
    ['build', 'macos-apple-silicon'],
    ['build-windows', 'windows-x64'],
    ['build-intel', 'macos-intel'],
  ]) {
    ok(jobsOf(release)[job].includes(`name: ${name} }`), job);
    ok(rust.includes(`            v0-rust-${name}-build-`), name);
    ok(name === 'macos-intel' || `${name}-${job}-`.startsWith(`${name}-build-`));
  }
  match(release, /shared-key: \$\{\{ matrix\.name \}\}-build-\$\{\{ env\.ImageOS \|\| matrix\.os \}\}\n/);
});

test('the result lists every long step and what the branch has stored', (t) => {
  const step = stepsOf(jobsOf(workflow).result).find((step) => step.includes('- name: Report job queues'));
  // It only informs, so it may fail.
  strictEqual(valueOf(step, 'continue-on-error'), 'true');
  const dir = mkdtempSync(join(tmpdir(), 'report & '));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  const at = (seconds) => new Date(Date.UTC(2026, 0, 1) + seconds * 1000).toISOString().replace('.000Z', 'Z');
  const ran = (name, from, to, conclusion = 'success') => ({ name, started_at: at(from), completed_at: at(to), conclusion });
  const job = {
    ...ran('test (macos-15)', 60, 1500),
    created_at: at(0),
    runner_id: 7,
    steps: [
      ran('Compiler tools', 60, 72),
      ran('A short step', 72, 81),
      ran('Wait for the checkers', 500, 500),
      ran('Rust tests', 500, 900),
      ran('Save the media engine', 900, 900, 'skipped'),
      ran('Clippy', 1000, 1480),
    ],
  };
  const running = {
    name: 'CI result',
    created_at: at(0),
    started_at: at(1500),
    completed_at: null,
    conclusion: null,
    runner_id: 8,
    steps: [],
  };
  const skipped = { ...ran('caches-lint', 5, 5, 'skipped'), created_at: at(5), runner_id: 0, steps: [] };
  writeFileSync(join(dir, 'jobs.json'), JSON.stringify({ jobs: [job, running, skipped] }));
  writeFileSync(
    join(dir, 'gh'),
    `#!/bin/bash
case "$*" in
  *attempts/2/jobs*) cat "$(dirname "$0")/jobs.json" ;;
  "api --method GET repos/o/r/actions/caches -f ref=refs/heads/a&b -f per_page=1 --jq .total_count") echo 0 ;;
  "api --method GET repos/o/r/actions/caches -f ref=refs/heads/main -f per_page=1 --jq .total_count") echo 27 ;;
  *) exit 9 ;;
esac
`,
    { mode: 0o755 },
  );
  const env = {
    ...process.env,
    PATH: `${dir}${delimiter}${process.env.PATH}`,
    GITHUB_REPOSITORY: 'o/r',
    GITHUB_RUN_ID: '1',
    GITHUB_RUN_ATTEMPT: '2',
    GITHUB_REF: 'refs/heads/a&b',
    GITHUB_STEP_SUMMARY: join(dir, 'summary'),
  };
  execFileSync('bash', ['-e', '-c', step.split('        run: |\n')[1]], { env });
  const lines = readFileSync(env.GITHUB_STEP_SUMMARY, 'utf8').trim().split('\n');
  ok(lines.includes('| test (macos-15) | 60 | 1440 |'));
  // The tests and the lints of the Mac stand apart, and a wait counts even when there was nothing to wait for.
  deepStrictEqual(
    lines.filter((line) => /^\| test \(macos-15\) \| \D/.test(line)),
    ['Compiler tools | 12', 'Wait for the checkers | 0', 'Rust tests | 400', 'Clippy | 480'].map(
      (end) => `| test (macos-15) | ${end} |`,
    ),
  );
  strictEqual(lines.at(-1), 'Cache entries stored now: 0 of refs/heads/a&b, 27 of refs/heads/main.');
});

test('a job names each cache it found, and tells a miss from one it does not use', () => {
  const step = stepsOf(jobsOf(workflow).test).find((step) => step.includes('- name: Write summary'));
  const says = (name, steps) => {
    const [, expression] = step.match(new RegExp(`- ${name} cache hit: \\$\\{\\{ (.+?) \\}\\}`));
    const all = Object.fromEntries(
      ['node', 'packages', 'nextest', 'media', 'browser'].map((id) => [id, { outcome: 'skipped', outputs: {} }]),
    );
    return new Function('steps', `return ${expression.replaceAll('.cache-hit', "['cache-hit']")}`)({ ...all, ...steps });
  };
  const ended = (hit) => ({ outcome: 'success', outputs: hit ? { 'cache-hit': hit } : {} });
  for (const [name, id] of [
    ['Test runner', 'nextest'],
    ['Media', 'media'],
    ['Browser', 'browser'],
  ]) {
    ok(workflow.includes(`        id: ${id}\n`), id);
    strictEqual(says(name, { [id]: ended('true') }), 'true');
    strictEqual(says(name, { [id]: ended('') }), 'no');
    strictEqual(says(name, {}), 'not used');
  }
  // On main the step that installs Node reads the packages, elsewhere a step that cannot save them.
  match(workflow, /- &node\n        id: node\n/);
  match(workflow, /name: Read the pnpm packages of main\n        id: packages\n/);
  strictEqual(says('pnpm packages', { node: ended('true') }), 'true');
  strictEqual(says('pnpm packages', { node: ended(''), packages: ended('true') }), 'true');
  strictEqual(says('pnpm packages', { node: ended(''), packages: ended('') }), 'no');
});

test('the entries of the tests are cleaned on main as soon as their own jobs have ended', () => {
  const jobs = jobsOf(workflow);
  const cleaning = { 'caches-tests': ['test', 'ci-test'] };
  for (const [name, [job, entries]] of Object.entries(cleaning)) {
    const clean = jobs[name];
    strictEqual(valueOf(clean, 'needs'), `[scope, ${job}]`);
    strictEqual(clean.match(/run: node \.github\/ci-caches\.mjs (.+)\n/)[1], entries);
    ok(allows(valueOf(clean, 'if'), onMain));
    for (const github of elsewhere) ok(!allows(valueOf(clean, 'if'), github));
    // The key to the entries goes to that program alone, and nothing stored is unpacked beside it.
    match(clean, /^    permissions:\n      contents: read\n      actions: write\n/m);
    strictEqual(clean.match(/github\.token/g).length, 1);
    // A release waits for the end of the whole run. So this job does nothing else and is given up soon, in a way
    // that counts as passed: a failed step is forgiven, while a job that runs out of time would be cancelled.
    strictEqual(valueOf(clean, 'continue-on-error'), 'true');
    strictEqual(valueOf(clean, 'timeout-minutes'), '3');
    const steps = stepsOf(clean).filter(Boolean);
    strictEqual(steps.length, 2);
    for (const step of steps) {
      strictEqual(valueOf(step, 'continue-on-error'), 'true');
      strictEqual(valueOf(step, 'timeout-minutes'), '1');
    }
  }
  for (const [name, job] of Object.entries(jobs)) {
    ok(!/^    needs: .*\bcaches/m.test(job), name);
    if (!(name in cleaning)) ok(!/actions: write|ci-caches\.mjs/.test(job), name);
  }
});

test('every test target is covered by the unit, integration or documentation command', () => {
  const result = execFileSync('rustup', [
    'run',
    'stable',
    'cargo',
    'metadata',
    '--no-deps',
    '--offline',
    '--locked',
    '--format-version',
    '1',
  ]);
  const targets = JSON.parse(result).packages.flatMap((p) => p.targets);
  const kinds = new Set(targets.filter((t) => t.test).flatMap((t) => t.kind));
  deepStrictEqual([...kinds].sort(), ['bin', 'lib', 'test']);
  ok(targets.some((t) => t.doctest));
  match(workflow, /node \.github\/ci-parallel-runner\.mjs tests/);
  match(parallel, /'nextest',\n\s+'run',[\s\S]*?'--no-fail-fast'/);
  match(parallel, /'--doc',\n\s+'--no-fail-fast'/);
  ok(!workflow.includes('schedule:'));
  ok(!/^  push:/m.test(workflow));
});

/** Runs the script of the job "CI result" with the results of the other jobs. */
function passed(needs, event = 'pull_request', trigger = {}) {
  const checks = {
    unlabel: { result: event === 'pull_request' ? 'success' : 'skipped' },
    ...needs,
  };
  const gate = workflow.slice(workflow.indexOf('jq -e --arg event')).split('\n      - name:')[0];
  const command = spawnSync('bash', ['-euc', gate], {
    env: {
      ...process.env,
      CHECKS: JSON.stringify(checks),
      EVENT: event,
      ACTION: trigger.action ?? (event === 'pull_request' ? 'labeled' : ''),
      LABEL: trigger.label ?? (event === 'pull_request' ? 'ci:run' : ''),
      DRAFT: trigger.draft ?? (event === 'pull_request' ? 'false' : ''),
    },
    encoding: 'utf8',
  });
  strictEqual(command.stderr, '');
  return command.status === 0;
}

test('each PR route requires all its jobs and production can never use a narrow route', () => {
  for (const [route, app, site, required] of [
    ['full', false, true, ['website']],
    ['full', true, true, ['website', 'preflight', 'lint-linux', 'lint-windows', 'test']],
    ['full', true, false, ['preflight', 'lint-linux', 'lint-windows', 'test']],
    ['frontend', true, false, ['preflight', 'frontend', 'test']],
    ['frontend-tests', true, false, ['preflight', 'frontend']],
    ['mac', true, false, ['preflight', 'test']],
  ]) {
    const outputs = { app: String(app), site: String(site), route, packages: route === 'full' && app ? 'all' : 'none' };
    const needs = { scope: { result: 'success', outputs } };
    for (const job of ['website', 'preflight', 'lint-linux', 'lint-windows', 'test', 'frontend'])
      needs[job] = { result: required.includes(job) ? 'success' : 'skipped' };
    ok(passed(needs), route);
    strictEqual(passed(needs, 'workflow_dispatch'), app && site && route === 'full');
    for (const job of ['scope', ...required]) {
      for (const result of ['failure', 'cancelled', 'skipped']) ok(!passed({ ...needs, [job]: { ...needs[job], result } }));
    }
    outputs.packages = 'ff-cli';
    ok(!passed(needs, 'workflow_dispatch'));
  }
});

test('a pause stops privileged work before credentials are used, including retries of individual jobs', () => {
  for (const [file, names] of [
    ['owner-merge', ['merge']],
    ['prepare-release', ['prepare', 'website']],
    ['release', ['plan', 'draft', 'publish']],
    ['recover', ['recover']],
  ]) {
    const source = readFileSync('.github/workflows/' + file + '.yml', 'utf8');
    ok(!source.includes('QUIREHUT_SERVICE_IDENTITY'));
    const jobs = jobsOf(source);
    for (const name of names) {
      const first = stepsOf(jobs[name])[0];
      strictEqual(valueOf(first, 'PAUSED'), '${{ vars.QUIREHUT_AUTOMATION_PAUSED }}', file + '/' + name);
      strictEqual(valueOf(first, 'if'), undefined);
      strictEqual(valueOf(first, 'continue-on-error'), undefined);
      const script = first.split('run: |\n')[1];
      for (const PAUSED of ['', 'false', 'true', '0', 'false ', 'unknown', '$(exit 0)']) {
        const { status } = spawnSync('bash', ['-euc', script], { env: { PAUSED } });
        strictEqual(status, !PAUSED || PAUSED === 'false' ? 0 : 1, file + '/' + name + '/' + PAUSED);
      }
    }
  }
});

test('only a manual dispatch can request publication and promotion has no build or upload steps', () => {
  for (const name of ['prepare-release', 'release', 'owner-merge']) {
    const source = readFileSync('.github/workflows/' + name + '.yml', 'utf8');
    const events = source.split('\non:\n')[1].split('\npermissions:')[0];
    deepStrictEqual(
      [...events.matchAll(/^  (\w+):/gm)].map((m) => m[1]),
      ['workflow_dispatch'],
    );
  }
  const release = readFileSync('.github/workflows/release.yml', 'utf8');
  const promotion = release.split('\n  publish:\n')[1];
  match(promotion, /scripts\/publish.sh all/);
  ok(!/package\.mjs|signer sign|release upload|upload-artifact|release create/.test(promotion));
  ok(!release.includes('--clobber'));
  ok(release.includes('Make the draft after checking main again'));
  ok(readFileSync('.github/ci-recover.mjs', 'utf8').includes('Make the draft after checking main again'));
});

test('the thread count stays numeric and within the former limit of four', async () => {
  const { allocate, aloneThreads } = await import('./ci-parallel-runner.mjs');
  ok(!/^ +threads=.+$/m.test(workflow));
  match(workflow, /node \.github\/ci-parallel-runner\.mjs tests/);
  for (const system of ['Linux', 'Windows', 'macOS'])
    for (const budget of [1, 2, 3, 4, 8])
      for (const browser of [false, true]) {
        const { rustThreads } = allocate({ os: system, budget, browser });
        ok(Number.isInteger(rustThreads) && rustThreads >= 1 && rustThreads <= 4, `${system} ${budget}`);
      }
  for (const cpu of [1, 2, 3, 4, 16]) ok(aloneThreads(cpu) >= 1 && aloneThreads(cpu) <= 4);
});

test('Windows uses the existing OpenSSL only when it supports the test commands', () => {
  const block = workflow.match(/          checkers=\([\s\S]*?retry choco install -y "\$\{checkers\[@\]\}"/)?.[0];
  ok(block);
  const tools = 'ca crl ocsp pkcs12 req ts x509';
  for (const [command, install] of [
    ['echo OpenSSL 3.2.0 ' + tools, false],
    ['echo OpenSSL 4.1.1 ' + tools, false],
    ['echo OpenSSL 4.1.1 ' + tools.replace('ts', ''), true],
    ['echo OpenSSL 3.2.0 ocsp', true],
    ['echo LibreSSL ' + tools, true],
    ['return 1', true],
  ]) {
    const script = 'openssl() { ' + command + '; }\nretry() { printf "%s " "$@"; }\n' + block;
    const result = execFileSync('bash', ['-euc', script], { encoding: 'utf8' });
    match(result, /install -y qpdf poppler tesseract /);
    strictEqual(result.includes(' openssl '), install);
  }
});

test('a pull request gets the quick checks under their own name', () => {
  const source = readFileSync('.github/workflows/pull-request.yml', 'utf8');
  const jobs = jobsOf(source);
  deepStrictEqual(Object.keys(jobs), ['checks']);
  // The release gate reads "CI result". Nothing but the full run may report it.
  strictEqual(valueOf(jobs.checks, 'name'), 'Pull request checks');
  ok(!source.includes('CI result'));
  match(source, /^    types: \[opened, reopened, synchronize, edited\]$/m);
  match(source, /^permissions:\n  contents: read\n/m);
  ok(!/pull_request_target|secrets\.|: write/.test(source));
  for (const part of ['scripts/rules.mjs', '--test .github/*.test.mjs', 'scripts/test-publish.sh', 'fmt --check', 'pnpm test', 'npm run build'])
    ok(jobs.checks.includes(part), part);
  // A skipped required check counts as passed on GitHub, so this job has no condition.
  strictEqual(valueOf(jobs.checks, 'if'), undefined);
  for (const [job, first] of [[jobs.checks, 'node scripts/rules.mjs'], [jobsOf(workflow).scope, 'Select checks']]) {
    const title = job.indexOf('node .github/owner-merge.mjs --title');
    ok(title >= 0 && title < job.indexOf(first));
    ok(job.includes('PR_TITLE: ${{ github.event.pull_request.title }}'));
    ok(job.includes('PR_NUMBER: ${{ github.event.pull_request.number }}'));
  }
  for (const title of ['fix: Read pages', 'Read pages.', 'a'.repeat(73), ' ']) {
    const checked = spawnSync(process.execPath, ['.github/owner-merge.mjs', '--title'], {
      env: { ...process.env, PR_TITLE: title, PR_NUMBER: '7' },
    });
    strictEqual(checked.status === 0, false, title);
  }
  const good = { ...process.env, PR_TITLE: 'Read very dense pages faster', PR_NUMBER: '7' };
  strictEqual(spawnSync(process.execPath, ['.github/owner-merge.mjs', '--title'], { env: good }).status, 0);
});

test('pull requests start CI only when ci:run is applied to a ready change', () => {
  const events = workflow.split('\non:\n')[1].split('\npermissions:')[0];
  deepStrictEqual(
    [...events.matchAll(/^  (\w+):/gm)].map((m) => m[1]),
    ['pull_request', 'workflow_dispatch'],
  );
  match(events, /^  pull_request:\n    types: \[labeled\]\n/m);
  ok(!/opened|synchronize|reopened|ready_for_review/.test(events));
  match(workflow, /run-name: >-\n  \$\{\{ github\.event_name == 'pull_request' && format\('PR #\{0\} against \{1\}', github\.event\.pull_request\.number, github\.event\.pull_request\.base\.sha\)/);
  match(
    workflow,
    /github\.event_name == 'workflow_dispatch' && format\('ci-main-\{0\}', github\.ref\)/,
  );
  match(workflow, /'ci-pr-expensive-queue'/);
  match(workflow, /format\('ci-noop-\{0\}', github\.run_id\)/);
  match(workflow, /^  cancel-in-progress: false$/m);
  ok(!/cancel-in-progress: \$\{\{ github\.event_name == 'pull_request' \}\}/.test(workflow));
  const jobs = jobsOf(workflow);
  strictEqual(
    valueOf(jobs.scope, 'if'),
    "github.event_name != 'pull_request' || (github.event.action == 'labeled' && github.event.label.name == 'ci:run' && github.event.pull_request.draft == false)",
  );
  strictEqual(valueOf(jobs.result, 'if'), 'always()');
  match(valueOf(jobs.result, 'needs'), /\bunlabel\b/);
  strictEqual(valueOf(jobs.unlabel, 'needs'), 'scope');
  match(jobs.unlabel, /pull-requests: write/);
  match(jobs.unlabel, /labels\/ci%3Arun/);
  match(workflow, /^permissions:\n  contents: read\n/m);
  const outputs = { app: 'true', site: 'true', route: 'full', packages: 'all' };
  const needs = { scope: { result: 'success', outputs }, frontend: { result: 'skipped' } };
  for (const job of ['website', 'preflight', 'lint-linux', 'lint-windows', 'test']) needs[job] = { result: 'success' };
  ok(passed(needs));
  ok(!passed(needs, 'pull_request', { label: 'bug' }));
  ok(!passed(needs, 'pull_request', { label: 'P0' }));
  ok(!passed(needs, 'pull_request', { draft: 'true' }));
  ok(!passed({ ...needs, unlabel: { result: 'skipped' } }));
  ok(!passed({ ...needs, scope: { result: 'skipped', outputs } }));
  ok(passed(needs, 'workflow_dispatch'));
  match(jobs.result, /actions: read/);
  match(jobs.result, /checks: read/);
  match(jobs.result, /node \.github\/ci-preserve\.mjs/);
  match(jobs.result, /ref: \$\{\{ github\.event\.pull_request\.base\.sha \}\}/);
  match(jobs.result, /sparse-checkout: \.github\/ci-preserve\.mjs/);
  const unlabel = readFileSync('.github/workflows/ci-unlabel.yml', 'utf8');
  match(unlabel, /types: \[labeled\]/);
  match(unlabel, /github\.event\.label\.name == 'ci:run'/);
  match(unlabel, /github\.event\.label\.name == 'ci:run' && format\('ci-unlabel-\{0\}', github\.event\.pull_request\.number\)/);
  match(unlabel, /format\('ci-unlabel-noop-\{0\}', github\.run_id\)/);
  match(unlabel, /cancel-in-progress: false/);
  match(unlabel, /pull-requests: write/);
  match(unlabel, /labels\/ci%3Arun/);
  ok(!unlabel.includes('ci-pr-expensive-queue'));
});

test('another label keeps a previous green CI result only for the same ready commit', () => {
  const sha = 'a'.repeat(40);
  const base = 'b'.repeat(40);
  const run = {
    id: 9,
    path: '.github/workflows/ci.yml',
    event: 'pull_request',
    head_sha: sha,
    display_title: 'PR #7 against ' + base,
    status: 'completed',
    conclusion: 'success',
  };
  const jobs = [
    { name: 'scope', conclusion: 'success' },
    { name: 'CI result', conclusion: 'success', head_sha: sha },
  ];
  const checks = [{ name: 'CI result', head_sha: sha, status: 'completed', conclusion: 'success' }];
  const ready = (change = {}) =>
    priorGreenCi({
      draft: false,
      label: 'area:ci',
      sha,
      base,
      number: 7,
      currentRunId: 12,
      runs: [run],
      jobs,
      checkRuns: checks,
      ...change,
    });
  ok(ready());
  ok(!ready({ draft: true }));
  ok(!ready({ label: 'ci:run' }));
  ok(!ready({ runs: [{ ...run, conclusion: 'failure' }] }));
  ok(!ready({ runs: [{ ...run, display_title: 'PR #7 against ' + sha }] }));
  ok(!ready({ runs: [{ ...run, head_sha: base }] }));
  ok(!ready({ jobs: [{ name: 'scope', conclusion: 'skipped' }, jobs[1]] }));
  ok(!ready({ checkRuns: [{ ...checks[0], conclusion: 'failure' }] }));
  ok(!ready({ checkRuns: [] }));
  ok(!ready({ runs: [{ ...run, id: 12 }] }));
});

test('a newer failed ci:run blocks preservation, and a second unrelated label still keeps a green result', () => {
  const sha = 'a'.repeat(40);
  const base = 'b'.repeat(40);
  const green = {
    id: 9,
    path: '.github/workflows/ci.yml',
    event: 'pull_request',
    head_sha: sha,
    display_title: 'PR #7 against ' + base,
    status: 'completed',
    conclusion: 'success',
  };
  const failed = { ...green, id: 11, conclusion: 'failure' };
  const firstLabel = { ...green, id: 12 };
  const secondLabel = { ...green, id: 13 };
  const realJobs = [
    { name: 'scope', conclusion: 'success' },
    { name: 'CI result', conclusion: 'success', head_sha: sha },
  ];
  const failedJobs = [
    { name: 'scope', conclusion: 'success' },
    { name: 'CI result', conclusion: 'failure', head_sha: sha },
  ];
  const preserveJobs = [
    { name: 'scope', conclusion: 'skipped' },
    { name: 'CI result', conclusion: 'failure', head_sha: sha },
  ];
  const checks = [{ name: 'CI result', head_sha: sha, status: 'completed', conclusion: 'success' }];
  const preserve = (runs, jobsByRun, currentRunId, checkRuns = checks) =>
    priorGreenCi({
      draft: false,
      label: 'documentation',
      sha,
      base,
      number: 7,
      currentRunId,
      runs,
      jobsByRun,
      checkRuns,
    });
  ok(
    !preserve(
      [secondLabel, failed, green],
      { 9: realJobs, 11: failedJobs, 13: preserveJobs },
      13,
      [{ name: 'CI result', head_sha: sha, status: 'completed', conclusion: 'failure' }],
    ),
  );
  ok(preserve([secondLabel, firstLabel, green], { 9: realJobs, 12: preserveJobs, 13: preserveJobs }, 13));
});

test('the scope job runs installer download and upgrade checks together', () => {
  const tests = workflow
    .split('  scope:\n')[1]
    .split('  website:\n')[0]
    .match(/node --test (.+)/)[1]
    .split(/\s+/);
  for (const suite of ['download', 'upgrade'])
    ok(tests.includes('tests/fixtures/' + suite + '.test.mjs') || tests.includes('tests/fixtures/*.test.mjs'), suite);
});

test('a missing or damaged runner archive is fetched again and a bad replacement is never extracted', (t) => {
  const dir = mkdtempSync(join(tmpdir(), 'runner test & '));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  writeFileSync(join(dir, 'cargo-nextest'), 'synthetic runner');
  const archive = execFileSync('tar', ['-czf', '-', 'cargo-nextest'], { cwd: dir });
  const hash = createHash('sha256').update(archive).digest('hex');
  const block = workflow.split('          version="$NEXTEST_VERSION"')[1].split('      - name:')[0];
  const script = 'version=fixture\n' + block.replace(/(Linux\) target=\S+ sum=)[0-9a-f]{64}/, (_, prefix) => prefix + hash);
  // A real executable lets the shared downloader encounter the same curl exits as the workflow.
  writeFileSync(
    join(dir, 'curl'),
    `#!/bin/sh
set -eu
printf x >> fetched
if [ "$REPLY_KIND" = "reset" ] && [ "$(cat fetched)" = x ]; then
  printf partial > nextest.tar.gz
  echo 'curl: (56) Connection reset by peer' >&2
  printf 000
  exit 56
fi
if [ "$REPLY_KIND" = "missing" ]; then
  printf 404
  exit 22
fi
cp response nextest.tar.gz
printf 200
`,
    { mode: 0o700 },
  );
  for (const [cache, replacement, pass, reply = 'normal', attempts = cache === archive ? 0 : 1] of [
    [undefined, archive, true],
    ['broken', archive, true],
    [archive, 'unused', true],
    ['broken', 'broken', false],
    [undefined, archive, true, 'reset', 2],
    [undefined, archive, false, 'missing', 1],
  ]) {
    const cwd = mkdtempSync(join(dir, 'run-'));
    if (cache) writeFileSync(join(cwd, 'nextest.tar.gz'), cache);
    writeFileSync(join(cwd, 'response'), replacement);
    const result = spawnSync('bash', ['-euc', script], {
      cwd,
      env: {
        ...process.env,
        PATH: dir + delimiter + process.env.PATH,
        GITHUB_WORKSPACE: process.cwd(),
        RUNNER_TEMP: cwd,
        RUNNER_OS: 'Linux',
        GITHUB_ENV: join(cwd, 'env'),
        REPLY_KIND: reply,
      },
    });
    strictEqual(result.status === 0, pass, result.stderr.toString());
    strictEqual(existsSync(join(cwd, 'fetched')), cache !== archive);
    if (attempts) strictEqual(readFileSync(join(cwd, 'fetched'), 'utf8'), 'x'.repeat(attempts), reply);
    strictEqual(existsSync(join(cwd, 'nextest', 'cargo-nextest')), pass);
  }
});

test('Linux and Mac use the page that was tested, and only after comparing its digest', (t) => {
  const steps = stepsOf(jobsOf(workflow).test);
  const verify = steps.find((step) => step.includes('EXPECTED: ${{ needs.preflight.outputs.digest }}'));
  const load = steps.find((step) => step.includes('actions/download-artifact@'));
  const build = steps.find((step) => /run: pnpm build\n/.test(step));
  const runs = (step, os, frontend) =>
    new Function('runner', 'needs', `return ${valueOf(step, 'if')}`)({ os }, { preflight: { outputs: { frontend } } });
  // The files of Linux and Mac were compared and are the same. Those of Windows were not, so it builds its own.
  for (const [os, uses] of [
    ['Linux', true],
    ['macOS', true],
    ['Windows', false],
  ])
    for (const [frontend, there] of [
      ['frontend-1-1', true],
      ['', false],
    ]) {
      strictEqual(runs(load, os, frontend), uses && there);
      strictEqual(runs(verify, os, frontend), uses && there);
      strictEqual(runs(build, os, frontend), !(uses && there));
    }
  const dir = mkdtempSync(join(tmpdir(), 'page & '));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  mkdirSync(join(dir, 'made/dist'), { recursive: true });
  mkdirSync(join(dir, 'apps/desktop'), { recursive: true });
  writeFileSync(join(dir, 'made/dist/index.html'), 'page');
  execFileSync('tar', ['-cf', join(dir, 'frontend.tar'), '-C', join(dir, 'made'), 'dist']);
  const digest = createHash('sha256')
    .update(readFileSync(join(dir, 'frontend.tar')))
    .digest('hex');
  const script = verify.split('        run: |\n')[1];
  const page = join(dir, 'apps/desktop/dist/index.html');
  for (const [expected, pass] of [
    ['', false],
    ['0'.repeat(64), false],
    [digest, true],
  ]) {
    const env = { ...process.env, RUNNER_TEMP: dir, EXPECTED: expected };
    strictEqual(spawnSync('bash', ['-euo', 'pipefail', '-c', script], { cwd: dir, env }).status === 0, pass, expected);
    strictEqual(existsSync(page), pass, expected);
  }
});

test('only repeated Mac tests use another runner, and installers never do', () => {
  const release = readFileSync('.github/workflows/release.yml', 'utf8');
  const expression = "runs-on: ${{ github.run_attempt == '1' && matrix.os || matrix.fallback_os }}";
  // Linux and Windows stay on their primary label until those fallbacks are qualified.
  // The publication gate knows an installer's system only from the name of its job.
  const allowed = (file, os) => (file === 'ci' && os === 'macos-15' ? 'macos-26' : os);
  const arch = {
    'macos-15': 'arm64',
    'macos-26': 'arm64',
    'macos-15-intel': 'x64',
    'ubuntu-24.04': 'x64',
    'ubuntu-26.04': 'x64',
    'windows-2022': 'x64',
    'windows-2025': 'x64',
  };
  for (const [file, source] of [['ci', workflow], ['release', release]]) {
    const pairs = [...source.matchAll(/os: ([\w.-]+), fallback_os: ([\w.-]+)/g)];
    ok(pairs.length > 0, file);
    for (const [, os, fallback] of pairs) {
      strictEqual(fallback, allowed(file, os), `${file} ${os}`);
      strictEqual(arch[os], arch[fallback], `${file} ${os}`);
      ok(!/large|xlarge|macos-14/.test(fallback), fallback);
    }
    const matrixRuns = [...source.matchAll(/^    runs-on: \$\{\{.*matrix.*\}\}$/gm)].map((m) => m[0]);
    ok(matrixRuns.length > 0, file);
    for (const line of matrixRuns) strictEqual(line, '    ' + expression, file);
    ok(!source.includes('resolve-macos-runner'), file);
  }
});

test('required job names stay the names of main, and fallback images stay out of them', () => {
  const format = (fmt, ...args) => fmt.replace(/\{(\d+)\}/g, (_, i) => args[Number(i)]);
  const render = (expr, matrix) => {
    const js = expr.replace(/\$\{\{(.*?)\}\}/g, (_, e) => '${' + e.trim() + '}');
    return new Function('matrix', 'format', 'return `' + js + '`')(matrix, format);
  };
  const release = readFileSync('.github/workflows/release.yml', 'utf8');
  const nameOf = (source, job) => source.split('\n  ' + job + ':\n')[1].match(/^    name: (.+)$/m)[1];
  strictEqual(nameOf(workflow, 'result'), 'CI result');
  strictEqual(nameOf(workflow, 'lint-linux'), 'lint (ubuntu-24.04, --features ff-worker/heif)');
  strictEqual(nameOf(workflow, 'lint-windows'), 'lint (windows-2022)');
  const publish = readFileSync('scripts/publish.sh', 'utf8');
  for (const job of ['lint-linux', 'lint-windows']) ok(publish.includes(`  "${nameOf(workflow, job)}"\n`), job);
  strictEqual(render(nameOf(workflow, 'frontend'), { os: 'macos-15' }), 'frontend (macos-15)');
  strictEqual(
    render(nameOf(workflow, 'test'), { os: 'macos-15', heif: false, media: 'macos-apple-silicon' }),
    'test (macos-15, false, macos-apple-silicon)',
  );
  strictEqual(render(nameOf(workflow, 'test'), { os: 'windows-2022', heif: false }), 'test (windows-2022, false)');
  strictEqual(
    render(nameOf(workflow, 'test'), { os: 'ubuntu-24.04', heif: true, media: 'linux-x64' }),
    'test (ubuntu-24.04, true, linux-x64)',
  );
  for (const [job, os, name, expected] of [
    ['build', 'ubuntu-24.04', 'linux-x64', 'build (ubuntu-24.04, linux-x64)'],
    ['build', 'macos-15', 'macos-apple-silicon', 'build (macos-15, macos-apple-silicon)'],
    ['build-intel', 'macos-15-intel', 'macos-intel', 'build-intel (macos-15-intel, macos-intel)'],
    ['build-windows', 'windows-2022', 'windows-x64', 'build-windows (windows-2022, windows-x64)'],
    ['try-linux', 'ubuntu-24.04', 'linux-x64', 'try-linux (ubuntu-24.04, linux-x64)'],
    ['try-windows', 'windows-2022', 'windows-x64', 'try-windows (windows-2022, windows-x64)'],
  ])
    strictEqual(render(nameOf(release, job), { os, name }), expected);
});

test('cache keys include the runtime image, cleanup lists both images, and the macOS floor stays 12.0', () => {
  const release = readFileSync('.github/workflows/release.yml', 'utf8');
  match(workflow, /shared-key: ci-test-\$\{\{ matrix\.os \}\}-\$\{\{ env\.ImageOS \|\| matrix\.os \}\}/);
  match(workflow, /key: nextest-\$\{\{ runner\.os \}\}-\$\{\{ runner\.arch \}\}-\$\{\{ env\.ImageOS \|\| matrix\.os \}\}/);
  match(workflow, /key: media-\$\{\{ matrix\.media \}\}-\$\{\{ env\.ImageOS \|\| matrix\.os \}\}/);
  match(release, /shared-key: \$\{\{ matrix\.name \}\}-build-\$\{\{ env\.ImageOS \|\| matrix\.os \}\}/);
  match(release, /key: media-\$\{\{ matrix\.name \}\}-\$\{\{ env\.ImageOS \|\| matrix\.os \}\}/);
  match(release, /key: ocr-\$\{\{ matrix\.os \}\}-\$\{\{ env\.ImageOS \|\| matrix\.os \}\}/);
  const rust = workflow.split('EXPECTED_RUST: |\n')[1].split(/^ {10}\w/m)[0];
  for (const prefix of [
    'v0-rust-ci-test-macos-15-macos15-base-',
    'v0-rust-ci-test-macos-15-macos26-base-',
    'v0-rust-ci-test-ubuntu-24.04-ubuntu24-heif-',
    'v0-rust-ci-test-ubuntu-24.04-ubuntu26-heif-',
    'v0-rust-ci-test-windows-2022-win22-base-',
    'v0-rust-ci-test-windows-2022-win25-base-',
    'v0-rust-macos-apple-silicon-build-macos15-',
    'v0-rust-macos-apple-silicon-build-macos26-',
    'v0-rust-macos-intel-build-macos15-',
    'v0-rust-macos-intel-build-macos26-',
  ])
    ok(rust.includes(prefix), prefix);
  // Pull requests still only restore caches.
  match(workflow, /save-if: \$\{\{ github\.job == 'test' && github\.event_name == 'workflow_dispatch' && github\.ref == 'refs\/heads\/main' \}\}/);
  for (const source of [workflow, release]) match(source, /^  MACOSX_DEPLOYMENT_TARGET: "12\.0"$/m);
  match(readFileSync('apps/desktop/src-tauri/tauri.conf.json', 'utf8'), /"minimumSystemVersion": "12\.0"/);
});

test('ci, release and recovery pin every action to a full commit', () => {
  for (const file of ['ci', 'release', 'recover']) {
    const source = readFileSync(`.github/workflows/${file}.yml`, 'utf8');
    const uses = [...source.matchAll(/^\s*(?:- )?uses: (\S+)(?: # (.+))?$/gm)];
    ok(uses.length > 0, file);
    for (const [, ref, comment] of uses) {
      if (ref.startsWith('./')) continue;
      match(ref, /@[0-9a-f]{40}$/, `${file} ${ref}`);
      ok(comment && /^v\d/.test(comment), `${file} ${ref}`);
    }
  }
  const recover = readFileSync('.github/workflows/recover.yml', 'utf8');
  match(recover, /ref: \$\{\{ github\.sha \}\}/);
  match(recover, /run_attempt <= 3/);
});

test('scope selects only the changes of a pull request when main advances', (t) => {
  const steps = stepsOf(jobsOf(workflow).scope);
  const checkout = steps.find((step) => step.includes('actions/checkout@'));
  strictEqual(valueOf(checkout, 'fetch-depth'), '2');
  ok(!/ref:/.test(checkout));
  const step = steps.find((step) => step.includes('- name: Select checks from the complete merge diff'));
  const script = step
    .split('        run: |\n')[1]
    .split('\n')
    .map((line) => line.replace(/^          /, ''))
    .join('\n');
  const dir = mkdtempSync(join(tmpdir(), 'scope merge '));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  const origin = join(dir, 'origin');
  mkdirSync(origin);
  const env = {
    ...process.env,
    GIT_CONFIG_NOSYSTEM: '1',
    GIT_CONFIG_GLOBAL: '/dev/null',
    GIT_AUTHOR_NAME: 'Test',
    GIT_AUTHOR_EMAIL: 'test@example.invalid',
    GIT_COMMITTER_NAME: 'Test',
    GIT_COMMITTER_EMAIL: 'test@example.invalid',
  };
  const git = (cwd, ...args) =>
    execFileSync('git', args, { cwd, env, encoding: 'utf8', stdio: ['ignore', 'pipe', 'pipe'] }).trim();
  const commit = (file) => {
    writeFileSync(join(origin, file), file);
    git(origin, 'add', '-A');
    git(origin, 'commit', '-qm', 'Change ' + file);
    return git(origin, 'rev-parse', 'HEAD');
  };
  git(origin, 'init', '-q', '-b', 'main');
  git(origin, 'config', 'uploadpack.allowAnySHA1InWant', 'true');
  mkdirSync(join(origin, '.github'));
  writeFileSync(
    join(origin, '.github/ci-scope.mjs'),
    "import { readFileSync } from 'node:fs';\nprocess.stdout.write(readFileSync(0, 'utf8').replaceAll('\\0', '\\n'));\n",
  );
  const oldBase = commit('initial');
  git(origin, 'checkout', '-qb', 'change');
  const head = commit('pull request');
  git(origin, 'checkout', '-q', 'main');
  const liveBase = commit('unrelated');
  git(origin, 'merge', '-q', '--no-ff', 'change', '-m', 'Merge change');
  const merged = git(origin, 'rev-parse', 'HEAD');

  let count = 0;
  const shallow = (sha) => {
    const cwd = join(dir, 'checkout-' + ++count);
    mkdirSync(cwd);
    git(cwd, 'init', '-q');
    git(cwd, 'remote', 'add', 'origin', pathToFileURL(origin).href);
    git(cwd, 'fetch', '-q', '--no-tags', '--depth=2', 'origin', sha);
    git(cwd, 'checkout', '-q', '--detach', 'FETCH_HEAD');
    return cwd;
  };
  const run = (cwd, base, event = 'pull_request') => {
    const output = join(dir, 'output-' + ++count);
    writeFileSync(output, '');
    const result = spawnSync('bash', ['-e', '-c', script], {
      cwd,
      env: { ...env, BASE: base, EXPECTED_SHA: '', GITHUB_EVENT_NAME: event, GITHUB_OUTPUT: output },
      encoding: 'utf8',
    });
    return { ...result, output: readFileSync(output, 'utf8') };
  };

  const merge = shallow(merged);
  strictEqual(git(merge, 'rev-parse', 'HEAD^1'), liveBase);
  strictEqual(git(merge, 'rev-parse', 'HEAD^2'), head);
  const missing = spawnSync('git', ['cat-file', '-e', oldBase + '^{commit}'], { cwd: merge, env });
  notStrictEqual(missing.status, 0);
  const advanced = run(merge, oldBase);
  strictEqual(advanced.status, 0, advanced.stderr);
  strictEqual(advanced.output, 'pull request\n');

  // Even when the older base is present, unrelated changes on main are not part of the pull request.
  git(merge, 'fetch', '-q', '--no-tags', '--depth=1', 'origin', oldBase);
  const present = run(merge, oldBase);
  strictEqual(present.status, 0, present.stderr);
  strictEqual(present.output, 'pull request\n');

  // A checkout that is not a merge uses the base of the event and fetches it when it is missing.
  git(origin, 'checkout', '-q', 'change');
  commit('second change');
  const later = commit('third change');
  const direct = shallow(later);
  const local = run(direct, git(origin, 'rev-parse', 'HEAD^1'));
  strictEqual(local.status, 0, local.stderr);
  strictEqual(local.output, 'third change\n');
  const fetched = run(direct, oldBase);
  strictEqual(fetched.status, 0, fetched.stderr);
  deepStrictEqual(fetched.output.trim().split('\n'), ['pull request', 'second change', 'third change']);

  const unavailable = run(direct, '1'.repeat(40));
  notStrictEqual(unavailable.status, 0);

  const manual = run(direct, '', 'workflow_dispatch');
  strictEqual(manual.status, 0, manual.stderr);
  strictEqual(manual.output, 'app=true\nsite=true\npackages=all\nroute=full\nos_targets=all\nheavy=run\n');
});

test('CI links with faster linkers in every command that compiles, and no installer ever does', () => {
  const profile = readFileSync('.github/ci-profile.toml', 'utf8').replace(/^#.*\n/gm, '');
  match(profile, /\[target\.x86_64-unknown-linux-gnu\]\nrustflags = \["-Clink-arg=-fuse-ld=mold"\]\n/);
  match(profile, /\[target\.x86_64-pc-windows-msvc\]\nlinker = "rust-lld\.exe"\n/);
  ok(!/profile\.release|\blto\b/.test(profile));
  // Other settings in one of them would compile every library once more.
  const commands = [...workflow.matchAll(/ -- cargo (?:build|clippy|test) .*/g)].map(([command]) => command);
  strictEqual(commands.length, 5);
  for (const command of commands) ok(/ --config \.github\/ci-profile\.toml /.test(command), command);
  // The Rust tests, doctests and Linux builds now run from the parallel runner, which keeps the same profile.
  match(workflow, /node \.github\/ci-parallel-runner\.mjs tests/);
  match(parallel, /const rustOptions = \(inputs\) => \[\'--config\', \'\.github\/ci-profile\.toml\'/);
  const builds = [...parallel.matchAll(/run\(\'cargo\', \[([\s\S]*?)\]\)/g)].map(([, args]) => args);
  ok(builds.length >= 3, String(builds.length));
  for (const args of builds) {
    if (/\'metadata\'/.test(args)) continue;
    ok(/\'--config\',\s*\'\.github\/ci-profile\.toml\'/.test(args), args);
  }
  ok(!/RUSTFLAGS/.test(workflow));
  match(workflow, /^  CARGO_INCREMENTAL: "0"$/m);
  for (const file of ['.github/workflows/release.yml', 'scripts/package.mjs', '.cargo/config.toml', 'Cargo.toml'])
    ok(!/ci-profile|ci-linux|\bmold\b|\blld\b|rust-lld/.test(readFileSync(file, 'utf8')), file);
});

test('Linux installs exactly these packages, from stored downloads where there are some', () => {
  const jobs = jobsOf(workflow);
  const needed = {
    'lint-linux': 'libwebkit2gtk-4.1-dev libheif-dev nasm',
    test: `libwebkit2gtk-4.1-dev libheif-dev libheif-examples libheif-plugin-x265 libheif-plugin-libde265
      libheif-plugin-aomdec nasm qpdf poppler-utils openssl meson ninja-build ffmpeg sane-utils tesseract-ocr
      tesseract-ocr-por tesseract-ocr-spa tesseract-ocr-ben tesseract-ocr-eng tesseract-ocr-osd libreoffice-writer
      libreoffice-calc libreoffice-impress libreoffice-draw fonts-liberation fonts-dejavu-core fonts-noto-core
      fonts-noto-color-emoji fonts-ipafont-gothic fonts-wqy-zenhei`,
  };
  for (const [name, packages] of Object.entries(needed)) {
    const steps = stepsOf(jobs[name]);
    const at = steps.findIndex((step) => step.includes('ci-linux.sh prepare '));
    const [prepare, read, install, save] = steps.slice(at);
    deepStrictEqual(prepare.split('ci-linux.sh prepare ')[1].replaceAll('\\\n', ' ').trim().split(/\s+/), packages.split(/\s+/));
    match(prepare, /\n        id: apt\n/);
    match(read, /uses: actions\/cache\/restore@55cc8345863c7cc4c66a329aec7e433d2d1c52a9 # v6\.1\.0\n/);
    strictEqual(valueOf(read, 'key'), '${{ steps.apt.outputs.key }}');
    strictEqual(valueOf(read, 'restore-keys'), '${{ steps.apt.outputs.prefix }}');
    strictEqual(valueOf(read, 'path'), '/var/cache/apt/archives/*.deb');
    // An interrupted download is only repeated in a step of a name that ci-recover.mjs knows.
    match(install, /- &install-packages\n        name: Linux libraries and checkers\n/);
    ok(readFileSync('.github/ci-recover.mjs', 'utf8').includes("  'Linux libraries and checkers',\n"));
    strictEqual(valueOf(install, 'run'), 'bash .github/ci-linux.sh install');
    match(save, /uses: actions\/cache\/save@55cc8345863c7cc4c66a329aec7e433d2d1c52a9 # v6\.1\.0\n/);
    strictEqual(valueOf(save, 'path'), valueOf(read, 'path'));
    strictEqual(valueOf(save, 'key'), '${{ steps.debs.outputs.cache-primary-key }}');
    for (const step of [prepare, read, install]) strictEqual(valueOf(step, 'if'), "runner.os == 'Linux'");
    for (const step of [prepare, read, install, save]) ok(!step.includes('continue-on-error'));
    ok(allows(valueOf(save, 'if'), onMain));
    for (const github of elsewhere) ok(!allows(valueOf(save, 'if'), github));
    ok(at < steps.findIndex((step) => /cargo (?:build|clippy)/.test(step)), name);
  }
});

/** Runs ci-linux.sh with stand-ins for everything that would reach the network or change the machine. */
function linux(t) {
  const dir = mkdtempSync(join(tmpdir(), 'linux & '));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  const program = (name, text) => writeFileSync(join(dir, 'bin', name), `#!/bin/bash\n${text}\n`, { mode: 0o700 });
  for (const name of ['bin', 'etc/apt.conf.d', 'etc/sources.list.d', 'archives']) mkdirSync(join(dir, name), { recursive: true });
  program('sudo', 'case "$1" in chown | tar) echo "$*" >> "$DIR/calls" ;; *) exec "$@" ;; esac');
  program('mold', 'echo "mold stand-in"');
  program(
    'apt-get',
    'echo "apt-get $*" >> "$DIR/calls"\n[[ "$1" != update ]] || (( $(grep -c "apt-get update" "$DIR/calls") > ${BROKEN:-0} ))',
  );
  program(
    'curl',
    `url=\${!#}
while (($#)); do if [[ "$1" == -o ]]; then to=$2; fi; shift; done
case "$url" in
  *github.com*) echo "$ARCHIVE" > "$to"; printf 200 ;;
  *) host=\${url#http://}; echo "asked \${host%%/*}" >> "$DIR/calls"; [[ " $DOWN " != *" \${host%%/*} "* ]] ;;
esac`,
  );
  const sum = createHash('sha256').update('the linker\n').digest('hex');
  const script = readFileSync('.github/ci-linux.sh', 'utf8');
  match(script, /^mold_sum=[0-9a-f]{64}$/m);
  writeFileSync(join(dir, 'script.sh'), script.replace(/^mold_sum=.+$/m, `mold_sum=${sum}`));
  const mirrors = join(dir, 'etc/apt-mirrors.txt');
  const reset = (first = 'azure.archive.ubuntu.com') => {
    writeFileSync(mirrors, `http://${first}/ubuntu/\tpriority:1\nhttp://security.ubuntu.com/ubuntu/\tpriority:2\n`);
    writeFileSync(join(dir, 'etc/sources.list.d/ubuntu.sources'), 'URIs: mirror+file:/etc/apt/apt-mirrors.txt\n');
    for (const name of ['calls', 'output', 'apt-packages']) writeFileSync(join(dir, name), '');
  };
  const run = (args, env = {}) => {
    const done = spawnSync('bash', [join(dir, 'script.sh'), ...args], {
      encoding: 'utf8',
      env: {
        ...process.env,
        PATH: join(dir, 'bin') + delimiter + process.env.PATH,
        DIR: dir,
        RUNNER_TEMP: dir,
        GITHUB_OUTPUT: join(dir, 'output'),
        APT_ETC: join(dir, 'etc'),
        APT_ARCHIVES: join(dir, 'archives'),
        ARCHIVE: 'the linker',
        ImageOS: 'ubuntu24',
        ImageVersion: '20261207.1',
        ...env,
      },
    });
    return { ...done, calls: readFileSync(join(dir, 'calls'), 'utf8'), output: readFileSync(join(dir, 'output'), 'utf8') };
  };
  return { reset, run, mirror: () => readFileSync(mirrors, 'utf8').split('/ubuntu')[0], dir };
}

test('Linux gives up on a mirror after 15 seconds and changes one that is slow or does not answer', (t) => {
  const { reset, run, mirror, dir } = linux(t);
  reset();
  let done = run(['prepare', 'nasm']);
  strictEqual(done.status, 0, done.stderr);
  strictEqual(mirror(), 'http://azure.archive.ubuntu.com');
  const settings = readFileSync(join(dir, 'etc/apt.conf.d/zz-ci'), 'utf8');
  for (const line of ['Acquire::http::Timeout "15";', 'Acquire::https::Timeout "15";', 'Acquire::Retries "3";'])
    ok(settings.includes(`${line}\n`), line);
  match(readFileSync('.github/ci-linux.sh', 'utf8'), /curl -fsS --connect-timeout 5 --max-time 10 /);

  const azure = 'azure.archive.ubuntu.com';
  for (const [first, down, chosen] of [
    [azure, azure, 'archive.ubuntu.com'],
    ['us-east-1.ec2.archive.ubuntu.com', 'us-east-1.ec2.archive.ubuntu.com', 'archive.ubuntu.com'],
    [azure, `${azure} archive.ubuntu.com`, 'us.archive.ubuntu.com'],
    // With no better one the machine tries its own list. A failure is reported where the packages are installed.
    [azure, `${azure} archive.ubuntu.com us.archive.ubuntu.com`, azure],
  ]) {
    reset(first);
    done = run(['prepare', 'nasm'], { DOWN: down });
    strictEqual(done.status, 0, done.stderr);
    strictEqual(mirror(), `http://${chosen}`, down);
  }

  // A mirror can also fail after it has answered.
  reset();
  run(['prepare', 'nasm', 'qpdf']);
  done = run(['install'], { BROKEN: '1' });
  strictEqual(done.status, 0, done.stderr);
  strictEqual(mirror(), 'http://archive.ubuntu.com');
  strictEqual(done.calls.match(/^apt-get install -y --no-install-recommends nasm qpdf$/gm).length, 1);
  match(done.calls, /^tar -xzf .*mold\.tar\.gz -C \/usr\/local /m);

  // Two failures end the step, and so does a linker that is not the pinned one.
  reset();
  run(['prepare', 'nasm']);
  notStrictEqual(run(['install'], { BROKEN: '9' }).status, 0);
  reset();
  run(['prepare', 'nasm']);
  done = run(['install'], { ARCHIVE: 'something else' });
  notStrictEqual(done.status, 0);
  ok(!/^tar /m.test(done.calls));
});

test('stored Linux packages belong to one list of packages and are renewed with each image', (t) => {
  const { reset, run } = linux(t);
  const keys = (packages, env) => {
    reset();
    return Object.fromEntries(
      run(['prepare', ...packages], env)
        .output.trim()
        .split('\n')
        .map((line) => line.split('=')),
    );
  };
  const now = keys(['nasm', 'qpdf']);
  match(now.key, /^apt-ubuntu24-[0-9a-f]{20}-20261207\.1$/);
  deepStrictEqual(keys(['nasm', 'qpdf']), now);
  const later = keys(['nasm', 'qpdf'], { ImageVersion: '20261214.1' });
  notStrictEqual(later.key, now.key);
  ok(now.key.startsWith(later.prefix));
  ok(!now.key.startsWith(keys(['nasm']).prefix));
  ok(!now.key.startsWith(keys(['nasm', 'qpdf'], { ImageOS: 'ubuntu26' }).prefix));
});

test('the media engine is stored under its pins and its recipe, never under the whole script', () => {
  const release = readFileSync('.github/workflows/release.yml', 'utf8');
  for (const [source, count] of [
    [workflow, 10],
    [release, 2],
  ]) {
    ok(!/hashFiles\([^)]*ffmpeg\.mjs/.test(source));
    const keys = [...source.matchAll(/media-(?:\$\{\{ matrix\.\w+ \}\}|[a-z]+-[a-z0-9-]*?)-(?:\$\{\{ env\.ImageOS \|\| [^}]+ \}\}|[\w.-]+)-\$\{\{ (hashFiles\([^)]*\)) \}\}/g)];
    strictEqual(keys.length, count);
    for (const [, hash] of keys) strictEqual(hash, "hashFiles('packaging/engines.json', 'scripts/ffmpeg-recipe.txt')");
  }
});

test('every installer reads the OCR engine of its own system, and only main stores that or a media engine', () => {
  const jobs = jobsOf(readFileSync('.github/workflows/release.yml', 'utf8'));
  // The steps are written once, so no system can lack a part of them.
  const steps = stepsOf(jobs.build.replace('steps: &steps', 'steps:'));
  const machines = ['build', 'build-intel', 'build-windows'].flatMap((name) => {
    if (name !== 'build') match(jobs[name], /^    steps: \*steps$/m);
    return [...jobs[name].matchAll(/- \{ os: ([\w.-]+), fallback_os: [\w.-]+, name: [\w-]+ \}/g)].map(([, os]) => os);
  });
  deepStrictEqual(machines.sort(), ['macos-15', 'macos-15-intel', 'ubuntu-24.04', 'windows-2022']);
  const at = (text) => steps.findIndex((step) => step.includes(text));
  const [read, build, save] = [
    'Restore the native OCR engine',
    'Prepare PDF, OCR and model files',
    'Save the native OCR engine',
  ].map(at);
  ok(read > 0 && read < build && build < save);
  strictEqual(
    valueOf(steps[read], 'key'),
    "ocr-${{ matrix.os }}-${{ env.ImageOS || matrix.os }}-${{ steps.pins.outputs.ocr }}-${{ hashFiles('scripts/tesseract.mjs') }}",
  );
  strictEqual(valueOf(steps[read], 'if'), undefined);
  strictEqual(valueOf(steps[save], 'key'), '${{ steps.ocr.outputs.cache-primary-key }}');
  strictEqual(valueOf(steps[save], 'if'), "github.ref == 'refs/heads/main' && steps.ocr.outputs.cache-hit != 'true'");
  // The digests of the sources are compared before they are unpacked.
  match(readFileSync('scripts/tesseract.mjs', 'utf8'), /if \(got !== sha256\) throw new Error/);
  for (const step of steps.filter((step) => step.includes('actions/cache/save@'))) {
    ok(allows(valueOf(step, 'if'), onMain), step);
    for (const github of elsewhere) ok(!allows(valueOf(step, 'if'), github), step);
  }
});

// Slice A of the incremental validation: fast Linux lint before the tests, and no repeated frontend legs.
test('the split lint jobs keep the names the publication gate requires', () => {
  const jobs = jobsOf(workflow);
  ok(!('lint' in jobs));
  const publish = readFileSync('scripts/publish.sh', 'utf8');
  const required = publish.split('required_ci_jobs=(\n')[1].split('\n)')[0];
  const names = [...required.matchAll(/^  "(.+)"$/gm)].map((m) => m[1]);
  for (const [job, os] of [
    ['lint-linux', 'ubuntu-24.04'],
    ['lint-windows', 'windows-2022'],
  ]) {
    strictEqual(valueOf(jobs[job], 'runs-on'), os);
    ok(!/strategy:|matrix\./.test(jobs[job].split('    steps:\n')[0]), job);
    strictEqual(valueOf(jobs[job], 'if'), "needs.scope.outputs.route == 'full' && needs.scope.outputs.app == 'true'");
    strictEqual(valueOf(jobs[job], 'needs'), '[scope, preflight]');
  }
  ok(names.includes(valueOf(jobs['lint-linux'], 'name')));
  ok(names.includes(valueOf(jobs['lint-windows'], 'name')));
  strictEqual(valueOf(jobs['lint-linux'], 'name'), 'lint (ubuntu-24.04, --features ff-worker/heif)');
  strictEqual(valueOf(jobs['lint-windows'], 'name'), 'lint (windows-2022)');
  ok(!/continue-on-error/.test(jobs['lint-linux'] + jobs['lint-windows']));
});

test('Linux lint restores the libraries of main and reads the other systems before the tests', () => {
  const jobs = jobsOf(workflow);
  const steps = stepsOf(jobs['lint-linux']);
  const at = (pattern) => {
    const found = steps.flatMap((step, i) => (pattern.test(step) ? [i] : []));
    strictEqual(found.length, 1, String(pattern));
    return found[0];
  };
  const cache = at(/uses: Swatinem\/rust-cache@[0-9a-f]{40} /);
  // Restore-only outside a manual run on main, like every other Rust cache.
  strictEqual(valueOf(steps[cache], 'save-if'), "${{ github.job == 'test' && github.event_name == 'workflow_dispatch' && github.ref == 'refs/heads/main' }}");
  ok(!/lookup-only/.test(steps[cache]));
  match(valueOf(steps[cache], 'shared-key'), /^ci-test-ubuntu-24\.04-/);
  const format = at(/cargo fmt --all --check/);
  const clippy = at(/run Clippy -- cargo clippy --config \.github\/ci-profile\.toml --locked --workspace --all-targets --features ff-worker\/heif -- -D warnings/);
  const targets = at(/rustup target add --toolchain 1\.100\.1 aarch64-apple-darwin x86_64-apple-darwin x86_64-pc-windows-msvc/);
  const platform = at(/run: node scripts\/platform-clippy\.mjs\n/);
  ok(cache < clippy);
  ok(format < clippy && clippy < targets && targets < platform);
  for (const step of [format, clippy, targets, platform]) ok(!/continue-on-error|^        if:/m.test(step), step);
  // Windows keeps its own native Clippy and does not repeat the cross-target check.
  const windows = stepsOf(jobs['lint-windows']);
  ok(windows.some((step) => /cargo clippy --config \.github\/ci-profile\.toml --locked --workspace --all-targets -- -D warnings/.test(step)));
  ok(!/platform-clippy/.test(jobs['lint-windows']));
});

test('the tests wait for the Linux lint, and a failed Linux lint stops them', () => {
  const jobs = jobsOf(workflow);
  strictEqual(valueOf(jobs.test, 'needs'), '[scope, preflight, lint-linux]');
  ok(!/lint-windows/.test(valueOf(jobs.test, 'needs')));
  const condition = valueOf(jobs.test, 'if').replace(/^\$\{\{|\}\}$/g, '');
  const runs = ({ scope = 'success', preflight = 'success', lint = 'success', app = 'true', route = 'full', cancelled = false } = {}) =>
    Boolean(
      new Function('cancelled', 'needs', `return (${condition})`)(() => cancelled, {
        scope: { result: scope, outputs: { app, route } },
        preflight: { result: preflight },
        'lint-linux': { result: lint },
      }),
    );
  strictEqual(runs(), true);
  for (const lint of ['failure', 'cancelled', 'skipped']) strictEqual(runs({ lint }), false, lint);
  strictEqual(runs({ cancelled: true }), false);
  strictEqual(runs({ preflight: 'failure' }), false);
  strictEqual(runs({ scope: 'failure' }), false);
  // Routes without a Linux lint still run their tests.
  for (const route of ['frontend', 'mac']) {
    strictEqual(runs({ route, lint: 'skipped' }), true, route);
    strictEqual(runs({ route, lint: 'failure' }), false, route);
  }
  strictEqual(runs({ route: 'frontend-tests', lint: 'skipped' }), false);
  strictEqual(runs({ app: 'false', lint: 'skipped', route: 'full' }), false);
});

test('a failed lint on Linux or Windows fails CI result', () => {
  const outputs = { app: 'true', site: 'false', route: 'full', packages: 'all' };
  const needs = {
    scope: { result: 'success', outputs },
    website: { result: 'skipped' },
    preflight: { result: 'success' },
    'lint-linux': { result: 'success' },
    'lint-windows': { result: 'success' },
    frontend: { result: 'skipped' },
    test: { result: 'success' },
  };
  ok(passed(needs));
  for (const job of ['lint-linux', 'lint-windows'])
    for (const result of ['failure', 'cancelled', 'skipped']) ok(!passed({ ...needs, [job]: { result } }), `${job} ${result}`);
  // The full route tests the page inside its test jobs, so the frontend job must not have run.
  for (const result of ['success', 'failure', 'cancelled']) ok(!passed({ ...needs, frontend: { result } }), result);
});

test('a change to the page alone is also tested on macOS and Windows', () => {
  const jobs = jobsOf(workflow);
  strictEqual(
    valueOf(jobs.frontend, 'if'),
    "needs.scope.outputs.route == 'frontend' || needs.scope.outputs.route == 'frontend-tests'",
  );
  deepStrictEqual([...jobs.frontend.matchAll(/\{ os: ([\w.-]+),/g)].map((m) => m[1]), ['macos-15', 'windows-2022']);
  match(jobs.frontend, /pnpm build && pnpm test\n/);
  ok(!/continue-on-error/.test(jobs.frontend));
  // Preflight still builds, tests and checks the formatting of the frontend on Ubuntu.
  const preflight = stepsOf(jobs.preflight).find((step) => step.includes('pnpm build && pnpm test && pnpm format:check'));
  ok(preflight);
  strictEqual(valueOf(jobs.preflight, 'runs-on'), 'ubuntu-24.04');
  strictEqual(valueOf(jobs.preflight, 'if'), "needs.scope.outputs.app == 'true'");
  ok(!/continue-on-error/.test(preflight));
});

test('the website check runs only when the change reaches the site', () => {
  const jobs = jobsOf(workflow);
  strictEqual(valueOf(jobs.website, 'if'), "needs.scope.outputs.site == 'true'");
  const base = {
    scope: { result: 'success', outputs: { app: 'true', site: 'false', route: 'full', packages: 'all' } },
    website: { result: 'skipped' },
    preflight: { result: 'success' },
    'lint-linux': { result: 'success' },
    'lint-windows': { result: 'success' },
    frontend: { result: 'skipped' },
    test: { result: 'success' },
  };
  ok(passed(base));
  for (const result of ['success', 'failure']) ok(!passed({ ...base, website: { result } }), result);
  const site = { ...base, scope: { result: 'success', outputs: { ...base.scope.outputs, site: 'true' } } };
  ok(!passed(site));
  ok(passed({ ...site, website: { result: 'success' } }));
  for (const result of ['failure', 'cancelled', 'skipped']) ok(!passed({ ...site, website: { result } }), result);
});

test('workflow outputs written by printf end with actual newlines', () => {
  const slash = String.fromCharCode(92);
  const doubled = slash + slash + 'n';
  const problems = (source) => {
    const found = [];
    const logical = source.replace(new RegExp(slash + slash + '\\n[ \\t]*', 'g'), ' ');
    for (const block of logical.split(/^(?=      - )/m)) {
      if (!/GITHUB_(?:OUTPUT|ENV|PATH|STEP_SUMMARY)/.test(block)) continue;
      for (const line of block.split('\n')) {
        if (!/\bprintf\b/.test(line)) continue;
        const formats = [...line.matchAll(/'([^']*)'/g)].map((entry) => entry[1]);
        if (formats.some((format) => format.includes(doubled))) found.push(line.trim());
      }
    }
    return found;
  };
  const bad = "      - name: Example\n        run: printf 'args=%s" + doubled + '\' x >> "$GITHUB_OUTPUT"\n';
  strictEqual(problems(bad).length, 1);
  deepStrictEqual(problems(bad.replace(doubled, slash + 'n')), []);
  for (const name of readdirSync('.github/workflows').filter((file) => /\.ya?ml$/.test(file))) {
    deepStrictEqual(problems(readFileSync(join('.github/workflows', name), 'utf8')), [], name);
  }
});

test('every build of the tests compiles the whole workspace', () => {
  // The features name one package, and tests start programs of others. A build of the selected packages alone
  // stops with "none of the selected packages contains these features", or leaves out a program that a test starts.
  const runner = readFileSync('.github/ci-parallel-runner.mjs', 'utf8');
  const builds = [
    ...[...workflow.matchAll(/cargo (?:build|test) --config [^\n]*/g)].map((m) => m[0]),
    ...[...runner.matchAll(/\[\s*'(?:build|test)',\s*'--config'[^\]]*\]/g)].map((m) => m[0]),
  ];
  strictEqual(builds.length, 5);
  for (const build of builds) ok(build.includes('--workspace'), build);
});

test('a production run keeps its Rust libraries when a test fails, but never an unfinished build', () => {
  const steps = workflow
    .split('\n  test:\n')[1]
    .split('\n  result:\n')[0]
    .split(/\n(?=      - )/);
  const at = (text) => steps.findIndex((step) => step.includes(text));
  // Set on the cache itself, it would also store a build that broke off, and an entry is never replaced.
  ok(!workflow.includes('cache-on-failure'));
  const keep = at('CACHE_ON_FAILURE');
  // After every build of the programs and the tests, and before the first test.
  ok(keep > at('name: Build the programs and prepare the browser') && keep > at('name: Build the tests'));
  ok(keep < at('name: Rust tests'));
  match(steps[keep], /\n        if: github.event_name == 'workflow_dispatch' && github.ref == 'refs\/heads\/main'\n/);
  match(steps[keep], /run: echo "CACHE_ON_FAILURE=true" >> "\$GITHUB_ENV"/);
  strictEqual(workflow.split('CACHE_ON_FAILURE').length, 2);
});
