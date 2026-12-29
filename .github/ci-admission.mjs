// Decides whether a requested pull request CI run should start the expensive jobs.
//
// The decision applies only to a first attempt of a pull request run that the label ci:run requested.
// Later attempts, reruns and manual runs on main are always admitted. A refusal fails the scope job, and the
// name of the failed step, "Decide pull request admission (<status>)", tells a later request that the earlier
// run was refused at admission and did not fail in the code.
import { appendFileSync, readFileSync } from 'node:fs';
import { classifyFailure } from './ci-recover.mjs';
import { pathToFileURL } from 'node:url';

export const stepPrefix = 'Decide pull request admission';
const dependency = /^\s*depends-on:\s*#(\d+)\s*$/gim;

/** Whether this run is a fresh request that admission control may refuse. */
export function applies(env) {
  return (
    env.GITHUB_EVENT_NAME === 'pull_request' &&
    String(env.GITHUB_RUN_ATTEMPT ?? '1') === '1' &&
    env.EVENT_ACTION === 'labeled' &&
    env.EVENT_LABEL === 'ci:run'
  );
}

export function dependencies(body) {
  return [...String(body ?? '').matchAll(dependency)].map((m) => Number(m[1]));
}

/**
 * Pure decision from facts that were already read.
 * `pull` is the live pull request, or null when it could not be read.
 * `blockers` are the pull requests named by Depends-on, each { number, merged, readable }.
 * `previous` is the newest earlier real CI run of the same head and base, as
 * { conclusion, admissionRefused } or null when there is none, or 'unreadable'.
 */
export function decide({ pull, blockers = [], previous = null }) {
  if (!pull) return 'declined_mergeability_pending';
  if (pull.draft === true) return 'declined_draft';
  if (pull.mergeable === false || pull.mergeable_state === 'dirty') return 'declined_dirty';
  if (pull.mergeable !== true) return 'declined_mergeability_pending';
  if (blockers.some((b) => !b.readable || b.merged !== true)) return 'declined_depends_on';
  if (previous === 'unreadable') return 'declined_history_unreadable';
  // Only the newest earlier real result counts. Infrastructure failures, timeouts without a failed step,
  // admission refusals and cancelled runs do not lock the commit.
  if (previous && ['code', 'mixed'].includes(previous.kind)) return 'declined_same_sha_code_fail';
  return 'admitted';
}

async function api(path, env, fetcher) {
  const response = await fetcher(`https://api.github.com/repos/${env.GITHUB_REPOSITORY}${path}`, {
    headers: {
      accept: 'application/vnd.github+json',
      ...(env.GH_TOKEN ? { authorization: `Bearer ${env.GH_TOKEN}` } : {}),
    },
  });
  if (!response.ok) throw new Error(`${path} answered ${response.status}`);
  return response.json();
}

const pause = (ms) => new Promise((resolve) => setTimeout(resolve, ms));

/** Reads the pull request, retrying briefly while GitHub is still computing whether it can merge. */
export async function readPull(number, env, fetcher = fetch, wait = pause) {
  let pull = null;
  for (let attempt = 0; attempt < 3; attempt++) {
    try {
      pull = await api(`/pulls/${number}`, env, fetcher);
    } catch {
      pull = null;
    }
    if (pull && pull.mergeable !== null && pull.mergeable !== undefined) return pull;
    if (pull && (pull.mergeable === false || pull.mergeable_state === 'dirty')) return pull;
    if (attempt < 2) await wait(2000);
  }
  return pull;
}

async function readBlockers(body, env, fetcher) {
  const blockers = [];
  for (const number of dependencies(body)) {
    try {
      const other = await api(`/pulls/${number}`, env, fetcher);
      blockers.push({ number, merged: other.merged === true || Boolean(other.merged_at), readable: true });
    } catch {
      blockers.push({ number, merged: false, readable: false });
    }
  }
  return blockers;
}

// An unrelated label asks only whether there is already a green result to keep.
// The job also runs on drafts, so a skipped scope alone cannot identify that case.
function preservationOnly(run, jobs) {
  const scope = jobs.filter((job) => job.name === 'scope');
  const gates = jobs.filter((job) => job.name === 'CI result');
  if (scope.length !== 1 || gates.length !== 1 || !['success', 'failure'].includes(run.conclusion)) return false;
  const [gate] = gates;
  if (gate.conclusion !== run.conclusion || !Array.isArray(gate.steps)) return false;
  const preserved = gate.steps.filter((step) => step.name === 'Keep a previous green CI result when another label is added');
  const required = gate.steps.filter((step) => step.name === 'Require every selected check to succeed');
  return (
    preserved.length === 1 &&
    preserved[0].conclusion === gate.conclusion &&
    required.length === 1 &&
    required[0].conclusion === 'skipped' &&
    gate.steps.every((step) => step === preserved[0] || ['success', 'skipped'].includes(step.conclusion)) &&
    jobs.every(
      (job) =>
        job.run_id === run.id &&
        job.run_attempt === run.run_attempt &&
        job.head_sha === run.head_sha &&
        job.status === 'completed' &&
        (job === gate || job.conclusion === 'skipped'),
    )
  );
}

/**
 * The newest earlier real CI result for the same pull request head and base. Completed runs are read from
 * newest to oldest, passing over admission refusals and cancelled runs, until a run that decided something.
 * Returns { kind } with kind 'success', 'code', 'mixed', 'infra' or 'timed_out', null when there is none,
 * or 'unreadable' when the runs or their jobs cannot be read.
 */
export async function readPrevious(event, env, fetcher = fetch) {
  try {
    const head = event.pull_request.head.sha;
    const base = event.pull_request.base.sha;
    const number = event.pull_request.number;
    const list = await api(`/actions/workflows/ci.yml/runs?event=pull_request&head_sha=${head}&per_page=100`, env, fetcher);
    const runs = (list.workflow_runs ?? [])
      .filter((run) => String(run.id) !== String(env.GITHUB_RUN_ID))
      .filter((run) => run.status === 'completed')
      .filter((run) => run.display_title === `PR #${number} against ${base}`)
      .filter((run) => run.conclusion !== 'skipped' && run.conclusion !== 'action_required')
      .sort((a, b) => b.id - a.id);
    const get = async (path) => {
      const response = await fetcher(`https://api.github.com/repos/${env.GITHUB_REPOSITORY}/${path}`, {
        headers: {
          accept: 'application/vnd.github+json',
          ...(env.GH_TOKEN ? { authorization: `Bearer ${env.GH_TOKEN}` } : {}),
        },
      });
      if (!response.ok) throw new Error(`${path} answered ${response.status}`);
      return path.endsWith('/logs') ? response.text() : response.json();
    };
    for (const run of runs) {
      if (run.conclusion === 'cancelled') continue;
      const page = await api(`/actions/runs/${run.id}/attempts/${run.run_attempt ?? 1}/jobs?per_page=100`, env, fetcher);
      const jobs = page.jobs;
      if (!Array.isArray(jobs) || jobs.length !== page.total_count) return 'unreadable';
      if (jobs.some((job) => job.name === 'scope' && job.conclusion === 'skipped')) {
        if (run.head_sha !== head || !preservationOnly(run, jobs)) return 'unreadable';
        continue;
      }
      const admissionRefused = jobs.some(
        (job) =>
          job.name === 'scope' &&
          (job.steps ?? []).some(
            (step) =>
              step.conclusion === 'failure' &&
              (step.name === 'Check the title before selecting expensive checks' ||
                String(step.name).startsWith(`${stepPrefix} (declined_`)),
          ),
      );
      if (admissionRefused) continue;
      if (run.conclusion === 'success') return { kind: 'success' };
      const kind = await classifyFailure(run, jobs, get);
      if (kind === 'unreadable') return 'unreadable';
      return { kind };
    }
    return null;
  } catch {
    return 'unreadable';
  }
}

export async function admission(env = process.env, fetcher = fetch, wait = pause) {
  if (!applies(env)) return { status: 'admitted', applied: false };
  const event = JSON.parse(readFileSync(env.GITHUB_EVENT_PATH, 'utf8'));
  const pull = await readPull(event.pull_request.number, env, fetcher, wait);
  const blockers = pull ? await readBlockers(pull.body, env, fetcher) : [];
  const previous = await readPrevious(event, env, fetcher);
  return { status: decide({ pull, blockers, previous }), applied: true };
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  let result;
  try {
    result = await admission();
  } catch {
    result = { status: applies(process.env) ? 'declined_mergeability_pending' : 'admitted', applied: applies(process.env) };
  }
  const line = JSON.stringify({ admission_status: result.status, admission_applied: result.applied });
  console.log(line);
  if (process.env.GITHUB_STEP_SUMMARY) appendFileSync(process.env.GITHUB_STEP_SUMMARY, `\`${line}\`\n`);
  if (process.env.GITHUB_OUTPUT) appendFileSync(process.env.GITHUB_OUTPUT, `admission_status=${result.status}\n`);
  if (process.env.GITHUB_ENV) appendFileSync(process.env.GITHUB_ENV, `ADMISSION_STATUS=${result.status}\n`);
  if (result.status !== 'admitted') {
    console.error(`This request does not start CI: ${result.status}.`);
    process.exitCode = 1;
  }
}
