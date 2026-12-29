import { deepStrictEqual, doesNotMatch, fail, match, ok, rejects, strictEqual } from 'node:assert';
import { readFileSync } from 'node:fs';
import { test } from 'node:test';
import { decide } from './ci-admission.mjs';
import { backoffSeconds, classifyFailure, planRetry, recover } from './ci-recover.mjs';

const repo = { full_name: 'golam-sorwar/QuireHut' };
const run = {
  id: 101,
  workflow_id: 3,
  path: '.github/workflows/ci.yml',
  status: 'completed',
  conclusion: 'failure',
  head_repository: repo,
  repository: repo,
  event: 'workflow_dispatch',
  head_branch: 'main',
  head_sha: 'a'.repeat(40),
  run_attempt: 1,
};
const job = {
  name: 'test (macos-15, false, macos-apple-silicon)',
  id: 10,
  run_id: 101,
  run_attempt: 1,
  head_sha: run.head_sha,
  status: 'completed',
  conclusion: 'cancelled',
  runner_id: 0,
  steps: [],
};
const result = { ...job, name: 'CI result', id: 11, conclusion: 'failure' };
const passed = { ...job, name: 'lint', id: 12, conclusion: 'success' };
const capacity = {
  annotation_level: 'failure',
  path: '.github',
  message: 'The job was not acquired by Runner of type hosted even after multiple attempts',
};
const unavailable = () => [capacity];
const transfer = (name) => ({
  ...job,
  runner_id: 17,
  conclusion: 'failure',
  steps: [{ name, conclusion: 'failure', started_at: '2026-01-01T12:00:00Z', completed_at: '2026-01-01T12:00:02Z' }],
});
const log = (msg) => (path) => (path.endsWith('/logs') ? '2026-01-01T12:00:01.1234567Z ' + msg : []);

test('an unassigned runner requires a confirmed failure, even with a capacity notice', async () => {
  const jobs = [job, passed, result];
  deepStrictEqual(await planRetry(run, jobs, unavailable), { jobId: 10, reason: 'hosted runner unavailable', delaySeconds: 30 });
  for (const annotations of [
    [],
    [{ ...capacity, annotation_level: 'notice' }],
    [{ ...capacity, path: 'file.txt' }],
    [{ ...capacity, message: 'Due to capacity constraints, jobs may experience longer queue times.' }],
    [capacity, { message: 'The operation was canceled by a user' }],
    [capacity, { ...capacity, message: 'A required check failed' }],
    [capacity, capacity],
  ])
    strictEqual(await planRetry(run, jobs, () => annotations), null);
  strictEqual(await planRetry(run, [{ ...job, runner_id: 15 }], unavailable), null);
  const github = () => [{ ...capacity, message: 'An internal server error occurred.' }];
  strictEqual((await planRetry(run, [job], github)).reason, 'runner or service interruption');
});

test('only a job that already queued for a machine is repeated after a shorter pause', async () => {
  const at = (n, stopped, get) => planRetry({ ...run, run_attempt: n }, [{ ...stopped, run_attempt: n }], get);
  const lost = () => [{ ...capacity, message: 'An internal server error occurred.' }];
  const download = transfer('Run actions/download-artifact@v8');
  for (const [i, [queued, other]] of [
    [30, 120],
    [120, 300],
  ].entries()) {
    strictEqual((await at(i + 1, job, unavailable)).delaySeconds, queued);
    strictEqual((await at(i + 1, job, lost)).delaySeconds, other);
    strictEqual((await at(i + 1, download, log('ECONNRESET'))).delaySeconds, other);
  }
  // CI stops after two repetitions. The third attempt is not repeated.
  strictEqual(await at(3, job, unavailable), null);
  strictEqual(await at(4, job, fail), null);
  const release = (n) =>
    planRetry(
      { ...run, path: '.github/workflows/release.yml', run_attempt: n },
      [
        { ...job, name: 'build (macos-15, macos-apple-silicon)', run_attempt: n },
        { ...job, id: 70, name: 'draft', conclusion: 'skipped', run_attempt: n },
        { ...job, id: 71, name: 'publish', conclusion: 'skipped', run_attempt: n },
      ],
      unavailable,
    );
  strictEqual((await release(3))?.delaySeconds, 600);
  strictEqual(await release(4), null);
});

test('a cancelled run requires exactly one confirmed unassigned hosted runner and no conflicting evidence', async () => {
  const cancelled = { ...run, conclusion: 'cancelled' };
  const skipped = { ...result, conclusion: 'skipped' };
  const jobs = [job, passed, skipped];
  const notice = { ...capacity, annotation_level: 'notice', message: 'Due to capacity constraints, jobs may queue.' };
  strictEqual((await planRetry(cancelled, jobs, () => [capacity, notice])).jobId, job.id);
  for (const annotations of [
    [],
    [notice],
    [{ ...capacity, message: 'An internal server error occurred.' }],
    [capacity, { ...notice, message: 'Manually cancelled by repository owner' }],
    [capacity, { ...notice, message: 'The operation was canceled.' }],
    [capacity, { ...capacity, message: 'Another failure' }],
  ])
    strictEqual(await planRetry(cancelled, jobs, () => annotations), null);
  for (const other of [
    { ...job, runner_id: 12 },
    { ...job, runner_name: 'assigned' },
    { ...job, conclusion: 'failure' },
    { ...job, steps: [{ name: 'Set up job', conclusion: 'success' }] },
    transfer('Run actions/checkout@v7'),
  ])
    strictEqual(await planRetry(cancelled, [other], unavailable), null);
  strictEqual(await planRetry(cancelled, [job, { ...passed, conclusion: 'cancelled' }], unavailable), null);
});

test('a mixed attempt, parallel failure or incomplete job cannot trigger recovery', async () => {
  for (const conclusion of ['success', 'timed_out', null])
    strictEqual(await planRetry({ ...run, conclusion }, [job], fail), null);
  for (const change of [
    { run_attempt: 2 },
    { run_id: 44 },
    { head_sha: 'other' },
    { status: 'queued' },
    { conclusion: 'failure' },
  ])
    strictEqual(await planRetry(run, [job, { ...passed, ...change }], fail), null);
  strictEqual(await planRetry(run, [job, job], fail), null);
  strictEqual(await planRetry(run, [job, { ...passed, id: job.id }], unavailable), null);
  strictEqual(await planRetry({ ...run, run_attempt: 4 }, [{ ...job, run_attempt: 4 }], fail), null);
});

test('temporary transfer failures only count in a matching step with no other safety failure', async () => {
  for (const [step, error] of [
    ['Run actions/upload-artifact@v7', 'HTTP 502'],
    ['Run actions/download-artifact@v8', 'ECONNRESET'],
    ['Install desktop dependencies before listing tests', 'ETIMEDOUT'],
    ['Run actions/checkout@v7', '503 Service Unavailable'],
    ['Build the programs', 'error: failed to download package with status code: 502'],
  ])
    strictEqual((await planRetry(run, [transfer(step)], log(error))).jobId, job.id);

  const download = transfer('Run actions/download-artifact@v8');
  for (const text of [
    '404',
    'artifact not found',
    'checksum mismatch',
    'integrity check',
    'invalid signature',
    'artifact expired',
    'test result: FAILED',
    'error[E0308]',
    'unauthorized',
    'lockfile is not up to date',
  ]) {
    const error = text === '404' ? 'HTTP 404' : 'ECONNRESET ' + text;
    strictEqual(await planRetry(run, [download], log(error)), null);
  }
  for (const step of ['Sign the Tauri updater package', 'Rust tests', 'Clippy', 'Complete workflows in a browser'])
    strictEqual(await planRetry(run, [transfer(step)], log('ETIMEDOUT')), null);
  const old = (path) => (path.endsWith('/logs') ? '2026-01-01T11:59:00Z ECONNRESET' : []);
  strictEqual(await planRetry(run, [download], old), null);
  strictEqual(await planRetry(run, [download], log('ETIMEDOUT'.padEnd(8 * 1024 * 1024))), null);
});

test('an installation in the background may be repeated although the step that waits for it failed as well', async () => {
  const failed = (name, start, end) => ({
    name,
    conclusion: 'failure',
    started_at: '2026-01-01T12:00:' + start + 'Z',
    completed_at: '2026-01-01T12:00:' + end + 'Z',
  });
  const waiting = failed('Wait for the checkers', '05', '06');
  const plan = (steps, message = 'curl: (56) Connection reset by peer') =>
    planRetry(run, [{ ...transfer('unused'), steps }, passed, result], log(message));
  strictEqual((await plan([failed('Compiler tools', '00', '02')]))?.jobId, job.id);
  strictEqual(await plan([failed('Compiler tools', '00', '02')], 'No package found'), null);

  for (const name of ['macOS libraries and checkers', 'Windows checkers']) {
    const install = failed(name, '00', '02');
    strictEqual((await plan([install, waiting]))?.jobId, job.id);
    strictEqual((await plan([install]))?.jobId, job.id);
    for (const text of ['No package found', 'ECONNRESET checksum mismatch', 'ETIMEDOUT error: could not compile'])
      strictEqual(await plan([install, waiting], text), null);
    // The reason must be in the installation. The time of the waiting step does not count.
    const later = (path) => (path.endsWith('/logs') ? '2026-01-01T12:00:05.5Z ECONNRESET' : []);
    strictEqual(await planRetry(run, [{ ...transfer('unused'), steps: [install, waiting] }, result], later), null);
    // Any other failure beside them is a real one until somebody has looked at it.
    for (const other of ['Rust tests', 'Build the tests', 'Clippy', 'Compiler tools', 'Check fixtures before the tests']) {
      for (const conclusion of ['failure', 'cancelled'])
        strictEqual(await plan([install, { ...failed(other, '02', '04'), conclusion }, waiting]), null);
      strictEqual(await plan([failed(other, '00', '02'), waiting]), null, other);
    }
    for (const conclusion of ['cancelled', 'timed_out']) {
      strictEqual(await plan([{ ...install, conclusion }, waiting]), null);
      if (conclusion === 'cancelled') strictEqual(await plan([install, { ...waiting, conclusion }]), null);
    }
  }
  strictEqual(await plan([failed('macOS libraries and checkers', '00', '02'), failed('Windows checkers', '00', '02'), waiting]), null);
  // Alone it says nothing about the cause, whatever stands in its log.
  strictEqual(await plan([{ ...waiting, started_at: '2026-01-01T12:00:00Z' }]), null);
  strictEqual(await plan([waiting, waiting]), null);

  // The names are those of the workflow.
  const steps = readFileSync('.github/workflows/ci.yml', 'utf8').split(/\n(?=      - )/);
  const names = (key) => steps.filter((step) => step.includes('\n        ' + key)).map((step) => step.match(/name: (.+)/)[1]);
  // The tests of the page run in the background too. They install nothing, so their failure is never repeated.
  const page = 'Check platform-specific desktop behaviour';
  deepStrictEqual(names('background: true'), [page, 'macOS libraries and checkers', 'Windows checkers']);
  strictEqual(await plan([failed(page, '00', '02'), waiting]), null);
  strictEqual(await plan([failed(page, '00', '02')]), null);
  strictEqual(await plan([failed(page, '00', '02'), failed('Windows checkers', '00', '02'), waiting]), null);
  deepStrictEqual(names('wait-all:'), ['Wait for the checkers']);
  strictEqual(steps.filter((step) => step.includes('- name: Compiler tools\n')).length, 1);
});

test('a release plan must prove that publication and draft writes never ran', async () => {
  const release = { ...run, path: '.github/workflows/release.yml' };
  const draft = { ...job, id: 70, name: 'draft', conclusion: 'skipped' };
  const publish = { ...draft, id: 80, name: 'publish' };
  const build = { ...job, name: 'build-intel (macos-15-intel, macos-intel)' };
  strictEqual((await planRetry(release, [build, draft, publish], unavailable)).jobId, job.id);
  const cancelled = { ...release, conclusion: 'cancelled' };
  strictEqual((await planRetry(cancelled, [build, draft, publish], unavailable)).jobId, job.id);
  strictEqual(await planRetry(cancelled, [build, draft, publish], () => []), null);
  strictEqual(await planRetry(cancelled, [build, draft, { ...publish, conclusion: 'success' }], unavailable), null);
  for (const jobs of [
    [build, publish],
    [build, draft],
    [build, draft, { ...publish, conclusion: 'failure' }],
  ])
    strictEqual(await planRetry(release, jobs, fail), null);
  const download = { ...transfer('Run actions/download-artifact@v8'), name: 'draft' };
  strictEqual(await planRetry(release, [download, publish], fail), null);
  for (const conclusion of ['failure', 'success', 'cancelled', 'skipped']) {
    const write = { name: 'Make the draft after checking main again', conclusion };
    const plan = await planRetry(release, [{ ...download, steps: [...download.steps, write] }, publish], log('ECONNRESET'));
    strictEqual(plan?.jobId, conclusion === 'skipped' ? job.id : undefined);
  }
  // Waiting for CI writes nothing, so an interrupted runner may repeat it. Its verdict may not.
  const waiting = { ...job, name: 'wait-for-ci' };
  strictEqual((await planRetry(release, [waiting, draft, publish], unavailable)).jobId, job.id);
  const refused = { ...transfer('Wait until CI is green on this commit'), name: 'wait-for-ci' };
  strictEqual(await planRetry(release, [refused, draft, publish], log('HTTP 502')), null);
  await recover(release, { get: fail, wait: fail, retry: fail });
});

test('a failed cache clean-up never hides a real failure and never stops the recovery of a missing Mac', async () => {
  const gate = { ...result, steps: [{ name: 'Require every selected check to succeed', conclusion: 'failure' }] };
  const release = { ...run, path: '.github/workflows/release.yml' };
  const skipped = (name, id) => ({ ...job, id, name, conclusion: 'skipped' });
  const build = { ...job, name: 'build (macos-15, macos-apple-silicon)' };
  const broken = transfer('Rust tests');
  for (const conclusion of ['failure', 'cancelled']) {
    for (const name of ['caches', 'caches-lint', 'caches (test)']) {
      const caches = { ...job, id: 40, name, conclusion, runner_id: 9, steps: [{ name: 'Delete', conclusion }] };
      strictEqual((await planRetry(run, [job, passed, gate, caches], unavailable))?.jobId, job.id);
      strictEqual((await planRetry({ ...run, conclusion: 'cancelled' }, [job, passed, caches], unavailable))?.jobId, job.id);
      const other = [skipped('draft', 41), skipped('publish', 42), caches];
      strictEqual((await planRetry(release, [build, ...other], unavailable))?.jobId, job.id);

      // Everything else is judged as if the clean-up did not exist. On its own it is no reason to repeat anything.
      strictEqual(await planRetry(run, [broken, gate, caches], log('assertion failed')), null);
      strictEqual(await planRetry(run, [job, { ...broken, id: 43, name: 'preflight' }, gate, caches], unavailable), null);
      strictEqual(await planRetry(release, [{ ...build, ...broken, name: build.name }, ...other], log('assertion failed')), null);
      strictEqual(await planRetry(run, [passed, caches], fail), null);
      strictEqual(await planRetry(release, [{ ...build, conclusion: 'success' }, ...other], fail), null);
      for (const other of ['test (caches)', 'cachesx', 'lint-caches'])
        strictEqual(await planRetry(run, [job, gate, { ...caches, name: other }], unavailable), null);
    }
  }
});

// Model an API that retains successful jobs while replacing the interrupted job on each attempt.
function fixture(pr = false) {
  const base = { ref: 'main', sha: 'b'.repeat(40), repo };
  const trigger = pr ? { ...run, event: 'pull_request', head_branch: 'ci/test', pull_requests: [{ number: 7, base }] } : run;
  const state = {
    trigger,
    next: { ...trigger },
    head: pr ? base.sha : run.head_sha,
    latest: run.id,
    delays: [],
    posts: [],
    extra: 0,
    pr: {
      number: 7,
      state: 'open',
      draft: false,
      base,
      head: { ref: trigger.head_branch, sha: run.head_sha, repo },
      merge_commit_sha: 'c'.repeat(40),
    },
    parents: [{ sha: base.sha }, { sha: run.head_sha }],
    get(path) {
      if (path === 'actions/workflows/recover.yml' || path === 'actions/workflows/ci.yml')
        return { path: path.replace('actions/', '.github/'), state: 'active' };
      const n = state.next.run_attempt;
      if (path === 'actions/runs/101') return { ...state.next };
      if (path === 'actions/runs/101/attempts/' + n + '/jobs?per_page=100') {
        const gate = state.next.conclusion === 'cancelled' ? { ...result, conclusion: 'skipped' } : result;
        const jobs = [{ ...job, id: 100 + n }, passed, gate].map((j) => ({ ...j, run_attempt: n }));
        return { jobs, total_count: jobs.length + state.extra };
      }
      if (path === 'check-runs/' + (100 + n) + '/annotations?per_page=100') return unavailable();
      if (path === 'git/ref/heads/main') return { object: { sha: state.head } };
      if (path === 'check-suites/21') return state.suite;
      if (path === 'pulls/7') return state.pr;
      if (path === 'git/commits/' + 'c'.repeat(40)) return { parents: state.parents };
      const query = pr ? 'pull_request&branch=ci%2Ftest' : 'workflow_dispatch&branch=main';
      if (path === 'actions/workflows/ci.yml/runs?event=' + query + '&per_page=100')
        return { workflow_runs: [{ id: state.latest }] };
      fail('Unexpected API read ' + path);
    },
    retry(id) {
      state.posts.push(id);
      state.next.run_attempt++;
    },
    wait(ms) {
      state.delays.push(ms);
    },
  };
  return state;
}

test('retries target the failed job and stop after the third request, even with duplicate events', async () => {
  for (const pr of [true, false]) {
    const state = fixture(pr);
    await recover(state.trigger, state);
    await recover(state.trigger, state);
    // Between two requests recovery looks every 30 seconds whether the repeated run has ended.
    // CI repeats a commit twice, and each pause stays within a fifth of 30 and 120 seconds.
    strictEqual(state.delays.length, 3);
    ok(state.delays[0] >= 24000 && state.delays[0] <= 36000, String(state.delays[0]));
    strictEqual(state.delays[1], 30000);
    ok(state.delays[2] >= 96000 && state.delays[2] <= 144000, String(state.delays[2]));
    deepStrictEqual(state.posts, [101, 102]);
  }
});

test('a cancellation is rechecked against the original verdict before a targeted request', async () => {
  for (const change of ['none', 'before', 'during']) {
    const s = fixture();
    const trigger = { ...s.trigger, conclusion: 'cancelled' };
    if (change !== 'before') s.next.conclusion = 'cancelled';
    await recover(trigger, {
      ...s,
      wait() {
        if (change === 'during') s.next.conclusion = 'failure';
      },
      retry(id) {
        s.retry(id);
        s.next.conclusion = 'success';
      },
    });
    deepStrictEqual(s.posts, change === 'none' ? [101] : []);
  }
});

test('an empty event association requires matching evidence from the original run or check suite', async () => {
  for (const source of ['run', 'suite', 'missing', 'wrong head', 'ambiguous', 'changed base']) {
    const s = fixture(true);
    const original = { ...s.trigger.pull_requests[0], head: { sha: run.head_sha, ref: 'ci/test' } };
    s.trigger.pull_requests = [];
    s.next.pull_requests = source === 'run' ? [original] : [];
    s.next.check_suite_id = 21;
    s.suite = { id: 21, head_sha: run.head_sha, pull_requests: [original] };
    if (source === 'missing') s.suite.pull_requests = [];
    if (source === 'wrong head') s.suite.head_sha = 'other';
    if (source === 'ambiguous') s.suite.pull_requests.push(original);
    await recover(s.trigger, {
      ...s,
      wait() {
        if (source === 'changed base') {
          original.base = s.pr.base = { ref: 'main', sha: 'd'.repeat(40), repo };
          s.head = original.base.sha;
          s.parents[0].sha = original.base.sha;
        }
      },
      retry(id) {
        s.retry(id);
        s.next.conclusion = 'success';
      },
    });
    deepStrictEqual(s.posts, ['run', 'suite'].includes(source) ? [101] : []);
  }
});

test('the exact PR run title recovers missing associations only on the tested merge and current main', async () => {
  for (const change of [
    null,
    (s) => (s.pr.number = 8),
    (s) => (s.pr.draft = true),
    (s) => delete s.pr.draft,
    (s) => (s.pr.base.repo = { full_name: 'fork/QuireHut' }),
    (s) => (s.pr.head.repo = null),
    (s) => (s.next.repository = { full_name: 'fork/QuireHut' }),
    (s) => (s.next.display_title += ' extra'),
    (s) => s.next.workflow_id++,
    (s) => (s.head = 'e'.repeat(40)),
    (s) => s.parents.reverse(),
    (s) => s.latest++,
    (s) => (s.next.pull_requests = [{ number: 8, head: s.pr.head, base: s.pr.base }]),
  ]) {
    const s = fixture(true);
    s.trigger.display_title = s.next.display_title = 'PR #7 against ' + s.pr.base.sha;
    s.trigger.pull_requests = s.next.pull_requests = [];
    s.next.check_suite_id = 21;
    s.suite = { id: 21, head_sha: run.head_sha, pull_requests: [] };
    let checked = false;
    await recover(s.trigger, {
      ...s,
      wait() {
        if (!checked) {
          checked = true;
          change?.(s);
        }
      },
      retry(id) {
        s.retry(id);
        s.next.conclusion = 'success';
      },
    });
    strictEqual(checked, true);
    deepStrictEqual(s.posts, change ? [] : [101]);
  }
});

test('wrong or ambiguous PR titles cannot replace run associations', async () => {
  const sha = 'b'.repeat(40);
  for (const title of [
    'PR #07 against ' + sha,
    'PR #7 against ' + sha + ' extra',
    'PR #7 against ' + sha.slice(0, 39),
    'PR #7 against ' + 'd'.repeat(40),
    'PR #0 against ' + sha,
    'PR #9007199254740993 against ' + sha,
  ]) {
    const s = fixture(true);
    s.trigger.display_title = s.next.display_title = title;
    s.trigger.pull_requests = s.next.pull_requests = [];
    await recover(s.trigger, { ...s, wait: fail, retry: fail });
  }
});

test('a successful retry ends recovery without recording a second failure', async () => {
  const state = fixture();
  const decisions = await recover(run, {
    ...state,
    retry(id) {
      state.retry(id);
      state.next.conclusion = 'success';
    },
  });
  deepStrictEqual(state.posts, [101]);
  deepStrictEqual(decisions.map(({ attempt, action }) => [attempt, action]), [[1, 'retried']]);
});

test('a timeout on the retry request never claims that the fallback was used', async () => {
  const state = fixture();
  const summary = [];
  await rejects(
    recover(run, {
      ...state,
      summary,
      retry(id) {
        state.posts.push(id);
        throw Error('timeout');
      },
    }),
    /timeout/,
  );
  deepStrictEqual(state.posts, [101]);
  const decision = recorded(summary);
  strictEqual(decision.action, 'unconfirmed');
  strictEqual(decision.fallback_used, false);
});

test('a changed commit, duplicate run, partial response or cancellation during backoff stops recovery', async () => {
  for (const change of [
    (s) => s.latest++,
    (s) => s.extra++,
    (s) => s.next.run_attempt++,
    (s) => (s.next.conclusion = 'cancelled'),
    (s) => (s.head = 'moved'),
    (s) => (s.next.head_repository = { full_name: 'fork/QuireHut' }),
  ]) {
    const state = fixture();
    await recover(run, {
      ...state,
      wait() {
        change(state);
      },
    });
    deepStrictEqual(state.posts, []);
  }
});

test('an outdated pull request or changed merge parents cannot cause a rerun', async () => {
  for (const change of [
    (s) => (s.pr.state = 'closed'),
    (s) => (s.pr.head.sha = 'new'),
    (s) => (s.pr.base = { ref: 'main', sha: 'new' }),
    (s) => (s.pr.head.repo = null),
    (s) => s.parents.reverse(),
    (s) => (s.trigger.pull_requests = s.next.pull_requests = []),
  ]) {
    const state = fixture(true);
    change(state);
    await recover(state.trigger, { ...state, wait: fail, retry: fail });
  }
});

function trial(branch = 'work/fix-mac-release-bundle') {
  const owner = { login: 'golam-sorwar' };
  const trigger = {
    ...run,
    path: '.github/workflows/release.yml',
    conclusion: 'cancelled',
    display_title: 'Try installers',
    actor: owner,
    triggering_actor: owner,
    repository: repo,
    head_branch: branch,
  };
  const stopped = { ...job, name: 'build (macos-15, macos-apple-silicon)' };
  const jobs = [
    stopped,
    { ...passed, name: 'plan' },
    { ...passed, name: 'media', id: 13 },
    { ...passed, name: 'build (ubuntu-24.04, linux-x64)', id: 14 },
    { ...passed, name: 'build-windows (windows-2022, windows-x64)', id: 15 },
    { ...job, name: 'draft', id: 16, conclusion: 'skipped' },
    { ...job, name: 'publish', id: 17, conclusion: 'skipped' },
    { ...passed, name: 'try-linux (ubuntu-24.04, linux-x64)', id: 20 },
    { ...passed, name: 'try-windows (windows-2022, windows-x64)', id: 21 },
  ];
  const artifacts = [
    'media-windows-x64',
    'installer-media-source',
    'installer-linux-x64',
    'installer-windows-x64',
    'tried-linux-x64-attempt-1',
    'engine-log-macos-apple-silicon-attempt-1',
    'tools-linux-x64',
    'tools-windows-x64',
  ].map((name) => ({ name, expired: false, size_in_bytes: 100 }));
  const state = {
    trigger,
    next: { ...trigger },
    head: trigger.head_sha,
    latest: trigger.id,
    partial: 0,
    posts: [],
    jobs,
    artifacts,
    annotations: unavailable(),
    get(path) {
      if (path === 'actions/workflows/recover.yml' || path === 'actions/workflows/release.yml')
        return { path: path.replace('actions/', '.github/'), state: 'active' };
      if (path === 'actions/runs/101') return { ...state.next };
      if (path === 'actions/runs/101/attempts/1/jobs?per_page=100') return { jobs, total_count: jobs.length };
      if (path === 'actions/runs/101/artifacts?per_page=100') return { artifacts, total_count: artifacts.length + state.partial };
      if (path === 'check-runs/10/annotations?per_page=100') return state.annotations;
      if (path === 'git/ref/heads/' + branch) return { object: { sha: state.head } };
      if (
        path ===
        'actions/workflows/release.yml/runs?event=workflow_dispatch&branch=' + encodeURIComponent(branch) + '&per_page=100'
      )
        return { workflow_runs: [{ id: state.latest }] };
      fail('Unexpected trial read ' + path);
    },
    retry(id) {
      state.posts.push(id);
      state.next.run_attempt++;
      state.next.conclusion = 'success';
    },
    wait() {},
  };
  return state;
}

test('an owner trial can recover an unassigned installer job on the current work branch or main', async () => {
  for (const branch of ['work/fix-mac-release-bundle', 'main']) {
    const s = trial(branch);
    const decision = recorded(await recover(s.trigger, s));
    deepStrictEqual(s.posts, [10]);
    strictEqual(decision.from_runner, 'macos-15');
    strictEqual(decision.to_runner, 'macos-15');
    strictEqual(decision.fallback_used, false);
  }
  const windows = trial();
  [windows.jobs[0].name, windows.jobs[4].name] = [windows.jobs[4].name, windows.jobs[0].name];
  windows.artifacts[3].name = 'installer-macos-apple-silicon';
  windows.artifacts.pop();
  windows.jobs.pop();
  await recover(windows.trigger, windows);
  deepStrictEqual(windows.posts, [10]);
});

test('a job that recovery may ignore can neither fail a run nor hold up a check, a draft or a publication', () => {
  for (const file of ['ci', 'release']) {
    const jobs = readFileSync('.github/workflows/' + file + '.yml', 'utf8').split('\njobs:\n')[1].split(/\n(?=  [\w-]+:\n)/);
    for (const text of jobs) {
      const [, name] = text.match(/^\s*([\w-]+):/);
      if (/^caches(?:$|-)/.test(name)) match(text, /\n    continue-on-error: true\n/, name);
      else doesNotMatch(text.match(/\n    needs: .*/)?.[0] ?? '', /\bcaches\b/, name);
    }
  }
});

test('a trial on main is recovered whatever became of its cache clean-up', async () => {
  for (const conclusion of ['success', 'failure', 'skipped']) {
    const s = trial('main');
    s.jobs.push({ ...passed, name: 'caches', id: 18, conclusion }, { ...passed, name: 'caches-build', id: 19, conclusion });
    await recover(s.trigger, s);
    deepStrictEqual(s.posts, [10]);
  }
});

test('media recovery requires the dependent Windows job to have produced no payload', async () => {
  for (const retained of [true, false]) {
    const s = trial();
    [s.jobs[0].name, s.jobs[2].name] = [s.jobs[2].name, s.jobs[0].name];
    s.artifacts[0].name = 'installer-macos-apple-silicon';
    s.artifacts.splice(1, 1);
    if (!retained) {
      s.jobs[4].conclusion = 'skipped';
      s.artifacts.splice(2, 1);
      s.artifacts.pop();
    }
    await recover(s.trigger, s);
    deepStrictEqual(s.posts, retained ? [] : [10]);
  }
});

test('an interrupted trial of an installer is repeated without building the installer again', async () => {
  for (const [at, target] of [
    [7, 'linux'],
    [8, 'windows'],
  ]) {
    const s = trial();
    // The Mac was built, and the machine that should try the other installer never came.
    [s.jobs[0].name, s.jobs[at].name] = [s.jobs[at].name, s.jobs[0].name];
    ok(s.jobs[0].name.startsWith('try-' + target));
    s.artifacts.push({ ...s.artifacts[0], name: 'installer-macos-apple-silicon' });
    await recover(s.trigger, s);
    deepStrictEqual(s.posts, [10]);

    // Without the installer of the build there is nothing to try again.
    const lost = trial();
    [lost.jobs[0].name, lost.jobs[at].name] = [lost.jobs[at].name, lost.jobs[0].name];
    lost.artifacts.push({ ...lost.artifacts[0], name: 'installer-macos-apple-silicon' });
    lost.artifacts.splice(
      lost.artifacts.findIndex((a) => a.name === 'tools-' + target + '-x64'),
      1,
    );
    await recover(lost.trigger, lost);
    deepStrictEqual(lost.posts, []);
  }
  // An installer that does not work is no interruption.
  const release = { ...run, path: '.github/workflows/release.yml' };
  const others = ['draft', 'publish'].map((name, i) => ({ ...job, id: 30 + i, name, conclusion: 'skipped' }));
  const failed = { ...transfer('Install it and try it'), name: 'try-windows (windows-2022, windows-x64)' };
  strictEqual(await planRetry(release, [failed, ...others], log('ETIMEDOUT')), null);
  const download = { ...transfer('Run actions/download-artifact@v8'), name: failed.name };
  strictEqual((await planRetry(release, [download, ...others], log('ECONNRESET')))?.jobId, job.id);
});

test('release events without an owner trial never enter the recovery loop', async () => {
  for (const change of [
    { display_title: 'Prepare private draft' },
    { display_title: 'Promote draft 42' },
    { display_title: 'release' },
    { event: 'pull_request' },
    { actor: { login: 'contributor' } },
    { head_branch: 'feature/test' },
    { head_branch: 'work/../main' },
    { head_repository: { full_name: 'fork/QuireHut' } },
  ])
    await recover({ ...trial().trigger, ...change }, { get: fail, retry: fail, wait: fail });
});

test('owner trial recovery stops when evidence changes or an artifact would collide', async () => {
  for (const change of [
    (s) => (s.next.display_title = 'Prepare private draft'),
    (s) => (s.next.actor = { login: 'other' }),
    (s) => (s.next.triggering_actor = { login: 'other' }),
    (s) => (s.next.head_repository = { full_name: 'fork/QuireHut' }),
    (s) => (s.head = 'moved'),
    (s) => s.latest++,
    (s) => (s.jobs[5].conclusion = 'success'),
    (s) => (s.jobs[6].conclusion = 'success'),
    (s) => s.jobs.splice(5, 1),
    (s) => s.jobs.splice(6, 1),
    (s) => (s.annotations = []),
    (s) => s.annotations.push({ message: 'Cancelled by user' }),
    (s) => s.partial++,
    (s) => (s.artifacts[0].expired = true),
    (s) => s.artifacts.splice(0, 1),
    (s) => s.artifacts.push({ ...s.artifacts[0], name: 'installer-macos-apple-silicon' }),
    (s) => s.artifacts.push({ ...s.artifacts[0], name: 'tried-macos-apple-silicon-attempt-2' }),
    (s) => s.artifacts.push({ ...s.artifacts[0], name: 'engine-log-macos-apple-silicon-attempt-2' }),
  ]) {
    const s = trial();
    let waited = false;
    await recover(s.trigger, {
      ...s,
      wait() {
        waited = true;
        change(s);
      },
    });
    strictEqual(waited, true);
    deepStrictEqual(s.posts, []);
  }
});

test('a language download outage can be followed by two nested Node error stacks', async () => {
  const step = transfer('Prepare PDF, OCR and model files');
  function evidence(status, extra = '', from = 'languages.mjs', caller = 'bundle') {
    const lines = [
      'Error: ara: ' + status,
      '    at ' + caller + ' (file:///home/runner/work/repo/scripts/' + from + ':52:24)',
      'Error: Command failed: node /home/runner/work/repo/scripts/languages.mjs bundle fast /tmp/tessdata ara',
      ...Array(21).fill('    at a caller'),
      extra,
      '##[error]Process completed with exit code 1.',
      '##[group]Run actions/upload-artifact@v7',
      ...Array(24).fill('    diagnostic upload setup'),
    ];
    return log(lines.join('\n2026-01-01T12:00:01.1234567Z '));
  }
  strictEqual((await planRetry(run, [step], evidence(503)))?.jobId, job.id);
  for (const status of [429, 503, 'UND_ERR_SOCKET', 'EAI_AGAIN'])
    strictEqual((await planRetry(run, [step], evidence(status, '', 'languages.mjs', 'languageFile')))?.jobId, job.id);
  for (const get of [evidence(403), evidence(404), evidence(501), evidence(505), evidence(503, 'checksum mismatch'), evidence(503, '', 'other.mjs')])
    strictEqual(await planRetry(run, [step], get), null);
  strictEqual(await planRetry(run, [transfer('Rust tests')], evidence(503)), null);
});

test('both Mac queues can be recovered together only when every cancellation is confirmed', async () => {
  const lint = { ...job, id: 13, name: 'lint (macos-15)' };
  const gate = { ...result, steps: [{ name: 'Require every selected check to succeed', conclusion: 'failure' }] };
  const jobs = [lint, job, passed, gate];
  const notice = { ...capacity, annotation_level: 'notice', message: 'Due to capacity constraints, jobs targeting macOS arm64 runners may experience longer queue times.' };
  const confirmed = () => [capacity, notice];
  deepStrictEqual(await planRetry(run, jobs, confirmed), {
    jobId: 10,
    jobIds: [10, 13],
    delaySeconds: 30,
    reason: 'hosted runners unavailable',
  });
  // A change to the page alone is checked by other jobs, which wait in the same queue.
  const page = { ...lint, name: 'frontend (macos-15)' };
  deepStrictEqual((await planRetry(run, [page, job, gate], confirmed))?.jobIds, [10, 13]);
  strictEqual(await planRetry(run, [{ ...page, name: 'website / verify' }, job, gate], confirmed), null);
  for (const other of [
    { ...lint, runner_id: 45 },
    { ...lint, conclusion: 'failure' },
    { ...lint, id: job.id },
    { ...lint, steps: [{ name: 'Set up job', conclusion: 'cancelled' }] },
  ])
    strictEqual(await planRetry(run, [job, other, gate], confirmed), null);
  strictEqual(await planRetry(run, jobs, (path) => path.startsWith('check-runs/13/') ? [notice] : confirmed()), null);
  strictEqual(await planRetry(run, jobs, () => [...confirmed(), { message: 'Manually cancelled' }]), null);
  strictEqual(await planRetry(run, [job, lint, result], confirmed), null);
  strictEqual(await planRetry(run, [...jobs, { ...passed, id: 16, name: 'preflight', conclusion: 'failure' }], confirmed), null);
  for (const changed of [false, true]) {
    const s = fixture(true);
    let next = lint;
    const posts = [];
    await recover(s.trigger, {
      get(path) {
        if (path.endsWith('/jobs?per_page=100')) return { jobs: [job, next, passed, gate], total_count: 4 };
        if (path.includes('/annotations?')) return confirmed();
        return s.get(path);
      },
      wait() {
        if (changed) next = { ...lint, id: 15 };
      },
      retry: fail,
      retryFailed(id) {
        posts.push(id);
        s.next = { ...run, run_attempt: 2, conclusion: 'success' };
      },
    });
    deepStrictEqual(posts, changed ? [] : [run.id]);
  }
});

const fields = [
  'timestamp_utc', 'workflow', 'run_id', 'job_id', 'run_attempt', 'attempt', 'head_sha', 'pr_number',
  'runner_label', 'runner_id', 'runner_name', 'actual_image_os', 'created_at', 'started_at', 'completed_at',
  'queue_wait_s', 'job_duration_s', 'conclusion', 'classification', 'action', 'reason', 'backoff_s',
  'rerun_scope', 'fallback_used', 'from_runner', 'to_runner',
];
const recorded = (summary) => {
  strictEqual(summary.length, 1);
  for (const field of fields) ok(field in summary[0], field);
  return summary[0];
};

test('CI declines a third attempt and records the exhausted budget', async () => {
  const state = fixture();
  state.trigger = { ...state.trigger, run_attempt: 3 };
  state.next = { ...state.next, run_attempt: 3 };
  const summary = [];
  await recover(state.trigger, { ...state, summary, random: () => 0.5 });
  deepStrictEqual(state.posts, []);
  const decision = recorded(summary);
  strictEqual(decision.action, 'declined');
  strictEqual(decision.reason, 'attempt_budget_exhausted');
  strictEqual(decision.attempt, 3);
});

test('release drafts may be repeated a third time and stop on the fourth attempt', async () => {
  const draft = (n) => [
    { ...job, name: 'build (macos-15, macos-apple-silicon)', run_attempt: n },
    { ...job, id: 70, name: 'draft', conclusion: 'skipped', run_attempt: n },
    { ...job, id: 71, name: 'publish', conclusion: 'skipped', run_attempt: n },
  ];
  const releaseRun = (n) => ({ ...run, path: '.github/workflows/release.yml', run_attempt: n });
  strictEqual((await planRetry(releaseRun(3), draft(3), unavailable))?.delaySeconds, 600);
  strictEqual(await planRetry(releaseRun(4), draft(4), unavailable), null);
  strictEqual(await planRetry({ ...run, run_attempt: 3 }, [{ ...job, run_attempt: 3 }], unavailable), null);
});

test('jitter keeps each pause within a fifth of its base', () => {
  for (const base of [120, 300, 600]) {
    strictEqual(backoffSeconds(base, () => 0), Math.round(base * 0.8));
    strictEqual(backoffSeconds(base, () => 0.5), base);
    strictEqual(backoffSeconds(base, () => 1), Math.round(base * 1.2));
    for (const sample of [0, 0.1, 0.25, 0.5, 0.75, 0.9, 0.999]) {
      const value = backoffSeconds(base, () => sample);
      ok(value >= base * 0.8 && value <= base * 1.2, base + ' ' + value);
    }
  }
});

test('a mixed code and infrastructure failure is declined with a structured reason', async () => {
  const state = fixture();
  const broken = { ...transfer('Rust tests'), id: 43, name: 'test (ubuntu-24.04, true, linux-x64)', runner_id: 8 };
  const summary = [];
  await recover(state.trigger, {
    ...state,
    summary,
    get(path) {
      if (path.endsWith('/jobs?per_page=100')) {
        const jobs = [{ ...job, id: 101 }, broken, passed, result];
        return { jobs, total_count: jobs.length };
      }
      if (path.includes('/annotations?')) return path.includes('/101/') ? unavailable() : [];
      return state.get(path);
    },
    retry: fail,
    retryFailed: fail,
  });
  deepStrictEqual(state.posts, []);
  const decision = recorded(summary);
  strictEqual(decision.action, 'declined');
  strictEqual(decision.reason, 'mixed_code_failure');
  strictEqual(decision.classification, 'mixed');
});

test('cancelling a running Mac job cannot hide a Linux test failure from admission or recovery', async () => {
  const state = fixture(true);
  const mac = { ...job, runner_id: 17, steps: [{ name: 'Rust tests', conclusion: 'cancelled' }] };
  const linux = { ...transfer('Rust tests'), id: 43, name: 'test (ubuntu-24.04, true, linux-x64)', runner_id: 8 };
  const gate = { ...result, steps: [{ name: 'Require every selected check to succeed', conclusion: 'failure' }] };
  for (const jobs of [[mac, linux, gate], [linux, mac, gate]]) {
    const get = (path) => {
      if (path.endsWith('/jobs?per_page=100')) return { jobs, total_count: jobs.length };
      if (path.includes('/annotations?')) return [];
      return state.get(path);
    };
    const kind = await classifyFailure(state.trigger, jobs, get);
    const status = decide({ pull: { mergeable: true }, previous: { kind } });
    const decision = recorded(await recover(state.trigger, { ...state, get, retry: fail, retryFailed: fail }));
    deepStrictEqual({ kind, status }, { kind: 'mixed', status: 'declined_same_sha_code_fail' });
    strictEqual(decision.action, 'declined');
    strictEqual(decision.classification, 'mixed');
    strictEqual(decision.reason, 'mixed_code_failure');
  }
});

test('a user cancellation and a superseded run are declined with a structured reason', async () => {
  for (const [annotations, classification] of [
    [[{ ...capacity, message: 'The operation was canceled.' }], 'cancelled_queued'],
    [[capacity, { ...capacity, message: 'The operation was canceled.' }], 'cancelled_queued'],
    [[{ ...capacity, annotation_level: 'notice' }], 'cancelled_queued'],
    [[{ annotation_level: 'failure', path: '.github', message: 'The run was canceled because a higher priority waiting request exists' }], 'superseded'],
  ]) {
    const state = fixture();
    const trigger = { ...state.trigger, conclusion: 'cancelled' };
    state.next.conclusion = 'cancelled';
    const summary = [];
    await recover(trigger, {
      ...state,
      summary,
      get(path) {
        if (path.includes('/annotations?')) return annotations;
        return state.get(path);
      },
      retry: fail,
    });
    deepStrictEqual(state.posts, []);
    const decision = recorded(summary);
    strictEqual(decision.action, 'declined');
    strictEqual(decision.classification, classification);
    ok(decision.reason);
  }
});

test('a cancellation during a running Mac test is distinct from a queue timeout', async () => {
  const state = fixture();
  state.next.conclusion = 'cancelled';
  const decisions = await recover({ ...run, conclusion: 'cancelled' }, {
    ...state,
    get(path) {
      if (path.endsWith('/jobs?per_page=100')) {
        const step = { name: 'Viewer memory and restart after 600 open and close cycles', conclusion: 'cancelled' };
        return { jobs: [{ ...job, runner_id: 17, steps: [step] }], total_count: 1 };
      }
      if (path.includes('/annotations?')) return [{ ...capacity, message: 'The operation was canceled.' }];
      return state.get(path);
    },
    retry: fail,
  });
  const decision = recorded(decisions);
  strictEqual(decision.action, 'declined');
  strictEqual(decision.classification, 'cancelled_running');
  strictEqual(decision.fallback_used, false);
});

test('a cancelled run is not retried for an internal server error annotation', async () => {
  const cancelled = { ...run, conclusion: 'cancelled' };
  strictEqual(
    await planRetry(cancelled, [job], () => [{ ...capacity, message: 'Internal server error. Correlation ID: abc' }]),
    null,
  );
  strictEqual(await planRetry(cancelled, [job], () => [capacity, { ...capacity, message: 'Internal server error. Correlation ID: abc' }]), null);
});

test('a queued and an assigned cancellation do not lock the commit as broken or permit an automatic retry', async () => {
  const running = {
    ...job,
    id: 32,
    name: 'test (ubuntu-24.04, true, linux-x64)',
    runner_id: 17,
    steps: [{ name: 'Rust tests', conclusion: 'cancelled' }],
  };
  const gate = { ...result, steps: [{ name: 'Require every selected check to succeed', conclusion: 'failure' }] };
  const jobs = [job, running, gate];
  const get = (path) => path.startsWith('check-runs/10/annotations?') ? unavailable() : [];
  strictEqual(await classifyFailure(run, jobs, get), 'infra');
  strictEqual(await planRetry(run, jobs, get), null);
});

function labelRun(id) {
  return { ...run, id, event: 'pull_request', display_title: 'PR #7 against ' + 'b'.repeat(40) };
}

function labelJobs(id) {
  const jobs = [
    { ...job, run_id: id, name: 'scope', conclusion: 'skipped' },
    {
      ...result,
      run_id: id,
      steps: [
        { name: 'Keep a previous green CI result when another label is added', conclusion: 'failure' },
        { name: 'Require every selected check to succeed', conclusion: 'skipped' },
      ],
    },
  ];
  return { jobs, total_count: jobs.length };
}

test('a skipped scope alone cannot authorise recovery past a newer run', async () => {
  const state = fixture(true);
  await recover(state.trigger, {
    ...state,
    get(path) {
      if (path.startsWith('actions/workflows/ci.yml/runs?'))
        return { workflow_runs: [labelRun(202), state.trigger] };
      if (path === 'actions/runs/202/attempts/1/jobs?per_page=100')
        return { jobs: [labelJobs(202).jobs[0]], total_count: 1 };
      return state.get(path);
    },
    retry: fail,
    retryFailed: fail,
  });
  deepStrictEqual(state.posts, []);
});

test('a later preservation run does not make the failed CI run outdated', async () => {
  const state = fixture(true);
  state.latest = 202;
  const summary = [];
  await recover(state.trigger, {
    ...state,
    summary,
    random: () => 0.5,
    get(path) {
      if (path === 'actions/workflows/ci.yml/runs?event=pull_request&branch=ci%2Ftest&per_page=100')
        return { workflow_runs: [labelRun(202), { id: state.trigger.id, run_attempt: 1 }] };
      if (path === 'actions/runs/202/attempts/1/jobs?per_page=100') return labelJobs(202);
      return state.get(path);
    },
    retry(id) {
      state.retry(id);
      state.next.conclusion = 'success';
    },
  });
  deepStrictEqual(state.posts, [101]);
  strictEqual(summary[0].action, 'retried');
});

test('a later real CI run still makes the failed run outdated', async () => {
  const state = fixture(true);
  const summary = [];
  await recover(state.trigger, {
    ...state,
    summary,
    get(path) {
      if (path === 'actions/workflows/ci.yml/runs?event=pull_request&branch=ci%2Ftest&per_page=100')
        return { workflow_runs: [{ id: 303, run_attempt: 1 }, { id: state.trigger.id, run_attempt: 1 }] };
      if (path === 'actions/runs/303/attempts/1/jobs?per_page=100')
        return { jobs: [{ id: 9, name: 'scope', conclusion: 'success' }], total_count: 1 };
      return state.get(path);
    },
    retry: fail,
  });
  deepStrictEqual(state.posts, []);
  strictEqual(recorded(summary).action, 'declined');
});

test('a newer real CI run stays newer when a preservation run follows it', async () => {
  const state = fixture(true);
  const summary = [];
  await recover(state.trigger, {
    ...state,
    summary,
    get(path) {
      if (path === 'actions/workflows/ci.yml/runs?event=pull_request&branch=ci%2Ftest&per_page=100')
        return {
          workflow_runs: [
            labelRun(404),
            { id: 303, run_attempt: 1 },
            { id: state.trigger.id, run_attempt: 1 },
          ],
        };
      if (path === 'actions/runs/404/attempts/1/jobs?per_page=100') return labelJobs(404);
      if (path === 'actions/runs/303/attempts/1/jobs?per_page=100')
        return { jobs: [{ id: 9, name: 'scope', conclusion: 'success' }], total_count: 1 };
      return state.get(path);
    },
    retry: fail,
  });
  deepStrictEqual(state.posts, []);
  strictEqual(recorded(summary).action, 'declined');
});

test('telemetry names the runner the attempt used, and only macOS switches', async () => {
  const first = fixture();
  const summary = [];
  await recover(first.trigger, {
    ...first,
    summary,
    random: () => 0.5,
    retry(id) {
      first.retry(id);
      first.next.conclusion = 'success';
    },
  });
  strictEqual(summary[0].action, 'retried');
  strictEqual(summary[0].from_runner, 'macos-15');
  strictEqual(summary[0].to_runner, 'macos-26');
  strictEqual(summary[0].fallback_used, true);

  const second = fixture();
  second.trigger = { ...second.trigger, run_attempt: 2 };
  second.next = { ...second.next, run_attempt: 2 };
  const later = [];
  await recover(second.trigger, {
    ...second,
    summary: later,
    random: () => 0.5,
    retry(id) {
      second.retry(id);
      second.next.conclusion = 'success';
    },
  });
  strictEqual(later[0].action, 'retried');
  strictEqual(later[0].from_runner, 'macos-26');
  strictEqual(later[0].to_runner, 'macos-26');

  const third = fixture();
  third.trigger = { ...third.trigger, run_attempt: 3 };
  third.next = { ...third.next, run_attempt: 3 };
  const declined = [];
  await recover(third.trigger, { ...third, summary: declined, retry: fail });
  strictEqual(declined[0].action, 'declined');
  strictEqual(declined[0].reason, 'attempt_budget_exhausted');
  strictEqual(declined[0].from_runner, 'macos-26');
});

test('a later Linux attempt stays on ubuntu-24.04', async () => {
  const state = fixture();
  state.trigger = { ...state.trigger, run_attempt: 2 };
  state.next = { ...state.next, run_attempt: 2 };
  const summary = [];
  await recover(state.trigger, {
    ...state,
    summary,
    random: () => 0.5,
    get(path) {
      const page = state.get(path);
      if (path.includes('/jobs?per_page=100'))
        return {
          ...page,
          jobs: page.jobs.map((job) =>
            job.name.startsWith('test (macos') ? { ...job, name: 'test (ubuntu-24.04, true, linux-x64)' } : job,
          ),
        };
      return page;
    },
    retry(id) {
      state.retry(id);
      state.next.conclusion = 'success';
    },
  });
  strictEqual(summary[0].action, 'retried');
  strictEqual(summary[0].from_runner, 'ubuntu-24.04');
  strictEqual(summary[0].to_runner, 'ubuntu-24.04');
  strictEqual(summary[0].fallback_used, false);
});

const stamp = (text) => (path) =>
  path.endsWith('/logs')
    ? text
        .split('\n')
        .map((line, i) => `2026-01-01T12:00:01.${String(i).padStart(3, '0')}0000Z ${line}`)
        .join('\n')
    : [];
const statusOf = (task, state, exit) => `parallel-ci-status phase=1 task="${task}" status=${state} exit=${exit} signal=`;
const combinedStatuses = (programs, tests, browser) =>
  [statusOf('Build the programs', ...programs), statusOf('Build the tests', ...tests), statusOf('Prepare the browser', ...browser)].join('\n');
const runnerSummary = [
  '| Task | Phase | Status | Exit | Signal | Seconds | Log |',
  '| --- | ---: | --- | ---: | --- | ---: | --- |',
  '| Build the programs | 1 | passed | 0 |  | 40.1 | Build-the-programs.log |',
  '| Build the tests | 1 | passed | 0 |  | 38.2 | Build-the-tests.log |',
  '| Prepare the browser | 1 | failed | 1 |  | 95.3 | Prepare-the-browser.log |',
];

test('the combined Linux build step retries a browser download failure only when the builds passed', async () => {
  const step = transfer('Build the programs and prepare the browser');
  const built = combinedStatuses(['passed', 0], ['passed', 0], ['failed', 1]);
  for (const browser of ['npm error code ETIMEDOUT', 'npm error 503 Service Unavailable']) {
    strictEqual((await planRetry(run, [step], stamp(`[Prepare the browser] ${browser}\n${built}`)))?.jobId, job.id, browser);
    strictEqual(await planRetry(run, [step], stamp(`[Prepare the browser] ${browser}`)), null, `missing status / ${browser}`);
    strictEqual(await planRetry(run, [step], stamp(`${browser}\n${built}`)), null, `unprefixed / ${browser}`);
  }
  const failedPrograms = combinedStatuses(['failed', 101], ['blocked', ''], ['passed', 0]);
  strictEqual(
    (await planRetry(run, [step], stamp(`[Build the programs] error: failed to download package with status code: 502\n${failedPrograms}`)))?.jobId,
    job.id,
  );
  strictEqual(await planRetry(run, [step], stamp('error: failed to download package with status code: 502')), null);
});

test('the combined Linux build step fails closed unless the failed task itself ended with a temporary failure', async () => {
  const step = transfer('Build the programs and prepare the browser');
  const built = combinedStatuses(['passed', 0], ['passed', 0], ['failed', 1]);
  // Realistic order: a long browser error, then the runner summary and the status lines.
  const npmError = [
    'npm error code ETIMEDOUT',
    'npm error syscall connect',
    'npm error errno ETIMEDOUT',
    'npm error network request to https://registry.npmjs.org/playwright failed',
    'npm error network This is a problem related to network connectivity.',
    'npm error network In most cases you are behind a proxy or have bad network settings.',
    'npm error network',
    'npm error network If you are behind a proxy, please make sure that the proxy is configured.',
    'npm error A complete log of this run can be found in: /tmp/npm-cache/_logs/debug-0.log',
    'npm error code ETIMEDOUT',
    'npm error errno ETIMEDOUT',
  ].map((line) => `[Prepare the browser] ${line}`);
  const footer = [...runnerSummary, ...built.split('\n'), 'parallel-ci-telemetry {"budget":4}', 'parallel CI: Prepare the browser: failed'];
  strictEqual((await planRetry(run, [step], stamp([...npmError, ...footer].join('\n'))))?.jobId, job.id);

  // A download message from another task does not excuse a deterministic test build failure.
  const testsFailed = combinedStatuses(['passed', 0], ['failed', 101], ['passed', 0]);
  for (const other of ['[Prepare the browser] error: failed to download package', '[Build the programs] error: failed to download package with status code: 502'])
    strictEqual(
      await planRetry(run, [step], stamp(`${other}\n[Build the tests] error[E0308]: mismatched types\n${testsFailed}`)),
      null,
      other,
    );

  // Every failed build must itself end with a transient download failure.
  const bothFailed = combinedStatuses(['failed', 101], ['failed', 101], ['passed', 0]);
  strictEqual(
    await planRetry(
      run,
      [step],
      stamp(
        `[Build the programs] error: failed to download package with status code: 502\n[Build the tests] error: failed to run custom build command for \`ring v0.17.0\`\n${bothFailed}`,
      ),
    ),
    null,
  );
  strictEqual(
    (
      await planRetry(
        run,
        [step],
        stamp(
          `[Build the programs] error: failed to download package with status code: 502\n[Build the tests] error: failed to fetch package with status code: 503\n${bothFailed}`,
        ),
      )
    )?.jobId,
    job.id,
  );

  for (const build of [
    'error: failed to run custom build command for `ring v0.17.0`',
    'error: failed to parse manifest at `/home/runner/work/QuireHut/QuireHut/Cargo.toml`',
  ]) {
    const failedBuild = combinedStatuses(['failed', 101], ['blocked', ''], ['failed', 1]);
    strictEqual(
      await planRetry(run, [step], stamp(`[Build the programs] ${build}\n[Prepare the browser] npm error code ETIMEDOUT\n${failedBuild}`)),
      null,
      build,
    );
  }
  strictEqual(await planRetry(run, [step], stamp('[Prepare the browser] npm error 503 Service Unavailable')), null, 'no status');
  strictEqual(
    await planRetry(
      run,
      [step],
      stamp(`[Build the programs] parallel-ci-status phase=1 task="Build the programs" status=passed exit=0 signal=\n[Prepare the browser] npm error code ETIMEDOUT`),
    ),
    null,
    'prefixed status line',
  );
});

test('disabling recovery or its target during backoff stops the retry before a POST', async () => {
  for (const name of ['ci', 'recover']) {
    const s = fixture();
    const decisions = await recover(s.trigger, {
      ...s,
      get(path) {
        if (s.delays.length && path === 'actions/workflows/' + name + '.yml')
          return { path: '.github/workflows/' + name + '.yml', state: 'disabled_manually' };
        return s.get(path);
      },
    });
    deepStrictEqual(s.posts, []);
    strictEqual(decisions.at(-1).reason, 'workflow_disabled_or_unreadable');
  }
});

// What a Windows machine printed when the PDF engine could not be fetched: curl once, then the download script.
const offline =
  'curl: (35) schannel: next InitializeSecurityContext failed: CRYPT_E_REVOCATION_OFFLINE (0x80092013) - ' +
  'The revocation function was unable to check revocation because the revocation server was offline.';
const refused = (answer = offline, status = 35) =>
  [
    'Downloading https://github.com/bblanchon/pdfium-binaries/releases/download/chromium%2F8218/pdfium-win-x64.tgz',
    answer,
    'node:internal/errors:999',
    '  const err = new Error(message);',
    'Error: Command failed: curl -q --proto =https --proto-redir =https -fsSL --write-out %{http_code} -o vendor\\pdfium-win-x64.tgz.part',
    answer,
    '    at curl (file:///D:/a/QuireHut/QuireHut/scripts/download.mjs:44:22)',
    '    at download (file:///D:/a/QuireHut/QuireHut/scripts/setup.mjs:20:3)',
    `  status: ${status},`,
    '  signal: null,',
    ...Array(40).fill('       99, 117, 114, 108,  58,  32,  40,  51,  53,  41,  32, 115,'),
    '}',
    'Node.js v26.15.1',
    '##[error]Process completed with exit code 1.',
  ].join('\n');
const files = 'Prepare PDF, OCR and model files';

test('a download that Windows refused because the revocation server did not answer is repeated', async () => {
  const windows = { ...transfer(files), name: 'test (windows-2022, false)' };
  deepStrictEqual(await planRetry(run, [windows], stamp(refused())), {
    jobId: job.id,
    delaySeconds: 120,
    reason: 'temporary download or transfer failure',
  });
  // The download script tried three more times and got the same answer each time.
  const tried = [offline, 'Interrupted download. Retrying in 1s (1 of 3).', offline, 'Interrupted download. Retrying in 2s (2 of 3).'];
  strictEqual((await planRetry(run, [windows], stamp(tried.join('\n') + '\n' + refused()))).jobId, job.id);
  // A step that runs curl itself ends with the exit code of curl.
  const direct = offline + '\n##[error]Process completed with exit code 35.';
  strictEqual((await planRetry(run, [transfer('Windows checkers')], stamp(direct))).jobId, job.id);
  // The installer build of a draft fetches the same file in a step of the same name.
  const draft = { ...run, path: '.github/workflows/release.yml' };
  const jobs = [
    { ...transfer(files), name: 'build-windows (windows-2022, windows-x64)' },
    { ...passed, id: 70, name: 'draft', conclusion: 'skipped' },
    { ...passed, id: 71, name: 'publish', conclusion: 'skipped' },
  ];
  strictEqual((await planRetry(draft, jobs, stamp(refused()))).reason, 'temporary download or transfer failure');
});

test('any other answer about a certificate stays final, and so does the same answer in any other place', async () => {
  const step = transfer(files);
  const answer = (code, text) => 'curl: (' + code + ') ' + text;
  for (const [name, text] of [
    ['a withdrawn certificate', refused(offline.replace('CRYPT_E_REVOCATION_OFFLINE (0x80092013)', 'CRYPT_E_REVOKED (0x80092010)'))],
    ['the certificate is revoked', refused(answer(35, 'schannel: next InitializeSecurityContext failed: CRYPT_E_REVOKED (0x80092010) - The certificate is revoked.'))],
    ['an untrusted issuer', refused(answer(35, 'schannel: next InitializeSecurityContext failed: SEC_E_UNTRUSTED_ROOT (0x80090325) - The certificate chain was issued by an authority that is not trusted.'))],
    ['an invalid certificate', refused(answer(60, 'SSL certificate problem: unable to get local issuer certificate'), 60)],
    ['a wrong host name', refused(answer(60, 'schannel: SNI or certificate check failed: SEC_E_WRONG_PRINCIPAL (0x80090322)'), 60)],
    ['another failed handshake', refused(answer(35, 'schannel: next InitializeSecurityContext failed: SEC_E_ILLEGAL_MESSAGE (0x80090326)'))],
    ['words after the answer', refused(offline + ' Repeat this job.')],
    ['words before the answer', refused('warning: ' + offline)],
    ['another exit code', refused(offline, 22)],
    ['a second answer of another kind', answer(22, 'The requested URL returned error: 404') + '\n' + refused()],
    ['a mismatch in the same step', refused() .replace('Node.js v26.15.1', 'checksum mismatch')],
    ['the word certificate in the same step', 'The certificate of the server was not checked\n' + refused()],
    ['no exit of the step', refused().replace('##[error]Process completed with exit code 1.', '')],
    ['the answer after the exit', refused() + '\n' + offline],
    ['an exit code of curl that is not 35', offline + '\n##[error]Process completed with exit code 60.'],
    ['two exits', refused() + '\n##[error]Process completed with exit code 35.'],
  ])
    strictEqual(await planRetry(run, [step], stamp(text)), null, name);

  // The same answer says nothing in a step that compiles, tests, signs or uses an action.
  for (const name of ['Rust tests', 'Build the tests', 'Clippy', 'Sign the Tauri updater package', 'Run actions/checkout@v7', 'Complete workflows in a browser'])
    strictEqual(await planRetry(run, [transfer(name)], stamp(refused())), null, name);
  // Nor when another step failed too, when the job was cancelled or when an annotation names a real fault.
  const second = { ...step, steps: [...step.steps, { ...step.steps[0], name: 'Rust tests' }] };
  strictEqual(await planRetry(run, [second], stamp(refused())), null);
  strictEqual(await planRetry({ ...run, conclusion: 'cancelled' }, [{ ...step, conclusion: 'cancelled' }], stamp(refused())), null);
  const fault = (path) => (path.endsWith('/logs') ? stamp(refused())(path) : [{ annotation_level: 'failure', path: '.github', message: 'invalid signature' }]);
  strictEqual(await planRetry(run, [step], fault), null);
});

const bot = { login: 'github-actions[bot]' };
const person = { login: 'golam-sorwar' };

test('the listener leaves alone an attempt that the release controller started and repeats itself', async () => {
  const decisions = await recover(
    { ...run, actor: bot, triggering_actor: bot },
    { get: () => fail('Nothing is read'), retry: () => fail('Nothing is repeated'), retryFailed: () => fail('Nothing is repeated'), wait: fail },
  );
  deepStrictEqual(
    decisions.map((d) => [d.action, d.reason, d.run_id, d.attempt]),
    [['declined', 'owned_by_release_controller', 101, 1]],
  );
  // The same holds for a later attempt, whether the controller or the owner asked for it.
  for (const triggering_actor of [bot, person]) {
    const later = await recover({ ...run, run_attempt: 2, actor: bot, triggering_actor }, { get: fail, retry: fail, retryFailed: fail, wait: fail });
    strictEqual(later[0].reason, 'owned_by_release_controller');
  }
});

test('a run that a person started still belongs to the listener in every attempt', async () => {
  for (const [actor, triggering_actor] of [
    [person, person],
    // The listener's own request for the next attempt of the owner's run.
    [person, bot],
    [undefined, undefined],
  ]) {
    const state = fixture();
    const trigger = { ...state.trigger, actor, triggering_actor };
    state.next = { ...trigger };
    const decisions = await recover(trigger, state);
    deepStrictEqual(state.posts, [101, 102]);
    ok(decisions.every((d) => d.reason !== 'owned_by_release_controller'));
  }
  // A pull request is never the controller's, whoever is named.
  const state = fixture(true);
  const trigger = { ...state.trigger, actor: bot, triggering_actor: bot };
  state.next = { ...trigger };
  await recover(trigger, state);
  deepStrictEqual(state.posts, [101, 102]);
});

test('recovery never repeats a draft or a promotion, whoever started it and whatever the controller does', async () => {
  const release = { ...run, path: '.github/workflows/release.yml' };
  for (const title of ['Prepare private draft', 'Promote draft 4']) {
    for (const [actor, triggering_actor] of [
      [bot, bot],
      [person, person],
      [person, bot],
    ]) {
      const decisions = await recover(
        { ...release, display_title: title, actor, triggering_actor },
        { get: () => fail('Nothing is read'), retry: () => fail('Nothing is repeated'), retryFailed: () => fail('Nothing is repeated'), wait: fail },
      );
      deepStrictEqual(decisions.map((d) => [d.action, d.reason]), [['declined', 'not_a_recoverable_run']]);
    }
  }
  const workflow = readFileSync('.github/workflows/recover.yml', 'utf8');
  match(workflow, /github\.event\.workflow_run\.display_title == 'Try installers'/);
  match(workflow, /github\.event\.workflow_run\.actor\.login == github\.repository_owner/);
  // It cannot cancel a run or start one. Its two requests repeat jobs of the run that the event names.
  const script = readFileSync('.github/ci-recover.mjs', 'utf8');
  deepStrictEqual([...script.matchAll(/'POST'\)|\/(?:cancel|dispatches)\b/g)].map((m) => m[0]), ["'POST')", "'POST')"]);
  deepStrictEqual([...script.matchAll(/api\(`actions\/(?:jobs|runs)\/\$\{(?:job|run)\}\/([a-z-]+)`, 'POST'\)/g)].map((m) => m[1]), ['rerun', 'rerun-failed-jobs']);
});
