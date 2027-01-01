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
import { describe, outputs as reuseOutputs, plan as reusePlan, reusedSuffix, title as fullTitle } from './ci-reuse.mjs';
import { requiredJobs } from './prepare-release.mjs';

const workflow = readFileSync('.github/workflows/ci.yml', 'utf8');
const parallel = readFileSync('.github/ci-parallel-runner.mjs', 'utf8');
test('adding a workspace package leaves the Rust cache path list and version intact', () => {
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
  for (const name of ['ff-core', 'quirehut-desktop', 'web-engine']) ok(excluded(name), name);
  deepStrictEqual(exclude, ['ff-*', 'quirehut-desktop', 'web-engine'].map((name) => '!target/debug/build/' + name));
});

test('restored dependencies never bring outputs of the workspace into a build', (t) => {
  const cwd = mkdtempSync(join(tmpdir(), 'restored-cache-'));
  t.after(() => rmSync(cwd, { recursive: true, force: true }));
  const env = { ...process.env, GITHUB_OUTPUT: join(cwd, 'output') };
  const jobs = jobsOf(workflow);
  const restore = stepsOf(jobs.test).find((step) => valueOf(step, 'id') === 'found');
  const save = stepsOf(jobs.test).find((step) => step.includes('Keep workspace outputs out'));
  strictEqual(valueOf(restore, 'run'), 'node .github/ci-packages.mjs libraries');
  strictEqual(valueOf(save, 'run'), valueOf(restore, 'run'));
  ok(jobs.test.indexOf(save) > jobs.test.indexOf('Project preview security tests'));
  for (const job of ['lint-linux', 'lint-windows', 'browser']) ok(jobs[job].includes(restore), job);
  const packages = [...readWorkspace(process.cwd()).map((p) => p.name), 'another-engine'];
  writeFileSync(join(cwd, 'Cargo.toml'), `[workspace]\nmembers = ${JSON.stringify(packages)}\n`);
  for (const name of packages) {
    mkdirSync(join(cwd, name));
    writeFileSync(join(cwd, name, 'Cargo.toml'), `[package]\nname = "${name}"\nversion = "1.0.0"\n[lib]\npath = "lib.rs"\n`);
    writeFileSync(join(cwd, name, 'lib.rs'), '');
  }
  const probe = () => execFileSync(process.execPath, [join(process.cwd(), '.github/ci-packages.mjs'), 'libraries'], { cwd, env });
  probe();
  const root = join(cwd, 'target/debug/build');
  for (const name of ['ff', 'image', ...packages]) mkdirSync(join(root, name), { recursive: true });
  probe();
  for (const name of packages) mkdirSync(join(root, name));
  probe();
  strictEqual(readFileSync(env.GITHUB_OUTPUT, 'utf8'), 'libraries=false\nlibraries=true\nlibraries=true\n');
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

/** The systems of the jobs that compile Rust in a full run. */
const systems = {
  'lint-linux': ['ubuntu-24.04'],
  'lint-windows': ['windows-2022'],
  test: ['ubuntu-24.04', 'macos-15', 'windows-2022'],
  browser: ['ubuntu-24.04'],
};
/** A step that starts Cargo on the workspace, itself or through the program that builds for the browser workflows. */
const compiles = /cargo (?:build|clippy|test) |ci-parallel-runner\.mjs build/;
const systemOf = (os) => ({ ubuntu: 'Linux', macos: 'macOS', windows: 'Windows' })[os.split('-')[0]];

test('every job that builds Rust restores its libraries, only main saves them, and Linux lint does too', () => {
  const jobs = jobsOf(workflow);
  const building = Object.keys(jobs).filter((name) => compiles.test(jobs[name]));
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
    ok(steps.indexOf(caches[0]) < steps.findIndex((step) => compiles.test(step)), name);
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
    /rustup toolchain install 1\.101\.0 --profile minimal \$\{\{ runner\.os == 'macOS' && '--component clippy' \|\| '' \}\}/,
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
  // Neither the step nor the job forgives a failure, so the job fails. One step alone is forgiven: it keeps a
  // report of the build and checks nothing.
  ok(!/continue-on-error/.test(clippy));
  ok(!/continue-on-error/.test(jobs.test.split('    steps:\n')[0]));
  deepStrictEqual(
    stepsOf(jobs.test)
      .filter((step) => /continue-on-error/.test(step))
      .map((step) => valueOf(step, 'name')),
    ['Keep the build timings'],
  );
  // The job "CI result" always runs, waits for that job and reads its result.
  strictEqual(valueOf(jobs.result, 'name'), 'CI result');
  strictEqual(valueOf(jobs.result, 'if'), 'always()');
  match(valueOf(jobs.result, 'needs'), /\btest\b/);
  match(jobs.result, /CHECKS: \$\{\{ toJSON\(needs\) \}\}/);
  ok(!/continue-on-error/.test(stepsOf(jobs.result).find((step) => step.includes('jq -e --arg event'))));
  const outputs = { app: 'true', site: 'true', route: 'full', packages: 'all', heavy: 'run' };
  const needs = { scope: { result: 'success', outputs }, frontend: { result: 'skipped' } };
  for (const job of ['website', 'preflight', 'lint-linux', 'lint-windows', 'test', 'browser']) needs[job] = { result: 'success' };
  for (const event of ['pull_request', 'workflow_dispatch']) {
    ok(passed(needs, event));
    ok(!passed({ ...needs, test: { result: 'failure' } }, event));
    ok(!passed({ ...needs, browser: { result: 'failure' } }, event));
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
    env: { ...process.env, PATH: dir + delimiter + process.env.PATH, RUSTUP_TOOLCHAIN: '1.101.0', SCOPE_LOG: log },
  });
  strictEqual(result.status, 0, result.stderr);
  deepStrictEqual(readFileSync(log, 'utf8').trim().split('\n'), [
    '|scripts/rules.mjs',
    '|scripts/check-agent-docs.mjs',
    '|--test .github/*.test.mjs tests/fixtures/*.test.mjs',
  ]);
  match(workflow.split('\njobs:\n')[0], /^env:\n(?:(?: .*)?\n)*?  RUSTUP_TOOLCHAIN: 1\.101\.0\n/m);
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
    // The browser job names Linux in words, where the test jobs take it from their list of systems.
    .map(([step, key]) => [step, key.replace("media-linux-x64-${{ env.ImageOS || 'ubuntu-24.04' }}-", 'media-linux-x64-ubuntu24-')])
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
  strictEqual(reading.length, 11);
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
  const summary = (job) => stepsOf(jobsOf(workflow)[job]).find((step) => step.includes('- name: Write summary'));
  const says = (name, steps, step = summary(name === 'Browser' ? 'browser' : 'test')) => {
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
  // The browser belongs to the job that runs the workflows, which reads the media engine as well.
  ok(!summary('test').includes('Browser cache hit'));
  strictEqual(says('Media', { media: ended('true') }, summary('browser')), 'true');
  strictEqual(says('Media', { media: ended('') }, summary('browser')), 'no');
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
  const gate = workflow.slice(workflow.indexOf('jq -e --arg event')).split(/\n {6}(?:- |#)/)[0];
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
  for (const [route, app, site, heavy, required] of [
    ['full', false, true, 'run', ['website']],
    ['full', true, true, 'run', ['website', 'preflight', 'lint-linux', 'lint-windows', 'test', 'browser']],
    ['full', true, false, 'run', ['preflight', 'lint-linux', 'lint-windows', 'test', 'browser']],
    // A narrow change to Rust leaves the heavy steps out, and the browser workflows with them.
    ['full', true, false, 'skip', ['preflight', 'lint-linux', 'lint-windows', 'test']],
    ['frontend', true, false, 'run', ['preflight', 'frontend', 'test', 'browser']],
    ['frontend-tests', true, false, 'run', ['preflight', 'frontend']],
    ['mac', true, false, 'run', ['preflight', 'test']],
  ]) {
    const outputs = { app: String(app), site: String(site), route, packages: route === 'full' && app ? 'all' : 'none', heavy };
    const needs = { scope: { result: 'success', outputs } };
    const jobs = ['website', 'preflight', 'lint-linux', 'lint-windows', 'test', 'browser', 'frontend'];
    for (const job of jobs) needs[job] = { result: required.includes(job) ? 'success' : 'skipped' };
    ok(passed(needs), route);
    strictEqual(passed(needs, 'workflow_dispatch'), app && site && route === 'full' && heavy === 'run');
    for (const job of ['scope', ...required]) {
      for (const result of ['failure', 'cancelled', 'skipped']) ok(!passed({ ...needs, [job]: { ...needs[job], result } }));
    }
    // A job that the route does not select must not have run, whatever it reports.
    for (const job of jobs.filter((job) => !required.includes(job)))
      for (const result of ['success', 'failure', 'cancelled']) ok(!passed({ ...needs, [job]: { result } }), `${route} ${job} ${result}`);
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
  const asked = (event) => (text) => new Function('github', `return (${text.replace(/^\$\{\{|\}\}$/g, '')})`)({ event });
  const ready = asked({ pull_request: { draft: false } });
  const draft = asked({ pull_request: { draft: true } });
  const [name, condition] = [valueOf(jobs.checks, 'name'), valueOf(jobs.checks, 'if')];
  strictEqual(ready(name), 'Pull request checks');
  strictEqual(ready(condition), true);
  // A draft uses no machine. GitHub counts a skipped required check as passed, so its job has another name, also
  // when GitHub shows the name of a skipped job as it is written here.
  strictEqual(draft(condition), false);
  for (const shown of [draft(name), name]) ok(shown && shown !== 'Pull request checks', shown);
  // Without an answer about the draft, the checks run under their own name.
  const unknown = asked({ pull_request: {} });
  deepStrictEqual([unknown(name), unknown(condition)], ['Pull request checks', true]);
  ok(!source.includes('CI result'));
  match(source, /^    types: \[opened, reopened, synchronize, edited, ready_for_review\]$/m);
  match(source, /^permissions:\n  contents: read\n/m);
  ok(!/pull_request_target|secrets\.|: write/.test(source));
  for (const part of ['scripts/rules.mjs', '--test .github/*.test.mjs', 'scripts/test-publish.sh', 'fmt --check', 'pnpm test', 'npm run build'])
    ok(jobs.checks.includes(part), part);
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
  const outputs = { app: 'true', site: 'true', route: 'full', packages: 'all', heavy: 'run' };
  const needs = { scope: { result: 'success', outputs }, frontend: { result: 'skipped' } };
  for (const job of ['website', 'preflight', 'lint-linux', 'lint-windows', 'test', 'browser']) needs[job] = { result: 'success' };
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
  // Two commits, as before, for every run but a manual one that asked to keep earlier results.
  const depth = valueOf(checkout, 'fetch-depth');
  strictEqual(depth, "${{ inputs.reuse && '200' || '2' }}");
  const depthFor = (inputs) => new Function('inputs', `return (${depth.replace(/^\$\{\{|\}\}$/g, '')})`)(inputs);
  for (const inputs of [{}, { reuse: false }, { reuse: '' }, { expected_sha: 'a'.repeat(40) }]) strictEqual(depthFor(inputs), '2');
  strictEqual(depthFor({ reuse: true }), '200');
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
  strictEqual(commands.length, 7);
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
    [workflow, 11],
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
    const kept = `needs.scope.outputs.reuse_${job.replace('-', '_')}`;
    const condition = valueOf(jobs[job], 'if');
    strictEqual(condition, `needs.scope.outputs.route == 'full' && needs.scope.outputs.app == 'true' && ${kept} != 'reuse'`);
    // Only the word that the job scope writes for a kept result skips the lint. No output at all runs it.
    const runs = (outputs) => Boolean(new Function('needs', `return (${condition})`)({ scope: { outputs } }));
    for (const value of [undefined, '', 'run', 'true', 'REUSE'])
      strictEqual(runs({ route: 'full', app: 'true', [`reuse_${job.replace('-', '_')}`]: value }), true, String(value));
    strictEqual(runs({ route: 'full', app: 'true', [`reuse_${job.replace('-', '_')}`]: 'reuse' }), false);
    strictEqual(runs({ route: 'frontend', app: 'true' }), false);
    strictEqual(runs({ route: 'full', app: 'false' }), false);
    strictEqual(valueOf(jobs[job], 'needs'), '[scope, preflight]');
  }
  ok(names.includes(valueOf(jobs['lint-linux'], 'name')));
  ok(names.includes(valueOf(jobs['lint-windows'], 'name')));
  strictEqual(valueOf(jobs['lint-linux'], 'name'), 'lint (ubuntu-24.04, --features ff-worker/heif)');
  strictEqual(valueOf(jobs['lint-windows'], 'name'), 'lint (windows-2022)');
  ok(!/continue-on-error/.test(jobs['lint-linux'] + jobs['lint-windows']));
});

test('Linux lint restores the libraries of main, reads Linux once and then only the other systems', () => {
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
  const targets = at(/rustup target add --toolchain 1\.101\.0 aarch64-apple-darwin x86_64-apple-darwin x86_64-pc-windows-msvc/);
  const platform = at(/run: node scripts\/platform-clippy\.mjs --other-systems\n/);
  ok(cache < clippy);
  ok(format < clippy && clippy < targets && targets < platform);
  for (const step of [format, clippy, targets, platform]) ok(!/continue-on-error|^        if:/m.test(steps[step]), steps[step]);
  // Each Linux feature set is linted once. The preview check reuses the ordinary dependencies,
  // the platform script leaves this system out, and no other step names the Linux target.
  strictEqual(workflow.split('platform-clippy.mjs').length, 2);
  strictEqual(steps.filter((step) => /cargo clippy .*--workspace /.test(step)).length, 2);
  ok(!/--target[ =]x86_64-unknown-linux-gnu/.test(workflow));
  // Windows keeps its own native Clippy and does not repeat the cross-target check.
  const windows = stepsOf(jobs['lint-windows']);
  ok(windows.some((step) => /cargo clippy --config \.github\/ci-profile\.toml --locked --workspace --all-targets -- -D warnings/.test(step)));
  ok(!/platform-clippy/.test(jobs['lint-windows']));
});

test('project preview lints and security tests run once on manual Linux jobs only', () => {
  const jobs = jobsOf(workflow);
  const checks = [
    ['lint-linux', 'Project preview Clippy', 'Clippy',
      'cargo clippy --config .github/ci-profile.toml --locked --workspace --all-targets --features ff-worker/heif,quirehut-desktop/project-preview -- -D warnings'],
    ['test', 'Project preview security tests', 'Rust tests',
      'cargo test --config .github/ci-profile.toml --locked --workspace --bin QuireHut --features ff-worker/heif,quirehut-desktop/project-preview browser::'],
  ];
  for (const [job, name, after, command] of checks) {
    const steps = stepsOf(jobs[job]);
    const selected = steps.filter((step) => valueOf(step, 'name') === name);
    strictEqual(selected.length, 1, name);
    const step = selected[0];
    // A trailing colon ends a YAML key when the command is a plain scalar.
    ok(!/^ +run: .*: *$/m.test(step), name);
    strictEqual(valueOf(step, 'run'), `node .github/ci-report.mjs run "${name}" -- ${command}`);
    strictEqual(valueOf(step, 'if'), "github.event_name == 'workflow_dispatch' && runner.os == 'Linux'");
    ok(!/continue-on-error/.test(step));
    strictEqual(steps.indexOf(step), steps.findIndex((other) => valueOf(other, 'name') === after) + 1);
    const runs = new Function('github', 'runner', `return (${valueOf(step, 'if')})`);
    for (const event of ['workflow_dispatch', 'pull_request', 'push', 'schedule', ''])
      for (const os of ['Linux', 'macOS', 'Windows', ''])
        strictEqual(runs({ event_name: event }, { os }), event === 'workflow_dispatch' && os === 'Linux', `${name}: ${event} ${os}`);
  }
  const preview = Object.entries(jobs).flatMap(([job, source]) =>
    stepsOf(source).filter((step) => step.includes('quirehut-desktop/project-preview')).map((step) => [job, valueOf(step, 'name')]),
  );
  deepStrictEqual(preview, checks.map(([job, name]) => [job, name]));
  strictEqual(workflow.split('quirehut-desktop/project-preview').length, 3);
});

test('the tests start beside the lints, and only scope and preflight can hold them back', () => {
  const jobs = jobsOf(workflow);
  // The longest test job decides how long a run takes, so no test job waits for a lint job.
  strictEqual(valueOf(jobs.test, 'needs'), '[scope, preflight]');
  for (const job of ['lint-linux', 'lint-windows', 'browser']) strictEqual(valueOf(jobs[job], 'needs'), '[scope, preflight]', job);
  const condition = valueOf(jobs.test, 'if').replace(/^\$\{\{|\}\}$/g, '');
  ok(!/lint/.test(condition));
  const runs = ({ scope = 'success', preflight = 'success', app = 'true', route = 'full', cancelled = false } = {}) =>
    Boolean(
      new Function('cancelled', 'needs', `return (${condition})`)(() => cancelled, {
        scope: { result: scope, outputs: { app, route } },
        preflight: { result: preflight },
      }),
    );
  strictEqual(runs(), true);
  strictEqual(runs({ cancelled: true }), false);
  for (const result of ['failure', 'cancelled', 'skipped']) {
    strictEqual(runs({ preflight: result }), false, result);
    strictEqual(runs({ scope: result }), false, result);
  }
  for (const route of ['frontend', 'mac']) strictEqual(runs({ route }), true, route);
  strictEqual(runs({ route: 'frontend-tests' }), false);
  strictEqual(runs({ app: 'false' }), false);
  // Wrong formatting is refused in seconds by preflight, before a lint or a test takes a machine.
  const format = stepsOf(jobs.preflight).filter((step) => /^ +cargo fmt --check$/m.test(step));
  strictEqual(format.length, 1);
  ok(!/continue-on-error|^        if:/m.test(format[0]));
  ok(!/continue-on-error/.test(jobs.preflight));
  // A lint that fails while the tests run still fails the run: CI result waits for both and reads their results.
  for (const job of ['lint-linux', 'lint-windows', 'test']) match(valueOf(jobs.result, 'needs'), new RegExp(`\\b${job}\\b`));
});

test('a failed lint on Linux or Windows fails CI result', () => {
  const outputs = { app: 'true', site: 'false', route: 'full', packages: 'all', heavy: 'run' };
  const needs = {
    scope: { result: 'success', outputs },
    website: { result: 'skipped' },
    preflight: { result: 'success' },
    'lint-linux': { result: 'success' },
    'lint-windows': { result: 'success' },
    frontend: { result: 'skipped' },
    test: { result: 'success' },
    browser: { result: 'success' },
  };
  ok(passed(needs));
  for (const job of ['lint-linux', 'lint-windows'])
    for (const result of ['failure', 'cancelled', 'skipped']) ok(!passed({ ...needs, [job]: { result } }), `${job} ${result}`);
  // The full route tests the page inside its test jobs, so the frontend job must not have run.
  for (const result of ['success', 'failure', 'cancelled']) ok(!passed({ ...needs, frontend: { result } }), result);
});

test('a change to the page alone is also tested on macOS and Windows', () => {
  const jobs = jobsOf(workflow);
  // The third case is a manual run that keeps the Mac or Windows tests after a change to the page.
  strictEqual(
    valueOf(jobs.frontend, 'if'),
    "needs.scope.outputs.route == 'frontend' || needs.scope.outputs.route == 'frontend-tests' || needs.scope.outputs.reuse_page == 'true'",
  );
  const pages = (outputs) => Boolean(new Function('needs', `return (${valueOf(jobs.frontend, 'if')})`)({ scope: { outputs } }));
  for (const route of ['frontend', 'frontend-tests']) strictEqual(pages({ route }), true, route);
  for (const reuse_page of [undefined, '', 'false', 'reuse']) strictEqual(pages({ route: 'full', reuse_page }), false);
  strictEqual(pages({ route: 'full', reuse_page: 'true' }), true);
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
    scope: { result: 'success', outputs: { app: 'true', site: 'false', route: 'full', packages: 'all', heavy: 'run' } },
    website: { result: 'skipped' },
    preflight: { result: 'success' },
    'lint-linux': { result: 'success' },
    'lint-windows': { result: 'success' },
    frontend: { result: 'skipped' },
    test: { result: 'success' },
    browser: { result: 'success' },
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

test('default test builds compile the workspace and preview security tests select only the desktop', () => {
  // The features name one package, and tests start programs of others. A build of the selected packages alone
  // stops with "none of the selected packages contains these features", or leaves out a program that a test starts.
  const runner = readFileSync('.github/ci-parallel-runner.mjs', 'utf8');
  const builds = [
    ...[...workflow.matchAll(/cargo (?:build|test) --config [^\n]*/g)].map((m) => m[0]),
    ...[...runner.matchAll(/\[\s*'(?:build|test)',\s*'--config'[^\]]*\]/g)].map((m) => m[0]),
  ];
  strictEqual(builds.length, 6);
  ok(builds.every((build) => build.includes('--workspace')));
  deepStrictEqual(builds.filter((build) => build.includes('project-preview')), [
    'cargo test --config .github/ci-profile.toml --locked --workspace --bin QuireHut --features ff-worker/heif,quirehut-desktop/project-preview browser::',
  ]);
});

test('a production run keeps its Rust libraries when a test fails, but never an unfinished build', () => {
  const steps = stepsOf(jobsOf(workflow).test);
  const at = (text) => steps.findIndex((step) => step.includes(text));
  // Set on the cache itself, it would also store a build that broke off, and an entry is never replaced.
  ok(!workflow.includes('cache-on-failure'));
  const keep = at('CACHE_ON_FAILURE');
  // After every build of the programs and the tests, and before the first test.
  ok(keep > at('name: Build the programs') && keep > at('name: Build the tests'));
  ok(keep < at('name: Rust tests'));
  // Every system builds in these two steps. The extra Linux command targets the preview binary.
  for (const name of ['Build the programs', 'Build the tests']) ok(!/runner\.os/.test(valueOf(steps[at('name: ' + name)], 'if') ?? ''), name);
  const builds = steps.filter((step) => /cargo (?:build|test) [^\n]*--workspace|ci-parallel-runner\.mjs build/.test(step));
  deepStrictEqual(builds.map((step) => valueOf(step, 'name')), ['Build the programs', 'Build the tests', 'Project preview security tests']);
  strictEqual(steps.filter((step) => /cargo (?:build|test) |ci-parallel-runner\.mjs build/.test(step)).length, 3);
  match(steps[keep], /\n        if: github.event_name == 'workflow_dispatch' && github.ref == 'refs\/heads\/main'\n/);
  match(steps[keep], /run: echo "CACHE_ON_FAILURE=true" >> "\$GITHUB_ENV"/);
  strictEqual(workflow.split('CACHE_ON_FAILURE').length, 2);
});

test('CI result waits for every job that checks something, and a missing or unknown result never passes', () => {
  const jobs = jobsOf(workflow);
  // Only the job itself and the jobs that clean caches decide nothing.
  const checking = Object.keys(jobs).filter((name) => name !== 'result' && !name.startsWith('caches'));
  const needed = valueOf(jobs.result, 'needs').replace(/^\[|\]$/g, '').split(', ');
  deepStrictEqual([...needed].sort(), [...checking].sort());
  const gate = stepsOf(jobs.result).find((step) => step.includes('jq -e --arg event'));
  for (const name of checking) ok(gate.includes(/^\w+$/.test(name) ? `.${name}` : `.["${name}"]`), name);
  // Nothing forgives the step that decides, and no later step can turn its failure into a success.
  ok(!/continue-on-error/.test(gate));
  ok(!/continue-on-error/.test(jobs.result.split('    steps:\n')[0]));
  match(gate, /^        id: gate\n/m);
  strictEqual(valueOf(jobs.result, 'if'), 'always()');
  for (const name of Object.keys(jobs).filter((job) => job.startsWith('caches'))) {
    ok(!needed.includes(name), name);
    ok(Object.values(jobs).every((job) => !new RegExp(`needs: .*\\b${name}\\b`).test(job)), name);
  }

  const outputs = { app: 'true', site: 'true', route: 'full', packages: 'all', heavy: 'run' };
  const needs = { scope: { result: 'success', outputs }, frontend: { result: 'skipped' } };
  const required = ['website', 'preflight', 'lint-linux', 'lint-windows', 'test', 'browser'];
  for (const job of required) needs[job] = { result: 'success' };
  for (const event of ['pull_request', 'workflow_dispatch']) {
    ok(passed(needs, event), event);
    for (const job of ['scope', ...required]) {
      // A job that GitHub did not report at all is as bad as one that failed.
      const { [job]: _, ...without } = needs;
      ok(!passed(without, event), `${event} without ${job}`);
      for (const result of ['failure', 'cancelled', 'skipped', 'timed_out', 'neutral', '', null])
        ok(!passed({ ...needs, [job]: { ...needs[job], result } }, event), `${event} ${job} ${result}`);
    }
  }
  const { unlabel: _, ...unlabelled } = { unlabel: { result: 'success' }, ...needs };
  ok(!passed({ ...unlabelled, unlabel: { result: 'failure' } }));
  // Lints that end while the tests still run cannot pass for them, and tests cannot pass for a lint.
  ok(!passed({ ...needs, test: { result: 'cancelled' } }, 'workflow_dispatch'));
  ok(!passed({ ...needs, 'lint-linux': { result: 'failure' }, test: { result: 'success' } }, 'workflow_dispatch'));
  // A production run never leaves the heavy steps out, so it cannot pass without the browser workflows.
  const light = { ...needs, scope: { result: 'success', outputs: { ...outputs, heavy: 'skip' } }, browser: { result: 'skipped' } };
  ok(!passed(light, 'workflow_dispatch'));
  ok(!passed({ ...light, browser: { result: 'success' } }, 'workflow_dispatch'));
  // An answer about the heavy steps that is missing or unknown keeps the browser workflows required.
  for (const heavy of [undefined, '', 'no', 'SKIP'])
    ok(!passed({ ...needs, scope: { result: 'success', outputs: { ...outputs, heavy } }, browser: { result: 'skipped' } }), String(heavy));
});

test('each system keeps its complete lints, and the portable crates are read for the three other targets', () => {
  const jobs = jobsOf(workflow);
  const native = /run: node \.github\/ci-report\.mjs run Clippy -- cargo clippy --config \.github\/ci-profile\.toml --locked --workspace --all-targets( --features ff-worker\/heif)? -- -D warnings\n/;
  // Linux and Windows on machines of their own, the Mac in its test job. Each reads every crate and every target.
  for (const [job, os, heif] of [
    ['lint-linux', 'ubuntu-24.04', true],
    ['lint-windows', 'windows-2022', false],
  ]) {
    const found = stepsOf(jobs[job]).filter((step) => native.test(step));
    strictEqual(found.length, 1, job);
    strictEqual(Boolean(native.exec(found[0])[1]), heif, job);
    strictEqual(valueOf(found[0], 'if'), undefined, job);
    strictEqual(valueOf(jobs[job], 'runs-on'), os);
    ok(!/continue-on-error|timeout-minutes: 0/.test(jobs[job]), job);
  }
  const mac = stepsOf(jobs.test).filter((step) => native.test(step));
  strictEqual(mac.length, 1);
  strictEqual(valueOf(mac[0], 'if'), "runner.os == 'macOS' && needs.scope.outputs.route == 'full'");
  match(jobs.test, /\{"os":"macos-15","fallback_os":"macos-26","heif":false,"media":"macos-apple-silicon"\},\{"os":"windows-2022"/);

  // The crates written in Rust alone are also read for both Macs and for Windows, on the Linux machine.
  const steps = stepsOf(jobs['lint-linux']);
  const targets = ['aarch64-apple-darwin', 'x86_64-apple-darwin', 'x86_64-pc-windows-msvc'];
  ok(steps.some((step) => step.includes(`run: rustup target add --toolchain 1.101.0 ${targets.join(' ')}\n`)));
  const script = readFileSync('scripts/platform-clippy.mjs', 'utf8');
  deepStrictEqual(
    [...script.split('const systems = [')[1].split('];')[0].matchAll(/target: '([\w-]+)'/g)].map((m) => m[1]),
    ['x86_64-unknown-linux-gnu', ...targets],
  );
  match(script, /const portable = \['ff-core', 'ff-resize', 'ff-translate', 'ff-export', 'ff-jobs'\];/);
  // Every pass of the script refuses warnings, reads all targets of a crate and keeps the lockfile.
  match(script, /'clippy',\n\s+'--locked',[\s\S]+?'--all-targets',\n\s+'--target',\n\s+target,\n\s+'--',\n\s+'-D',\n\s+'warnings',/);
  // Leaving this system out is a choice of the caller. Without the option the script reads it as before.
  match(script, /let othersOnly = false;/);
  strictEqual(script.split('othersOnly = true').length, 2);
  match(script, /if \(option === '--other-systems'\) othersOnly = true;/);
});

test('the lints of a system and the browser job look for the very entry that its tests store', () => {
  const jobs = jobsOf(workflow);
  const cacheOf = (job) => stepsOf(jobs[job]).find((step) => step.includes('uses: Swatinem/rust-cache@'));
  // The key of the tests, written out for one system as GitHub does it.
  const keyFor = (os) =>
    valueOf(cacheOf('test'), 'shared-key')
      .replace("${{ env.ImageOS || matrix.os }}", `\${{ env.ImageOS || '${os}' }}`)
      .replace("${{ matrix.os == 'ubuntu-24.04' && 'heif' || 'base' }}", os === 'ubuntu-24.04' ? 'heif' : 'base')
      .replace('${{ matrix.os }}', os);
  strictEqual(valueOf(cacheOf('lint-linux'), 'shared-key'), keyFor('ubuntu-24.04'));
  strictEqual(valueOf(cacheOf('lint-windows'), 'shared-key'), keyFor('windows-2022'));
  strictEqual(valueOf(cacheOf('browser'), 'shared-key'), keyFor('ubuntu-24.04'));
  // An entry also belongs to its list of paths. With another list a lint would never find what the tests stored.
  const rest = (job) =>
    cacheOf(job)
      .split('\n')
      .filter((line) => !line.includes('shared-key:') && !/^ +#/.test(line))
      .join('\n');
  for (const job of ['lint-linux', 'lint-windows', 'browser']) strictEqual(rest(job), rest('test'), job);
  // Only the tests of a run started by hand on main write it. A lint ends first and holds fewer libraries, and
  // the browser job builds the programs without the tests.
  for (const job of ['lint-linux', 'lint-windows', 'test', 'browser']) {
    const save = valueOf(cacheOf(job), 'save-if');
    strictEqual(allows(save, { ...onMain, job }), job === 'test', job);
    for (const github of elsewhere) ok(!allows(save, { ...github, job }), job);
  }
  // The libraries are complete when the tests are built. Nothing but that step asks to keep them after a failure.
  ok(!/CACHE_ON_FAILURE/.test(jobs['lint-linux'] + jobs['lint-windows'] + jobs.browser));
});

test('the browser workflows have a machine of their own on every route with Linux tests and the heavy steps', () => {
  const jobs = jobsOf(workflow);
  // The publication gate and the recovery read complete job names.
  strictEqual(valueOf(jobs.browser, 'name'), 'browser (ubuntu-24.04)');
  strictEqual(valueOf(jobs.browser, 'runs-on'), 'ubuntu-24.04');
  strictEqual(valueOf(jobs.browser, 'needs'), '[scope, preflight]');
  ok(!/continue-on-error|^    permissions:|strategy:/m.test(jobs.browser));
  const expression = (job) => valueOf(jobs[job], 'if').replace(/^\$\{\{|\}\}$/g, '');
  const runs = (job, { scope = 'success', preflight = 'success', app = 'true', route = 'full', heavy = 'run', cancelled = false }) =>
    Boolean(
      new Function('cancelled', 'needs', `return (${expression(job)})`)(() => cancelled, {
        scope: { result: scope, outputs: { app, route, heavy } },
        preflight: { result: preflight },
      }),
    );
  // The workflows belong to the heavy steps of Linux. Every route with a test job has a Linux one, except that
  // of the Mac.
  for (const scope of ['success', 'failure', 'cancelled', 'skipped'])
    for (const preflight of ['success', 'failure', 'cancelled', 'skipped'])
      for (const app of ['true', 'false'])
        for (const route of ['full', 'frontend', 'frontend-tests', 'mac'])
          for (const heavy of ['run', 'skip', ''])
            for (const cancelled of [false, true]) {
              const state = { scope, preflight, app, route, heavy, cancelled };
              strictEqual(runs('browser', state), runs('test', state) && route !== 'mac' && heavy !== 'skip', JSON.stringify(state));
            }
  match(jobs.test, /needs\.scope\.outputs\.route == 'mac' &&\n +'\[\{"os":"macos-15",[^\]]*\}\]' \|\|/);

  // CI result asks for it exactly where it runs. One that was left out there, or ran elsewhere, never passes.
  for (const route of ['full', 'frontend', 'frontend-tests', 'mac'])
    for (const heavy of ['run', 'skip']) {
      const full = route === 'full';
      if (heavy === 'skip' && !full) continue;
      const outputs = { app: 'true', site: 'false', route, packages: full ? 'all' : 'none', heavy };
      const needs = { scope: { result: 'success', outputs }, website: { result: 'skipped' }, preflight: { result: 'success' } };
      for (const job of ['lint-linux', 'lint-windows']) needs[job] = { result: full ? 'success' : 'skipped' };
      needs.frontend = { result: route.startsWith('frontend') ? 'success' : 'skipped' };
      needs.test = { result: runs('test', { route, heavy }) ? 'success' : 'skipped' };
      const expected = runs('browser', { route, heavy });
      ok(passed({ ...needs, browser: { result: expected ? 'success' : 'skipped' } }), `${route} ${heavy}`);
      ok(!passed({ ...needs, browser: { result: expected ? 'skipped' : 'success' } }), `${route} ${heavy}`);
      ok(!passed(needs), `${route} ${heavy} without the job`);
      for (const result of ['failure', 'cancelled', 'timed_out', '']) ok(!passed({ ...needs, browser: { result } }), `${route} ${heavy} ${result}`);
    }
});

test('the two Linux jobs share the tasks of one job, and the other systems keep theirs together', async () => {
  const { allocate, planTasks, readInputs } = await import('./ci-parallel-runner.mjs');
  const jobs = jobsOf(workflow);
  const test = stepsOf(jobs.test);
  const browser = stepsOf(jobs.browser);
  const starting = (steps, mode) => steps.filter((step) => step.includes(`run: node .github/ci-parallel-runner.mjs ${mode}\n`));

  // What each job tells the program that runs the tasks.
  const tests = starting(test, 'tests');
  strictEqual(tests.length, 1);
  strictEqual(starting(test, 'build').length, 0);
  const partOf = (system) =>
    new Function('runner', `return (${valueOf(tests[0], 'PART').replace(/^\$\{\{|\}\}$/g, '')})`)({ os: system });
  deepStrictEqual(['Linux', 'Windows', 'macOS'].map(partOf), ['rust', '', '']);
  strictEqual(valueOf(jobs.browser.split('    steps:\n')[0], 'PART'), 'browser');
  strictEqual(starting(browser, 'build').length, 1);
  strictEqual(starting(browser, 'tests').length, 1);
  ok(browser.indexOf(starting(browser, 'build')[0]) < browser.indexOf(starting(browser, 'tests')[0]));
  ok(browser.every((step) => !/^ +PART:/m.test(step)));
  for (const step of [...starting(browser, 'build'), ...starting(browser, 'tests'), ...tests]) {
    strictEqual(valueOf(step, 'PACKAGES'), '${{ needs.scope.outputs.packages }}');
    strictEqual(valueOf(step, 'HEAVY'), '${{ needs.scope.outputs.heavy }}');
    ok(!/continue-on-error|^        if:/m.test(step));
  }
  strictEqual(valueOf(starting(browser, 'tests')[0], 'timeout-minutes'), valueOf(tests[0], 'timeout-minutes'));

  // The tasks themselves, as that program chooses them for the words above.
  const plan = (system, heavy, packages, part) => {
    const inputs = readInputs({ PACKAGES: packages, HEAVY: heavy, RUNNER_OS: system, FEATURES: '', PART: part });
    const runner = { env: {}, work: '', resources: { cpu: 4, budget: 4 }, lists: { parallel: ['a'], isolated: ['b'] }, filters: {} };
    const allocation = allocate({ os: system, budget: 4, browser: inputs.browser, rust: inputs.part !== 'browser' });
    const { parallel, isolated } = planTasks(runner, inputs, allocation, true);
    return [...parallel, ...isolated].map((task) => task.name).sort();
  };
  for (const packages of ['all', 'none', 'ff-pdf ff-cli']) {
    // With the heavy steps both jobs run. Together they run every task once.
    const whole = plan('Linux', 'run', packages, '');
    const rust = plan('Linux', 'run', packages, partOf('Linux'));
    const flows = plan('Linux', 'run', packages, 'browser');
    deepStrictEqual([...rust, ...flows].sort(), whole, packages);
    strictEqual(new Set([...rust, ...flows]).size, whole.length, packages);
    ok(flows.length >= 3 && flows.every((name) => /browser|Scrolling/i.test(name)), packages);
    ok(rust.every((name) => !/browser|Scrolling/i.test(name)), packages);
    // Without them the browser job is left out, and the test job alone still runs all that is selected.
    deepStrictEqual(plan('Linux', 'skip', packages, partOf('Linux')), plan('Linux', 'skip', packages, ''), packages);
    // The other systems are not divided: the program is told nothing and runs every task of that system.
    for (const system of ['Windows', 'macOS'])
      strictEqual(readInputs({ PACKAGES: packages, HEAVY: 'run', RUNNER_OS: system, FEATURES: '', PART: partOf(system) }).part, 'all');
  }
  // The browser job builds the programs the workflows start and no tests. The test job builds both on every system.
  const building = readInputs({ PACKAGES: 'all', HEAVY: 'run', RUNNER_OS: 'Linux', FEATURES: '', PART: 'browser' });
  deepStrictEqual([building.rust, building.browser], [false, true]);
  for (const name of ['Build the programs', 'Build the tests']) {
    const step = test.find((step) => step.includes(`- name: ${name}\n`));
    ok(!/runner\.os|matrix\./.test(valueOf(step, 'if') ?? ''), name);
  }

  // The browser job prepares what the Linux tests prepare, from the very same steps, apart from the runner of the
  // Rust tests. So a workflow finds the same checkers, engines, models and page in both layouts.
  const named = (step) => step.match(/^ {6}- &([\w-]+)\n/)?.[1];
  const shared = browser.map(named).filter(Boolean);
  deepStrictEqual(shared, [
    'source',
    'runner-image',
    'pnpm',
    'node',
    'pnpm-store',
    'pnpm-packages',
    'python',
    'compiler',
    'settings',
    'found',
    'test-packages',
    'read-packages',
    'install-packages',
    'python-packages',
    'linux-fixtures',
    'engines',
    'desktop-packages',
    'page-fetch',
    'page-verify',
    'page-build',
    'models',
    'times',
  ]);
  const inTests = test.map(named).filter(Boolean);
  // In the order of the test job, and nothing of that job is left out but what only its own tasks need.
  deepStrictEqual(
    inTests.filter((name) => shared.includes(name)),
    shared,
  );
  const left = test.filter((step) => !shared.includes(named(step)) && !/^        if: .*runner\.os (?:!= 'Linux'|== '(?:macOS|Windows)')/m.test(step));
  const before = left.slice(0, left.findIndex((step) => step.includes('- name: Build the programs\n')));
  deepStrictEqual(
    before.filter(Boolean).map((step) => step.match(/^ {6}- (?:&[\w-]+\n {8})?(?:name: (.+)|uses: ([\w/-]+)@.+|run: (.+)|if: (.+))\n/)?.slice(1).find(Boolean)),
    [
      'Swatinem/rust-cache',
      'Read the nextest archive',
      'Test runner',
      'Save the nextest archive',
      'Save the Linux packages',
      "matrix.media && needs.scope.outputs.heavy != 'skip'",
      "matrix.media && needs.scope.outputs.heavy != 'skip'",
      'Keep the engine build log after a failure',
      'Save the media engine',
    ],
  );
  // Those of them that the workflows need are written out for Linux in the browser job, which saves none of them.
  const media = (steps) => steps.find((step) => step.includes('The media engine, unless it was built before'));
  strictEqual(
    valueOf(media(browser), 'key'),
    valueOf(media(test), 'key').replace('${{ matrix.media }}', 'linux-x64').replace('matrix.os }}', "'ubuntu-24.04' }}"),
  );
  strictEqual(valueOf(media(browser), 'path'), valueOf(media(test), 'path'));
  ok(browser.some((step) => step.includes('run: node scripts/ffmpeg.mjs && echo "FF_NEEDS_MEDIA=1" >> "$GITHUB_ENV"\n')));
  strictEqual(valueOf(jobs.browser.split('    steps:\n')[0], 'FEATURES'), '--features ff-worker/heif');

  // The browser itself is kept by the one job that uses it, and only main stores it.
  const stores = (steps, action) => steps.filter((step) => step.includes(`uses: actions/cache/${action}@`));
  deepStrictEqual(
    stores(browser, 'save').map((step) => valueOf(step, 'name')),
    ['Save the browser'],
  );
  const kept = stores(browser, 'save')[0];
  strictEqual(valueOf(kept, 'if'), "github.ref == 'refs/heads/main' && steps.browser.outputs.cache-hit != 'true'");
  strictEqual(valueOf(kept, 'key'), '${{ steps.browser.outputs.cache-primary-key }}');
  const read = stores(browser, 'restore').find((step) => step.includes('id: browser\n'));
  strictEqual(valueOf(read, 'key'), 'playwright-${{ runner.os }}-${{ env.PLAYWRIGHT_VERSION }}');
  strictEqual(valueOf(read, 'path'), valueOf(kept, 'path'));
  ok(browser.indexOf(read) < browser.indexOf(starting(browser, 'build')[0]));
  ok(browser.indexOf(kept) > browser.indexOf(starting(browser, 'tests')[0]));
  for (const step of [...starting(browser, 'build'), ...starting(browser, 'tests')])
    strictEqual(valueOf(step, 'BROWSER_CACHE_HIT'), '${{ steps.browser.outputs.cache-hit }}');
  ok(!/playwright|BROWSER_CACHE_HIT|steps\.browser\./i.test(jobs.test.replace('PLAYWRIGHT_VERSION', '')));
  // Two jobs of one run never give a file the same name.
  const files = [...workflow.matchAll(/uses: actions\/upload-artifact@[^\n]+\n +with:\n +name: (.+)\n/g)].map((m) => m[1]);
  strictEqual(new Set(files).size, files.length);
  ok(files.includes('engine-log-browser-${{ github.run_attempt }}'));
});

test('a push, an update or a merge of a pull request starts nothing in the full workflow', () => {
  const events = workflow.split('\non:\n')[1].split('\npermissions:')[0];
  strictEqual(
    events,
    [
      '  pull_request:',
      '    types: [labeled]',
      '  workflow_dispatch:',
      '    inputs:',
      '      expected_sha:',
      '        description: Frozen main commit supplied by the release controller',
      '        type: string',
      "        default: ''",
      '      reuse:',
      '        description: Keep earlier results that this commit cannot change. Such a run never validates a release',
      '        type: boolean',
      '        default: false',
    ].join('\n'),
  );
  ok(!/^  (?:push|schedule|pull_request_target|workflow_run|merge_group|workflow_call|release|create):/m.test(workflow));
  const jobs = jobsOf(workflow);
  // Every job but the result waits for scope, and scope runs only for a run started by hand or the label ci:run.
  for (const [name, job] of Object.entries(jobs)) {
    if (name === 'scope' || name === 'result') continue;
    match(valueOf(job, 'needs'), /\bscope\b/, name);
    ok(!/always\(\)/.test(job.split('    steps:\n')[0]), name);
  }
  const admits = (github) => Boolean(new Function('github', `return (${valueOf(jobs.scope, 'if')})`)(github));
  const labelled = (name, draft = false) => ({ event_name: 'pull_request', event: { action: 'labeled', label: { name }, pull_request: { draft } } });
  strictEqual(admits({ event_name: 'workflow_dispatch', event: {} }), true);
  strictEqual(admits(labelled('ci:run')), true);
  strictEqual(admits(labelled('ci:run', true)), false);
  for (const name of ['ci:full', 'bug', 'ci:run ', 'CI:RUN', '']) strictEqual(admits(labelled(name)), false, name);
  // The quick checks of a pull request build no Rust program and start no other workflow.
  const quick = readFileSync('.github/workflows/pull-request.yml', 'utf8');
  ok(!/cargo (?:\+\S+ )?(?:build|test|clippy|check)\b|nextest|ci-parallel-runner|package\.mjs|platform-clippy/.test(quick));
  for (const file of readdirSync('.github/workflows')) {
    const source = readFileSync(join('.github/workflows', file), 'utf8');
    ok(!/gh workflow run|workflows\/ci\.yml\/dispatches|createWorkflowDispatch/.test(source), file);
  }
});

test('CI result names the first failure with the rights it already has and without changing the verdict', () => {
  const jobs = jobsOf(workflow);
  const head = jobs.result.split('    steps:\n')[0];
  match(head, /    permissions:\n      contents: read\n      actions: read\n      checks: read\n    needs:/);
  ok(!/: write/.test(jobs.result));
  const steps = stepsOf(jobs.result);
  const gate = steps.findIndex((step) => step.includes('jq -e --arg event'));
  // One checkout fetches the two scripts of this job, and nothing else of the repository.
  const fetch = steps.findIndex((step) => step.includes('.github/ci-result.mjs\n') && step.includes('sparse-checkout'));
  const says = steps.findIndex((step) => step.includes('run: node .github/ci-result.mjs\n'));
  ok(gate >= 0 && gate < fetch && fetch < says);
  match(steps[fetch], /\n          sparse-checkout: \|\n            \.github\/ci-result\.mjs\n            \.github\/ci-reuse\.mjs\n          sparse-checkout-cone-mode: false\n/);
  // Both run after a failed verdict as well, and only where the verdict itself runs.
  const when = "always() && (github.event_name != 'pull_request' || github.event.label.name == 'ci:run')";
  for (const at of [fetch, says]) {
    strictEqual(valueOf(steps[at], 'if'), when);
    strictEqual(valueOf(steps[at], 'continue-on-error'), 'true');
  }
  match(steps[fetch], /uses: actions\/checkout@[0-9a-f]{40} /);
  strictEqual(valueOf(steps[fetch], 'persist-credentials'), 'false');
  strictEqual(valueOf(steps[fetch], 'sparse-checkout-cone-mode'), 'false');
  ok(!/\bref:/.test(steps[fetch]));
  strictEqual(valueOf(steps[says], 'GH_TOKEN'), '${{ github.token }}');
  strictEqual(valueOf(steps[says], 'CHECKS'), '${{ toJSON(needs) }}');
  // The summary may say "passed" only when the step that decides passed, and the step that confirms kept results
  // did not fail. That step is skipped in every run that did not ask to keep results.
  const verdict = valueOf(steps[says], 'GATE');
  strictEqual(verdict, "${{ steps.gate.outcome == 'success' && steps.kept.outcome != 'failure' && 'success' || 'failure' }}");
  const said = (gate, kept) =>
    new Function('steps', `return (${verdict.replace(/^\$\{\{|\}\}$/g, '')})`)({ gate: { outcome: gate }, kept: { outcome: kept } });
  for (const kept of ['success', 'skipped', undefined, '']) strictEqual(said('success', kept), 'success', String(kept));
  strictEqual(said('success', 'failure'), 'failure');
  for (const gate of ['failure', 'cancelled', 'skipped', undefined])
    for (const kept of ['success', 'skipped', 'failure']) strictEqual(said(gate, kept), 'failure', `${gate} ${kept}`);
  strictEqual(valueOf(steps[says], 'EVENT'), '${{ github.event_name }}');
  // The script reads and writes a summary. It has no request that changes anything.
  const script = readFileSync('.github/ci-result.mjs', 'utf8');
  ok(!/--method|DELETE|POST|PATCH|PUT|::error/.test(script));
  ok(!/process\.exit\((?!0\))|process\.exitCode/.test(script));
});

/** The checks that a manual run may keep from an earlier one, as the workflow lists them for ci-reuse.mjs. */
const reuseJobs = () => describe(workflow.match(/^  REUSE_JOBS: >-\n((?: {4}.*\n)+)/m)[1]);
/** A job name as GitHub writes it for one entry of the matrix. */
const named = (template, matrix) =>
  template.replace(/\$\{\{(.*?)\}\}/g, (_, expression) =>
    String(new Function('matrix', 'format', `return (${expression})`)(matrix, (text, value) => text.replace('{0}', value))),
  );

test('the list of checks for kept results holds every check a release requires, under the name its job has', () => {
  const jobs = jobsOf(workflow);
  const listed = reuseJobs();
  const names = listed.map((job) => job.name);
  // A check that the release requires and this list forgets could be skipped without anyone proving it.
  for (const name of requiredJobs('ci')) ok(names.includes(name), name);
  for (const name of ['scope', 'website / verify']) ok(names.includes(name), name);
  // The checks that are quick or decide the rest always run, and only CI result itself is the last one.
  const kind = (name) => listed.find((job) => job.name === name).kind;
  for (const name of ['scope', 'preflight', 'website / verify']) strictEqual(kind(name), 'always', name);
  strictEqual(kind('CI result'), 'self');
  ok('scope' in jobs && 'preflight' in jobs && !/^    name:/m.test(jobs.scope + jobs.preflight));
  match(jobs.website, /^    uses: \.\/\.github\/workflows\/site\.yml$/m);
  match(readFileSync('.github/workflows/site.yml', 'utf8'), /\njobs:\n  verify:\n/);
  strictEqual(valueOf(jobs.result, 'name'), 'CI result');

  // The entries of the test matrix are the complete matrix of a full run, in its order and with every field,
  // so a run that keeps nothing starts exactly the jobs of a full run.
  const matrix = valueOf(jobs.test, 'include').replace(/^\$\{\{|\}\}$/g, '');
  const started = (outputs) =>
    new Function('fromJSON', 'needs', `return (${matrix})`)((text) => JSON.parse(text), { scope: { outputs } });
  const full = started({ route: 'full', os_targets: 'all' });
  const legs = listed.filter((job) => job.matrix);
  deepStrictEqual(
    legs.map((job) => job.leg),
    full,
  );
  strictEqual(full.length, 3);
  // Each entry builds its name through the template of the job, so a changed template cannot leave an old name here.
  const template = valueOf(jobs.test, 'name');
  for (const job of legs) strictEqual(named(template, job.leg), job.name);
  for (const job of legs) strictEqual(job.matrix, 'reuse_test_matrix');
  deepStrictEqual(
    legs.map((job) => job.system),
    ['linux', 'macos', 'windows'],
  );
  for (const [job, os] of legs.map((job) => [job, job.leg.os]))
    match(os, { linux: /^ubuntu-/, macos: /^macos-/, windows: /^windows-/ }[job.system]);

  // Without an answer about kept results the matrix is the one each route had before.
  const os = (outputs) => started(outputs).map((leg) => leg.os);
  deepStrictEqual(os({ route: 'mac', os_targets: 'all' }), ['macos-15']);
  deepStrictEqual(os({ route: 'frontend', os_targets: 'all' }), ['ubuntu-24.04']);
  deepStrictEqual(os({ route: 'full', os_targets: 'linux' }), ['ubuntu-24.04']);
  deepStrictEqual(os({ route: 'full', os_targets: 'all', reuse_test_matrix: '' }), ['ubuntu-24.04', 'macos-15', 'windows-2022']);
  // With an answer, exactly the entries that still run.
  deepStrictEqual(os({ route: 'full', os_targets: 'all', reuse_test_matrix: JSON.stringify([legs[0].leg]) }), ['ubuntu-24.04']);

  // The tests of the page that stand in for kept Mac and Windows tests are jobs of this workflow.
  const pages = [...jobs.frontend.matchAll(/\{ os: ([\w.-]+),/g)].map((m) => named(valueOf(jobs.frontend, 'name'), { os: m[1] }));
  for (const job of listed.filter((job) => job.page)) ok(pages.includes(job.page), job.page);
  deepStrictEqual(
    listed.filter((job) => job.page).map((job) => job.system),
    ['macos', 'windows'],
  );
  // Linux has no such stand-in: its tests run after every change to the page.
  ok(listed.filter((job) => job.system === 'linux').every((job) => job.page === undefined));
});

test('a check is skipped for a kept result only by the answer that the job scope gives for that check', () => {
  const jobs = jobsOf(workflow);
  const listed = reuseJobs();
  const declared = jobs.scope.split('    outputs:\n')[1].split('    steps:\n')[0];
  const reads = (key) => declared.match(new RegExp(`^      ${key}: \\$\\{\\{ steps\\.reuse\\.outputs\\.${key} \\}\\}$`, 'm'));
  const byName = (name) => Object.values(jobs).filter((job) => valueOf(job, 'name') === name);
  const single = listed.filter((job) => job.output);
  deepStrictEqual(single.map((job) => job.output).sort(), ['reuse_browser', 'reuse_lint_linux', 'reuse_lint_windows']);
  strictEqual(new Set(single.map((job) => job.output)).size, single.length);
  for (const { name, output } of single) {
    ok(reads(output), output);
    const found = byName(name);
    strictEqual(found.length, 1, name);
    // The job with this name reads this answer, and no other job does.
    const condition = valueOf(found[0], 'if');
    ok(condition.includes(`needs.scope.outputs.${output} != 'reuse'`), name);
    strictEqual(Object.values(jobs).filter((job) => (valueOf(job, 'if') ?? '').includes(`outputs.${output} `)).length, 1, output);
    match(valueOf(found[0], 'needs'), /\bscope\b/);
  }
  ok(reads('reuse_test_matrix'));
  const condition = valueOf(jobs.test, 'if').replace(/^\$\{\{|\}\}$/g, '');
  ok(condition.includes("needs.scope.outputs.reuse_test_matrix != '[]'"));
  const runs = (outputs) =>
    Boolean(
      new Function('cancelled', 'needs', `return (${condition})`)(() => false, {
        scope: { result: 'success', outputs: { app: 'true', route: 'full', ...outputs } },
        preflight: { result: 'success' },
      }),
    );
  // Only the empty list skips the tests. No answer, or one that names a system, starts them.
  for (const reuse_test_matrix of [undefined, '', '[{"os":"windows-2022"}]', '[ ]', 'reuse'])
    strictEqual(runs({ reuse_test_matrix }), true, String(reuse_test_matrix));
  strictEqual(runs({ reuse_test_matrix: '[]' }), false);
  strictEqual(runs({ reuse_test_matrix: '[]', app: 'false' }), false);
  const browser = valueOf(jobs.browser, 'if').replace(/^\$\{\{|\}\}$/g, '');
  const browses = (outputs) =>
    Boolean(
      new Function('cancelled', 'needs', `return (${browser})`)(() => false, {
        scope: { result: 'success', outputs: { app: 'true', route: 'full', heavy: 'run', ...outputs } },
        preflight: { result: 'success' },
      }),
    );
  for (const reuse_browser of [undefined, '', 'run', 'true'])
    strictEqual(browses({ reuse_browser }), true, String(reuse_browser));
  strictEqual(browses({ reuse_browser: 'reuse' }), false);
  for (const more of [{ heavy: 'skip' }, { route: 'mac' }, { route: 'frontend-tests' }]) strictEqual(browses(more), false);
  for (const key of ['reuse', 'reuse_plan', 'reuse_page']) ok(reads(key), key);
  // The script writes exactly the answers that the job hands on, and no step but the one of the script writes them.
  const all = listed.filter((job) => job.output || job.matrix);
  const head = 'a'.repeat(40);
  const written = reuseOutputs(reusePlan({ head, required: listed, stop: 'off' }), listed).map((line) => line.split('=')[0]);
  const handed = [...declared.matchAll(/^      (\w+): \$\{\{ steps\.reuse\.outputs\.(\w+) \}\}$/gm)];
  for (const [, key, from] of handed) strictEqual(key, from);
  deepStrictEqual(written.toSorted(), handed.map((m) => m[1]).toSorted());
  strictEqual(all.length, 6);
  strictEqual(workflow.split('steps.reuse.outputs.').length - 1, handed.length);
  // A plan that keeps nothing starts every job: each single answer says "run" and the matrix is the full one.
  const lines = Object.fromEntries(
    reuseOutputs(reusePlan({ head, required: listed, stop: 'off' }), listed).map((line) => [
      line.split('=')[0],
      line.slice(line.indexOf('=') + 1),
    ]),
  );
  strictEqual(lines.reuse, 'false');
  strictEqual(lines.reuse_page, 'false');
  for (const { output } of single) strictEqual(lines[output], 'run');
  deepStrictEqual(
    JSON.parse(lines.reuse_test_matrix),
    listed.filter((job) => job.matrix).map((job) => job.leg),
  );
});

test('only a manual run that asks for it keeps earlier results, and its title says so', () => {
  const jobs = jobsOf(workflow);
  const input = workflow.split('\non:\n')[1].split('\npermissions:')[0].split('      reuse:\n')[1];
  // Off unless a person turns it on. The release controller starts CI without it.
  match(input, /^        type: boolean\n        default: false$/m);
  const controller = readFileSync('.github/prepare-release.mjs', 'utf8');
  deepStrictEqual(
    [...controller.matchAll(/\bstart\('ci', (.*?)\)/g)].map((m) => m[1]),
    ['{ expected_sha: sha }'],
  );
  const steps = stepsOf(jobs.scope);
  const plans = steps.filter((step) => step.includes('ci-reuse.mjs'));
  strictEqual(plans.length, 1);
  const [step] = plans;
  match(step, /^        id: reuse\n/m);
  match(step, /^        run: node \.github\/ci-reuse\.mjs plan\n/m);
  const condition = valueOf(step, 'if');
  strictEqual(condition, "github.event_name == 'workflow_dispatch' && inputs.reuse");
  const plansFor = (github, inputs) => Boolean(new Function('github', 'inputs', `return (${condition})`)(github, inputs));
  strictEqual(plansFor({ event_name: 'workflow_dispatch' }, { reuse: true }), true);
  for (const reuse of [false, undefined, '']) strictEqual(plansFor({ event_name: 'workflow_dispatch' }, { reuse }), false);
  // A labelled pull request has no inputs, and no value of one could turn the step on for it.
  strictEqual(plansFor({ event_name: 'pull_request' }, {}), false);
  strictEqual(plansFor({ event_name: 'pull_request' }, { reuse: true }), false);
  // The step runs after the selection it builds on, reads with the token of the job, and gets no other secret.
  ok(steps.indexOf(step) > steps.findIndex((item) => /^        id: paths$/m.test(item)));
  ok(!/continue-on-error|secrets\./.test(step));
  deepStrictEqual(
    [...step.matchAll(/^          (\w+): (.*)$/gm)].map((m) => m.slice(1)),
    [
      ['GH_TOKEN', '${{ github.token }}'],
      ['REUSE', '${{ inputs.reuse }}'],
      ['EXPECTED_SHA', '${{ inputs.expected_sha }}'],
    ],
  );
  // The job keeps the rights it had: it reads, and it writes nothing.
  deepStrictEqual(
    [...jobs.scope.split('    outputs:\n')[0].matchAll(/^      ([\w-]+): (\w+)$/gm)].map((m) => m.slice(1)),
    [
      ['contents', 'read'],
      ['actions', 'read'],
      ['pull-requests', 'read'],
    ],
  );

  // The title of a full run is the one the release looks for. Only the input adds the words that the release refuses.
  const name = workflow.match(/^run-name: >-\n  \$\{\{(.*)\}\}\n/m)[1];
  const titled = (github, inputs) =>
    new Function('github', 'inputs', 'format', `return (${name})`)(github, inputs, (text, ...values) =>
      text.replace(/\{(\d)\}/g, (_, i) => values[Number(i)]),
    );
  const sha = 'b'.repeat(40);
  const manual = { event_name: 'workflow_dispatch', sha };
  for (const inputs of [{}, { reuse: false }, { reuse: '' }, { expected_sha: sha }])
    strictEqual(titled(manual, inputs), fullTitle(sha));
  strictEqual(titled(manual, { reuse: true }), fullTitle(sha) + reusedSuffix);
  strictEqual(reusedSuffix, ' with reused results');
  strictEqual(workflow.split("' with reused results'").length, 2);
  const pull = { event_name: 'pull_request', sha, event: { pull_request: { number: 7, base: { sha: 'c'.repeat(40) } } } };
  for (const inputs of [{}, { reuse: true }]) strictEqual(titled(pull, inputs), `PR #7 against ${'c'.repeat(40)}`);
  // The release and the publication refuse that ending by the same words.
  ok(readFileSync('.github/prepare-release.mjs', 'utf8').includes("endsWith(' with reused results')"));
  ok(readFileSync('scripts/publish.sh', 'utf8').includes('endswith(" with reused results")'));
});

test('a kept result turns CI result green only after the step that proves it, and nothing forgives that step', () => {
  const jobs = jobsOf(workflow);
  const steps = stepsOf(jobs.result);
  const at = (text) => steps.findIndex((step) => step.includes(text));
  const kept = at('        id: kept\n');
  const [gate, fetch, says] = [
    at('jq -e --arg event'),
    at('            .github/ci-reuse.mjs\n'),
    at('run: node .github/ci-result.mjs\n'),
  ];
  ok(gate >= 0 && gate < fetch && fetch < kept && kept < says);
  match(steps[kept], /^        run: node \.github\/ci-reuse\.mjs verify\n/m);
  // A failure of this step fails the job, like a failure of the step "gate". The two steps beside it only report.
  ok(!/continue-on-error/.test(steps[kept]));
  ok(!/continue-on-error/.test(jobs.result.split('    steps:\n')[0]));
  const condition = valueOf(steps[kept], 'if');
  strictEqual(condition, "always() && github.event_name == 'workflow_dispatch' && inputs.reuse");
  const proves = (github, inputs) =>
    Boolean(new Function('always', 'github', 'inputs', `return (${condition})`)(() => true, github, inputs));
  // In every manual run that asked for it, also after the step "gate" or the checkout failed. Never elsewhere.
  strictEqual(proves({ event_name: 'workflow_dispatch' }, { reuse: true }), true);
  for (const reuse of [false, undefined, '']) strictEqual(proves({ event_name: 'workflow_dispatch' }, { reuse }), false);
  strictEqual(proves({ event_name: 'pull_request' }, { reuse: true }), false);
  deepStrictEqual(
    [...steps[kept].matchAll(/^          (\w+): (.*)$/gm)].map((m) => m.slice(1)),
    [
      ['GH_TOKEN', '${{ github.token }}'],
      ['REUSE_PLAN', '${{ needs.scope.outputs.reuse_plan }}'],
    ],
  );
  // Both uses of the script are a step of their own, so a wrong argument can never read as a passed check.
  strictEqual(workflow.split('ci-reuse.mjs plan').length, 2);
  strictEqual(workflow.split('ci-reuse.mjs verify').length, 2);
  deepStrictEqual(
    [...jobs.result.split('    steps:\n')[0].matchAll(/^      ([\w-]+): (\w+)$/gm)].map((m) => m.slice(1)),
    [
      ['contents', 'read'],
      ['actions', 'read'],
      ['checks', 'read'],
    ],
  );

  // The step "gate" accepts a skipped check only in a manual run, only when the job scope said that results are
  // kept, and only for the check that scope named. Everything else is as strict as in a full run.
  const outputs = { app: 'true', site: 'true', route: 'full', packages: 'all', heavy: 'run' };
  const needs = (more, results = {}) => {
    const all = { scope: { result: 'success', outputs: { ...outputs, ...more } }, frontend: { result: 'skipped' } };
    for (const job of ['website', 'preflight', 'lint-linux', 'lint-windows', 'test', 'browser']) all[job] = { result: 'success' };
    for (const [job, result] of Object.entries(results)) all[job] = { result };
    return all;
  };
  const answers = {
    'lint-linux': ['reuse_lint_linux', 'reuse'],
    'lint-windows': ['reuse_lint_windows', 'reuse'],
    test: ['reuse_test_matrix', '[]'],
    browser: ['reuse_browser', 'reuse'],
  };
  for (const [job, [key, value]] of Object.entries(answers)) {
    const skipped = { [job]: 'skipped' };
    ok(passed(needs({ reuse: 'true', [key]: value }, skipped), 'workflow_dispatch'), job);
    // The same answer never forgives a check that ran and failed, or one that was stopped.
    for (const result of ['failure', 'cancelled', 'timed_out', 'neutral', '', null])
      ok(!passed(needs({ reuse: 'true', [key]: value }, { [job]: result }), 'workflow_dispatch'), `${job} ${result}`);
    // Without the word of scope that results are kept, or with another answer, a skipped check fails the run.
    for (const reuse of ['false', '', undefined, 'TRUE', true])
      ok(!passed(needs({ reuse, [key]: value }, skipped), 'workflow_dispatch'), `${job} reuse ${reuse}`);
    for (const other of ['run', '', undefined, 'true', '[ ]'])
      ok(!passed(needs({ reuse: 'true', [key]: other }, skipped), 'workflow_dispatch'), `${job} ${other}`);
    // The answer for one check never covers another one.
    for (const else_ of Object.keys(answers).filter((name) => name !== job))
      ok(!passed(needs({ reuse: 'true', [key]: value }, { [else_]: 'skipped' }), 'workflow_dispatch'), `${job} for ${else_}`);
    // A pull request never keeps a result, whatever the outputs say.
    ok(!passed(needs({ reuse: 'true', [key]: value }, skipped)), `${job} in a pull request`);
  }
  // Scope, preflight and the website always run. No answer skips them.
  const every = {
    reuse: 'true',
    reuse_lint_linux: 'reuse',
    reuse_lint_windows: 'reuse',
    reuse_test_matrix: '[]',
    reuse_browser: 'reuse',
  };
  const none = { 'lint-linux': 'skipped', 'lint-windows': 'skipped', test: 'skipped', browser: 'skipped' };
  ok(passed(needs(every, none), 'workflow_dispatch'));
  for (const job of ['preflight', 'website']) ok(!passed(needs(every, { ...none, [job]: 'skipped' }), 'workflow_dispatch'), job);
  ok(!passed({ ...needs(every, none), scope: { result: 'skipped', outputs: { ...outputs, ...every } } }, 'workflow_dispatch'));
  // A check that ran although scope said it is kept still passes: a fresh result is never worse than a kept one.
  ok(passed(needs(every, { ...none, test: 'success' }), 'workflow_dispatch'));
  // When scope asks for the tests of the page on the other systems, they must have run and passed.
  const page = { ...every, reuse_page: 'true' };
  ok(passed(needs(page, { ...none, frontend: 'success' }), 'workflow_dispatch'));
  for (const result of ['skipped', 'failure', 'cancelled'])
    ok(!passed(needs(page, { ...none, frontend: result }), 'workflow_dispatch'), result);
  // And without that answer they must not have run, as in every full run.
  ok(!passed(needs(every, { ...none, frontend: 'success' }), 'workflow_dispatch'));
  // The narrower routes of a pull request stay closed to a manual run that keeps results.
  for (const route of ['frontend', 'mac', 'frontend-tests'])
    ok(!passed(needs({ ...every, route }, none), 'workflow_dispatch'), route);
});
