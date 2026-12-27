import { deepStrictEqual, match, ok, strictEqual } from 'node:assert';
import { execFileSync, spawnSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { delimiter, join } from 'node:path';
import { test } from 'node:test';
import { readWorkspace } from './ci-packages.mjs';

const workflow = readFileSync('.github/workflows/ci.yml', 'utf8');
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
const onMain = { ...owner, event_name: 'workflow_dispatch', ref: 'refs/heads/main' };
const elsewhere = [
  { ...owner, event_name: 'pull_request', ref: 'refs/pull/7/merge', event: { pull_request: { number: 7 } } },
  { ...owner, event_name: 'pull_request', ref: 'refs/pull/7/merge', actor: 'someone', event: { pull_request: { number: 7 } } },
  { ...owner, event_name: 'workflow_dispatch', ref: 'refs/heads/work/other' },
];

test('every lint and test job that builds Rust restores its libraries and saves them only on main', () => {
  const jobs = jobsOf(workflow);
  const building = Object.keys(jobs).filter((name) => /cargo (?:build|clippy|test) /.test(jobs[name]));
  deepStrictEqual(building, ['lint', 'test']);
  for (const name of building) {
    const steps = stepsOf(jobs[name]);
    // One step restores at once and saves at the end of the job.
    const [own, ...more] = steps.filter((step) => /uses: Swatinem\/rust-cache@[0-9a-f]{40} /.test(step));
    ok(steps.indexOf(own) < steps.findIndex((step) => /cargo (?:build|clippy|test) /.test(step)), name);
    // A condition would leave a system without either.
    strictEqual(valueOf(own, 'if'), undefined, name);
    match(
      valueOf(own, 'shared-key'),
      /^ci-\$\{\{ github\.job \}\}-\$\{\{ matrix\.os \}\}-\$\{\{ matrix\.os == 'ubuntu-24\.04' && 'heif' \|\| 'base' \}\}-\$\{\{ needs\.scope\.outputs\.profile \}\}$/,
    );
    // Only the lints of the Mac, which run in its test job, have another one.
    strictEqual(more.length, name === 'test' ? 1 : 0);
    for (const step of [own, ...more]) {
      ok(!step.includes('lookup-only'));
      const save = valueOf(step, 'save-if');
      ok(allows(save, onMain), name);
      for (const github of elsewhere) ok(!allows(save, github), `${name} ${github.ref}`);
    }
  }
});

test('one Mac runs the tests and then the complete lints, also when a test failed', () => {
  const { lint, test: tests, ...others } = jobsOf(workflow);
  deepStrictEqual(
    [...lint.matchAll(/^ +- \{ os: ([\w.-]+),/gm)].map((m) => m[1]),
    ['ubuntu-24.04', 'windows-2022'],
  );
  match(lint, /^    runs-on: \$\{\{ matrix\.os \}\}\n/m);
  for (const job of ['scope', 'preflight', 'result', 'caches']) ok(!/runs-on: macos/.test(others[job]), job);
  const steps = stepsOf(tests);
  const command = (step) =>
    step.match(/^        run: (node .*cargo clippy .+)$/m)?.[1].replace(/ \$\{\{ matrix\.features \}\}/, '');
  const at = steps.findIndex(command);
  const clippy = steps[at];
  strictEqual(command(clippy), command(stepsOf(lint).find(command)));
  match(command(clippy), / -- cargo clippy --locked --workspace --all-targets -- -D warnings$/);
  ok(!/continue-on-error/.test(clippy));
  // After everything that only a Mac tests.
  ok(steps.findLastIndex((step) => /if: runner\.os == 'macOS'\n/.test(step)) < at);
  ok(steps.findIndex((step) => /nextest run/.test(step)) < at);

  const runs = (step, { os = 'macOS', route = 'full', programs = 'success', cancelled = false } = {}) =>
    new Function('runner', 'needs', 'steps', 'cancelled', `return ${valueOf(step, 'if')}`)(
      { os },
      { scope: { outputs: { route } } },
      { programs: { outcome: programs } },
      () => cancelled,
    );
  // Without a status function GitHub adds success(), and a failed test would skip the lints.
  match(valueOf(clippy, 'if'), /!cancelled\(\)/);
  strictEqual(runs(clippy), true);
  for (const more of [{ os: 'Linux' }, { os: 'Windows' }, { route: 'mac' }, { cancelled: true }, { programs: 'skipped' }])
    strictEqual(runs(clippy, more), false, JSON.stringify(more));
  match(tests, /id: programs\n        run: node .* cargo build /);

  // Its libraries have an entry of their own. The entry of the tests is not stored again while the locked
  // libraries stay the same, so it would never receive them.
  const cache = steps.find((step) => /shared-key: ci-lint-macos-15-base-\$\{\{ needs\.scope\.outputs\.profile \}\}\n/.test(step));
  ok(steps.indexOf(cache) < at);
  strictEqual(runs(cache), true);
  for (const more of [{ os: 'Linux' }, { os: 'Windows' }, { route: 'mac' }]) strictEqual(runs(cache, more), false);
  const folder = valueOf(clippy, 'CARGO_TARGET_DIR');
  const stored = (step) =>
    step
      .match(/cache-directories: \|\n((?: +!?target\/.*\n)+)/)[1]
      .trim()
      .split(/\s+/);
  const own = stored(steps.find((step) => step.includes('- &rust-cache')));
  deepStrictEqual(
    stored(cache),
    own.map((path) => path.replace('target/debug/', `${folder}/debug/`)),
  );
  match(
    tests,
    /rustup toolchain install 1\.100\.1 --profile minimal \$\{\{ runner\.os == 'macOS' && '--component clippy' \|\| '' \}\}/,
  );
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
  const read = [...stepsOf(jobs.lint), ...stepsOf(jobs.test)].filter((step) => step.includes('actions/cache/restore@'));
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
      const key = keys.find((k) => k.startsWith(start + name + (name ? '-${{' : '${{')));
      ok(key, start + name);
      for (const call of hashes(key)) ok(known.has(call), call);
    }
  // The systems that run the tests read their own media engine there.
  ok(keys.some((k) => k.startsWith('media-${{ matrix.media }}-')));
  // They are read beside the tests, which must not see their files and which take longest. Clippy is over by then,
  // and a warning in it changes nothing. A Windows entry has another version, so only a Windows machine finds it.
  const steps = stepsOf(jobs.lint);
  const clippy = steps.findIndex((step) => step.includes('cargo clippy'));
  const kept = steps.filter((step) => step.includes('actions/cache/restore@'));
  strictEqual(kept.length, 8);
  for (const step of kept) {
    ok(steps.indexOf(step) > clippy);
    const system = /ocr-windows/.test(step) ? 'Windows' : 'Linux';
    strictEqual(valueOf(step, 'if'), `runner.os == '${system}' && github.ref == 'refs/heads/main' && !cancelled()`);
  }
});

test('the caches are cleaned in a last job on main that cannot fail a run', () => {
  const { caches, ...others } = jobsOf(workflow);
  strictEqual(valueOf(caches, 'needs'), '[scope, lint, test]');
  strictEqual(valueOf(caches, 'continue-on-error'), 'true');
  match(caches, /^    permissions:\n      contents: read\n      actions: write\n/m);
  ok(allows(valueOf(caches, 'if'), onMain));
  for (const github of elsewhere) ok(!allows(valueOf(caches, 'if'), github));
  match(caches, /run: node \.github\/ci-caches\.mjs\n/);
  // The key to the entries goes to that program alone, and nothing stored is unpacked beside it.
  strictEqual(caches.match(/github\.token/g).length, 1);
  // A release waits for the end of the whole run. So this job does nothing else and is given up soon, in a way that
  // counts as passed: a failed step is forgiven, while a job that runs out of time would be cancelled.
  const steps = stepsOf(caches).filter(Boolean);
  strictEqual(steps.length, 2);
  for (const step of steps) {
    strictEqual(valueOf(step, 'continue-on-error'), 'true');
    strictEqual(valueOf(step, 'timeout-minutes'), '1');
  }
  strictEqual(valueOf(caches, 'timeout-minutes'), '3');
  for (const [name, job] of Object.entries(others)) {
    ok(!/^    needs: .*\bcaches\b/m.test(job), name);
    ok(!/actions: write/.test(job), name);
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
  match(workflow, /"\$NEXTEST_BIN" nextest run .*\n[^\n]*--no-fail-fast/);
  match(workflow, /cargo test .* --doc --no-fail-fast/);
  ok(!workflow.includes('schedule:'));
  ok(!/^  push:/m.test(workflow));
});

test('each PR route requires all its jobs and production can never use a narrow route', () => {
  const gate = workflow.slice(workflow.indexOf('jq -e --arg event')).split('\n      - name:')[0];
  const passed = (needs, event = 'pull_request') => {
    const command = spawnSync('bash', ['-euc', gate], {
      env: { ...process.env, CHECKS: JSON.stringify(needs), EVENT: event },
      encoding: 'utf8',
    });
    strictEqual(command.stderr, '');
    return command.status === 0;
  };
  for (const [route, app, site, required] of [
    ['full', false, true, ['website']],
    ['full', true, true, ['website', 'preflight', 'lint', 'test']],
    ['full', true, false, ['preflight', 'lint', 'test']],
    ['frontend', true, false, ['preflight', 'frontend', 'test']],
    ['frontend-tests', true, false, ['preflight', 'frontend']],
    ['mac', true, false, ['preflight', 'test']],
  ]) {
    const outputs = { app: String(app), site: String(site), route, packages: route === 'full' && app ? 'all' : 'none' };
    const needs = { scope: { result: 'success', outputs } };
    for (const job of ['website', 'preflight', 'lint', 'test', 'frontend'])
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

test('the thread count stays numeric even with coloured command output', () => {
  const assignment = workflow.match(/^ +threads=.+$/m)[0];
  const count = execFileSync('bash', ['-ec', assignment + '\nprintf %s "$threads"'], {
    env: { ...process.env, FORCE_COLOR: '1' },
    encoding: 'utf8',
    stdio: 'pipe',
  });
  match(count, /^[1-4]$/);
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
    match(result, /nasm qpdf poppler tesseract/);
    strictEqual(result.includes(' openssl '), install);
  }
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
