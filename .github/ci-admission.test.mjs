import { deepStrictEqual, ok, strictEqual } from 'node:assert';
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { test } from 'node:test';
import { admission, applies, decide, dependencies, readPrevious, readPull } from './ci-admission.mjs';

const clean = { draft: false, mergeable: true, mergeable_state: 'clean' };

test('admission applies only to a first attempt requested by the label ci:run', () => {
  const base = { GITHUB_EVENT_NAME: 'pull_request', GITHUB_RUN_ATTEMPT: '1', EVENT_ACTION: 'labeled', EVENT_LABEL: 'ci:run' };
  strictEqual(applies(base), true);
  strictEqual(applies({ ...base, GITHUB_RUN_ATTEMPT: '2' }), false);
  strictEqual(applies({ ...base, EVENT_LABEL: 'bug' }), false);
  strictEqual(applies({ ...base, EVENT_ACTION: 'synchronize' }), false);
  strictEqual(applies({ ...base, GITHUB_EVENT_NAME: 'workflow_dispatch' }), false);
});

test('a clean pull request with no earlier failure is admitted', () => {
  strictEqual(decide({ pull: clean }), 'admitted');
  strictEqual(decide({ pull: clean, previous: { kind: 'success' } }), 'admitted');
});

test('mergeable false or a dirty state is declined, and a draft is declined', () => {
  strictEqual(decide({ pull: { ...clean, mergeable: false } }), 'declined_dirty');
  strictEqual(decide({ pull: { ...clean, mergeable_state: 'dirty' } }), 'declined_dirty');
  strictEqual(decide({ pull: { ...clean, draft: true } }), 'declined_draft');
  strictEqual(decide({ pull: null }), 'declined_mergeability_pending');
});

test('mergeable null is read again three times and then declined as pending', async () => {
  let calls = 0;
  const waits = [];
  const fetcher = async () => {
    calls++;
    return { ok: true, json: async () => ({ ...clean, mergeable: null, mergeable_state: 'unknown' }) };
  };
  const pull = await readPull(7, { GITHUB_REPOSITORY: 'o/r' }, fetcher, async (ms) => waits.push(ms));
  strictEqual(calls, 3);
  deepStrictEqual(waits, [2000, 2000]);
  strictEqual(decide({ pull }), 'declined_mergeability_pending');
});

test('mergeable that becomes known during the retries is used', async () => {
  let calls = 0;
  const fetcher = async () => {
    calls++;
    return { ok: true, json: async () => (calls < 2 ? { ...clean, mergeable: null } : clean) };
  };
  const pull = await readPull(7, { GITHUB_REPOSITORY: 'o/r' }, fetcher, async () => {});
  strictEqual(calls, 2);
  strictEqual(decide({ pull }), 'admitted');
});

test('Depends-on lines are read, and only merged dependencies are admitted', () => {
  deepStrictEqual(dependencies('Depends-on: #12\ntext\n  depends-on: #3\nDepends-on: nope'), [12, 3]);
  strictEqual(decide({ pull: clean, blockers: [{ number: 12, merged: false, readable: true }] }), 'declined_depends_on');
  strictEqual(decide({ pull: clean, blockers: [{ number: 12, merged: false, readable: false }] }), 'declined_depends_on');
  strictEqual(decide({ pull: clean, blockers: [{ number: 12, merged: true, readable: true }] }), 'admitted');
});

test('an earlier code failure on the same head and base is declined', () => {
  for (const kind of ['code', 'mixed'])
    strictEqual(decide({ pull: clean, previous: { kind } }), 'declined_same_sha_code_fail', kind);
});

test('an earlier infrastructure failure or an unclassified timeout is admitted', () => {
  strictEqual(decide({ pull: clean, previous: { kind: 'infra' } }), 'admitted');
  strictEqual(decide({ pull: clean, previous: { kind: 'timed_out' } }), 'admitted');
  strictEqual(decide({ pull: clean, previous: 'unreadable' }), 'declined_history_unreadable');
});

const event = {
  pull_request: { number: 5, head: { sha: 'a'.repeat(40) }, base: { sha: 'b'.repeat(40) } },
};

const sha = 'a'.repeat(40);
const capacity = {
  annotation_level: 'failure',
  path: '.github',
  message: 'The job was not acquired by Runner of type hosted even after multiple attempts',
};
const baseJob = (runId, id, name, conclusion, extra = {}) => ({
  id,
  run_id: runId,
  run_attempt: 1,
  head_sha: sha,
  status: 'completed',
  name,
  conclusion,
  runner_id: 17,
  steps: [],
  ...extra,
});
// A test step that failed on the runner is a verified code failure.
const codeJobs = (runId) => [
  baseJob(runId, runId * 10, 'test (ubuntu-24.04, true, linux-x64)', 'failure', {
    steps: [{ name: 'Test', conclusion: 'failure', started_at: '2026-01-01T12:00:00Z', completed_at: '2026-01-01T12:00:02Z' }],
  }),
  baseJob(runId, runId * 10 + 1, 'CI result', 'failure', {
    steps: [{ name: 'Require every selected check to succeed', conclusion: 'failure' }],
  }),
];
// A job that never got a hosted runner is a lost runner.
const lostRunnerJobs = (runId) => [
  baseJob(runId, runId * 10, 'test (macos-15, false, macos-apple-silicon)', 'cancelled', { runner_id: 0 }),
  baseJob(runId, runId * 10 + 1, 'CI result', 'failure'),
];
const transferJobs = (runId) => [
  baseJob(runId, runId * 10, 'test (ubuntu-24.04, true, linux-x64)', 'failure', {
    steps: [
      {
        name: 'Run actions/download-artifact@v8',
        conclusion: 'failure',
        started_at: '2026-01-01T12:00:00Z',
        completed_at: '2026-01-01T12:00:02Z',
      },
    ],
  }),
];
const mixedJobs = (runId) => [
  ...lostRunnerJobs(runId).slice(0, 1),
  baseJob(runId, runId * 10 + 2, 'test (ubuntu-24.04, true, linux-x64)', 'failure', {
    steps: [{ name: 'Test', conclusion: 'failure' }],
  }),
  baseJob(runId, runId * 10 + 1, 'CI result', 'failure'),
];
const refusedJobs = (status = 'declined_dirty') => [
  {
    name: 'scope',
    conclusion: 'failure',
    steps: [{ name: `Decide pull request admission (${status})`, conclusion: 'failure' }],
  },
];

function history(runs, jobsByRun, options = {}) {
  return async (url) => {
    if (url.includes('/actions/workflows/ci.yml/runs')) return { ok: true, json: async () => ({ workflow_runs: runs }) };
    if (url.includes('/annotations')) {
      const id = Number(url.match(/check-runs\/(\d+)/)[1]);
      const lost = Object.values(jobsByRun)
        .flat()
        .some((job) => job.id === id && job.runner_id === 0);
      return { ok: true, json: async () => (lost ? [capacity] : []) };
    }
    if (url.endsWith('/logs')) return { ok: true, text: async () => '2026-01-01T12:00:01.1234567Z ECONNRESET' };
    const id = Number(url.match(/runs\/(\d+)\//)[1]);
    if (options.jobsFail === id) return { ok: false, status: 500 };
    const jobs = jobsByRun[id] ?? [];
    return { ok: true, json: async () => ({ jobs, total_count: options.total ?? jobs.length }) };
  };
}

const run = (id, conclusion, extra = {}) => ({
  id,
  status: 'completed',
  conclusion,
  run_attempt: 1,
  path: '.github/workflows/ci.yml',
  head_sha: sha,
  display_title: `PR #5 against ${'b'.repeat(40)}`,
  ...extra,
});
const env = { GITHUB_REPOSITORY: 'o/r', GITHUB_RUN_ID: '99' };

async function outcome(runs, jobs, options) {
  const previous = await readPrevious(event, env, history(runs, jobs, options));
  return { previous, status: decide({ pull: clean, previous }) };
}

test('other bases and the current run are ignored', async () => {
  const otherBase = await readPrevious(
    event,
    env,
    history([run(8, 'failure', { display_title: `PR #5 against ${'c'.repeat(40)}` }), run(99, 'failure')], {
      8: codeJobs(8),
      99: codeJobs(99),
    }),
  );
  strictEqual(otherBase, null);
  strictEqual(await readPrevious(event, env, async () => ({ ok: false, status: 403 })), 'unreadable');
});

test('an earlier pure retryable infrastructure failure is admitted', async () => {
  const lost = await outcome([run(3, 'failure')], { 3: lostRunnerJobs(3) });
  deepStrictEqual(lost, { previous: { kind: 'infra' }, status: 'admitted' });
  const transfer = await outcome([run(4, 'failure')], { 4: transferJobs(4) });
  deepStrictEqual(transfer, { previous: { kind: 'infra' }, status: 'admitted' });
});

test('an earlier mixed infrastructure and code failure is declined', async () => {
  deepStrictEqual(await outcome([run(3, 'failure')], { 3: mixedJobs(3) }), {
    previous: { kind: 'mixed' },
    status: 'declined_same_sha_code_fail',
  });
});

test('an earlier unclassified timeout is admitted, and a timeout with a failed step is declined', async () => {
  const timed = await outcome([run(3, 'timed_out')], {
    3: [baseJob(3, 30, 'test (ubuntu-24.04, true, linux-x64)', 'timed_out')],
  });
  deepStrictEqual(timed, { previous: { kind: 'timed_out' }, status: 'admitted' });
  const failed = await outcome([run(4, 'timed_out')], { 4: codeJobs(4) });
  strictEqual(failed.status, 'declined_same_sha_code_fail');
});

test('an earlier verified code failure is declined', async () => {
  deepStrictEqual(await outcome([run(3, 'failure')], { 3: codeJobs(3) }), {
    previous: { kind: 'code' },
    status: 'declined_same_sha_code_fail',
  });
});

test('correcting a title can retry the same commit but cannot erase a previous test failure', async () => {
  const title = baseJob(2, 20, 'scope', 'failure', {
    steps: [{ name: 'Check the title before selecting expensive checks', conclusion: 'failure' }],
  });
  const denied = run(2, 'failure');
  strictEqual((await outcome([denied], { 2: [title] })).status, 'admitted');
  const earlier = await outcome([run(1, 'failure'), denied], { 1: codeJobs(1), 2: [title] });
  strictEqual(earlier.status, 'declined_same_sha_code_fail');
});

test('adding an unrelated label neither locks the commit nor hides an earlier code failure', async () => {
  const jobs = [
    baseJob(2, 20, 'scope', 'skipped'),
    baseJob(2, 21, 'CI result', 'failure', {
      steps: [
        { name: 'Keep a previous green CI result when another label is added', conclusion: 'failure' },
        { name: 'Require every selected check to succeed', conclusion: 'skipped' },
      ],
    }),
  ];
  const label = run(2, 'failure');
  strictEqual((await outcome([label], { 2: jobs })).status, 'admitted');
  strictEqual((await outcome([run(1, 'failure'), label], { 1: codeJobs(1), 2: jobs })).status, 'declined_same_sha_code_fail');
  const kept = {
    ...jobs[1],
    conclusion: 'success',
    steps: [{ ...jobs[1].steps[0], conclusion: 'success' }, jobs[1].steps[1]],
  };
  const previous = await outcome([run(1, 'failure'), run(2, 'success')], { 1: codeJobs(1), 2: [jobs[0], kept] });
  strictEqual(previous.status, 'declined_same_sha_code_fail');
  for (const ambiguous of [
    [jobs[0]],
    [jobs[0], { ...jobs[1], steps: [] }],
    [jobs[0], { ...jobs[1], run_attempt: 2 }],
    [jobs[0], { ...jobs[1], steps: [...jobs[1].steps, { name: 'Checkout', conclusion: 'failure' }] }],
    [jobs[0], { ...jobs[1], steps: [jobs[1].steps[0], ...codeJobs(2)[1].steps] }],
    [...jobs, baseJob(2, 22, 'scope', 'skipped')],
    [...jobs, baseJob(2, 23, 'test', 'failure')],
  ]) strictEqual((await outcome([label], { 2: ambiguous })).status, 'declined_history_unreadable');
  strictEqual((await outcome([label], { 2: jobs }, { total: 3 })).status, 'declined_history_unreadable');
});

test('a code failure stays declined behind a later admission refusal', async () => {
  const result = await outcome([run(1, 'failure'), run(2, 'failure')], { 1: codeJobs(1), 2: refusedJobs() });
  strictEqual(result.status, 'declined_same_sha_code_fail');
  const unreadable = await outcome([run(1, 'failure'), run(2, 'failure')], {
    1: codeJobs(1),
    2: refusedJobs('declined_history_unreadable'),
  });
  strictEqual(unreadable.status, 'declined_same_sha_code_fail');
});

test('a code failure stays declined behind a later cancelled run', async () => {
  const result = await outcome([run(1, 'failure'), run(2, 'cancelled')], { 1: codeJobs(1), 2: [] });
  strictEqual(result.status, 'declined_same_sha_code_fail');
});

test('an earlier success newer than an older code failure is admitted', async () => {
  const result = await outcome([run(1, 'failure'), run(2, 'success'), run(3, 'cancelled')], {
    1: codeJobs(1),
    2: [],
    3: [],
  });
  deepStrictEqual(result, { previous: { kind: 'success' }, status: 'admitted' });
});

test('a failure to read an earlier run fails closed as an unreadable history', async () => {
  const result = await outcome([run(3, 'failure')], { 3: codeJobs(3) }, { jobsFail: 3 });
  deepStrictEqual(result, { previous: 'unreadable', status: 'declined_history_unreadable' });
});

test('a run that is not a fresh ci:run request is admitted without reading anything', async (t) => {
  const dir = mkdtempSync(join(tmpdir(), 'admission-'));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  const path = join(dir, 'event.json');
  writeFileSync(path, JSON.stringify(event));
  const result = await admission(
    { GITHUB_EVENT_NAME: 'pull_request', GITHUB_EVENT_PATH: path, GITHUB_RUN_ATTEMPT: '1' },
    async () => {
      throw new Error('must not read');
    },
  );
  deepStrictEqual(result, { status: 'admitted', applied: false });
});

test('the scope job reads pull requests and runs, and never writes', () => {
  const workflow = readFileSync('.github/workflows/ci.yml', 'utf8');
  const scope = workflow.split('\n  scope:\n')[1].split('\n  website:\n')[0];
  ok(/^    permissions:\n      contents: read\n      actions: read\n      pull-requests: read\n/m.test(scope));
  ok(!/write/.test(scope.match(/^    permissions:\n(?:      .*\n)+/m)[0]));
  ok(scope.includes('node .github/ci-admission.mjs'));
  ok(!/labels\/ci|--method DELETE/.test(scope));
});
