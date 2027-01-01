// Lets a manual CI run on main keep the result of an earlier run for a check that the change cannot reach.
//   node .github/ci-reuse.mjs plan     in the job "scope": which heavy checks run again and which results are kept
//   node .github/ci-reuse.mjs verify   in the job "CI result": green only with a fresh pass or a proven earlier one
//
// Nothing is stored between runs. The proof is GitHub's own record of an earlier run, and the files that differ
// between that commit and this one. The same selection that routes a pull request (ci-scope.mjs) says what those
// files can reach. Every doubt runs the check again, and a run that asked for reuse can never release.
import { execFileSync } from 'node:child_process';
import { appendFileSync } from 'node:fs';
import { fileURLToPath, pathToFileURL } from 'node:url';

const repo = 'golam-sorwar/QuireHut';
const owner = 'golam-sorwar';
const bot = 'github-actions[bot]';
const workflow = '.github/workflows/ci.yml';
/** The run-name of ci.yml. A run that asked for reuse says so in its title, which is how the release refuses it. */
export const title = (sha) => 'Production CI at ' + sha;
export const reusedSuffix = ' with reused results';
// A runner image and the packages it installs change without a commit. A week is the age of a cache entry too.
const maxAgeDays = 7;
// Each earlier run costs one request for its jobs, and each commit that passed a check costs one selection.
const maxRuns = 6;
const maxCommits = 200;
// The selection reads at most 40 files as a narrow change. See ci-scope.mjs.
const maxFiles = 40;
const budgetMs = 90_000;

const positive = (n) => Number.isSafeInteger(n) && n > 0;
const commit = (sha) => typeof sha === 'string' && /^[a-f0-9]{40}$/.test(sha);
const short = (sha) => String(sha).slice(0, 8);
const reusable = (job) => !['always', 'self'].includes(job.kind);
/** Names come from the workflow and conclusions from GitHub. Neither may break a table or add a link. */
const plain = (text) =>
  String(text ?? '')
    .replace(/[|`\r\n<>[\]]/g, ' ')
    .replace(/\s+/g, ' ')
    .trim()
    .slice(0, 200);

/**
 * The required checks, as the workflow lists them in REUSE_JOBS. Each has a name and a kind:
 * `lint`, `test` and `browser` are heavy and may keep an earlier result, `always` runs on every commit, and `self`
 * is the job that decides. A heavy check names its system, and either the output that its job reads (`output`) or
 * its entry in a matrix (`matrix` and `leg`). `page` names the job that tests the page on the same system.
 */
export function describe(text) {
  const list = JSON.parse(text);
  const key = (value) => typeof value === 'string' && /^[a-z][a-z0-9_]{0,40}$/.test(value);
  const name = (value) => typeof value === 'string' && /^[^\r\n]{1,100}$/.test(value);
  const valid = (job) =>
    job &&
    typeof job === 'object' &&
    name(job.name) &&
    typeof job.kind === 'string' &&
    /^[a-z]{1,20}$/.test(job.kind) &&
    (job.page === undefined || name(job.page)) &&
    (!reusable(job) ||
      (['linux', 'macos', 'windows'].includes(job.system) &&
        (key(job.output) ? job.matrix === undefined : key(job.matrix) && job.leg && typeof job.leg === 'object')));
  if (!Array.isArray(list) || !list.length || list.length > 50 || !list.every(valid)) throw new Error('unknown list of checks');
  if (new Set(list.map((job) => job.name)).size !== list.length) throw new Error('a check is listed twice');
  return list;
}

/** A manual run of ci.yml on main of this repository, started by the owner or by the release controller. */
export function trustedRun(run) {
  if (!run || !positive(run.id) || !positive(run.run_attempt) || !commit(run.head_sha)) return false;
  const actor = run.actor?.login;
  const started = run.triggering_actor?.login;
  // The one who started a run starts its first attempt. A later attempt comes from the owner or from the recovery.
  const people = [owner, bot].includes(actor) && (started === actor || (run.run_attempt > 1 && [owner, bot].includes(started)));
  return (
    people &&
    run.repository?.full_name === repo &&
    run.head_repository?.full_name === repo &&
    run.path === workflow &&
    run.event === 'workflow_dispatch' &&
    run.head_branch === 'main' &&
    [title(run.head_sha), title(run.head_sha) + reusedSuffix].includes(run.display_title)
  );
}

/** Whether a machine ran the steps of this job to the end. A skipped job and a job that kept an earlier result have none. */
function ran(job) {
  const steps = Array.isArray(job?.steps) ? job.steps : [];
  return (
    job?.status === 'completed' &&
    job.conclusion === 'success' &&
    typeof job.name === 'string' &&
    positive(job.id) &&
    positive(job.runner_id) &&
    typeof job.runner_name === 'string' &&
    job.runner_name !== '' &&
    steps.every((step) => step?.status === 'completed' && ['success', 'skipped'].includes(step.conclusion)) &&
    // Setting up, at least one step of the workflow, and finishing.
    steps.filter((step) => step.conclusion === 'success').length >= 3 &&
    Date.parse(job.completed_at) > Date.parse(job.started_at)
  );
}

/** Whether `job` is proof that its check passed on the commit of `run`. A cache hit or a skipped job never is. */
export function trusted(run, job) {
  return trustedRun(run) && ran(job) && job.run_id === run.id && job.head_sha === run.head_sha;
}

/**
 * The earlier runs that may count, the one of the newest commit first. `ancestors` are the commits that the
 * current one contains, itself first, so a run of any other commit is left out. `skip` is the current run.
 */
export function candidates(runs, ancestors, skip = null) {
  const order = new Map((Array.isArray(ancestors) ? ancestors : []).map((sha, index) => [sha, index]));
  return (Array.isArray(runs) ? runs : [])
    .filter((run) => trustedRun(run) && run.id !== skip && order.has(run.head_sha))
    .sort((a, b) => order.get(a.head_sha) - order.get(b.head_sha) || b.id - a.id);
}

const listOf = (jobs, id) => (jobs instanceof Map ? jobs.get(id) : jobs?.[id]);
const jobUrl = (run, job) => `https://github.com/${repo}/actions/runs/${run}/job/${job}`;
const runUrl = (run) => `https://github.com/${repo}/actions/runs/${run}`;
const old = (job, now, days) => !(now - Date.parse(job.completed_at) <= days * 86_400_000);
const proofOf = (run, job) => ({
  run: run.id,
  attempt: run.run_attempt,
  job: job.id,
  sha: run.head_sha,
  url: jobUrl(run.id, job.id),
  seconds: Math.round((Date.parse(job.completed_at) - Date.parse(job.started_at)) / 1000),
});

/**
 * For each name in `names`, the newest earlier run that says something about that check.
 * `jobs` holds the complete job list of the newest attempt of each run, by run ID, or nothing when it could not be read.
 * The answer is the proof `{ run, attempt, job, sha, url, seconds }`, or `{ none, run }` with the rule that refused.
 *
 * The newest run decides. A check that failed, was stopped or never started there runs again, even when an older
 * run passed it. Only a run that itself kept earlier results is passed over for the checks it did not run, so the
 * proof is always the run in which a machine did the work.
 */
export function evidence(runs, jobs, ancestors, { names = [], now = Date.now(), skip = null, days = maxAgeDays } = {}) {
  const found = {};
  const open = new Set(names);
  for (const run of candidates(runs, ancestors, skip)) {
    if (!open.size) break;
    const list = listOf(jobs, run.id);
    if (!Array.isArray(list)) {
      // An unread run may hold a failure. Nothing older may be used in its place.
      for (const name of open) found[name] = { none: 'unreadable', run: run.id };
      open.clear();
      break;
    }
    for (const name of [...open]) {
      const mine = list.filter((job) => job?.name === name);
      const absent = !mine.length || (mine.length === 1 && mine[0].status === 'completed' && mine[0].conclusion === 'skipped');
      if (absent && run.display_title.endsWith(reusedSuffix)) continue;
      open.delete(name);
      if (mine.length === 1 && trusted(run, mine[0])) {
        found[name] = old(mine[0], now, days) ? { none: 'stale', run: run.id } : proofOf(run, mine[0]);
      } else {
        const how = ['failure', 'cancelled', 'timed_out'].includes(mine[0]?.conclusion) ? mine[0].conclusion : 'unfinished';
        found[name] = absent ? { none: 'not-run', run: run.id } : { none: 'failed', run: run.id, how };
      }
    }
  }
  for (const name of open) found[name] = { none: 'missing' };
  return found;
}

/**
 * The files of `git diff --no-renames --raw -z` between two commits. Only added and changed regular files are a
 * plain change. A deletion, a new mode, a symbolic link, a submodule or a line that cannot be read is `unsafe`.
 */
export function changes(raw) {
  const parts = String(raw).split('\0');
  if (parts.at(-1) === '') parts.pop();
  const files = [];
  let unsafe = parts.length % 2 !== 0;
  for (let i = 0; i + 1 < parts.length; i += 2) {
    const meta = /^:(\d{6}) (\d{6}) [0-9a-f]+ [0-9a-f]+ ([A-Z])\d*$/.exec(parts[i]);
    files.push(parts[i + 1]);
    if (!meta || !parts[i + 1]) unsafe = true;
    else if (!['A', 'M'].includes(meta[3]) || !['100644', '100755'].includes(meta[2])) unsafe = true;
    else if (meta[3] === 'M' && meta[1] !== meta[2]) unsafe = true;
  }
  return { files, unsafe };
}

// What every heavy check depends on, whatever the selection says. The selection already runs everything for
// these today. They are named here as well, so that a later change to the selection cannot let one of them through.
const always = [
  [/^\.github\//, 'a workflow or a script of CI changed'],
  [/(?:^|\/)(?:rust-toolchain(?:\.toml)?$|\.cargo\/)/, 'the compiler or its settings changed'],
  [/(?:^|\/)(?:Cargo\.(?:lock|toml)|build\.rs)$/, 'a Rust dependency, a build setting or a build script changed'],
  [/(?:^|\/)(?:package\.json|pnpm-lock\.yaml|pnpm-workspace\.yaml|\.npmrc)$/, 'a dependency of the page changed'],
  [/^packaging\//, 'the pinned engines or the packaging changed'],
  [/^scripts\//, 'a script that the checks run changed'],
];

/** Why these files invalidate every earlier result, or null when the selection may decide. */
export function pinned(files) {
  for (const [pattern, why] of always) if (files.some((file) => pattern.test(file))) return why;
  return null;
}

/** The six lines that ci-scope.mjs prints, or null when they are not exactly what this file knows. */
export function selection(text) {
  const found = {};
  for (const line of String(text).split('\n').filter(Boolean)) {
    const at = line.indexOf('=');
    if (at < 1 || line.slice(0, at) in found) return null;
    found[line.slice(0, at)] = line.slice(at + 1);
  }
  const names = /^(?:all|none|(?:ff-[a-z0-9-]+|quirehut-desktop)(?: (?:ff-[a-z0-9-]+|quirehut-desktop))*)$/;
  const known =
    Object.keys(found).sort().join() === 'app,heavy,os_targets,packages,route,site' &&
    ['true', 'false'].includes(found.app) &&
    ['true', 'false'].includes(found.site) &&
    ['full', 'mac', 'frontend', 'frontend-tests'].includes(found.route) &&
    ['all', 'linux'].includes(found.os_targets) &&
    ['run', 'skip'].includes(found.heavy) &&
    names.test(found.packages);
  return known ? found : null;
}

const everything = (rule, why) => ({ run: true, rule, why });
const keep = (rule, why, page = false) => ({ run: false, rule, why, page });

/**
 * Whether the change between the commit that passed and the current one can reach `job`.
 * `change` is `{ same: true }` for equal files, or `{ files, unsafe, selection }` with the answer of ci-scope.mjs.
 * The rows follow the conditions of the jobs in ci.yml for a pull request: a check that a pull request with these
 * files would run in any form runs again here, completely, except for individual browser flows below.
 */
export function reached(change, job) {
  if (change?.same === true) return keep('same-files', 'no file differs from the commit that passed');
  if (!change || !Array.isArray(change.files) || !change.files.length)
    return everything('unknown', 'what the change reaches could not be worked out');
  if (change.unsafe !== false) return everything('unsafe', 'a file was deleted or renamed, or is no longer a plain file');
  if (change.files.length > maxFiles) return everything('many', `more than ${maxFiles} files changed`);
  const fixed = pinned(change.files);
  if (fixed) return everything('pinned', fixed);
  const s = change.selection;
  if (!s || typeof s !== 'object') return everything('unknown', 'what the change reaches could not be worked out');
  if (s.app === 'false') {
    return s.packages === 'none' && s.site === 'true'
      ? keep('documents', 'only documents changed')
      : everything('unknown', 'what the change reaches could not be worked out');
  }
  const narrow = s.packages === 'none' && s.os_targets === 'linux';
  const kind = job.kind;
  const system = job.system;
  // A page is built once for all systems, but its tests run on each of them.
  const pageTests = () =>
    job.page
      ? keep('page', 'only the page or its tests changed, and the tests of the page run on this system', true)
      : everything('page', 'the tests of the page have to run on this system');
  if (s.route === 'frontend' && narrow) {
    // Only the browser job imports individual flows. Shared helpers can also feed
    // the native checks, so keep the wider selection for everything outside flows/.
    if (s.heavy === 'run' && change.files.every((path) => /^tests\/ui\/flows\/[\w-]+\.mjs$/.test(path))) {
      if (kind === 'browser') return everything('flows', 'a browser workflow changed');
      if (kind === 'test' && (system === 'linux' || job.page))
        return keep('flows', 'only browser workflows changed');
    }
    if (kind === 'lint') return keep('page', 'only the page or its tests changed, and the lints read neither');
    if (kind === 'test' && system !== 'linux') return pageTests();
    return everything('page', 'the page or its workflows changed');
  }
  if (s.route === 'frontend-tests' && narrow) {
    if (kind === 'test' && system !== 'linux') return pageTests();
    if (['lint', 'test', 'browser'].includes(kind))
      return keep('page', 'only tests of the page changed, and preflight runs them');
    return everything('page', 'tests of the page changed');
  }
  if (s.route === 'mac' && s.packages === 'none') {
    if (kind === 'test' && system === 'macos') return everything('mac', 'a check of the Mac installer changed');
    if (['lint', 'test', 'browser'].includes(kind)) return keep('mac', 'only checks that run on the Mac changed');
    return everything('mac', 'a check of the Mac installer changed');
  }
  if (s.route === 'full' && s.os_targets === 'linux' && s.heavy === 'skip' && !['all', 'none'].includes(s.packages)) {
    // The selection has proven that none of the changed crates, and nothing they depend on, differs by system.
    if (kind === 'test' && system !== 'linux')
      return keep('linux-proof', 'the changed Rust code is the same on every system, so the Linux tests prove it');
    if (kind === 'browser') return keep('linux-proof', 'the changed Rust code reaches no workflow of the page');
    return everything('rust', 'Rust code of this check changed');
  }
  return everything('all', 'the change can reach every system');
}

const refused = {
  unreadable: 'an earlier run could not be read',
  stale: `the earlier result is older than ${maxAgeDays} days`,
  'not-run': 'it did not run in the newest earlier run',
  failed: 'it did not pass in the newest earlier run',
  missing: 'no earlier result was found',
};
const off = {
  off: 'reuse was not asked for',
  place: 'earlier results are kept only in a manual run on main',
  release: 'a release is validated in full',
  list: 'the list of checks differs from the one the release requires',
  error: 'the earlier results could not be read',
};

/**
 * Decides for each heavy check whether it runs or keeps an earlier result.
 * `required` is the list from `describe`, `evidence` the answer of `evidence`, and `select(sha)` gives the change
 * between that commit and `head` in the form `reached` reads. `stop` names a reason to run everything.
 */
export function plan({ head, required, evidence: found = {}, select, stop = null }) {
  const seen = new Map();
  const changeSince = (sha) => {
    if (!seen.has(sha)) {
      let change = null;
      try {
        change = select(sha);
      } catch {
        // An unreadable diff is an unknown change.
      }
      seen.set(sha, change);
    }
    return seen.get(sha);
  };
  const jobs = required.filter(reusable).map((job) => {
    const again = (rule, reason, run) => ({ name: job.name, action: 'run', rule, reason, ...(positive(run) ? { run } : {}) });
    if (stop) return again(stop, off[stop] ?? off.error);
    const proof = found[job.name];
    if (!proof || proof.none || !positive(proof.run) || !commit(proof.sha)) {
      const rule = proof?.none in refused ? proof.none : 'missing';
      return again(rule, refused[rule] + (rule === 'failed' ? ` (${plain(proof.how)})` : ''), proof?.run);
    }
    const verdict =
      proof.sha === head ? keep('same-commit', 'this commit passed the check before') : reached(changeSince(proof.sha), job);
    if (verdict.run) return again(verdict.rule, verdict.why + ` since ${short(proof.sha)}`, proof.run);
    const { run, attempt, job: id, sha, url, seconds } = proof;
    return {
      name: job.name,
      action: 'reuse',
      rule: verdict.rule,
      reason: verdict.why,
      run,
      attempt,
      job: id,
      sha,
      url,
      seconds: Number.isFinite(seconds) && seconds > 0 ? seconds : 0,
      page: verdict.page === true,
    };
  });
  return { head, reuse: jobs.some((job) => job.action === 'reuse'), jobs };
}

/**
 * The lines for GITHUB_OUTPUT. A single job reads `<output>=run` or `reuse`. A matrix reads the entries that
 * still run, and an empty list means that its job is skipped. `reuse_page` asks for the tests of the page on the
 * other systems, and `reuse_plan` carries the whole decision to the job "CI result".
 */
export function outputs(decided, required) {
  const lines = [`reuse=${decided.reuse}`];
  const action = (job) => decided.jobs.find((entry) => entry.name === job.name)?.action ?? 'run';
  const matrices = new Map();
  for (const job of required.filter(reusable)) {
    if (job.output) lines.push(`${job.output}=${action(job)}`);
    else matrices.set(job.matrix, [...(matrices.get(job.matrix) ?? []), ...(action(job) === 'reuse' ? [] : [job.leg])]);
  }
  for (const [name, legs] of matrices) lines.push(`${name}=${JSON.stringify(legs)}`);
  lines.push(`reuse_page=${decided.jobs.some((job) => job.action === 'reuse' && job.page)}`);
  lines.push(`reuse_plan=${JSON.stringify(decided)}`);
  // One value on one line. A line break would start another output.
  if (lines.some((line) => /[\r\n]/.test(line))) throw new Error('an output spans two lines');
  return lines;
}

/**
 * The verdict of the job "CI result" for a run that asked for reuse.
 * `results` is the complete job list of this attempt, and `proof` the earlier results as they were read again
 * just now, by name. A required check counts only when a machine ran it to success in this run, or when the plan
 * names an earlier run, that run still proves it, and the check did not run here. Everything else fails.
 * A later attempt of the earlier run lists the same finished job under a new ID, so the run and its commit are compared.
 */
export function verify(decided, results, { required, proof = {}, head, run } = {}) {
  const here = Array.isArray(results) ? results : [];
  const planned = decided && decided.head === head && Array.isArray(decided.jobs) ? decided.jobs : [];
  const fresh = (name) => {
    const mine = here.filter((job) => job?.name === name);
    return mine.length === 1 && ran(mine[0]) && mine[0].run_id === run && mine[0].head_sha === head ? mine[0] : null;
  };
  const checks = [];
  for (const job of Array.isArray(required) ? required : []) {
    if (job.kind === 'self') continue;
    const mine = here.filter((entry) => entry?.name === job.name);
    const done = fresh(job.name);
    const entry = planned.find((item) => item?.name === job.name);
    const seconds = done ? Math.round((Date.parse(done.completed_at) - Date.parse(done.started_at)) / 1000) : 0;
    if (done) {
      checks.push({ name: job.name, state: 'passed', seconds, why: entry?.action === 'run' ? entry.reason : '' });
      continue;
    }
    const idle = !mine.length || (mine.length === 1 && mine[0].status === 'completed' && mine[0].conclusion === 'skipped');
    const again = proof[job.name];
    const proven =
      reusable(job) &&
      entry?.action === 'reuse' &&
      idle &&
      positive(entry.run) &&
      again?.run === entry.run &&
      again.sha === entry.sha;
    if (proven && entry.page && !(job.page && fresh(job.page))) {
      checks.push({ name: job.name, state: 'failed', why: 'the tests of the page did not pass on this system' });
    } else if (proven) {
      checks.push({ name: job.name, state: 'reused', why: entry.reason, entry, page: entry.page ? job.page : undefined });
    } else {
      const how =
        mine.length > 1
          ? 'listed twice'
          : !mine.length
            ? 'did not run'
            : plain(mine[0].conclusion ?? mine[0].status ?? 'unknown');
      const why =
        entry?.action === 'reuse' && idle
          ? 'the earlier run no longer proves it'
          : `${how}${entry?.reason ? `: ${entry.reason}` : ''}`;
      checks.push({ name: job.name, state: 'failed', why });
    }
  }
  return { ok: checks.length > 0 && checks.every((check) => check.state !== 'failed'), checks };
}

function minutes(seconds) {
  const whole = Math.round(seconds / 60);
  return whole < 60 ? `${whole} min` : `${Math.floor(whole / 60)} h ${whole % 60} min`;
}

const earlier = (entry) =>
  positive(entry.run) && positive(entry.job) && commit(entry.sha)
    ? `[run ${entry.run}, attempt ${positive(entry.attempt) ? entry.attempt : 1}](${jobUrl(entry.run, entry.job)}) at \`${short(entry.sha)}\`, ${minutes(entry.seconds)}`
    : '';

/**
 * The text for the summary. With the plan alone it says what will run. With the verdict of `verify` it says what
 * ran, what was kept and from which run, what could not be kept and why, what is still wrong, and the time saved.
 */
export function report(decided, verdict = null) {
  const lines = [`### Earlier results for \`${short(decided.head)}\``, ''];
  const kept = decided.jobs.filter((job) => job.action === 'reuse');
  const again = decided.jobs.filter((job) => job.action !== 'reuse');
  // Before the run only the plan is known. At its end only what was really kept counts.
  const used = verdict ? verdict.checks.filter((check) => check.state === 'reused').map((check) => check.entry) : kept;
  const saved = used.reduce((sum, job) => sum + job.seconds, 0);
  if (!verdict) {
    lines.push('| Check | Decision | Earlier run | Why |', '| --- | --- | --- | --- |');
    for (const job of decided.jobs) {
      const from = job.action === 'reuse' ? earlier(job) : positive(job.run) ? `[run ${job.run}](${runUrl(job.run)})` : '';
      lines.push(`| ${plain(job.name)} | ${job.action === 'reuse' ? 'kept' : 'runs'} | ${from} | ${plain(job.reason)} |`);
    }
    lines.push(
      '',
      `${again.length} of ${decided.jobs.length} heavy checks run on this commit. ${kept.length} keep an earlier result.`,
    );
    if (kept.some((job) => job.page)) lines.push('The tests of the page run on the systems whose tests are kept.');
  } else {
    lines.push('| Check | Result | Earlier run | Why |', '| --- | --- | --- | --- |');
    for (const check of verdict.checks) {
      const state = { passed: `passed in this run, ${minutes(check.seconds)}`, reused: 'kept', failed: '**not valid**' }[
        check.state
      ];
      const from = check.state === 'reused' ? earlier(check.entry) : '';
      const page = check.page ? `. Page tests: ${plain(check.page)}` : '';
      lines.push(`| ${plain(check.name)} | ${state} | ${from} | ${plain(check.why)}${page} |`);
    }
    const of = (state) => verdict.checks.filter((check) => check.state === state);
    const names = (list) => (list.length ? list.map((check) => plain(check.name)).join(', ') : 'none');
    lines.push(
      '',
      `- Checks that ran here: ${names(of('passed'))}.`,
      `- Results kept from earlier runs: ${names(of('reused'))}.`,
      `- Not kept: ${again.length ? again.map((job) => `${plain(job.name)} (${plain(job.reason)})`).join(', ') : 'none'}.`,
      `- Still without a valid result: ${names(of('failed'))}.`,
    );
  }
  lines.push(
    '',
    saved > 0
      ? `Estimated machine time saved: ${minutes(saved)}. This is the sum of the earlier times of the kept checks. The run ends sooner only when its longest check was kept.`
      : 'No time was saved.',
  );
  if (verdict) {
    lines.push(
      '',
      verdict.ok
        ? `**Every required check has a valid result for \`${short(decided.head)}\`.**`
        : `**This commit is not validated: ${verdict.checks.filter((check) => check.state === 'failed').length} required checks have no valid result.**`,
    );
  }
  lines.push('', 'A run with kept results cannot release. A release validates its commit in full.', '');
  return lines.join('\n');
}

/**
 * The whole decision of the job "scope". `api(path)` reads GitHub, `git(args)` reads the checkout, `scope(files)`
 * is the answer of ci-scope.mjs for a plain change, and `gate()` the checks that a release requires.
 * Anything that goes wrong, and anything unexpected, runs every check.
 */
export function planning(env, { api, git, scope, gate, now = Date.now() }) {
  const required = describe(env.REUSE_JOBS);
  const head = env.GITHUB_SHA;
  const all = (stop) => plan({ head, required, stop });
  if (env.REUSE !== 'true') return all('off');
  try {
    const here = env.GITHUB_EVENT_NAME === 'workflow_dispatch' && env.GITHUB_REF === 'refs/heads/main';
    if (!here || env.GITHUB_REPOSITORY !== repo || !commit(head)) return all('place');
    if (env.EXPECTED_SHA) return all('release');
    if (!gate().every((name) => required.some((job) => job.name === name))) return all('list');
    // The selection reads the files of the checkout, so the checkout has to be the commit of this run.
    if (git(['rev-parse', 'HEAD']).trim() !== head) return all('error');
    const ancestors = git(['rev-list', `--max-count=${maxCommits}`, head])
      .split('\n')
      .filter(Boolean);
    if (ancestors[0] !== head || !ancestors.every(commit)) return all('error');
    const listed = api('actions/workflows/ci.yml/runs?branch=main&event=workflow_dispatch&per_page=50').workflow_runs;
    const runs = candidates(listed, ancestors, Number(env.GITHUB_RUN_ID)).slice(0, maxRuns);
    const names = required.filter(reusable).map((job) => job.name);
    const options = { names, now, skip: Number(env.GITHUB_RUN_ID) };
    const jobs = new Map();
    let found = evidence([], jobs, ancestors, options);
    // One run is read at a time, and no older one once every check has its answer.
    for (let count = 1; count <= runs.length && Object.values(found).some((answer) => answer.none === 'missing'); count++) {
      const run = runs[count - 1];
      try {
        const page = api(`actions/runs/${run.id}/attempts/${run.run_attempt}/jobs?per_page=100`);
        if (Array.isArray(page.jobs) && page.jobs.length === page.total_count) jobs.set(run.id, page.jobs);
      } catch {
        // The run stays unread, and nothing older than it is used.
      }
      found = evidence(runs.slice(0, count), jobs, ancestors, options);
    }
    const tree = (sha) => git(['rev-parse', `${sha}^{tree}`]).trim();
    const select = (sha) => {
      if (tree(sha) === tree(head)) return { same: true };
      const change = changes(git(['diff', '--no-renames', '--raw', '-z', sha, head]));
      const narrow = !change.unsafe && change.files.length > 0 && change.files.length <= maxFiles && !pinned(change.files);
      return narrow ? { ...change, selection: selection(scope(change.files)) } : change;
    };
    return plan({ head, required, evidence: found, select });
  } catch {
    return all('error');
  }
}

/**
 * Reads again, at the end of the run, every earlier result that the plan kept. The run and its jobs come from
 * GitHub once more, and GitHub compares the two commits, because this job has no history of its own.
 */
export function proving(decided, { api, head, now = Date.now() }) {
  const proof = {};
  const read = new Map();
  const kept = (Array.isArray(decided?.jobs) ? decided.jobs : []).filter((job) => job?.action === 'reuse');
  for (const entry of kept) {
    if (!positive(entry.run) || !commit(entry.sha)) continue;
    if (!read.has(entry.run)) {
      if (read.size >= maxRuns) continue;
      let known = null;
      try {
        const run = api(`actions/runs/${entry.run}`);
        const page = api(`actions/runs/${entry.run}/attempts/${run.run_attempt}/jobs?per_page=100`);
        const complete = Array.isArray(page.jobs) && page.jobs.length === page.total_count;
        let inside = run.head_sha === head;
        if (!inside && commit(run.head_sha)) {
          const compared = api(`compare/${run.head_sha}...${head}`);
          inside = compared.merge_base_commit?.sha === run.head_sha && ['ahead', 'identical'].includes(compared.status);
        }
        if (complete && inside) known = { run, jobs: page.jobs };
      } catch {
        // An earlier run that cannot be read proves nothing.
      }
      read.set(entry.run, known);
    }
    const known = read.get(entry.run);
    if (!known) continue;
    const found = evidence([known.run], { [known.run.id]: known.jobs }, [known.run.head_sha], { names: [entry.name], now });
    if (found[entry.name]?.job) proof[entry.name] = found[entry.name];
  }
  return proof;
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const env = process.env;
  const started = Date.now();
  // The job "scope" has five minutes for everything. Past this budget nothing more is read, and what is left runs.
  const inTime = () => {
    if (Date.now() - started > budgetMs) throw new Error('out of time');
  };
  const api = (path) => {
    inTime();
    const options = { encoding: 'utf8', stdio: 'pipe', maxBuffer: 16 << 20, timeout: 30_000 };
    return JSON.parse(execFileSync('gh', ['api', `repos/${repo}/${path}`], options));
  };
  const say = (text) => {
    if (env.GITHUB_STEP_SUMMARY) appendFileSync(env.GITHUB_STEP_SUMMARY, text);
    console.log(text);
  };
  if (process.argv[2] === 'plan') {
    const root = fileURLToPath(new URL('..', import.meta.url));
    const git = (args) => {
      inTime();
      return execFileSync('git', args, { cwd: root, encoding: 'utf8', stdio: 'pipe', maxBuffer: 16 << 20, timeout: 30_000 });
    };
    const scope = (files) => {
      inTime();
      return execFileSync(process.execPath, [fileURLToPath(new URL('ci-scope.mjs', import.meta.url))], {
        cwd: root,
        input: files.join('\0') + '\0',
        env: { ...env, CI_DIFF_UNSAFE: 'false', CI_FULL: 'false' },
        encoding: 'utf8',
        stdio: 'pipe',
        timeout: 30_000,
      });
    };
    // The release reads its required checks from scripts/publish.sh, through this function of its controller.
    // The list of the workflow must not fall behind it. The function reads from the top of the repository.
    let gate = () => {
      throw new Error('the checks of the release were not read');
    };
    if (env.REUSE === 'true') {
      try {
        process.chdir(root);
        const { requiredJobs } = await import('./prepare-release.mjs');
        gate = () => requiredJobs('ci');
      } catch {
        // Without the list nothing is kept.
      }
    }
    // A wrong list of checks in the workflow stops the job. Everything else ends in a plan that runs every check.
    const required = describe(env.REUSE_JOBS);
    const decided = planning(env, { api, git, scope, gate });
    const lines = outputs(decided, required);
    if (env.GITHUB_OUTPUT) appendFileSync(env.GITHUB_OUTPUT, lines.join('\n') + '\n');
    for (const line of lines) console.log(line);
    say(report(decided));
  } else if (process.argv[2] === 'verify') {
    let ok = false;
    try {
      const head = env.GITHUB_SHA;
      const run = Number(env.GITHUB_RUN_ID);
      const required = describe(env.REUSE_JOBS);
      const decided = JSON.parse(env.REUSE_PLAN);
      if (!commit(head) || !positive(run) || decided?.head !== head) throw new Error('the plan belongs to another commit');
      const page = api(`actions/runs/${run}/attempts/${Number(env.GITHUB_RUN_ATTEMPT)}/jobs?per_page=100`);
      if (!Array.isArray(page.jobs) || page.jobs.length !== page.total_count) throw new Error('incomplete job list');
      const verdict = verify(decided, page.jobs, { required, proof: proving(decided, { api, head }), head, run });
      say(report(decided, verdict));
      ok = verdict.ok;
    } catch {
      // The error can hold what a server answered. The log needs only what it means.
      console.log('::error::The kept results could not be confirmed. This run does not validate its commit.');
    }
    if (!ok) process.exitCode = 1;
  } else {
    console.error('Use: node .github/ci-reuse.mjs plan | verify');
    process.exitCode = 2;
  }
}
