import { deepStrictEqual, ok, strictEqual, throws } from 'node:assert/strict';
import { execFileSync, spawnSync } from 'node:child_process';
import { chmodSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { delimiter, join } from 'node:path';
import { test } from 'node:test';
import {
  candidates,
  changes,
  describe,
  evidence,
  outputs,
  pinned,
  plan,
  planning,
  proving,
  reached,
  report,
  reusedSuffix,
  selection,
  title,
  trusted,
  trustedRun,
  verify,
} from './ci-reuse.mjs';

// Every run, job, commit and name below is made up. The names differ from the real ones on purpose: the script
// must take them from the list it is given.
const repo = 'golam-sorwar/QuireHut';
const owner = 'golam-sorwar';
const bot = 'github-actions[bot]';
const now = Date.parse('2030-03-10T12:00:00Z');
const [h1, h2, h3, other] = ['1', '2', '3', 'f'].map((digit) => digit.repeat(40));

const lintLinux = 'lint (linux)';
const lintWindows = 'lint (windows)';
const testLinux = 'test (linux)';
const testMac = 'test (mac)';
const testWindows = 'test (windows)';
const browser = 'workflows (linux)';
const heavy = [lintLinux, lintWindows, testLinux, testMac, testWindows, browser];
const required = [
  { name: 'verdict', kind: 'self' },
  { name: 'first look', kind: 'always' },
  { name: lintLinux, kind: 'lint', system: 'linux', output: 'lint_linux' },
  { name: lintWindows, kind: 'lint', system: 'windows', output: 'lint_windows' },
  { name: testLinux, kind: 'test', system: 'linux', matrix: 'test_matrix', leg: { os: 'linux' } },
  { name: testMac, kind: 'test', system: 'macos', matrix: 'test_matrix', leg: { os: 'mac' }, page: 'page (mac)' },
  { name: testWindows, kind: 'test', system: 'windows', matrix: 'test_matrix', leg: { os: 'windows' }, page: 'page (windows)' },
  { name: browser, kind: 'browser', system: 'linux', output: 'browser' },
];

function run(id, sha, more = {}) {
  return {
    id,
    run_attempt: 1,
    head_sha: sha,
    head_branch: 'main',
    event: 'workflow_dispatch',
    path: '.github/workflows/ci.yml',
    status: 'completed',
    repository: { full_name: repo },
    head_repository: { full_name: repo },
    actor: { login: owner },
    triggering_actor: { login: owner },
    display_title: title(sha),
    ...more,
  };
}

const step = (name, conclusion = 'success') => ({ name, status: 'completed', conclusion });
let nextJob = 5000;
/** A job as GitHub lists it. `how` is its conclusion, `none` for a cancelled job that never got a machine. */
function job(of, name, how = 'success', more = {}) {
  const base = { id: nextJob++, run_id: of.id, head_sha: of.head_sha, name, status: 'completed', run_attempt: of.run_attempt };
  if (how === 'skipped') return { ...base, conclusion: 'skipped', runner_id: null, runner_name: null, steps: [], ...more };
  if (how === 'none') return { ...base, conclusion: 'cancelled', runner_id: 0, runner_name: '', steps: [], ...more };
  return {
    ...base,
    conclusion: how,
    runner_id: 77,
    runner_name: 'machine 77',
    started_at: '2030-03-10T09:00:00Z',
    completed_at: '2030-03-10T09:20:00Z',
    steps: [step('Set up job'), step('Build'), step('Tests', how), step('Complete job')],
    ...more,
  };
}

/** The job list of a run in which every heavy check passed, except the ones named in `results`. */
function jobsOf(of, results = {}) {
  const list = [
    job(of, 'first look'),
    job(of, 'verdict', Object.values(results).some((how) => how !== 'success') ? 'failure' : 'success'),
  ];
  for (const name of heavy) if (results[name] !== 'absent') list.push(job(of, name, results[name] ?? 'success'));
  return list;
}

const scopeOf = (route, more = {}) => ({
  app: 'true',
  site: 'false',
  packages: 'none',
  route,
  os_targets: 'linux',
  heavy: 'run',
  ...more,
});
const pageTests = { files: ['apps/desktop/tests/home.test.ts'], unsafe: false, selection: scopeOf('frontend-tests') };
const pageWorkflows = { files: ['tests/ui/flows/notes-share.mjs'], unsafe: false, selection: scopeOf('frontend') };
const macChecks = {
  files: ['tests/fixtures/check_mac_install.sh'],
  unsafe: false,
  selection: scopeOf('mac', { os_targets: 'all' }),
};
const documents = {
  files: ['docs/help.md'],
  unsafe: false,
  selection: scopeOf('full', { app: 'false', site: 'true', os_targets: 'all' }),
};
const everySystem = {
  files: ['crates/broker/src/notebook/versions.rs'],
  unsafe: false,
  selection: scopeOf('full', { site: 'true', packages: 'all', os_targets: 'all' }),
};

/** Plans for `head` from made-up runs. `since` gives the change from each earlier commit to the head. */
function decide(head, world, since, ancestors) {
  const runs = world.map(([of]) => of);
  const jobs = new Map(world.map(([of, list]) => [of.id, list]));
  const found = evidence(runs, jobs, ancestors, { names: heavy, now });
  return plan({ head, required, evidence: found, select: (sha) => since[sha] });
}
const actions = (decided) => Object.fromEntries(decided.jobs.map((entry) => [entry.name, entry.action]));
const entry = (decided, name) => decided.jobs.find((item) => item.name === name);
const all = (action) => Object.fromEntries(heavy.map((name) => [name, action]));

test('a manual run on main by the owner or the release controller is trusted, and its finished job is proof', () => {
  const mine = run(1, h1);
  ok(trusted(mine, job(mine, testLinux)));
  const controller = run(2, h1, { actor: { login: bot }, triggering_actor: { login: bot } });
  ok(trusted(controller, job(controller, testLinux)));
  // The recovery repeats a job of the owner's run, and the owner may repeat a run of the controller.
  ok(trustedRun(run(3, h1, { run_attempt: 2, triggering_actor: { login: bot } })));
  ok(trustedRun(run(4, h1, { run_attempt: 2, actor: { login: bot } })));
  ok(trustedRun(run(5, h1, { display_title: title(h1) + reusedSuffix })));
});

test('a run from a pull request, another person, a fork, another workflow, another branch or another title is not trusted', () => {
  for (const change of [
    { event: 'pull_request' },
    { event: 'push' },
    { actor: { login: 'someone-else' }, triggering_actor: { login: 'someone-else' } },
    { triggering_actor: { login: 'someone-else' } },
    // On a first attempt the one who started the run is the one who triggered it.
    { triggering_actor: { login: bot } },
    { head_repository: { full_name: 'someone-else/QuireHut' } },
    { repository: { full_name: 'someone-else/QuireHut' } },
    { path: '.github/workflows/release.yml' },
    { path: '.github/workflows/other.yml' },
    { head_branch: 'work/fix' },
    { display_title: 'ci' },
    { display_title: title(h2) },
    { display_title: 'PR #7 against ' + h1 },
    { head_sha: 'abc' },
    { id: 0 },
    { run_attempt: 0 },
  ]) {
    const changed = run(1, h1, change);
    ok(!trustedRun(changed), JSON.stringify(change));
    ok(!trusted(changed, job(run(1, h1), testLinux)), JSON.stringify(change));
  }
  ok(!trustedRun(null));
});

test('a skipped job, a job without a machine, a failed step and a job of another run or commit are no proof', () => {
  const mine = run(1, h1);
  for (const [why, made] of [
    ['skipped', job(mine, testLinux, 'skipped')],
    ['no machine', job(mine, testLinux, 'none')],
    ['failed', job(mine, testLinux, 'failure')],
    ['cancelled', job(mine, testLinux, 'cancelled')],
    ['timed out', job(mine, testLinux, 'timed_out')],
    ['still running', job(mine, testLinux, 'success', { status: 'in_progress', conclusion: null })],
    [
      'a failed step under a green job',
      job(mine, testLinux, 'success', { steps: [step('Set up job'), step('Tests', 'failure'), step('Complete job')] }),
    ],
    [
      'nothing but set-up',
      job(mine, testLinux, 'success', { steps: [step('Set up job'), step('Tests', 'skipped'), step('Complete job')] }),
    ],
    ['no steps', job(mine, testLinux, 'success', { steps: [] })],
    ['a failed job whose steps all passed', job(mine, testLinux, 'success', { conclusion: 'failure' })],
    ['a neutral job', job(mine, testLinux, 'success', { conclusion: 'neutral' })],
    ['no number of a machine', job(mine, testLinux, 'success', { runner_id: 0 })],
    ['no name of a machine', job(mine, testLinux, 'success', { runner_name: '' })],
    ['green without a machine', job(mine, testLinux, 'success', { runner_id: 0, runner_name: '' })],
    ['no time', job(mine, testLinux, 'success', { completed_at: '2030-03-10T09:00:00Z' })],
    ['another run', job(run(2, h1), testLinux)],
    ['another commit', job(run(1, h2), testLinux)],
  ])
    ok(!trusted(mine, made), why);
});

test('a Windows failure followed by a fix in tests of the page runs Windows again and keeps the rest', () => {
  const first = run(10, h1);
  const decided = decide(h2, [[first, jobsOf(first, { [testWindows]: 'failure' })]], { [h1]: pageTests }, [h2, h1]);
  deepStrictEqual(actions(decided), { ...all('reuse'), [testWindows]: 'run' });
  strictEqual(entry(decided, testWindows).rule, 'failed');
  strictEqual(entry(decided, testWindows).reason, 'it did not pass in the newest earlier run (failure)');
  // The Mac keeps its tests, so the tests of the page run there for this commit.
  strictEqual(entry(decided, testMac).page, true);
  strictEqual(entry(decided, testLinux).page, false);
  deepStrictEqual(
    [entry(decided, testLinux).run, entry(decided, testLinux).sha, entry(decided, testLinux).seconds],
    [10, h1, 1200],
  );
  ok(entry(decided, testLinux).url.startsWith(`https://github.com/${repo}/actions/runs/10/job/`));
});

test('a Windows fix in Rust code that every system compiles runs everything again', () => {
  const first = run(10, h1);
  const decided = decide(h2, [[first, jobsOf(first, { [testWindows]: 'failure' })]], { [h1]: everySystem }, [h2, h1]);
  deepStrictEqual(actions(decided), all('run'));
  strictEqual(decided.reuse, false);
  strictEqual(entry(decided, testLinux).rule, 'all');
  strictEqual(entry(decided, testLinux).reason, `the change can reach every system since ${h1.slice(0, 8)}`);
});

test('a fix confined to a failed browser flow reruns the browser and keeps the passing native jobs', () => {
  const first = run(10, h1);
  const decided = decide(h2, [[first, jobsOf(first, { [browser]: 'failure' })]], { [h1]: pageWorkflows }, [h2, h1]);
  deepStrictEqual(actions(decided), {
    [lintLinux]: 'reuse',
    [lintWindows]: 'reuse',
    [testLinux]: 'reuse',
    [testMac]: 'reuse',
    [testWindows]: 'reuse',
    [browser]: 'run',
  });
  strictEqual(entry(decided, testLinux).rule, 'flows');
  strictEqual(entry(decided, testMac).page, false);
  strictEqual(entry(decided, testWindows).page, false);
  const mixed = { ...pageWorkflows, files: [...pageWorkflows.files, 'apps/desktop/src/App.vue'] };
  const wider = decide(h2, [[first, jobsOf(first)]], { [h1]: mixed }, [h2, h1]);
  strictEqual(entry(wider, testLinux).action, 'run');
  strictEqual(entry(wider, testMac).page, true);
  strictEqual(entry(wider, browser).action, 'run');
});

test('a Mac failure followed by a fix of a Mac check runs only the Mac', () => {
  const first = run(10, h1);
  const decided = decide(h2, [[first, jobsOf(first, { [testMac]: 'none' })]], { [h1]: macChecks }, [h2, h1]);
  deepStrictEqual(actions(decided), { ...all('reuse'), [testMac]: 'run' });
});

test('failures on several systems all run again, whatever the change is', () => {
  const first = run(10, h1);
  const failed = { [testWindows]: 'failure', [testMac]: 'timed_out', [lintLinux]: 'cancelled' };
  const decided = decide(h2, [[first, jobsOf(first, failed)]], { [h1]: documents }, [h2, h1]);
  deepStrictEqual(actions(decided), { ...all('reuse'), [testWindows]: 'run', [testMac]: 'run', [lintLinux]: 'run' });
  strictEqual(entry(decided, testMac).reason, 'it did not pass in the newest earlier run (timed_out)');
  strictEqual(entry(decided, testLinux).rule, 'documents');
});

test('a changed dependency, workflow, toolchain, build script or CI script runs everything and names the rule', () => {
  const first = run(10, h1);
  for (const [file, why] of [
    ['Cargo.lock', 'a Rust dependency, a build setting or a build script changed'],
    ['crates/pdf/Cargo.toml', 'a Rust dependency, a build setting or a build script changed'],
    ['crates/worker/build.rs', 'a Rust dependency, a build setting or a build script changed'],
    ['.github/workflows/ci.yml', 'a workflow or a script of CI changed'],
    ['.github/ci-profile.toml', 'a workflow or a script of CI changed'],
    ['rust-toolchain.toml', 'the compiler or its settings changed'],
    ['.cargo/config.toml', 'the compiler or its settings changed'],
    ['apps/desktop/pnpm-lock.yaml', 'a dependency of the page changed'],
    ['apps/desktop/package.json', 'a dependency of the page changed'],
    ['packaging/engines.json', 'the pinned engines or the packaging changed'],
    ['scripts/test.sh', 'a script that the checks run changed'],
  ]) {
    strictEqual(pinned([file, 'docs/help.md']), why);
    // Even a selection that wrongly calls this a change of documents cannot keep a result.
    const change = { files: ['docs/help.md', file], unsafe: false, selection: documents.selection };
    const decided = decide(h2, [[first, jobsOf(first)]], { [h1]: change }, [h2, h1]);
    deepStrictEqual(actions(decided), all('run'), file);
    strictEqual(entry(decided, testMac).rule, 'pinned');
    strictEqual(entry(decided, testMac).reason, `${why} since ${h1.slice(0, 8)}`);
  }
  strictEqual(pinned(['docs/help.md', 'apps/desktop/src/App.vue', 'crates/pdf/src/lib.rs']), null);
});

test('consecutive fixes keep each check from the commit where a machine last passed it', () => {
  // First commit: Windows and the Mac fail. Second: a run with kept results passes Windows, the Mac fails again.
  const first = run(10, h1);
  const second = run(20, h2, { display_title: title(h2) + reusedSuffix });
  const world = [
    [first, jobsOf(first, { [testWindows]: 'failure', [testMac]: 'failure' })],
    [
      second,
      [
        job(second, 'first look'),
        job(second, lintLinux, 'skipped'),
        job(second, lintWindows, 'skipped'),
        job(second, browser, 'skipped'),
      ].concat(job(second, testWindows), job(second, testMac, 'failure')),
    ],
  ];
  const decided = decide(h3, world, { [h1]: pageTests, [h2]: pageTests }, [h3, h2, h1]);
  deepStrictEqual(actions(decided), { ...all('reuse'), [testMac]: 'run' });
  // Windows ran at the second commit. Linux and the lints were only kept there, so their proof is the first run.
  deepStrictEqual([entry(decided, testWindows).run, entry(decided, testWindows).sha], [20, h2]);
  deepStrictEqual([entry(decided, testLinux).run, entry(decided, testLinux).sha], [10, h1]);
  deepStrictEqual([entry(decided, lintWindows).run, entry(decided, lintWindows).sha], [10, h1]);
  strictEqual(entry(decided, testMac).run, 20);
});

test('each check is judged by the change since its own commit', () => {
  const first = run(10, h1);
  const second = run(20, h2, { display_title: title(h2) + reusedSuffix });
  const world = [
    [first, jobsOf(first, { [testWindows]: 'failure' })],
    [second, [job(second, 'first look'), job(second, testWindows)]],
  ];
  // Since the first commit Rust code of every system changed. Since the second only a document did.
  const decided = decide(h3, world, { [h1]: everySystem, [h2]: documents }, [h3, h2, h1]);
  deepStrictEqual(actions(decided), { ...all('run'), [testWindows]: 'reuse' });
});

test('a check that a run with kept results did not run is never proof from that run', () => {
  const second = run(20, h2, { display_title: title(h2) + reusedSuffix });
  const world = [[second, [job(second, 'first look'), job(second, lintLinux, 'skipped'), job(second, testWindows)]]];
  const found = evidence([second], new Map([[20, world[0][1]]]), [h3, h2], { names: heavy, now });
  strictEqual(found[testWindows].run, 20);
  for (const name of heavy.filter((item) => item !== testWindows)) deepStrictEqual(found[name], { none: 'missing' }, name);
});

test('the newest earlier run decides: a later failure, a stopped job or a job that never started hides an older pass', () => {
  const first = run(10, h1);
  const second = run(20, h2);
  const results = {
    [testWindows]: 'failure',
    [testMac]: 'none',
    [lintLinux]: 'cancelled',
    [testLinux]: 'skipped',
    [browser]: 'absent',
  };
  const world = [
    [first, jobsOf(first)],
    [second, jobsOf(second, results)],
  ];
  const found = evidence([first, second], new Map(world.map(([of, list]) => [of.id, list])), [h3, h2, h1], { names: heavy, now });
  deepStrictEqual(found[testWindows], { none: 'failed', run: 20, how: 'failure' });
  deepStrictEqual(found[testMac], { none: 'failed', run: 20, how: 'cancelled' });
  deepStrictEqual(found[lintLinux], { none: 'failed', run: 20, how: 'cancelled' });
  // A full run that never reached a check did not finish it. That check runs again.
  deepStrictEqual(found[testLinux], { none: 'not-run', run: 20 });
  deepStrictEqual(found[browser], { none: 'not-run', run: 20 });
  strictEqual(found[lintWindows].run, 20);
  const decided = decide(h3, world, { [h1]: documents, [h2]: documents }, [h3, h2, h1]);
  deepStrictEqual(actions(decided), { ...all('run'), [lintWindows]: 'reuse' });
});

test('a job that finished before its run was cancelled still counts, and a job the cancellation stopped does not', () => {
  const first = run(10, h1, { conclusion: 'cancelled' });
  const world = [[first, jobsOf(first, { [testWindows]: 'cancelled', [testMac]: 'none' })]];
  const decided = decide(h2, world, { [h1]: documents }, [h2, h1]);
  deepStrictEqual(actions(decided), { ...all('reuse'), [testWindows]: 'run', [testMac]: 'run' });
});

test('missing, expired, unreadable or doubled earlier results run the check', () => {
  deepStrictEqual(actions(decide(h2, [], {}, [h2, h1])), all('run'));
  strictEqual(entry(decide(h2, [], {}, [h2, h1]), testLinux).reason, 'no earlier result was found');

  const first = run(10, h1);
  const aged = jobsOf(first).map((item) => ({
    ...item,
    started_at: '2030-03-01T09:00:00Z',
    completed_at: '2030-03-01T09:20:00Z',
  }));
  const stale = decide(h2, [[first, aged]], { [h1]: documents }, [h2, h1]);
  deepStrictEqual(actions(stale), all('run'));
  strictEqual(entry(stale, testLinux).reason, 'the earlier result is older than 7 days');

  // The job list of the newer run could not be read. The older run must not stand in for it.
  const second = run(20, h2);
  const found = evidence([first, second], new Map([[10, jobsOf(first)]]), [h3, h2, h1], { names: heavy, now });
  for (const name of heavy) deepStrictEqual(found[name], { none: 'unreadable', run: 20 });

  const twice = [...jobsOf(first), job(first, testLinux)];
  const doubled = decide(h2, [[first, twice]], { [h1]: documents }, [h2, h1]);
  strictEqual(actions(doubled)[testLinux], 'run');
  strictEqual(actions(doubled)[testMac], 'reuse');
});

test('a run of a commit that the current one does not contain is ignored, also when it is newer', () => {
  // A new commit arrived and was tested while this run was waiting. Its result says nothing about this commit.
  const first = run(10, h1);
  const later = run(30, other);
  const world = [
    [first, jobsOf(first, { [testWindows]: 'failure' })],
    [later, jobsOf(later)],
  ];
  const decided = decide(h2, world, { [h1]: documents, [other]: documents }, [h2, h1]);
  deepStrictEqual(actions(decided), { ...all('reuse'), [testWindows]: 'run' });
  for (const item of decided.jobs) strictEqual(item.run, 10);
  deepStrictEqual(
    candidates([later, first, run(11, h1), run(40, h2)], [h2, h1], 40).map((item) => item.id),
    [11, 10],
  );
});

test('an untrusted run is neither proof nor a reason to run', () => {
  const first = run(10, h1);
  const pull = run(20, h2, { event: 'pull_request' });
  const stranger = run(21, h2, { actor: { login: 'someone-else' }, triggering_actor: { login: 'someone-else' } });
  const world = [
    [first, jobsOf(first, { [testWindows]: 'failure' })],
    [pull, jobsOf(pull)],
    [stranger, jobsOf(stranger)],
  ];
  const decided = decide(h3, world, { [h1]: documents, [h2]: documents }, [h3, h2, h1]);
  deepStrictEqual(actions(decided), { ...all('reuse'), [testWindows]: 'run' });
  for (const item of decided.jobs) strictEqual(item.run, 10);
});

test('the same commit keeps what passed without asking the selection, and equal files count the same', () => {
  const first = run(10, h1);
  const world = [[first, jobsOf(first, { [testLinux]: 'failure' })]];
  const runs = world.map(([of]) => of);
  const found = evidence(runs, new Map(world.map(([of, list]) => [of.id, list])), [h1], { names: heavy, now });
  const decided = plan({
    head: h1,
    required,
    evidence: found,
    select: () => {
      throw new Error('the selection is not needed for the same commit');
    },
  });
  deepStrictEqual(actions(decided), { ...all('reuse'), [testLinux]: 'run' });
  strictEqual(entry(decided, testMac).rule, 'same-commit');
  strictEqual(entry(decided, testMac).page, false);
  const same = decide(h2, world, { [h1]: { same: true } }, [h2, h1]);
  strictEqual(entry(same, testMac).rule, 'same-files');
});

test('an unknown or unclear change runs everything', () => {
  const first = run(10, h1);
  const world = [[first, jobsOf(first)]];
  const broken = () => {
    throw new Error('git failed');
  };
  for (const [why, since, rule] of [
    ['the diff failed', broken, 'unknown'],
    ['no answer', () => undefined, 'unknown'],
    ['no files', () => ({ files: [], unsafe: false, selection: documents.selection }), 'unknown'],
    ['a deletion', () => ({ ...documents, unsafe: true }), 'unsafe'],
    ['an unstated safety', () => ({ files: documents.files, selection: documents.selection }), 'unsafe'],
    ['41 files', () => ({ ...documents, files: Array(41).fill('docs/help.md') }), 'many'],
    ['no selection', () => ({ files: ['docs/help.md'], unsafe: false, selection: null }), 'unknown'],
    ['documents with packages', () => ({ ...documents, selection: { ...documents.selection, packages: 'ff-pdf' } }), 'unknown'],
    ['page with packages', () => ({ ...pageTests, selection: scopeOf('frontend-tests', { packages: 'ff-broker' }) }), 'all'],
    ['page on every system', () => ({ ...pageWorkflows, selection: scopeOf('frontend', { os_targets: 'all' }) }), 'all'],
    ['an unknown route', () => ({ ...pageTests, selection: scopeOf('somewhere') }), 'all'],
  ]) {
    const found = evidence([first], new Map(world.map(([of, list]) => [of.id, list])), [h2, h1], { names: heavy, now });
    const decided = plan({ head: h2, required, evidence: found, select: since });
    deepStrictEqual(actions(decided), all('run'), why);
    strictEqual(entry(decided, testMac).rule, rule, why);
  }
});

test('what a change reaches follows the jobs that a pull request with the same files would run', () => {
  const by = Object.fromEntries(required.map((item) => [item.name, item]));
  const rows = (change) => Object.fromEntries(heavy.map((name) => [name, reached(change, by[name]).run ? 'run' : 'reuse']));
  deepStrictEqual(rows(documents), all('reuse'));
  deepStrictEqual(rows(everySystem), all('run'));
  deepStrictEqual(rows(pageTests), all('reuse'));
  deepStrictEqual(rows(pageWorkflows), { ...all('reuse'), [browser]: 'run' });
  deepStrictEqual(rows(macChecks), { ...all('reuse'), [testMac]: 'run' });
  // Rust code that the selection has proven to be the same on every system: Linux tests and both lints run.
  const portable = {
    files: ['crates/core/tests/units.rs'],
    unsafe: false,
    selection: scopeOf('full', { packages: 'ff-core', heavy: 'skip' }),
  };
  deepStrictEqual(rows(portable), { ...all('run'), [testMac]: 'reuse', [testWindows]: 'reuse', [browser]: 'reuse' });
  strictEqual(reached(portable, by[testMac]).page, false);
  deepStrictEqual(rows({ ...portable, selection: { ...portable.selection, heavy: 'run' } }), all('run'));

  // Tests of the page run on each system. Without a job that runs them there, the tests of that system run.
  strictEqual(reached(pageTests, by[testMac]).page, true);
  strictEqual(reached(pageTests, by[testLinux]).page, false);
  strictEqual(reached(pageTests, { ...by[testMac], page: undefined }).run, true);
  strictEqual(reached(pageWorkflows, { ...by[testWindows], page: undefined }).run, true);
  // A check of a kind this file does not know runs for every change but one of documents.
  const unknown = { name: 'something new', kind: 'other', system: 'linux', output: 'new' };
  deepStrictEqual(
    [documents, pageTests, pageWorkflows, macChecks, portable, everySystem].map((change) => reached(change, unknown).run),
    [false, true, true, true, true, true],
  );
});

test('the raw diff is a plain change only for added and edited regular files', () => {
  const id = (digit) => digit.repeat(40);
  const line = (meta, path) => `${meta}\0${path}\0`;
  const edited = line(`:100644 100644 ${id('a')} ${id('b')} M`, 'docs/help.md');
  const added = line(`:000000 100755 ${id('0')} ${id('b')} A`, 'tests/ui/flows/new one.mjs');
  deepStrictEqual(changes(edited + added), { files: ['docs/help.md', 'tests/ui/flows/new one.mjs'], unsafe: false });
  deepStrictEqual(changes(''), { files: [], unsafe: false });
  for (const [why, raw] of [
    ['deleted', line(`:100644 000000 ${id('a')} ${id('0')} D`, 'docs/gone.md')],
    ['a new mode', line(`:100644 100755 ${id('a')} ${id('a')} M`, 'scripts/run.sh')],
    ['a symbolic link', line(`:000000 120000 ${id('0')} ${id('b')} A`, 'docs/link.md')],
    ['a submodule', line(`:000000 160000 ${id('0')} ${id('b')} A`, 'vendor/thing')],
    ['a type change', line(`:100644 120000 ${id('a')} ${id('b')} T`, 'docs/help.md')],
    ['a rename', `:100644 100644 ${id('a')} ${id('a')} R100\0docs/a.md\0docs/b.md\0`],
    ['a broken line', 'what\0docs/help.md\0'],
    ['a line without a path', `:100644 100644 ${id('a')} ${id('b')} M\0`],
  ])
    strictEqual(changes(edited + raw).unsafe, true, why);
});

test('only the exact six lines of the selection are read', () => {
  const text = 'app=true\nsite=false\npackages=none\nroute=frontend\nos_targets=linux\nheavy=run\n';
  deepStrictEqual(selection(text), scopeOf('frontend'));
  strictEqual(selection(text.replace('packages=none', 'packages=ff-pdf quirehut-desktop')).packages, 'ff-pdf quirehut-desktop');
  for (const bad of [
    '',
    text + 'more=1\n',
    text + 'app=false\n',
    text.replace('heavy=run\n', ''),
    text.replace('route=frontend', 'route=elsewhere'),
    text.replace('app=true', 'app=yes'),
    text.replace('os_targets=linux', 'os_targets=windows'),
    text.replace('packages=none', 'packages=none; rm'),
    text.replace('heavy=run', 'heavy'),
  ])
    strictEqual(selection(bad), null, JSON.stringify(bad));
});

test('the real selection gives answers that this file reads', () => {
  const scope = (file) =>
    selection(
      execFileSync(process.execPath, ['.github/ci-scope.mjs'], {
        input: file + '\0',
        encoding: 'utf8',
        env: { ...process.env, CI_DIFF_UNSAFE: 'false', CI_FULL: 'false' },
      }),
    );
  const by = Object.fromEntries(required.map((item) => [item.name, item]));
  const rows = (file) => {
    const change = { files: [file], unsafe: false, selection: scope(file) };
    return Object.fromEntries(heavy.map((name) => [name, reached(change, by[name]).run ? 'run' : 'reuse']));
  };
  deepStrictEqual(rows('docs/help.md'), all('reuse'));
  deepStrictEqual(rows('tests/ui/run.mjs'), { ...all('reuse'), [testLinux]: 'run', [browser]: 'run' });
  deepStrictEqual(rows('tests/ui/flows/notes-share.mjs'), { ...all('reuse'), [browser]: 'run' });
  deepStrictEqual(rows('tests/fixtures/check_mac_install.sh'), { ...all('reuse'), [testMac]: 'run' });
  // Code behind the page that every system compiles, and a file that no longer exists.
  deepStrictEqual(rows('crates/core/src/ops.rs'), all('run'));
  deepStrictEqual(rows('docs/gone.md'), all('run'));
});

test('the outputs name each single job, the entries of a matrix that still run, and the page tests', () => {
  const first = run(10, h1);
  const decided = decide(h2, [[first, jobsOf(first, { [testWindows]: 'failure' })]], { [h1]: pageTests }, [h2, h1]);
  const lines = outputs(decided, required);
  deepStrictEqual(lines.slice(0, 6), [
    'reuse=true',
    'lint_linux=reuse',
    'lint_windows=reuse',
    'browser=reuse',
    'test_matrix=[{"os":"windows"}]',
    'reuse_page=true',
  ]);
  deepStrictEqual(JSON.parse(lines[6].slice('reuse_plan='.length)), decided);
  strictEqual(lines.length, 7);

  const kept = outputs(decide(h2, [[first, jobsOf(first)]], { [h1]: documents }, [h2, h1]), required);
  ok(kept.includes('test_matrix=[]') && kept.includes('reuse_page=false'));
  const fresh = outputs(plan({ head: h2, required, stop: 'off' }), required);
  deepStrictEqual(fresh.slice(0, 6), [
    'reuse=false',
    'lint_linux=run',
    'lint_windows=run',
    'browser=run',
    'test_matrix=[{"os":"linux"},{"os":"mac"},{"os":"windows"}]',
    'reuse_page=false',
  ]);
});

test('a wrong list of checks is refused', () => {
  deepStrictEqual(describe(JSON.stringify(required)), required);
  for (const bad of [
    'null',
    '[]',
    '{}',
    JSON.stringify([...required, required[0]]),
    JSON.stringify([{ name: 'x', kind: 'test', system: 'linux' }]),
    JSON.stringify([{ name: 'x', kind: 'test', system: 'amiga', output: 'x' }]),
    JSON.stringify([{ name: 'x', kind: 'test', system: 'linux', output: 'X=1' }]),
    JSON.stringify([{ name: 'x', kind: 'test', system: 'linux', matrix: 'legs' }]),
    JSON.stringify([{ name: 'x', kind: 'test', system: 'linux', output: 'a', matrix: 'b', leg: {} }]),
    JSON.stringify([{ name: 'two\nlines', kind: 'always' }]),
    JSON.stringify([{ name: 'x', kind: 'always', page: 7 }]),
    JSON.stringify([{ name: 'x' }]),
  ])
    throws(() => describe(bad), JSON.stringify(bad));
  throws(() => describe(undefined));
});

/** A made-up GitHub and checkout for the whole decision of the job "scope". */
function scopeJob({
  env = {},
  world = [],
  since = {},
  ancestors = [h2, h1],
  gate = () => ['verdict', 'first look', ...heavy],
  break: broken = {},
} = {}) {
  const calls = { api: [], git: [], scope: [] };
  const io = {
    now,
    gate,
    api(path) {
      calls.api.push(path);
      if (broken.api?.(path)) throw new Error('HTTP 502');
      if (path.startsWith('actions/workflows/ci.yml/runs?'))
        return { total_count: world.length, workflow_runs: world.map(([of]) => of) };
      const id = Number(/^actions\/runs\/(\d+)\/attempts\/\d+\/jobs\?per_page=100$/.exec(path)?.[1]);
      const found = world.find(([of]) => of.id === id);
      if (!found) throw new Error('HTTP 404');
      return { total_count: found[1].length + (broken.short === id ? 1 : 0), jobs: found[1] };
    },
    git(args) {
      calls.git.push(args.join(' '));
      if (broken.git?.(args)) throw new Error('git failed');
      if (args[0] === 'rev-parse' && args[1] === 'HEAD') return (broken.head ?? ancestors[0]) + '\n';
      if (args[0] === 'rev-list') return ancestors.join('\n') + '\n';
      if (args[0] === 'rev-parse') {
        const sha = args[1].slice(0, 40);
        return (sha === ancestors[0] || since[sha]?.same ? 'tree of the head' : 'tree ' + sha) + '\n';
      }
      if (args[0] === 'diff') return since[args.at(-2)].raw;
      throw new Error('unexpected git call');
    },
    scope(files) {
      calls.scope.push(files);
      return since[Object.keys(since).find((sha) => since[sha].files?.join() === files.join())].answer;
    },
  };
  const all = {
    REUSE: 'true',
    REUSE_JOBS: JSON.stringify(required),
    GITHUB_EVENT_NAME: 'workflow_dispatch',
    GITHUB_REF: 'refs/heads/main',
    GITHUB_REPOSITORY: repo,
    GITHUB_SHA: ancestors[0],
    GITHUB_RUN_ID: '99',
    ...env,
  };
  return { decided: planning(all, io), calls };
}
const blob = (digit) => digit.repeat(40);
const rawOf = (...files) => files.map((file) => `:100644 100644 ${blob('a')} ${blob('b')} M\0${file}\0`).join('');
const answer = (found) =>
  Object.entries(found)
    .map(([key, value]) => `${key}=${value}\n`)
    .join('');
const pageFix = { files: pageTests.files, raw: rawOf(...pageTests.files), answer: answer(pageTests.selection) };

test('reuse is off unless the run asks for it, and then nothing is read', () => {
  const first = run(10, h1);
  for (const value of [undefined, '', 'false', 'True', '1']) {
    const { decided, calls } = scopeJob({ env: { REUSE: value }, world: [[first, jobsOf(first)]], since: { [h1]: pageFix } });
    deepStrictEqual(actions(decided), all('run'));
    strictEqual(decided.reuse, false);
    strictEqual(entry(decided, testLinux).reason, 'reuse was not asked for');
    deepStrictEqual(calls, { api: [], git: [], scope: [] });
  }
});

test('the job scope reads the earlier runs, the diff and the selection, and keeps what the fix cannot reach', () => {
  const first = run(10, h1);
  const mine = run(99, h2);
  const world = [
    [mine, [job(mine, 'first look')]],
    [first, jobsOf(first, { [testWindows]: 'failure' })],
  ];
  const { decided, calls } = scopeJob({ world, since: { [h1]: pageFix } });
  deepStrictEqual(actions(decided), { ...all('reuse'), [testWindows]: 'run' });
  // The list of runs and the jobs of one earlier run. The current run is never its own proof.
  deepStrictEqual(calls.api, [
    'actions/workflows/ci.yml/runs?branch=main&event=workflow_dispatch&per_page=50',
    'actions/runs/10/attempts/1/jobs?per_page=100',
  ]);
  ok(calls.git.includes(`diff --no-renames --raw -z ${h1} ${h2}`));
  // One selection for the one earlier commit, however many checks ask.
  deepStrictEqual(calls.scope, [pageTests.files]);
});

test('a release validation, another branch, another event or another repository never keeps a result', () => {
  const first = run(10, h1);
  for (const [env, reason] of [
    [{ EXPECTED_SHA: h2 }, 'a release is validated in full'],
    [{ GITHUB_REF: 'refs/heads/work/fix' }, 'earlier results are kept only in a manual run on main'],
    [{ GITHUB_EVENT_NAME: 'pull_request' }, 'earlier results are kept only in a manual run on main'],
    [{ GITHUB_REPOSITORY: 'someone-else/QuireHut' }, 'earlier results are kept only in a manual run on main'],
    [{ GITHUB_SHA: 'main' }, 'earlier results are kept only in a manual run on main'],
  ]) {
    const { decided, calls } = scopeJob({ env, world: [[first, jobsOf(first)]], since: { [h1]: pageFix } });
    deepStrictEqual(actions(decided), all('run'), JSON.stringify(env));
    strictEqual(entry(decided, testLinux).reason, reason);
    deepStrictEqual(calls.api, []);
  }
});

test('whatever cannot be read in the job scope runs every check', () => {
  const first = run(10, h1);
  const world = [[first, jobsOf(first)]];
  for (const [why, setup, reason] of [
    ['the list of runs', { break: { api: (path) => path.includes('/workflows/') } }, 'the earlier results could not be read'],
    ['the history', { break: { git: (args) => args[0] === 'rev-list' } }, 'the earlier results could not be read'],
    ['a checkout of another commit', { break: { head: other } }, 'the earlier results could not be read'],
    [
      'the gate',
      {
        gate: () => {
          throw new Error('unreadable');
        },
      },
      'the earlier results could not be read',
    ],
    [
      'a check the release requires and the list lacks',
      { gate: () => ['a new check', ...heavy] },
      'the list of checks differs from the one the release requires',
    ],
    ['the jobs of the run', { break: { api: (path) => path.includes('/attempts/') } }, 'an earlier run could not be read'],
    ['an incomplete job list', { break: { short: 10 } }, 'an earlier run could not be read'],
    [
      'the diff',
      { break: { git: (args) => args[0] === 'diff' } },
      `what the change reaches could not be worked out since ${h1.slice(0, 8)}`,
    ],
    [
      'the trees',
      { break: { git: (args) => args[1]?.endsWith('^{tree}') } },
      `what the change reaches could not be worked out since ${h1.slice(0, 8)}`,
    ],
    [
      'an answer of the selection',
      { since: { [h1]: { ...pageFix, answer: 'route=frontend-tests\n' } } },
      `what the change reaches could not be worked out since ${h1.slice(0, 8)}`,
    ],
    [
      'a deleted file',
      { since: { [h1]: { ...pageFix, raw: `:100644 000000 ${blob('a')} ${blob('0')} D\0docs/gone.md\0` } } },
      `a file was deleted or renamed, or is no longer a plain file since ${h1.slice(0, 8)}`,
    ],
    [
      'a changed workflow',
      { since: { [h1]: { raw: rawOf('.github/workflows/ci.yml') } } },
      `a workflow or a script of CI changed since ${h1.slice(0, 8)}`,
    ],
  ]) {
    const { decided, calls } = scopeJob({ world, since: { [h1]: pageFix }, ...setup });
    deepStrictEqual(actions(decided), all('run'), why);
    strictEqual(entry(decided, testLinux).reason, reason, why);
    // The selection is asked only about a plain, narrow change.
    if (['a deleted file', 'a changed workflow'].includes(why)) deepStrictEqual(calls.scope, []);
  }
  throws(() => scopeJob({ env: { REUSE_JOBS: '[]' } }));
});

test('the job scope reads a bounded number of earlier runs', () => {
  const commits = Array.from({ length: 12 }, (_, index) => index.toString(16).repeat(40));
  // Every run kept everything, so each one sends the search further back.
  const world = commits.slice(1).map((sha, index) => {
    const of = run(100 - index, sha, { display_title: title(sha) + reusedSuffix });
    return [of, [job(of, 'first look')]];
  });
  const { decided, calls } = scopeJob({ world, ancestors: commits });
  deepStrictEqual(actions(decided), all('run'));
  strictEqual(calls.api.length, 7);
  strictEqual(entry(decided, testLinux).reason, 'no earlier result was found');
});

test('equal files at two commits keep the result without a selection', () => {
  const first = run(10, h1);
  const { decided, calls } = scopeJob({
    world: [[first, jobsOf(first, { [testMac]: 'none' })]],
    since: { [h1]: { same: true } },
  });
  deepStrictEqual(actions(decided), { ...all('reuse'), [testMac]: 'run' });
  strictEqual(entry(decided, testLinux).rule, 'same-files');
  deepStrictEqual(calls.scope, []);
  ok(!calls.git.some((call) => call.startsWith('diff')));
});

/** The job list of the current run for a plan: what the plan keeps is skipped or absent, the rest ran. */
function resultsOf(decided, mine, results = {}) {
  const list = [job(mine, 'first look', results['first look'] ?? 'success')];
  for (const item of decided.jobs) {
    const single = required.find((check) => check.name === item.name).output;
    if (item.action === 'run') list.push(job(mine, item.name, results[item.name] ?? 'success'));
    else if (single) list.push(job(mine, item.name, 'skipped'));
  }
  for (const item of required.filter((check) => check.page))
    if (results[item.page] !== 'absent') list.push(job(mine, item.page, results[item.page] ?? 'success'));
  return list;
}
const proofFor = (decided) =>
  Object.fromEntries(
    decided.jobs
      .filter((item) => item.action === 'reuse')
      .map((item) => [item.name, { run: item.run, job: item.job, sha: item.sha }]),
  );
const states = (verdict) => Object.fromEntries(verdict.checks.map((check) => [check.name, check.state]));

test('the verdict is green when every check passed here or is proven by the run the plan names', () => {
  const first = run(10, h1);
  const mine = run(99, h2);
  const decided = decide(h2, [[first, jobsOf(first, { [testWindows]: 'failure' })]], { [h1]: pageTests }, [h2, h1]);
  const verdict = verify(decided, resultsOf(decided, mine), { required, proof: proofFor(decided), head: h2, run: 99 });
  strictEqual(verdict.ok, true);
  deepStrictEqual(states(verdict), {
    'first look': 'passed',
    [lintLinux]: 'reused',
    [lintWindows]: 'reused',
    [testLinux]: 'reused',
    [testMac]: 'reused',
    [testWindows]: 'passed',
    [browser]: 'reused',
  });
  // Without reuse the same rule asks for a fresh pass of everything.
  const full = plan({ head: h2, required, stop: 'off' });
  strictEqual(verify(full, resultsOf(full, mine), { required, head: h2, run: 99 }).ok, true);
});

test('a skipped, missing, failed, stopped or doubled check without proof fails the verdict', () => {
  const first = run(10, h1);
  const mine = run(99, h2);
  const decided = decide(h2, [[first, jobsOf(first, { [testWindows]: 'failure' })]], { [h1]: pageTests }, [h2, h1]);
  const good = () => resultsOf(decided, mine);
  const judge = (results, more = {}) =>
    verify(decided, results, { required, proof: proofFor(decided), head: h2, run: 99, ...more });
  for (const [why, results, failed] of [
    ['the check that had to run failed', resultsOf(decided, mine, { [testWindows]: 'failure' }), [testWindows]],
    ['it was cancelled', resultsOf(decided, mine, { [testWindows]: 'cancelled' }), [testWindows]],
    ['it found no machine', resultsOf(decided, mine, { [testWindows]: 'none' }), [testWindows]],
    ['it was skipped', resultsOf(decided, mine, { [testWindows]: 'skipped' }), [testWindows]],
    ['it is missing', good().filter((item) => item.name !== testWindows), [testWindows]],
    ['it is listed twice', [...good(), job(mine, testWindows)], [testWindows]],
    ['a kept check also failed here', [...good(), job(mine, testLinux, 'failure')], [testLinux]],
    ['a check that always runs was skipped', resultsOf(decided, mine, { 'first look': 'skipped' }), ['first look']],
    ['the page tests of a kept system failed', resultsOf(decided, mine, { 'page (mac)': 'failure' }), [testMac]],
    ['the page tests of a kept system did not run', resultsOf(decided, mine, { 'page (mac)': 'absent' }), [testMac]],
    ['a job of another run', good().map((item) => (item.name === testWindows ? { ...item, run_id: 98 } : item)), [testWindows]],
    [
      'a job of another commit',
      good().map((item) => (item.name === testWindows ? { ...item, head_sha: h1 } : item)),
      [testWindows],
    ],
  ]) {
    const verdict = judge(results);
    strictEqual(verdict.ok, false, why);
    deepStrictEqual(
      Object.keys(states(verdict)).filter((name) => states(verdict)[name] === 'failed'),
      failed,
      why,
    );
  }
  const kept = [lintLinux, lintWindows, testLinux, testMac, browser];
  const failedOf = (verdict) => Object.keys(states(verdict)).filter((name) => states(verdict)[name] === 'failed');
  // The earlier runs no longer prove anything, or prove another job, run or commit.
  deepStrictEqual(failedOf(judge(good(), { proof: {} })), kept);
  deepStrictEqual(
    failedOf(judge(good(), { proof: { ...proofFor(decided), [testMac]: { ...proofFor(decided)[testMac], run: 11 } } })),
    [testMac],
  );
  deepStrictEqual(
    failedOf(judge(good(), { proof: { ...proofFor(decided), [testMac]: { ...proofFor(decided)[testMac], sha: h2 } } })),
    [testMac],
  );
  // A plan for another commit, no plan and an unreadable job list keep nothing.
  deepStrictEqual(failedOf(judge(good(), { head: h3 })), ['first look', ...heavy]);
  deepStrictEqual(failedOf(verify(null, good(), { required, proof: proofFor(decided), head: h2, run: 99 })), kept);
  strictEqual(verify(decided, null, { required, proof: proofFor(decided), head: h2, run: 99 }).ok, false);
  strictEqual(verify(decided, good(), { required: [], proof: proofFor(decided), head: h2, run: 99 }).ok, false);
});

test('a plan cannot keep a check that always runs, nor one it did not decide to keep', () => {
  const mine = run(99, h2);
  const forged = {
    head: h2,
    jobs: [
      { name: 'first look', action: 'reuse', run: 10, job: 1, sha: h1, reason: '' },
      { name: testLinux, action: 'run', run: 10, job: 2, sha: h1, reason: '' },
    ],
  };
  const proof = { 'first look': { run: 10, job: 1, sha: h1 }, [testLinux]: { run: 10, job: 2, sha: h1 } };
  const verdict = verify(forged, [job(mine, 'first look', 'skipped')], { required, proof, head: h2, run: 99 });
  deepStrictEqual(states(verdict), { 'first look': 'failed', ...all('failed') });
});

/** A made-up GitHub for the job that reads the kept results again at the end of the run. */
function proofJob(decided, world, { head = h2, compare = {}, broken = () => false } = {}) {
  const calls = [];
  const api = (path) => {
    calls.push(path);
    if (broken(path)) throw new Error('HTTP 502');
    const one = /^actions\/runs\/(\d+)$/.exec(path);
    if (one) return world.find(([of]) => of.id === Number(one[1]))[0];
    const list = /^actions\/runs\/(\d+)\/attempts\/(\d+)\/jobs\?per_page=100$/.exec(path);
    if (list) {
      const [of, jobs] = world.find(([item]) => item.id === Number(list[1]));
      strictEqual(Number(list[2]), of.run_attempt);
      return { total_count: jobs.length, jobs };
    }
    const pair = /^compare\/([a-f0-9]{40})\.\.\.([a-f0-9]{40})$/.exec(path);
    strictEqual(pair[2], head);
    return compare[pair[1]] ?? { status: 'ahead', merge_base_commit: { sha: pair[1] } };
  };
  return { proof: proving(decided, { api, head, now }), calls };
}

test('the kept results are read again at the end, once for each earlier run', () => {
  const first = run(10, h1);
  const world = [[first, jobsOf(first, { [testWindows]: 'failure' })]];
  const decided = decide(h2, world, { [h1]: pageTests }, [h2, h1]);
  const { proof, calls } = proofJob(decided, world);
  deepStrictEqual(calls, ['actions/runs/10', 'actions/runs/10/attempts/1/jobs?per_page=100', `compare/${h1}...${h2}`]);
  deepStrictEqual(Object.keys(proof), [lintLinux, lintWindows, testLinux, testMac, browser]);
  strictEqual(verify(decided, resultsOf(decided, run(99, h2)), { required, proof, head: h2, run: 99 }).ok, true);
  // A plan that keeps nothing reads nothing.
  deepStrictEqual(proofJob(plan({ head: h2, required, stop: 'off' }), world).calls, []);
});

test('an earlier run that changed, cannot be read, or is not part of this commit proves nothing at the end', () => {
  const first = run(10, h1);
  const world = [[first, jobsOf(first, { [testWindows]: 'failure' })]];
  const decided = decide(h2, world, { [h1]: pageTests }, [h2, h1]);
  const mine = run(99, h2);
  const judge = (proof) => verify(decided, resultsOf(decided, mine), { required, proof, head: h2, run: 99 }).ok;

  // The whole earlier run was started again and its Linux tests are running or failed now.
  const again = run(10, h1, { run_attempt: 2 });
  for (const how of ['failure', 'cancelled']) {
    const changed = [[again, jobsOf(again).map((item) => (item.name === testLinux ? job(again, testLinux, how) : item))]];
    const { proof } = proofJob(decided, changed);
    ok(!(testLinux in proof));
    strictEqual(judge(proof), false);
  }
  // A later attempt lists the finished jobs under new IDs. They are the same proof for the same run and commit.
  strictEqual(judge(proofJob(decided, [[again, jobsOf(again)]]).proof), true);

  for (const [why, setup] of [
    ['the run', { broken: (path) => path === 'actions/runs/10' }],
    ['its jobs', { broken: (path) => path.includes('/attempts/') }],
    ['the comparison', { broken: (path) => path.startsWith('compare/') }],
    ['a commit beside this one', { compare: { [h1]: { status: 'diverged', merge_base_commit: { sha: other } } } }],
    ['a commit after this one', { compare: { [h1]: { status: 'behind', merge_base_commit: { sha: h2 } } } }],
  ]) {
    const { proof } = proofJob(decided, world, setup);
    deepStrictEqual(proof, {}, why);
    strictEqual(judge(proof), false, why);
  }
  const untrusted = [[run(10, h1, { event: 'pull_request' }), world[0][1]]];
  deepStrictEqual(proofJob(decided, untrusted).proof, {});
  const aged = [
    [first, world[0][1].map((item) => ({ ...item, started_at: '2030-03-01T09:00:00Z', completed_at: '2030-03-01T09:20:00Z' }))],
  ];
  deepStrictEqual(proofJob(decided, aged).proof, {});
});

test('the summary says what runs, what is kept and from where, why the rest is not, what failed and the time saved', () => {
  const first = run(10, h1);
  const mine = run(99, h2);
  const decided = decide(h2, [[first, jobsOf(first, { [testWindows]: 'failure' })]], { [h1]: pageTests }, [h2, h1]);
  const before = report(decided);
  ok(before.includes(`### Earlier results for \`${h2.slice(0, 8)}\``));
  ok(
    before.includes(
      `| ${testWindows} | runs | [run 10](https://github.com/${repo}/actions/runs/10) | it did not pass in the newest earlier run (failure) |`,
    ),
  );
  const link = entry(decided, testLinux).url;
  ok(
    before.includes(
      `| ${testLinux} | kept | [run 10, attempt 1](${link}) at \`${h1.slice(0, 8)}\`, 20 min | only tests of the page changed, and preflight runs them |`,
    ),
  );
  ok(before.includes('1 of 6 heavy checks run on this commit. 5 keep an earlier result.'));
  // Five kept checks of twenty minutes each.
  ok(before.includes('Estimated machine time saved: 1 h 40 min.'));
  ok(before.includes('A run with kept results cannot release.'));
  ok(!before.includes('required check'));

  const passed = verify(decided, resultsOf(decided, mine), { required, proof: proofFor(decided), head: h2, run: 99 });
  const after = report(decided, passed);
  ok(after.includes(`| ${testWindows} | passed in this run, 20 min |  | it did not pass in the newest earlier run (failure) |`));
  ok(after.includes(`| ${testMac} | kept | [run 10, attempt 1](`));
  ok(after.includes('Page tests: page (mac) |'));
  ok(after.includes(`- Checks that ran here: first look, ${testWindows}.`));
  ok(after.includes(`- Results kept from earlier runs: ${[lintLinux, lintWindows, testLinux, testMac, browser].join(', ')}.`));
  ok(after.includes(`- Not kept: ${testWindows} (it did not pass in the newest earlier run (failure)).`));
  ok(after.includes('- Still without a valid result: none.'));
  ok(after.includes(`**Every required check has a valid result for \`${h2.slice(0, 8)}\`.**`));

  const failed = verify(decided, resultsOf(decided, mine, { [testWindows]: 'failure' }), {
    required,
    proof: {},
    head: h2,
    run: 99,
  });
  const bad = report(decided, failed);
  ok(bad.includes(`| ${testWindows} | **not valid** |  | failure: it did not pass in the newest earlier run (failure) |`));
  ok(bad.includes(`| ${testLinux} | **not valid** |  | the earlier run no longer proves it |`));
  ok(bad.includes('**This commit is not validated: 6 required checks have no valid result.**'));
  // Nothing was kept in the end, so no time is claimed.
  ok(bad.includes('No time was saved.') && !bad.includes('Estimated'));
  ok(after.includes('Estimated machine time saved: 1 h 40 min.'));

  const nothing = report(plan({ head: h2, required, stop: 'off' }));
  ok(nothing.includes('No time was saved.') && nothing.includes('reuse was not asked for'));
});

test('a name with table or link characters cannot change the summary', () => {
  const hostile = 'test | [x](https://example.invalid) `<b>`';
  const list = [{ name: hostile, kind: 'test', system: 'linux', output: 'one' }];
  const text = report(plan({ head: h2, required: list, stop: 'off' }));
  ok(text.includes('| test x (https://example.invalid) b | runs |'));
  ok(!text.includes('[x]') && !text.includes('<b>'));
});

/**
 * Runs the script as the workflow does, with a made-up `gh` first in PATH. The stand-in answers each path from
 * a file of the same name and fails for every other path, as a request that GitHub refuses does.
 */
function command(t, mode, env, answers = {}) {
  const dir = mkdtempSync(join(tmpdir(), 'reuse-'));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  const file = (path) => join(dir, path.replace(/[^a-z0-9]/gi, '_'));
  for (const [path, body] of Object.entries(answers)) writeFileSync(file(`repos/${repo}/${path}`), JSON.stringify(body));
  writeFileSync(
    join(dir, 'gh'),
    '#!/bin/sh\necho "$2" >> "$CALLS"\nexec cat "$ANSWERS/$(printf %s "$2" | tr -c "a-zA-Z0-9" _)"\n',
  );
  chmodSync(join(dir, 'gh'), 0o755);
  writeFileSync(join(dir, 'calls'), '');
  const result = spawnSync(process.execPath, ['.github/ci-reuse.mjs', mode], {
    encoding: 'utf8',
    env: {
      PATH: dir + delimiter + process.env.PATH,
      HOME: process.env.HOME,
      ANSWERS: dir,
      CALLS: join(dir, 'calls'),
      GITHUB_OUTPUT: join(dir, 'output'),
      GITHUB_STEP_SUMMARY: join(dir, 'summary'),
      REUSE_JOBS: JSON.stringify(required),
      GITHUB_REPOSITORY: repo,
      GITHUB_EVENT_NAME: 'workflow_dispatch',
      GITHUB_REF: 'refs/heads/main',
      GITHUB_RUN_ID: '99',
      GITHUB_RUN_ATTEMPT: '1',
      ...env,
    },
  });
  const text = (name) => {
    try {
      return readFileSync(join(dir, name), 'utf8');
    } catch {
      return '';
    }
  };
  const calls = text('calls').split('\n').filter(Boolean);
  return { status: result.status, stdout: result.stdout, output: text('output'), summary: text('summary'), calls };
}

test('the command for the job scope writes outputs that run everything unless reuse is asked for', (t) => {
  const plain = command(t, 'plan', { GITHUB_SHA: h2 });
  strictEqual(plain.status, 0);
  deepStrictEqual(plain.output.split('\n').slice(0, 6), [
    'reuse=false',
    'lint_linux=run',
    'lint_windows=run',
    'browser=run',
    'test_matrix=[{"os":"linux"},{"os":"mac"},{"os":"windows"}]',
    'reuse_page=false',
  ]);
  ok(plain.summary.includes('reuse was not asked for'));
  deepStrictEqual(plain.calls, []);
  // Asked for, but GitHub answers nothing and the checkout is another commit: still a plan, and it runs everything.
  const blind = command(t, 'plan', { GITHUB_SHA: h2, REUSE: 'true' });
  strictEqual(blind.status, 0);
  ok(blind.output.startsWith('reuse=false\nlint_linux=run\n'));
  ok(blind.summary.includes('6 of 6 heavy checks run on this commit.'));
  // The list of checks is the workflow's own. A wrong one stops the job instead of guessing.
  const broken = command(t, 'plan', { GITHUB_SHA: h2, REUSE_JOBS: '[]' });
  ok(broken.status !== 0);
  strictEqual(broken.output, '');
  strictEqual(command(t, 'somewhere', { GITHUB_SHA: h2 }).status, 2);
});

test('the command for the job CI result passes only with proof, and fails when GitHub cannot be read', (t) => {
  const first = run(10, h1);
  const mine = run(99, h2);
  const earlier = jobsOf(first, { [testWindows]: 'failure' });
  // Fresh times, because the command reads the clock of the machine.
  const recent = new Date(Date.now() - 3_600_000).toISOString();
  const lately = new Date(Date.now() - 1_800_000).toISOString();
  for (const item of earlier) Object.assign(item, { started_at: recent, completed_at: lately });
  const found = evidence([first], { 10: earlier }, [h2, h1], { names: heavy });
  const decided = plan({ head: h2, required, evidence: found, select: () => pageTests });
  const here = resultsOf(decided, mine);
  const answers = {
    'actions/runs/99/attempts/1/jobs?per_page=100': { total_count: here.length, jobs: here },
    'actions/runs/10': first,
    'actions/runs/10/attempts/1/jobs?per_page=100': { total_count: earlier.length, jobs: earlier },
    [`compare/${h1}...${h2}`]: { status: 'ahead', merge_base_commit: { sha: h1 } },
  };
  const env = { GITHUB_SHA: h2, REUSE_PLAN: JSON.stringify(decided) };
  const good = command(t, 'verify', env, answers);
  strictEqual(good.status, 0, good.stdout);
  ok(good.summary.includes(`**Every required check has a valid result for \`${h2.slice(0, 8)}\`.**`));
  deepStrictEqual(
    good.calls,
    Object.keys(answers).map((path) => `repos/${repo}/${path}`),
  );

  for (const [why, change] of [
    ['the earlier run cannot be read', { 'actions/runs/10': undefined }],
    ['the commits cannot be compared', { [`compare/${h1}...${h2}`]: undefined }],
    [
      'the earlier commit is not part of this one',
      { [`compare/${h1}...${h2}`]: { status: 'diverged', merge_base_commit: { sha: other } } },
    ],
    [
      'the check that ran here failed',
      {
        'actions/runs/99/attempts/1/jobs?per_page=100': {
          total_count: here.length,
          jobs: resultsOf(decided, mine, { [testWindows]: 'failure' }),
        },
      },
    ],
    [
      'the job list of this run is incomplete',
      { 'actions/runs/99/attempts/1/jobs?per_page=100': { total_count: here.length + 1, jobs: here } },
    ],
  ]) {
    const left = Object.fromEntries(Object.entries({ ...answers, ...change }).filter(([, body]) => body !== undefined));
    strictEqual(command(t, 'verify', env, left).status, 1, why);
  }
  // A plan for another commit, a damaged plan and no plan at all.
  strictEqual(command(t, 'verify', { ...env, GITHUB_SHA: h3 }, answers).status, 1);
  strictEqual(command(t, 'verify', { ...env, REUSE_PLAN: '{"head":' }, answers).status, 1);
  const none = command(t, 'verify', { GITHUB_SHA: h2 }, answers);
  strictEqual(none.status, 1);
  ok(none.stdout.includes('::error::The kept results could not be confirmed.'));
  // Nothing that GitHub answered is echoed.
  ok(!none.stdout.includes('machine 77'));
});
