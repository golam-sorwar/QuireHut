import { deepStrictEqual, doesNotMatch, match, ok, strictEqual } from 'node:assert';
import { spawnSync } from 'node:child_process';
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { delimiter, join } from 'node:path';
import { test } from 'node:test';
import { failures, summary } from './ci-result.mjs';

const at = (minute) => `2026-12-29T19:${String(minute).padStart(2, '0')}:00Z`;
let next = 100;
/** A job as the list of a run gives it. The steps are numbered as GitHub numbers them, from 1. */
function job(name, conclusion, steps = [], more = {}) {
  const id = next++;
  return {
    id,
    name,
    conclusion,
    html_url: `https://github.com/golam-sorwar/QuireHut/actions/runs/7/job/${id}`,
    runner_id: 3,
    runner_name: 'GitHub Actions 3',
    completed_at: at(50),
    steps: steps.map(([stepName, result, minute = 10], i) => ({
      name: stepName,
      conclusion: result,
      number: i + 1,
      completed_at: at(minute),
    })),
    ...more,
  };
}
const green = () => [
  job('scope', 'success', [['Repository rules and routing tests', 'success']]),
  job('preflight', 'success', [['Check formatting', 'success']]),
  job('lint (ubuntu-24.04, --features ff-worker/heif)', 'success', [['Clippy', 'success']]),
  job('test (windows-2022, false)', 'success', [['Rust tests', 'success']]),
];
const needs = (results = {}) =>
  Object.fromEntries(
    ['scope', 'website', 'preflight', 'lint-linux', 'lint-windows', 'frontend', 'test'].map((name) => [
      name,
      { result: results[name] ?? (name === 'frontend' ? 'skipped' : 'success') },
    ]),
  );

test('a green run says so in one line', () => {
  strictEqual(summary({ needs: needs(), jobs: green(), gate: 'success' }), '### CI result: every required check passed\n\n');
});

test('the first failure is the step that failed first, with its job, a link to the step and what to do', () => {
  const windows = job('test (windows-2022, false)', 'failure', [
    ['Build the programs', 'success', 20],
    ['Build the tests', 'success', 25],
    ['Rust tests', 'failure', 41],
  ]);
  const lint = job('lint (ubuntu-24.04, --features ff-worker/heif)', 'failure', [
    ['Formatting', 'success', 5],
    ['Clippy', 'failure', 8],
    ['Clippy for the other systems', 'skipped', 8],
  ]);
  const jobs = [
    ...green().slice(0, 2),
    windows,
    lint,
    job('CI result', 'failure', [['Require every selected check to succeed', 'failure']]),
  ];
  deepStrictEqual(
    failures(jobs).map(({ job: found, step }) => [found.name, step.name]),
    [
      [lint.name, 'Clippy'],
      [windows.name, 'Rust tests'],
    ],
  );
  const text = summary({
    needs: needs({ 'lint-linux': 'failure', test: 'failure' }),
    jobs,
    gate: 'failure',
    event: 'workflow_dispatch',
  });
  match(text, /^### CI result: failed\n/);
  match(text, /\| Job \| lint \(ubuntu-24\.04, --features ff-worker\/heif\) \(failure\) \|/);
  match(text, /\| Step \| Clippy \|/);
  ok(text.includes(`| Log | [open the job at this step](${lint.html_url}#step:2:1) |`));
  match(text, /\| Next \| Run `cargo check-all` on that system/);
  // The other failure is named after it, with its own link, and nothing is said twice.
  ok(text.includes(`- [${windows.name} (failure)](${windows.html_url}#step:3:1), step Rust tests`));
  strictEqual(text.split('Rust tests').length, 2);
  match(text, /A fix of the code goes through a new pull request/);
  doesNotMatch(text, /CI result \(failure\)|Require every selected check/);
});

test('a real failure comes before a job that got no machine or was stopped', () => {
  const idle = job('test (macos-15, false, macos-apple-silicon)', 'cancelled', [], {
    runner_id: 0,
    runner_name: '',
    completed_at: at(15),
  });
  const stopped = job('lint (windows-2022)', 'cancelled', [['Clippy', 'cancelled', 12]]);
  const failed = job('test (ubuntu-24.04, true, linux-x64)', 'failure', [['Rust tests', 'failure', 40]]);
  deepStrictEqual(
    failures([idle, stopped, failed]).map(({ kind }) => kind),
    ['step', 'stopped', 'no-runner'],
  );
  const alone = summary({
    needs: needs({ test: 'cancelled' }),
    jobs: [...green().slice(0, 3), idle],
    gate: 'failure',
    event: 'workflow_dispatch',
  });
  match(alone, /\| Job \| test \(macos-15, false, macos-apple-silicon\) \(cancelled\) \|/);
  match(alone, /\| Step \| none started \|/);
  match(alone, /GitHub assigned no machine, so nothing ran\. \*\*Recover interrupted CI\*\* repeats such a job by itself/);
  // The job has no step to point at, so the link opens the job.
  ok(alone.includes(`(${idle.html_url}) |`));
  const cut = summary({ needs: needs({ 'lint-windows': 'cancelled' }), jobs: [stopped], gate: 'failure' });
  match(cut, /The job was stopped before it ended/);
  const late = job('test (windows-2022, false)', 'timed_out', [['Rust tests', 'cancelled', 59]]);
  match(summary({ needs: needs({ test: 'failure' }), jobs: [late], gate: 'failure' }), /The job ran out of time/);
});

test('each kind of step gets advice that fits it', () => {
  const advised = (jobName, stepName) =>
    /\| Next \| (.+) \|\n/.exec(
      summary({ needs: needs({ test: 'failure' }), jobs: [job(jobName, 'failure', [[stepName, 'failure']])], gate: 'failure' }),
    )[1];
  for (const [stepName, expected] of [
    ['Check the title before selecting expensive checks', /Correct the title/],
    ['Decide pull request admission (declined_draft)', /did not accept this request/],
    ['Repository rules and routing tests', /node scripts\/rules\.mjs/],
    ['Verify the release safeguards offline', /scripts\/test-publish\.sh/],
    ['Check formatting', /cargo fmt/],
    ['Formatting', /cargo fmt/],
    ['Check frontend build, tests and formatting', /pnpm build && pnpm test && pnpm format:check/],
    ['Clippy', /cargo check-all/],
    ['Clippy for the other systems', /node scripts\/platform-clippy\.mjs/],
    ['Build the programs', /did not compile/],
    ['Build the programs and prepare the browser', /did not compile/],
    ['Build the tests', /did not compile/],
    ['Rust tests', /table of tasks .* search the log for `FAIL` .* `cargo test --locked -p <crate> <name>`/],
    ['Browser workflows', /table of tasks .* names the workflow\. Run it alone: `node tests\/ui\/run\.mjs <name>`/],
    ['Linux libraries and checkers', /A download or an installation failed/],
    ['Wait for the checkers', /A download or an installation failed/],
    ['Run node scripts/setup.mjs', /A download or an installation failed/],
    ['Run Swatinem/rust-cache@d1527c8f67ef9af357290475d4af4b0fab8f12e0', /A download or an installation failed/],
    ['Something nobody has named yet', /Open the log at the failed step/],
  ])
    match(advised('test (ubuntu-24.04, true, linux-x64)', stepName), expected, stepName);
});

test('a refusal without a failed job shows the results, and an unreadable list still names the checks', () => {
  const skipped = summary({ needs: needs({ 'lint-windows': 'skipped' }), jobs: green(), gate: 'failure' });
  match(skipped, /^### CI result: failed\n/);
  match(skipped, /No job failed, but a check that this run requires did not run/);
  match(skipped, /\| lint-windows \| skipped \|/);
  match(skipped, /\| test \| success \|/);
  for (const jobs of [null, undefined, 'none', [null, 7, {}]]) {
    const text = summary({ needs: needs({ test: 'failure', 'lint-linux': 'cancelled' }), jobs, gate: 'failure' });
    match(text, /These checks did not pass: lint-linux, test\./);
  }
  // A verdict that is not known is never reported as a pass.
  for (const gate of ['', 'failure', 'skipped', 'cancelled', undefined])
    match(summary({ needs: needs(), jobs: green(), gate }), /^### CI result: failed\n/, String(gate));
  match(summary({ needs: needs({ test: 'failure' }), jobs: green(), gate: 'success' }), /^### CI result: failed\n/);
});

test('names from a run cannot break the table or add a link', () => {
  const hostile = job(
    'test | [x](https://example.test) `a`\n<b>',
    'failure',
    [['Rust | tests\n| Next | do nothing |', 'failure']],
    {
      html_url: 'https://example.test/job/1',
    },
  );
  const text = summary({ needs: needs({ test: 'failure' }), jobs: [hostile], gate: 'failure' });
  match(text, /\| Job \| test x \(https:\/\/example\.test\) a b \(failure\) \|/);
  doesNotMatch(text, /\]\(/);
  match(text, /\| Step \| Rust tests Next do nothing \|/);
  // Only a job page of GitHub becomes a link.
  match(text, /\| Log \| see the job in the list on the left \|/);
  strictEqual(text.split('\n').filter((line) => line.startsWith('| Next |')).length, 1);
});

test('the jobs that only clean caches and the deciding job itself are never the failure', () => {
  const jobs = [
    job('caches-tests', 'failure', [['Delete replaced Rust entries', 'failure']]),
    job('CI result', 'failure', [['x', 'failure']]),
  ];
  deepStrictEqual(failures(jobs), []);
  deepStrictEqual(failures([job('test (windows-2022, false)', null, [['Rust tests', null]])]), []);
});

test('the command writes the summary from the jobs of this attempt and never fails the job', (t) => {
  const dir = mkdtempSync(join(tmpdir(), 'ci result '));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  const out = join(dir, 'summary');
  const asked = join(dir, 'asked');
  const failed = job('preflight', 'failure', [['Check formatting', 'failure']]);
  writeFileSync(join(dir, 'jobs.json'), JSON.stringify({ total_count: 1, jobs: [failed] }));
  const run = (gh, env = {}) => {
    writeFileSync(out, '');
    writeFileSync(join(dir, 'gh'), `#!/bin/sh\necho "$*" >> "${asked}"\n${gh}\n`, { mode: 0o700 });
    return spawnSync(process.execPath, ['.github/ci-result.mjs'], {
      env: {
        ...process.env,
        PATH: dir + delimiter + process.env.PATH,
        GITHUB_REPOSITORY: 'golam-sorwar/QuireHut',
        GITHUB_RUN_ID: '7',
        GITHUB_RUN_ATTEMPT: '2',
        GITHUB_STEP_SUMMARY: out,
        CHECKS: JSON.stringify(needs({ preflight: 'failure' })),
        GATE: 'failure',
        EVENT: 'pull_request',
        ...env,
      },
      encoding: 'utf8',
    });
  };
  const good = run(`cat "${join(dir, 'jobs.json')}"`);
  strictEqual(good.status, 0);
  strictEqual(readFileSync(asked, 'utf8'), 'api repos/golam-sorwar/QuireHut/actions/runs/7/attempts/2/jobs?per_page=100\n');
  const text = readFileSync(out, 'utf8');
  match(text, /\| Job \| preflight \(failure\) \|/);
  match(text, /\| Next \| Run `cargo fmt`/);
  match(text, /apply `ci:run` again when the owner asks/);
  // Without the list the checks are still named, and a broken input is a warning, not a failure.
  const blind = run('echo "HTTP 403: secret answer" >&2; exit 1');
  strictEqual(blind.status, 0);
  match(readFileSync(out, 'utf8'), /These checks did not pass: preflight\./);
  doesNotMatch(blind.stdout + blind.stderr, /secret answer/);
  const broken = run('echo "{}"', { CHECKS: '{not json' });
  strictEqual(broken.status, 0);
  strictEqual(readFileSync(out, 'utf8'), '');
  match(broken.stdout, /::warning::The summary of the first failure could not be written/);
});
