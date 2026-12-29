// Treat run metadata, annotations and logs as data only. No PR files or artifacts enter this job.
import { requireActive } from './automation.mjs';
import { execFileSync } from 'node:child_process';
import { readFileSync } from 'node:fs';
import { setTimeout as sleep } from 'node:timers/promises';
import { fileURLToPath } from 'node:url';
import { readJobLog } from './job-log.mjs';

const repo = 'golam-sorwar/QuireHut';
const ci = '.github/workflows/ci.yml';
const release = '.github/workflows/release.yml';
const owner = repo.split('/')[0];
// One commit is repeated at most twice by CI, so a CI run stops after its third attempt.
// The release controller keeps three repetitions, which is four attempts.
const retries = { ci: 2, release: 3 };
const delays = [120, 300, 600];
// GitHub gives up on a job only after it queued for a quarter of an hour, so a long pause adds nothing but time.
// The last request keeps its full pause, to outlast a longer shortage.
const queueDelays = [30, 120, 600];
// A pause moves by up to a fifth either way, so runs that stopped together do not ask again together.
const jitter = 0.2;
export function backoffSeconds(seconds, random = Math.random) {
  const spread = (random() * 2 - 1) * jitter;
  return Math.round(seconds * (1 + Math.max(-jitter, Math.min(jitter, spread))));
}
const noRunner = 'hosted runner unavailable';
// A run keeps the actor that started it in every later attempt.
const byWorkflowToken = (run) => run.actor?.login === 'github-actions[bot]';
// Jobs that delete old caches change neither a verdict nor an installer, and no other job may need them.
const cleanup = /^caches(?:$|[ -])/;
const id = (n) => Number.isSafeInteger(n) && n > 0;
const interruptedRun = (run) => run.conclusion === 'failure' || run.conclusion === 'cancelled';
const never = [
  /\bcancel(?:l?ed|l?ing|l?ation)?\b|superseded|signature|checksum|digest mismatch|integrity check|certificate|differs from the published file/i,
  /unauthori[sz]ed|forbidden|permission denied|expired artifact|artifact .{0,120}(?:expired|not found|already exists)/i,
  /test result: FAILED|error\[E\d+\]|could not compile|failed to compile|lockfile is not up to date|ERR_PNPM_OUTDATED/i,
];
const unsafe = (text) => never.some((pattern) => pattern.test(text));
const runnerFailure = /^The (?:hosted )?runner .* lost communication with the server\b|^An internal server error occurred\b/i;
const transfer = new Set([
  'Set up job',
  'Test runner',
  'Compiler tools',
  'Windows checkers',
  'Linux libraries and checkers',
  'macOS libraries and checkers',
  'Python packages the tests use',
  'Install desktop dependencies before listing tests',
  'Prepare PDF, OCR and model files',
  'Prepare the two local models exercised by integration tests',
  'Run node scripts/setup.mjs',
  'Run pnpm install --frozen-lockfile',
  'Install Mac tools for compiling FFmpeg',
]);
// These are installed in the background. When one fails, the step that waits for it fails as well.
const background = new Set(['Windows checkers', 'macOS libraries and checkers']);
const install = /^Run (?:rustup toolchain install|sudo apt-get|choco install) /;
const action = /^Run (?:actions\/(?:checkout|setup-node|setup-python|upload-artifact|download-artifact)|pnpm\/action-setup)@/;
const interrupted =
  /(?:ECONNRESET|ETIMEDOUT|EAI_AGAIN|Connection (?:timed out|reset by peer)|Temporary failure (?:in name resolution|resolving)|curl: \((?:6|7|28|52|56)\)|(?:HTTP(?:\/\S+)?|status(?: code)?|error|response|returned)[: ]+(?:429|50[0234])\b|502 Bad Gateway|503 Service Unavailable|504 Gateway Timeout)/i;

const acquired = 'The job was not acquired by Runner of type hosted even after multiple attempts';

// Windows could not reach the server that says whether a certificate was withdrawn, so curl refused the
// connection and received nothing. The check stays on and a later attempt asks again. Only this exact answer
// with exit code 35 counts. A withdrawn, expired or untrusted certificate is reported in other words and stays final.
const revocationOffline =
  'curl: (35) schannel: next InitializeSecurityContext failed: CRYPT_E_REVOCATION_OFFLINE (0x80092013) - ' +
  'The revocation function was unable to check revocation because the revocation server was offline.';
function revocationUnanswered(lines) {
  const text = lines.map((line) => line.replace(/^\S+ /, ''));
  const answers = text.filter((line) => /^curl: \(\d+\)/.test(line));
  if (!answers.length || answers.some((line) => line !== revocationOffline)) return false;
  // Either the step ran curl itself, or the download script reports the exit code of its last try.
  const last = text.lastIndexOf(revocationOffline);
  const exits = text.filter((line) => /^##\[error\]Process completed with exit code \d+\.$/.test(line));
  if (exits.length !== 1 || text.indexOf(exits[0]) < last) return false;
  return exits[0] === '##[error]Process completed with exit code 35.' || text.slice(last + 1).includes('  status: 35,');
}

// The recovery decision and its report need the same evidence, including when the final gate failed.
function confirmedCapacity(notes) {
  const failures = notes.filter((a) => a.annotation_level === 'failure' && a.path === '.github' && a.message === acquired);
  return (
    notes.length < 100 &&
    failures.length === 1 &&
    notes.every((a) =>
      a === failures[0] || (a.annotation_level === 'notice' && /^Due to capacity constraints,/.test(a.message)),
    )
  );
}

async function cause(job, get, cancelled) {
  const annotations = await get(`check-runs/${job.id}/annotations?per_page=100`);
  if (!Array.isArray(annotations) || annotations.length >= 100 || annotations.some((a) => unsafe(a.message) || unsafe(a.title)))
    return null;
  const failures = annotations.filter((a) => a.annotation_level === 'failure' && a.path === '.github');
  let steps = job.steps.filter((step) => ['failure', 'cancelled'].includes(step.conclusion));
  // Only these two count as one failure. Any other failed step still prevents a repetition.
  if (steps.some((step) => background.has(step.name) && step.conclusion === 'failure'))
    steps = steps.filter((step) => step.name !== 'Wait for the checkers' || step.conclusion !== 'failure');
  // A capacity notice on its own can also accompany a manual cancellation.
  const unassigned = !job.steps.length && job.runner_id === 0 && !job.runner_name;
  const capacity = confirmedCapacity(annotations);
  if (!capacity && failures.some((a) => a.message === acquired)) return null;
  if (cancelled && (job.conclusion !== 'cancelled' || !capacity || !unassigned)) return null;
  if (unassigned && capacity) return noRunner;
  if (!steps.length && failures.some((a) => runnerFailure.test(a.message))) return 'runner or service interruption';
  if (job.conclusion !== 'failure' || steps.length !== 1 || steps[0].conclusion !== 'failure') return null;
  const step = steps[0];
  const cargo = /^(?:Build the programs|Build the programs and prepare the browser|Build the tests|Build workspace|Clippy)$/.test(step.name);
  if (!transfer.has(step.name) && !action.test(step.name) && !install.test(step.name) && !cargo) return null;
  if (failures.some((a) => runnerFailure.test(a.message))) return 'runner or service interruption';

  // Only inspect the failing step. An earlier successful download may have had a transient error.
  const log = await get(`actions/jobs/${job.id}/logs`);
  if (typeof log !== 'string' || Buffer.byteLength(log) > 8 * 1024 * 1024) return null;
  const from = Date.parse(step.started_at);
  const until = Date.parse(step.completed_at) + 1000;
  const lines = log.split(/\r?\n/).filter((line) => {
    const time = Date.parse(line.slice(0, 40).split(' ', 1)[0]);
    return time >= from && time < until;
  });
  if (lines.some((line) => line.length > 16384 || unsafe(line))) return null;
  // Job timestamps lose the fraction of a second. A diagnostic upload can
  // start in the same second in which the failed command exited.
  const exit = lines.findLastIndex((line) => line.includes('##[error]Process completed with exit code '));
  if (exit >= 0 && lines[exit + 1]?.includes('##[group]Run ')) lines.length = exit + 1;
  // The OCR builder invokes the language downloader in a child process. Two stack
  // traces separate the transfer failure from the runner's final exit code.
  if (step.name === 'Prepare PDF, OCR and model files') {
    const end = lines.slice(-48).map((line) => line.replace(/^\S+ /, ''));
    const outage = /^Error: [a-z][a-z0-9_]*: (429|50[0234]|ECONNRESET|ECONNREFUSED|ETIMEDOUT|EAI_AGAIN|ENETUNREACH|EHOSTUNREACH|UND_ERR_(?:SOCKET|(?:CONNECT|HEADERS|BODY)_TIMEOUT))$/;
    const index = end.findLastIndex((line) => outage.test(line));
    if (
      index >= 0 &&
      /^\s+at (?:bundle|languageFile) \(file:\/\/\/.*\/scripts\/languages\.mjs:\d+:\d+\)$/.test(end[index + 1]) &&
      end.slice(index + 2).some((line) => /^Error: Command failed: node .*[/\\]scripts[/\\]languages\.mjs bundle fast /.test(line))
    )
      return 'temporary language download failure';
  }
  if (transfer.has(step.name) && revocationUnanswered(lines)) return 'temporary download or transfer failure';
  const tail = lines.slice(-16).join('\n');
  const cargoDownload = /error: failed to (?:download|fetch)|failed to get .* as a dependency/i;
  if (step.name === 'Build the programs and prepare the browser') {
    // The runner summary follows the task output, so the end of the step log says little about the failed task.
    // Fail closed on the per-task status lines, then read only the end of the failed task's own output.
    if (!combinedBuildRetry(lines.map((line) => line.replace(/^\S+ /, '')))) return null;
  } else {
    if (!interrupted.test(tail)) return null;
    if (cargo && !cargoDownload.test(tail)) return null;
  }
  return 'temporary download or transfer failure';
}

const statusLine = /^parallel-ci-status phase=(\d+) task=("(?:[^"\\]|\\.)*") status=([a-z]+) exit=(-?\d*) signal=(\S*)$/;

/** Reads each task status exactly once. A missing, repeated, or malformed line leaves that task unconfirmed. */
function taskStatuses(lines) {
  const found = new Map();
  for (const line of lines) {
    const match = statusLine.exec(line.trim());
    if (!match) continue;
    let task;
    try {
      task = JSON.parse(match[2]);
    } catch {
      continue;
    }
    const entry = { phase: Number(match[1]), status: match[3], exit: match[4] === '' ? null : Number(match[4]), signal: match[5] };
    found.set(task, found.has(task) ? null : entry);
  }
  return found;
}

const passedCleanly = (entry) => Boolean(entry) && entry.status === 'passed' && entry.exit === 0 && entry.signal === '';
const failedCleanly = (entry) =>
  Boolean(entry) && entry.status === 'failed' && entry.signal === '' && Number.isInteger(entry.exit) && entry.exit !== 0;

/** The last lines one task printed, without the task prefix. */
function taskTail(lines, task) {
  const prefix = `[${task}] `;
  return lines
    .filter((line) => line.startsWith(prefix))
    .slice(-16)
    .map((line) => line.slice(prefix.length))
    .join('\n');
}

export function combinedBuildRetry(lines) {
  const statuses = taskStatuses(lines);
  const programs = statuses.get('Build the programs');
  const tests = statuses.get('Build the tests');
  const browser = statuses.get('Prepare the browser');
  const cargoDownload = /error: failed to (?:download|fetch)|failed to get .* as a dependency/i;
  const buildsPassed = passedCleanly(programs) && (passedCleanly(tests) || (Boolean(tests) && tests.status === 'skipped'));
  if (buildsPassed) return failedCleanly(browser) && interrupted.test(taskTail(lines, 'Prepare the browser'));
  // A build that is not confirmed to have passed may be repeated only when every failed build ended with a
  // transient Cargo download failure in its own output.
  if (![programs, tests].every(Boolean)) return false;
  // A blocked test build never started, so it neither confirms nor hides a failure of the program build.
  const failed = [
    ['Build the programs', programs],
    ['Build the tests', tests],
  ].filter(([, entry]) => !passedCleanly(entry) && !['skipped', 'blocked'].includes(entry.status));
  return (
    failed.length > 0 &&
    failed.every(([name, entry]) => failedCleanly(entry) && cargoDownload.test(taskTail(lines, name)))
  );
}

// The listener must never replay a draft or a promotion. Only the release controller owns draft retries.
function trial(run) {
  return (
    run.path === release &&
    run.event === 'workflow_dispatch' &&
    run.display_title === 'Try installers' &&
    run.actor?.login === owner &&
    run.head_repository?.full_name === repo &&
    (run.head_branch === 'main' || /^work\/[\w-][\w.-]*(?:\/[\w-][\w.-]*)*$/.test(run.head_branch))
  );
}

async function trialArtifacts(run, jobs, get) {
  // A retry can only add the interrupted payload. Every retained payload must match a successful producer.
  const media = jobs.find((job) => job.name === 'media');
  const targets = new Set();
  const expected = new Set();
  for (const job of jobs) {
    // A trial of an installer leaves nothing but diagnostics.
    if (job.conclusion === 'skipped' || /^(?:plan$|try-(?:linux|windows) \()/.test(job.name) || cleanup.test(job.name)) continue;
    if (job.name === 'media') {
      if (job.conclusion === 'success') {
        expected.add('media-windows-x64');
        expected.add('installer-media-source');
      }
    } else {
      const target = job.name.match(
        /^build(?:-intel|-windows)? \([^,]+, (linux-x64|windows-x64|macos-intel|macos-apple-silicon)\)$/,
      )?.[1];
      if (!target || targets.has(target) || (target === 'windows-x64' && media?.conclusion !== 'success')) return false;
      targets.add(target);
      if (job.conclusion === 'success') {
        expected.add('installer-' + target);
        if (!target.startsWith('macos-')) expected.add('tools-' + target);
      }
    }
  }
  const page = await get('actions/runs/' + run.id + '/artifacts?per_page=100');
  if (page.artifacts.length !== page.total_count) return false;
  for (const artifact of page.artifacts) {
    const diagnostic = artifact.name.match(/^(?:tried|engine-log)-[a-z0-9-]+-attempt-([1-9]\d*)$/);
    if (diagnostic && Number(diagnostic[1]) <= run.run_attempt) continue;
    if (artifact.expired !== false || !id(artifact.size_in_bytes) || !expected.delete(artifact.name)) return false;
  }
  return !expected.size;
}

// The release controller also checks the draft inputs, existing artifacts and current main before any retry.
export async function planRetry(run, jobs, get) {
  if (run.status !== 'completed' || !interruptedRun(run) || !id(run.id) || !id(run.run_attempt)) return null;
  const limit = run.path === ci ? retries.ci : retries.release;
  if (run.run_attempt > limit || !Array.isArray(jobs) || !jobs.length || jobs.length > 100) return null;
  if (
    jobs.some(
      (j) =>
        !id(j.id) ||
        j.run_id !== run.id ||
        j.head_sha !== run.head_sha ||
        j.status !== 'completed' ||
        j.run_attempt !== run.run_attempt ||
        !Array.isArray(j.steps),
    )
  )
    return null;
  if (new Set(jobs.map((j) => j.name)).size !== jobs.length || new Set(jobs.map((j) => j.id)).size !== jobs.length)
    return null;

  if (run.path === release) {
    if (run.event !== 'workflow_dispatch' || (run.head_branch !== 'main' && !trial(run))) return null;
    const draft = jobs.find((j) => j.name === 'draft');
    if (!draft || jobs.find((j) => j.name === 'publish')?.conclusion !== 'skipped') return null;
    if (trial(run) && (draft.conclusion !== 'skipped' || jobs.find((j) => j.name === 'plan')?.conclusion !== 'success'))
      return null;
    if (draft.conclusion !== 'skipped') {
      const idle = !draft.steps.length && draft.runner_id === 0;
      const write = draft.steps.find((s) => s.name === 'Make the draft after checking main again');
      if (draft.conclusion === 'success' || (!idle && write?.conclusion !== 'skipped')) return null;
    }
  } else if (run.path !== ci) return null;

  const failed = jobs.filter((j) => !cleanup.test(j.name) && !['skipped', 'success'].includes(j.conclusion));
  const cancelled = run.conclusion === 'cancelled';
  if (cancelled && failed.length !== 1) return null;
  const targets = failed.filter(
    (j) => !(run.path === ci && j.name === 'CI result' && j.conclusion === 'failure' && failed.length > 1),
  );
  // Several jobs can exhaust the hosted queue together. A failed-jobs
  // request is safe only when the gate is the sole additional failure.
  if (run.path === ci && targets.length > 1 && !cancelled) {
    const gate = failed.find((j) => j.name === 'CI result' && j.conclusion === 'failure');
    const errors = gate?.steps.filter((s) => ['failure', 'cancelled'].includes(s.conclusion));
    if (
      errors?.length !== 1 ||
      errors[0].name !== 'Require every selected check to succeed' ||
      errors[0].conclusion !== 'failure' ||
      !targets.every((j) => j.conclusion === 'cancelled' && /^(?:lint|frontend|test|browser) \(/.test(j.name))
    )
      return null;
    for (const j of targets) if ((await cause(j, get, true)) !== noRunner) return null;
    const jobIds = targets.map((j) => j.id).sort((a, b) => a - b);
    return { jobId: jobIds[0], jobIds, delaySeconds: queueDelays[run.run_attempt - 1], reason: 'hosted runners unavailable' };
  }
  // A parallel failure of unknown origin must be investigated before anything is repeated.
  if (targets.length !== 1 || !['failure', 'cancelled'].includes(targets[0].conclusion)) return null;
  const job = targets[0];
  if (run.path !== ci && !/^(?:media|(?:build(?:-intel|-windows)?|try-(?:linux|windows)) \(.+\)|wait-for-ci|draft)$/.test(job.name)) return null;
  const reason = await cause(job, get, cancelled);
  if (!reason) return null;
  return { jobId: job.id, delaySeconds: (reason === noRunner ? queueDelays : delays)[run.run_attempt - 1], reason };
}

// How a completed CI run failed, for admission control. The same checks decide whether recovery repeats a run,
// so the two never disagree: a run that recovery would repeat for a lost runner or a temporary transfer failure
// is infrastructure, a run with both an infrastructure and a code failure is mixed, and anything else that
// failed a step is code. A timeout without a failed step is not a verified code failure.
export async function classifyFailure(run, jobs, get) {
  if (!Array.isArray(jobs)) return 'unreadable';
  const failed = jobs.filter((j) => !cleanup.test(j.name) && !['skipped', 'success'].includes(j.conclusion));
  const notes = [];
  for (const job of failed) notes.push(...(await annotationsOf(job, get)));
  const classification = classify(run, jobs, notes);
  if (classification === 'mixed') return 'mixed';
  const plan = await planRetry(run, jobs, get);
  if (plan) return 'infra';
  if (['acquisition_timeout', 'cancelled_queued', 'cancelled_running'].includes(classification)) return 'infra';
  const failedSteps = failed.some(
    (j) => j.name !== 'CI result' && j.steps?.some((step) => ['failure', 'cancelled'].includes(step.conclusion)),
  );
  if (run.conclusion === 'timed_out' && !failedSteps) return 'timed_out';
  if (classification === 'test_failure' || failedSteps) return 'code';
  return run.conclusion === 'timed_out' ? 'timed_out' : 'code';
}

// A branch search cannot prove which base was tested. Only use associations bound to the run.
async function association(trigger, run, get) {
  if (trigger.display_title !== run.display_title) return null;
  const title = /^PR #([1-9]\d*) against ([a-f0-9]{40})$/.exec(run.display_title);
  const event = trigger.pull_requests;
  const live = run.pull_requests;
  if (!Array.isArray(event) || !Array.isArray(live) || event.length > 1 || live.length > 1) return null;
  let pulls = event.length ? event : live;
  if (!pulls.length && id(run.check_suite_id)) {
    const suite = await get('check-suites/' + run.check_suite_id);
    if (suite.id !== run.check_suite_id || suite.head_sha !== run.head_sha || !Array.isArray(suite.pull_requests)) return null;
    pulls = suite.pull_requests;
  }
  // GitHub sometimes returns no linked PR anywhere. The title records both original values.
  if (!pulls.length && title && id(Number(title[1]))) return { number: Number(title[1]), base: { sha: title[2] } };
  const original = pulls[0];
  if (pulls.length !== 1 || !id(original.number) || original.base?.ref !== 'main') return null;
  if (title && (original.number !== Number(title[1]) || original.base.sha !== title[2])) return null;
  for (const link of [...pulls, ...live]) {
    if (link.number !== original.number || link.base?.sha !== original.base.sha || link.base.ref !== 'main') return null;
    if ((!event.length || link.head) && (link.head?.sha !== run.head_sha || link.head.ref !== run.head_branch)) return null;
  }
  return original;
}

async function current(trigger, run, get) {
  if (
    trigger.head_repository?.full_name !== repo ||
    run.head_repository?.full_name !== repo ||
    run.repository?.full_name !== repo ||
    !id(run.workflow_id) ||
    !/^[a-f0-9]{40}$/.test(run.head_sha) ||
    run.path !== trigger.path ||
    run.head_branch !== trigger.head_branch ||
    trigger.id !== run.id ||
    run.event !== trigger.event ||
    run.head_sha !== trigger.head_sha ||
    run.workflow_id !== trigger.workflow_id
  )
    return false;
  const { event, head_branch: branch } = run;
  let identity = run.head_sha;
  let prTitle;
  if (event === 'workflow_dispatch') {
    if (run.path === ci && branch !== 'main') return false;
    if ((await get('git/ref/heads/' + branch)).object.sha !== run.head_sha) return false;
  } else if (event === 'pull_request') {
    const original = await association(trigger, run, get);
    if (!original) return false;
    const pr = await get(`pulls/${original.number}`);
    if (
      pr.number !== original.number ||
      pr.state !== 'open' ||
      pr.draft !== false ||
      pr.base.repo?.full_name !== repo ||
      pr.head.repo?.full_name !== repo ||
      pr.head.ref !== branch ||
      pr.head.sha !== run.head_sha ||
      pr.base.ref !== 'main' ||
      pr.base.sha !== original.base?.sha ||
      (await get('git/ref/heads/main')).object.sha !== pr.base.sha ||
      !/^[a-f0-9]{40}$/.test(pr.merge_commit_sha)
    )
      return false;
    prTitle = `PR #${original.number} against ${pr.base.sha}`;
    identity = [original.number, pr.base.sha, pr.merge_commit_sha].join('/');
    const merge = await get(`git/commits/${pr.merge_commit_sha}`);
    if (merge.parents.length !== 2 || merge.parents[0].sha !== pr.base.sha || merge.parents[1].sha !== pr.head.sha) return false;
  } else return false;
  const workflow = run.path === ci ? 'ci.yml' : 'release.yml';
  const latest = await get(`actions/workflows/${workflow}/runs?event=${event}&branch=${encodeURIComponent(branch)}&per_page=100`);
  if (!Array.isArray(latest.workflow_runs)) return null;
  // Only a confirmed label-only run on the same PR revision can leave the earlier run current.
  for (const newer of latest.workflow_runs) {
    if (newer.id === run.id) return identity;
    if (
      run.path !== ci ||
      event !== 'pull_request' ||
      newer.head_sha !== run.head_sha ||
      newer.display_title !== prTitle ||
      !(await preservation(newer, get))
    ) return null;
  }
  return null;
}

// An unrelated label asks only whether there is already a green result to keep.
// The job also runs on drafts, so a skipped scope alone cannot identify that case.
export function preservationOnly(run, jobs) {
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

async function preservation(newer, get) {
  if (!id(newer.id) || !id(newer.run_attempt) || newer.status !== 'completed') return false;
  const page = await get(`actions/runs/${newer.id}/attempts/${newer.run_attempt}/jobs?per_page=100`);
  if (!Array.isArray(page?.jobs) || page.jobs.length !== page.total_count) return false;
  return preservationOnly(newer, page.jobs);
}

const seconds = (from, until) => {
  const span = (Date.parse(until) - Date.parse(from)) / 1000;
  return Number.isFinite(span) ? Math.round(span) : null;
};

const pairs = {
  'macos-15': 'macos-26',
  'macos-15-intel': 'macos-26-intel',
  // Linux and Windows fallbacks stay dormant, so a later attempt keeps the primary label.
  'ubuntu-24.04': 'ubuntu-24.04',
  'windows-2022': 'windows-2022',
};
const primaryOf = (label) => Object.keys(pairs).find((name) => name === label || pairs[name] === label) ?? null;

// The label a job asked for is in its name, as in "test (macos-15, false, macos-apple-silicon)".
function labelOf(job) {
  const named = /\(((?:ubuntu|macos|windows)-[\w.-]+)/.exec(job?.name ?? '')?.[1];
  if (named) return named;
  return Array.isArray(job?.labels) && typeof job.labels[0] === 'string' ? job.labels[0] : null;
}

function prNumber(run) {
  const title = /^PR #([1-9]\d*) against [a-f0-9]{40}$/.exec(run?.display_title ?? '');
  if (title) return Number(title[1]);
  const linked = run?.pull_requests?.[0]?.number;
  return id(linked) ? linked : null;
}

async function annotationsOf(job, get) {
  if (!job) return [];
  try {
    const list = await get(`check-runs/${job.id}/annotations?per_page=100`);
    return Array.isArray(list) ? list : [];
  } catch {
    return [];
  }
}

function classify(run, jobs, notes) {
  const failed = (jobs ?? []).filter((j) => !cleanup.test(j.name) && !['skipped', 'success'].includes(j.conclusion));
  const targets = failed.filter((j) => !(run.path === ci && j.name === 'CI result' && failed.length > 1));
  const unassigned = (j) => !j.steps?.length && j.runner_id === 0 && !j.runner_name;
  const text = notes.map((a) => `${a.title ?? ''} ${a.message ?? ''}`).join('\n');
  const timeout = confirmedCapacity(notes);
  const cancelled = targets.some((j) => j.conclusion === 'cancelled');
  if (cancelled && targets.some((j) => j.steps?.some((step) => step.conclusion === 'failure'))) return 'mixed';
  if (/higher priority waiting request|superseded/i.test(text)) return 'superseded';
  // A combination of queued and running cancellations is still a cancellation.
  const queued = targets.some((j) => j.conclusion === 'cancelled' && unassigned(j));
  if (queued && targets.some((j) => j.conclusion !== 'cancelled')) return 'mixed';
  if (timeout && targets.length && targets.every((j) => unassigned(j))) return 'acquisition_timeout';
  if (targets.some((j) => j.conclusion === 'cancelled' && (id(j.runner_id) || j.runner_name || j.steps?.length)))
    return 'cancelled_running';
  if (run.conclusion === 'cancelled' || cancelled) return 'cancelled_queued';
  if (targets.some((j) => j.steps?.some((step) => ['failure', 'cancelled'].includes(step.conclusion)))) return 'test_failure';
  return 'infra_flake';
}

function declineReason(run, jobs, classification, limit) {
  if (run.run_attempt > limit) return 'attempt_budget_exhausted';
  if (classification === 'mixed') return 'mixed_code_failure';
  if (classification === 'superseded') return 'superseded';
  if (classification === 'cancelled_running') return 'cancelled_after_assignment';
  if (classification === 'cancelled_queued') return 'cancelled_without_acquisition_timeout';
  if (classification === 'test_failure') return 'code_failure';
  return 'not_a_confirmed_infrastructure_interruption';
}

async function record(summary, decision) {
  const line = JSON.stringify(decision);
  console.log(line);
  const table = [
    '',
    '| Recovery | Value |',
    '| --- | --- |',
    `| classification | ${decision.classification} |`,
    `| action | ${decision.action} |`,
    `| reason | ${decision.reason} |`,
    `| attempt | ${decision.attempt} |`,
    `| from_runner | ${decision.from_runner ?? ''} |`,
    `| to_runner | ${decision.to_runner ?? ''} |`,
    `| backoff_s | ${decision.backoff_s ?? ''} |`,
    '',
    '```json',
    line,
    '```',
    '',
  ].join('\n');
  if (process.env.GITHUB_STEP_SUMMARY) {
    try {
      const { appendFileSync } = await import('node:fs');
      appendFileSync(process.env.GITHUB_STEP_SUMMARY, table);
    } catch {
      // A summary that cannot be written does not change the decision.
    }
  }
  summary.push(decision);
}

function baseDecision(trigger, run, job, attempt) {
  const label = labelOf(job);
  const primary = primaryOf(label);
  const assigned = job && job.runner_id !== 0;
  return {
    timestamp_utc: new Date().toISOString(),
    workflow: (run ?? trigger).path === release ? 'release' : 'ci',
    run_id: trigger.id,
    job_id: job?.id ?? null,
    run_attempt: (run ?? trigger).run_attempt ?? attempt,
    attempt,
    head_sha: (run ?? trigger).head_sha ?? null,
    pr_number: prNumber(run ?? trigger),
    runner_label: label,
    runner_id: job?.runner_id ?? null,
    runner_name: job?.runner_name ?? null,
    actual_image_os: null,
    created_at: job?.created_at ?? null,
    started_at: job?.started_at ?? null,
    completed_at: job?.completed_at ?? null,
    queue_wait_s: job ? seconds(job.created_at, assigned ? job.started_at : job.completed_at) : null,
    job_duration_s: job && assigned ? seconds(job.started_at, job.completed_at) : null,
    conclusion: job?.conclusion ?? run?.conclusion ?? trigger.conclusion ?? null,
  };
}

export async function recover(trigger, { get, retry, retryFailed, wait = sleep, random = Math.random, summary = [] }) {
  const decisions = summary;
  const limit = trigger?.path === ci ? retries.ci : retries.release;
  const finish = async (action, reason, classification, extra = {}) => {
    const run = extra.run ?? trigger;
    const job = extra.job ?? null;
    const attempt = extra.attempt ?? trigger?.run_attempt ?? null;
    const label = labelOf(job);
    const primary = primaryOf(label);
    // An installer is always built on the system its job names. Only tests may move to another one.
    const fallbackLabel = primary && trigger.path === ci ? pairs[primary] : (primary ?? label);
    const switches = primary !== null && fallbackLabel !== primary;
    // The job name keeps the primary label, so the attempt tells which runner this attempt used.
    const from = attempt !== 1 && switches ? fallbackLabel : (primary ?? label);
    const nextAttempt = action === 'retried' ? attempt + 1 : attempt;
    const to = action === 'retried' && nextAttempt !== 1 && switches ? fallbackLabel : action === 'retried' ? (primary ?? label) : from;
    await record(decisions, {
      ...baseDecision(trigger, run, job, attempt),
      classification,
      action,
      reason,
      backoff_s: extra.backoff_s ?? null,
      rerun_scope: extra.rerun_scope ?? null,
      fallback_used: switches && (attempt !== 1 || (action === 'retried' && nextAttempt !== 1)),
      from_runner: from,
      to_runner: to,
    });
  };

  if (
    !trigger ||
    (trigger.path !== ci && !trial(trigger)) ||
    !id(trigger.id) ||
    !id(trigger.run_attempt) ||
    !interruptedRun(trigger)
  ) {
    if (trigger && id(trigger.id))
      await finish('declined', 'not_a_recoverable_run', 'infra_flake', { attempt: trigger.run_attempt ?? null });
    return decisions;
  }
  // The release controller starts its CI run with the token of its workflow and repeats that run itself.
  // GitHub sends no event for it. Should one arrive all the same, this listener leaves every attempt of the
  // run alone, so that two requests for the same attempt can never meet.
  if (trigger.path === ci && trigger.event === 'workflow_dispatch' && byWorkflowToken(trigger)) {
    await finish('declined', 'owned_by_release_controller', 'infra_flake', { attempt: trigger.run_attempt });
    return decisions;
  }

  const url = `actions/runs/${trigger.id}`;
  let seen = { run: trigger, jobs: [] };
  async function inspect(attempt) {
    const run = await get(url);
    // A previous attempt's job cannot explain the outcome of this one.
    seen = { run, jobs: [] };
    if (run.run_attempt !== attempt || !interruptedRun(run)) return null;
    if (attempt === trigger.run_attempt && run.conclusion !== trigger.conclusion) return null;
    if (trigger.path === release) {
      // Only a retry requested by this invocation may have the Actions bot as its triggering actor.
      const ownRetry = attempt > trigger.run_attempt && run.triggering_actor?.login === 'github-actions[bot]';
      if (!trial(run) || run.repository?.full_name !== repo || (!ownRetry && run.triggering_actor?.login !== owner)) return null;
    }
    const page = await get(url + '/attempts/' + attempt + '/jobs?per_page=100');
    if (page.jobs.length !== page.total_count) return null;
    seen.jobs = page.jobs;
    const plan = await planRetry(run, page.jobs, get);
    if (!plan || (trigger.path === release && !(await trialArtifacts(run, page.jobs, get)))) return null;
    const identity = await current(trigger, run, get);
    return identity ? { ...plan, identity, conclusion: run.conclusion } : null;
  }

  async function declined(attempt, reason) {
    const jobs = seen.jobs ?? [];
    const failed = jobs.filter((j) => !cleanup.test(j.name) && !['skipped', 'success'].includes(j.conclusion));
    const job = failed.find((j) => j.name !== 'CI result') ?? failed[0] ?? null;
    const notes = await annotationsOf(job, get);
    const classification = classify(seen.run ?? trigger, jobs, notes);
    await finish('declined', reason ?? declineReason(seen.run ?? trigger, jobs, classification, limit), classification, {
      run: seen.run,
      job,
      attempt,
    });
  }

  if (trigger.run_attempt > limit) {
    try {
      await inspect(trigger.run_attempt);
    } catch {
      // The decision is still recorded from what the event already says.
    }
    await declined(trigger.run_attempt, 'attempt_budget_exhausted');
    return decisions;
  }

  for (let attempt = trigger.run_attempt; attempt <= limit; attempt++) {
    let plan;
    try {
      plan = await inspect(attempt);
    } catch (error) {
      await declined(attempt, 'recovery_evidence_unavailable');
      throw error;
    }
    if (!plan) {
      await declined(attempt);
      return decisions;
    }
    const backoff = backoffSeconds(plan.delaySeconds, random);
    const job = (seen.jobs ?? []).find((j) => j.id === plan.jobId) ?? null;
    const scope = plan.jobIds ? 'failed_only' : 'single_job';
    console.log(`Run ${trigger.id}, attempt ${attempt}: ${plan.reason}. Checking again in ${backoff} seconds.`);
    await wait(backoff * 1000);
    const fresh = await inspect(attempt);
    if (
      fresh?.jobId !== plan.jobId ||
      fresh.jobIds?.join(',') !== plan.jobIds?.join(',') ||
      fresh.reason !== plan.reason ||
      fresh.identity !== plan.identity ||
      fresh.conclusion !== plan.conclusion
    ) {
      await declined(attempt, 'evidence_changed_during_backoff');
      return decisions;
    }
    const classification = plan.reason === noRunner || plan.reason === 'hosted runners unavailable' ? 'acquisition_timeout' : 'infra_flake';
    const evidence = { run: seen.run, job, attempt, backoff_s: backoff, rerun_scope: scope };
    // A stop during backoff is a declined retry, never an ambiguous POST.
    try {
      requireActive('recover', await get('actions/workflows/recover.yml'));
      const target = trigger.path === ci ? 'ci' : 'release';
      requireActive(target, await get('actions/workflows/' + target + '.yml'));
    } catch {
      await finish('declined', 'workflow_disabled_or_unreadable', classification, evidence);
      return decisions;
    }
    // The job endpoint also reruns dependents. Never repeat a POST on an ambiguous response.
    try {
      if (plan.jobIds) await retryFailed(trigger.id);
      else await retry(plan.jobId);
    } catch (error) {
      await finish('unconfirmed', 'retry_request_unconfirmed', classification, evidence);
      throw error;
    }
    await finish('retried', plan.reason, classification, evidence);
    if (attempt === limit) return decisions;
    // Do not depend on a second workflow_run delivery for an action triggered by GITHUB_TOKEN.
    for (let polls = 0; polls < 180; polls++) {
      await wait(30000);
      const next = await get(url);
      if (next.run_attempt === attempt && polls < 3) continue;
      if (next.run_attempt !== attempt + 1) {
        await declined(attempt, 'next_attempt_not_observed');
        return decisions;
      }
      if (next.status === 'completed') {
        if (next.conclusion === 'success') return decisions;
        break;
      }
    }
  }
  return decisions;
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  const api = (path, method = 'GET') =>
    execFileSync('gh', ['api', '--method', method, `repos/${repo}/${path}`], {
      encoding: 'utf8',
      stdio: 'pipe',
      maxBuffer: 8 * 1024 * 1024,
      timeout: 30000,
    });
  const { workflow_run: trigger } = JSON.parse(readFileSync(process.env.GITHUB_EVENT_PATH, 'utf8'));
  try {
    await recover(trigger, {
      get: (path) => (path.endsWith('/logs') ? readJobLog(repo, path.split('/')[2]) : JSON.parse(api(path))),
      retry: (job) => api(`actions/jobs/${job}/rerun`, 'POST'),
      retryFailed: (run) => api(`actions/runs/${run}/rerun-failed-jobs`, 'POST'),
    });
  } catch {
    // API failures can include untrusted job output. Keep the original CI result and do not echo it.
    console.error('Could not confirm workflow recovery. Check the original run before retrying.');
    process.exitCode = 1;
  }
}
