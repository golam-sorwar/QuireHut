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

function matchingCiRun(run, sha, base, number) {
  return (
    run?.path === '.github/workflows/ci.yml' &&
    run.event === 'pull_request' &&
    run.head_sha === sha &&
    run.display_title === 'PR #' + number + ' against ' + base
  );
}

function preservationRun(jobs) {
  const scope = (jobs ?? []).filter((job) => job.name === 'scope');
  return scope.length === 1 && scope[0].conclusion === 'skipped';
}

function newestRealCi(runs, sha, base, number, jobsOf) {
  const ordered = [...(runs ?? [])].sort((a, b) => (b.id ?? 0) - (a.id ?? 0));
  for (const run of ordered) {
    if (!matchingCiRun(run, sha, base, number)) continue;
    const jobs = jobsOf(run);
    if (preservationRun(jobs)) continue;
    return { run, jobs };
  }
  return undefined;
}

export function priorGreenCi({ draft, label, sha, base, number, currentRunId, runs, jobs, jobsByRun, checkRuns }) {
  if (draft === true || draft === 'true') return false;
  if (label === 'ci:run') return false;
  assert.match(sha, /^[a-f0-9]{40}$/);
  assert.match(base, /^[a-f0-9]{40}$/);
  assert.match(String(number), /^[1-9]\d*$/);
  const chosen = newestRealCi(runs, sha, base, number, (run) => {
    if (jobsByRun && Object.hasOwn(jobsByRun, run.id)) return jobsByRun[run.id];
    if (jobsByRun && Object.hasOwn(jobsByRun, String(run.id))) return jobsByRun[String(run.id)];
    return jobs;
  });
  if (!chosen || String(chosen.run.id) === String(currentRunId)) return false;
  if (chosen.run.status !== 'completed' || chosen.run.conclusion !== 'success') return false;
  const scope = chosen.jobs.filter((job) => job.name === 'scope');
  const result = chosen.jobs.filter((job) => job.name === 'CI result');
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
    const jobsByRun = {};
    const chosen = newestRealCi(runs, env.SHA, env.BASE, env.PR, (run) => {
      const page = api('actions/runs/' + run.id + '/attempts/' + run.run_attempt + '/jobs?per_page=100');
      assert.equal(page.jobs.length, page.total_count);
      jobsByRun[run.id] = page.jobs;
      return page.jobs;
    });
    if (!chosen) process.exit(1);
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
        jobsByRun,
        checkRuns: checks.check_runs,
      })
        ? 0
        : 1,
    );
  } catch {
    process.exit(1);
  }
}
