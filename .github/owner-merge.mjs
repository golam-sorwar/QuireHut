// Read only GitHub metadata. Never check out a proposed change with a write token.
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { setTimeout as sleep } from 'node:timers/promises';
import { pathToFileURL } from 'node:url';

export const repo = 'golam-sorwar/QuireHut';
export const owner = 'golam-sorwar';
const live = new Set(['queued', 'in_progress', 'waiting', 'pending', 'requested']);
const blocked = new Set(['skipped', 'pending', 'cancelled', 'neutral', 'failure', 'timed_out', 'action_required', 'stale']);

export function gh(...args) {
  return execFileSync('gh', args, { encoding: 'utf8', timeout: 60000, maxBuffer: 8 << 20, stdio: ['pipe', 'pipe', 'inherit'] });
}
export function api(path, body, method = body ? 'POST' : 'GET') {
  const args = ['api', 'repos/' + repo + '/' + path, '--method', method];
  if (body) args.push('--input', '-');
  const output = execFileSync('gh', args, {
    input: JSON.stringify(body),
    encoding: 'utf8',
    timeout: 60000,
    maxBuffer: 8 << 20,
    stdio: ['pipe', 'pipe', 'inherit'],
  });
  return output && JSON.parse(output);
}

export function emergencyOverride(actor, triggering, override, reason) {
  const requested = override === true || override === 'true';
  if (!requested) return false;
  assert.equal(actor, owner, 'Only the owner may override a release freeze.');
  assert.equal(triggering, owner, 'Only the owner may override a release freeze.');
  assert.equal(typeof reason, 'string');
  assert(reason.trim(), 'An emergency override needs a reason.');
  return true;
}

export function metadataBranch(ref) {
  return /^work\/downloads-v\d+\.\d+\.\d+$/.test(ref ?? '');
}

export function completeRuns(page) {
  assert(Array.isArray(page?.workflow_runs));
  assert(Number.isSafeInteger(page.total_count) && page.total_count <= page.workflow_runs.length, 'Incomplete workflow runs');
  assert(page.workflow_runs.length < 100, 'Incomplete workflow runs');
  return page.workflow_runs;
}

export function completeReleases(releases) {
  assert(Array.isArray(releases) && releases.length < 100, 'Incomplete release history');
  return releases;
}

export function releaseFrozen({
  prepareRuns = [],
  releaseRuns = [],
  releases = [],
  allowReleaseRunId,
  metadata = false,
} = {}) {
  const allowed =
    metadata && /^[1-9]\d*$/.test(String(allowReleaseRunId ?? '')) ? String(allowReleaseRunId) : '';
  if (
    prepareRuns.some(
      (run) =>
        live.has(run.status) &&
        !(
          allowed &&
          String(run.id) === allowed &&
          run.path === '.github/workflows/prepare-release.yml'
        ),
    )
  )
    return true;
  if (releaseRuns.some((run) => live.has(run.status) && run.display_title !== 'Try installers')) return true;
  return releases.some((release) => release.draft === true);
}

export function currentCiResult(checkRuns, sha) {
  assert.match(sha, /^[a-f0-9]{40}$/);
  const found = [...checkRuns]
    .filter((check) => check.name === 'CI result' && check.head_sha === sha)
    .sort((a, b) => (b.id ?? 0) - (a.id ?? 0));
  if (found.length === 0) return false;
  const latest = found[0];
  if (latest.status && latest.status !== 'completed') return false;
  if (blocked.has(latest.conclusion) || latest.conclusion !== 'success') return false;
  return true;
}

export function matchingCiRun(run, sha, base, number) {
  assert.match(sha, /^[a-f0-9]{40}$/);
  assert.match(base, /^[a-f0-9]{40}$/);
  return (
    run?.path === '.github/workflows/ci.yml' &&
    run.event === 'pull_request' &&
    run.head_sha === sha &&
    run.display_title === 'PR #' + number + ' against ' + base
  );
}

export function preservationRun(jobs) {
  const scope = (jobs ?? []).filter((job) => job.name === 'scope');
  return scope.length === 1 && scope[0].conclusion === 'skipped';
}

export function newestRealCi(runs, sha, base, number, jobsOf) {
  const ordered = [...(runs ?? [])].sort((a, b) => (b.id ?? 0) - (a.id ?? 0));
  for (const run of ordered) {
    if (!matchingCiRun(run, sha, base, number)) continue;
    const jobs = jobsOf(run);
    if (preservationRun(jobs)) continue;
    return { run, jobs };
  }
  return undefined;
}

export function selectCiRun(runs, sha, base, number) {
  return (runs ?? []).find((run) => matchingCiRun(run, sha, base, number) && run.conclusion !== 'skipped');
}

export function eligible(pr, sha, base, decision, run, jobs) {
  assert.match(sha, /^[a-f0-9]{40}$/);
  assert.match(base, /^[a-f0-9]{40}$/);
  assert(Number.isSafeInteger(pr.number) && pr.number > 0);
  assert.equal(pr.user.login, owner);
  assert.equal(pr.user.type, 'User');
  assert.equal(pr.head.repo.full_name, repo);
  assert.equal(pr.base.repo.full_name, repo);
  assert.match(pr.head.ref, /^work\/[a-zA-Z0-9._/-]+$/);
  assert.equal(pr.head.sha, sha);
  assert.equal(pr.base.sha, base);
  assert.equal(pr.base.ref, 'main');
  assert.equal(pr.state, 'open');
  assert.equal(pr.draft, false);
  assert.equal(decision.headRefOid, sha);
  assert.equal(decision.baseRefOid, base);
  if (decision.mergeStateStatus !== 'CLEAN' || pr.mergeable !== true) return false;
  // GitHub returns an explicit null when no review is required. A missing field must stop the merge.
  if (decision.reviewDecision !== 'APPROVED' && decision.reviewDecision !== null) return false;
  if (
    run?.path !== '.github/workflows/ci.yml' ||
    run.head_repository.full_name !== repo ||
    run.display_title !== 'PR #' + pr.number + ' against ' + base ||
    run.status !== 'completed' ||
    run.head_sha !== sha ||
    run.event !== 'pull_request' ||
    run.head_branch !== pr.head.ref ||
    run.conclusion !== 'success'
  )
    return false;
  const checks = jobs.filter((j) => j.name === 'CI result');
  if (
    checks.length !== 1 ||
    checks[0].run_id !== run.id ||
    checks[0].run_attempt !== run.run_attempt ||
    checks[0].head_sha !== sha ||
    checks[0].conclusion !== 'success'
  )
    return false;
  if (checks[0].status && checks[0].status !== 'completed') return false;
  return jobs.every((job) => {
    if (job.name === 'CI result') return job.conclusion === 'success';
    if (job.status && job.status !== 'completed') return false;
    return !blocked.has(job.conclusion) || job.conclusion === 'skipped';
  });
}

// GitHub normally appends the PR number after the checked subject. Supply
// the final title ourselves so production CI sees a subject that still fits.
export function squashTitle(title, number) {
  assert(Number.isSafeInteger(number) && number > 0);
  assert(typeof title === 'string' && !/[\r\n]/.test(title));
  const subject = title.trim();
  assert(subject && subject.length <= 72 && !subject.endsWith('.') && !/^[a-z]+(\([^)]*\))?!?: /.test(subject),
    'Choose a plain PR title of at most 72 characters before merging.');
  const suffix = ' (#' + number + ')';
  return subject.endsWith(suffix) || subject.length + suffix.length > 72 ? subject : subject + suffix;
}

function workflowRuns(workflow) {
  const runs = [];
  for (const status of live) {
    runs.push(
      ...completeRuns(api('actions/workflows/' + workflow + '/runs?status=' + status + '&per_page=100')),
    );
  }
  return runs;
}

export function currentFreeze({ allowReleaseRunId, headRef } = {}) {
  return releaseFrozen({
    prepareRuns: workflowRuns('prepare-release.yml'),
    releaseRuns: workflowRuns('release.yml'),
    releases: completeReleases(api('releases?per_page=100')),
    allowReleaseRunId,
    metadata: metadataBranch(headRef),
  });
}

export async function merge(number, sha, base, auto = true, polls = 120, options = {}) {
  assert.match(String(number), /^[1-9]\d*$/);
  const override = emergencyOverride(options.actor, options.triggering, options.override ?? false, options.reason ?? '');
  const path = 'pulls/' + number;
  for (let i = 0; i < polls; i++) {
    if (i) await sleep(45000);
    const pr = api(path);
    assert.equal(String(pr.number), String(number));
    assert.equal(pr.head.sha, sha);
    if (pr.merged) return pr.merge_commit_sha;
    assert.equal(pr.state, 'open');
    if (!auto) continue;
    const freeze = { allowReleaseRunId: options.allowReleaseRunId, headRef: pr.head.ref };
    if (!override && currentFreeze(freeze)) continue;
    const decision = JSON.parse(
      gh(
        'api',
        'graphql',
        '-F',
        'pr=' + number,
        '-f',
        'query=query($pr:Int!){repository(owner:"golam-sorwar",name:"QuireHut"){pullRequest(number:$pr){headRefOid baseRefOid mergeStateStatus reviewDecision}}}',
      ),
    ).data.repository.pullRequest;
    const runs = api('actions/workflows/ci.yml/runs?event=pull_request&head_sha=' + sha + '&per_page=10').workflow_runs;
    const chosen = newestRealCi(runs, sha, base, Number(number), (candidate) => {
      const page = api('actions/runs/' + candidate.id + '/attempts/' + candidate.run_attempt + '/jobs?per_page=100');
      assert.equal(page.jobs.length, page.total_count);
      return page.jobs;
    });
    if (!chosen) continue;
    const { run, jobs } = chosen;
    if (run.conclusion !== 'success') continue;
    if (!jobs.some((job) => job.name === 'scope' && job.conclusion === 'success')) continue;
    if (!eligible(pr, sha, base, decision, run, jobs)) continue;
    const checkRuns = api('commits/' + sha + '/check-runs?per_page=100').check_runs;
    if (!currentCiResult(checkRuns, sha)) continue;
    const commits = api(path + '/commits?per_page=100');
    assert(
      commits.length === pr.commits &&
        commits.length &&
        commits.every((c) => c.author?.login === owner && c.committer?.login !== 'dependabot[bot]'),
    );
    assert.equal(api('commits/main').sha, base);
    if (!override && currentFreeze(freeze)) continue;
    const latest = api(path);
    assert.equal(latest.head.sha, sha);
    assert.equal(latest.base.sha, base);
    const commit_title = squashTitle(pr.title, pr.number);
    const result = api(path + '/merge', { sha, merge_method: 'squash', commit_title }, 'PUT');
    assert.equal(result.merged, true);
    assert.equal(api(path).merge_commit_sha, result.sha);
    return result.sha;
  }
  throw new Error('Waiting for review, required checks or merge of PR #' + number + '. No rule was bypassed.');
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const env = process.env;
  assert.equal(env.GITHUB_ACTOR, owner);
  assert.equal(env.GITHUB_TRIGGERING_ACTOR, owner);
  assert.equal(env.GITHUB_REPOSITORY, repo);
  assert.equal(env.GITHUB_REF, 'refs/heads/main');
  assert.equal(env.GITHUB_EVENT_NAME, 'workflow_dispatch');
  const sha = await merge(env.PR_NUMBER, env.PR_HEAD, env.GITHUB_SHA, true, 120, {
    actor: env.GITHUB_ACTOR,
    triggering: env.GITHUB_TRIGGERING_ACTOR,
    override: env.EMERGENCY_OVERRIDE,
    reason: env.OVERRIDE_REASON,
  });
  console.log('Merged ' + sha);
  // A merge by GITHUB_TOKEN does not emit a Pages push run.
  const info = api('commits/' + sha);
  if (
    info.files.some((f) =>
      [f.filename, f.previous_filename].some((path) => /^(docs\/|\.github\/workflows\/(pages|site)\.yml$)/.test(path)),
    )
  ) {
    await sleep(15000);
    if (!api('actions/workflows/pages.yml/runs?head_sha=' + sha).total_count && api('commits/main').sha === sha)
      api('actions/workflows/pages.yml/dispatches', { ref: 'main' });
  }
}
