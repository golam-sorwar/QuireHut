// Keep a green CI result when a later unrelated label starts a run that does no checks.
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { pathToFileURL } from 'node:url';

const repo = 'golam-sorwar/QuireHut';

function api(path) {
  const output = execFileSync('gh', ['api', 'repos/' + repo + '/' + path], {
    encoding: 'utf8',
    timeout: 60000,
    maxBuffer: 8 << 20,
    stdio: ['pipe', 'pipe', 'inherit'],
  });
  return output && JSON.parse(output);
}

export function priorGreenCi({ draft, label, sha, base, number, currentRunId, runs, jobs, checkRuns }) {
  if (draft === true || draft === 'true') return false;
  if (label === 'ci:run') return false;
  assert.match(sha, /^[a-f0-9]{40}$/);
  assert.match(base, /^[a-f0-9]{40}$/);
  assert.match(String(number), /^[1-9]\d*$/);
  const title = 'PR #' + number + ' against ' + base;
  const prior = (runs ?? []).find(
    (run) =>
      String(run.id) !== String(currentRunId) &&
      run.path === '.github/workflows/ci.yml' &&
      run.event === 'pull_request' &&
      run.head_sha === sha &&
      run.display_title === title &&
      run.status === 'completed' &&
      run.conclusion === 'success',
  );
  if (!prior) return false;
  const list = jobs ?? [];
  const scope = list.filter((job) => job.name === 'scope');
  const result = list.filter((job) => job.name === 'CI result');
  if (scope.length !== 1 || scope[0].conclusion !== 'success') return false;
  if (result.length !== 1 || result[0].conclusion !== 'success' || result[0].head_sha !== sha) return false;
  const checks = (checkRuns ?? []).filter((check) => check.name === 'CI result' && check.head_sha === sha);
  return checks.some((check) => check.conclusion === 'success' && check.status !== 'in_progress');
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const env = process.env;
  try {
    assert.equal(env.GITHUB_REPOSITORY, repo);
    if (env.DRAFT === 'true' || env.LABEL === 'ci:run') process.exit(1);
    const runs = api(
      'actions/workflows/ci.yml/runs?event=pull_request&head_sha=' + env.SHA + '&per_page=10',
    ).workflow_runs;
    const prior = runs.find(
      (run) =>
        String(run.id) !== String(env.GITHUB_RUN_ID) &&
        run.path === '.github/workflows/ci.yml' &&
        run.event === 'pull_request' &&
        run.display_title === 'PR #' + env.PR + ' against ' + env.BASE &&
        run.head_sha === env.SHA &&
        run.status === 'completed' &&
        run.conclusion === 'success',
    );
    if (!prior) process.exit(1);
    const jobs = api('actions/runs/' + prior.id + '/attempts/' + prior.run_attempt + '/jobs?per_page=100');
    assert.equal(jobs.jobs.length, jobs.total_count);
    const checks = api('commits/' + env.SHA + '/check-runs?per_page=100');
    assert.equal(checks.check_runs.length, checks.total_count);
    process.exit(
      priorGreenCi({
        draft: env.DRAFT,
        label: env.LABEL,
        sha: env.SHA,
        base: env.BASE,
        number: env.PR,
        currentRunId: env.GITHUB_RUN_ID,
        runs,
        jobs: jobs.jobs,
        checkRuns: checks.check_runs,
      })
        ? 0
        : 1,
    );
  } catch {
    process.exit(1);
  }
}
