// Manual owner workflow only. Signing and publication stay in the protected release workflow.
import { requireActive } from './automation.mjs';
import { AssertionError, ok } from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { appendFileSync, readFileSync, writeFileSync } from 'node:fs';
import { setTimeout as sleep } from 'node:timers/promises';
import { pathToFileURL } from 'node:url';
import { readJobLog } from './job-log.mjs';
import { backoffSeconds } from './ci-recover.mjs';

const repository = 'golam-sorwar/QuireHut';
// Before GitHub expands run-name, a new run may only have the workflow's name.
const pendingTitle = (title) => title == null || title === '' || title === 'release';
const titleTimeout = 'Timed out waiting for the release operation';
const controllerActor = (run) => run.actor?.login === 'github-actions[bot]' && run.triggering_actor?.login === run.actor.login;
// Only this workflow starts CI with the token of a workflow. Such a run keeps that actor in every attempt.
const startedByToken = (run) => run.actor?.login === 'github-actions[bot]';
const positive = (n) => Number.isSafeInteger(n) && n > 0;
// A manual CI run can keep results of earlier runs, and then its title says so. See ci-reuse.mjs.
// Only a run with the title of a full run validates a release.
const fullCi = (run, sha) => run.display_title === 'Production CI at ' + sha;
const keptCi = (run) => typeof run.display_title === 'string' && run.display_title.endsWith(' with reused results');
const read = (file) => readFileSync(file, 'utf8');
const number = '(0|[1-9][0-9]*)';
const stable = new RegExp('^' + [number, number, number].join('\\.') + '$');
// GitHub names a new run in its answer to the dispatch before each of its servers can show that run.
// These pauses follow one another while such a run is still missing. Together they take one minute.
const settle = [1000, 2000, 4000, 8000, 15000, 30000];
const settleLimit = 60000;
const statusOf = (error) => String(error?.stderr ?? '').match(/\bHTTP (\d{3})\b/)?.[1];
const missing = (error) => statusOf(error) === '404';
// Jobs that only delete old caches decide nothing.
const cleanup = /^caches(?:$|[ -])/;

// The job that failed first, for the report. It decides nothing.
function firstFailure(list, mode) {
  const failed = list.filter((j) => !cleanup.test(j.name) && !['success', 'skipped'].includes(j.conclusion));
  const own = failed.filter((j) => !(mode === 'ci' && j.name === 'CI result' && failed.length > 1));
  const time = (j) => Date.parse(j.completed_at) || Infinity;
  const job = own.sort((a, b) => time(a) - time(b))[0];
  if (!job) return undefined;
  const step = job.steps?.find((s) => ['failure', 'cancelled'].includes(s.conclusion))?.name;
  return { id: job.id, name: job.name, step, conclusion: job.conclusion };
}

export function prerequisites(env) {
  const { RELEASE_VERSION: version, GITHUB_SHA: sha } = env;
  ok(
    env.GITHUB_REPOSITORY === repository &&
      env.GITHUB_REF === 'refs/heads/main' &&
      env.GITHUB_EVENT_NAME === 'workflow_dispatch' &&
      env.GITHUB_ACTOR === 'golam-sorwar' &&
      env.GITHUB_TRIGGERING_ACTOR === env.GITHUB_ACTOR,
    'Only the owner may dispatch on main',
  );
  ok(
    /^[0-9a-f]{40}$/.test(sha) &&
      stable.test(version) &&
      /^[1-9]\d*$/.test(env.GITHUB_RUN_ID) &&
      ['true', 'false'].includes(env.AUTHORIZE_PUBLICATION),
    'Invalid release inputs',
  );
  ok(
    JSON.parse(read('apps/desktop/package.json')).version === version &&
      read('Cargo.toml').match(/^version = "([^"]+)"$/m)?.[1] === version &&
      read('CHANGELOG.md')
        .split('\n')
        .some((line) => line.split(' ').slice(0, 2).join(' ') === '## ' + version) &&
      read('docs/release-notes.md')
        .split('\n')
        .includes('## New in ' + version) &&
      read('docs/release-notes.md').includes('/releases/download/v' + version + '/'),
    'Check the version, changelog, release notes and links',
  );
}

// Read the same required job sets as the publication gate. Unknown formats must stop the release.
export function requiredJobs(kind) {
  const list = read('scripts/publish.sh')
    .split('required_' + kind + '_jobs=(\n')[1]
    ?.split('\n)')[0];
  const names = list?.split('\n').map((line) => line.match(/^  "([^"]+)"$/)?.[1]);
  ok(names?.every(Boolean) && names.length >= (kind === 'ci' ? 8 : 10), 'Cannot read the release gates');
  return names;
}

function complete(page, key) {
  ok(Array.isArray(page[key]) && page[key].length === page.total_count, 'Incomplete ' + key);
  return page[key];
}

function passed(jobs, name) {
  const found = jobs.filter((j) => j.name === name);
  return found.length === 1 && found[0].conclusion === 'success';
}

function assertNoCollision(jobs, jobId, artifacts, attempt) {
  const name = jobs.find((j) => j.id === jobId)?.name;
  const target = name?.match(/^build(?:-intel|-windows)? \([^,]+, ([a-z0-9-]+)\)$/)?.[1];
  // These jobs leave nothing but diagnostics, which carry the number of their attempt.
  const harmless = /^(?:try-(?:linux|windows) \([^()]+\)|wait-for-ci|draft)$/.test(name);
  ok(target || harmless || ['plan', 'media'].includes(name), 'Unknown retry scope');
  for (const artifact of artifacts) {
    const diagnostic = artifact.name.match(/^(?:tried|engine-log)-[a-z0-9-]+-attempt-([1-9]\d*)$/);
    if (diagnostic && Number(diagnostic[1]) <= attempt) continue;
    ok(
      !diagnostic &&
        artifact.expired === false &&
        artifact.size_in_bytes > 0 &&
        (harmless ||
          (target && !['installer-' + target, 'tools-' + target].includes(artifact.name)) ||
          (name === 'media' && !/(-windows-x64|-media-source)$/.test(artifact.name))),
      'An expired or colliding artifact prevents safe recovery',
    );
  }
}

export async function prepare(
  env,
  { get, post, verify, checkDraft, wait, planRetry, report, random = Math.random, failures = new Map() },
) {
  prerequisites(env);
  const { GITHUB_SHA: sha, RELEASE_VERSION: version } = env;
  const tag = 'v' + version;
  const publish = env.AUTHORIZE_PUBLICATION === 'true';
  report('## QuireHut ' + tag + ' at ' + sha + '\n\nPublication authorised: ' + publish);
  let moved = false;
  async function frozen() {
    moved = (await get('commits/main')).sha !== sha;
    ok(!moved, 'Main moved. The frozen release cannot continue');
  }
  async function release() {
    const releases = await get('releases?per_page=100');
    ok(releases.length < 100, 'Incomplete release history');
    const matches = releases.filter((r) => r.tag_name === tag);
    ok(matches.length <= 1, 'Multiple releases match the version');
    const r = matches[0];
    if (r)
      ok(
        positive(r.id) && r.target_commitish === sha && !r.prerelease && typeof r.draft === 'boolean',
        'Release does not match frozen main',
      );
    return r;
  }
  async function runs(workflow) {
    const query = '/runs?head_sha=' + sha + '&branch=main&event=workflow_dispatch&per_page=100';
    return complete(await get('actions/workflows/' + workflow + '.yml' + query), 'workflow_runs');
  }
  async function activeOwner() {
    const run = await current('prepare-release', Number(env.GITHUB_RUN_ID));
    ok(
      run.status === 'in_progress' &&
        run.run_attempt === 1 &&
        run.actor?.login === env.GITHUB_ACTOR &&
        run.triggering_actor?.login === env.GITHUB_ACTOR &&
        run.display_title === 'Prepare ' + tag + ' / publish ' + publish,
      'The owner dispatch is no longer active or its authorisation changed',
    );
  }
  async function noPriorPromotion(id) {
    const history = await runs('release');
    ok(
      history.every((r) => r.status === 'completed' && typeof r.display_title === 'string' && !pendingTitle(r.display_title)),
      'Incomplete release history or active release',
    );
    // Even a failed or cancelled promotion may have made a public write.
    ok(
      !history.some((r) => r.display_title === 'Promote draft ' + id),
      'Promotion already attempted for this draft. Inspect the previous run before manual intervention',
    );
  }
  let production;
  let stopped = false;
  // The wait for the other run may still be under way when one of them has stopped the release.
  async function pause(ms) {
    await wait(ms);
    ok(!stopped, 'The release has stopped');
  }
  async function beforeWrite(workflow) {
    ok(!stopped, 'The release has stopped');
    if (production) {
      const latest = (await runs('ci'))[0];
      ok(
        latest?.id === production.id &&
          latest.run_attempt === production.run_attempt &&
          latest.status === 'completed' &&
          latest.conclusion === 'success',
        'Production evidence changed',
      );
    }
    await activeOwner();
    await frozen();
    requireActive(workflow, await get('actions/workflows/' + workflow + '.yml'));
    requireActive('prepare-release', await get('actions/workflows/prepare-release.yml'));
    ok(!stopped, 'The release has stopped');
  }
  // Runs that this controller started and has not read yet, with the time of their dispatch.
  const unseen = new Map();
  async function start(workflow, inputs) {
    await beforeWrite(workflow);
    // Require GitHub's exact dispatch result. Never infer identity from the newest run or replay a POST.
    if (workflow === 'release') inputs.controller = env.GITHUB_RUN_ID;
    const response = await post('actions/workflows/' + workflow + '.yml/dispatches', { ref: 'main', inputs });
    ok(positive(response?.workflow_run_id), 'Ambiguous dispatch. Inspect Actions before continuing');
    unseen.set(response.workflow_run_id, Date.now());
    return response.workflow_run_id;
  }
  // Only such a run may be missing, and only for a minute after its dispatch. The same ID is read again and
  // nothing is sent again. Any other missing run, and one that stays missing, ends the release.
  async function read(id, deadline, rest) {
    for (let tries = 0; ; tries++) {
      const timeout = deadline === undefined ? 60000 : Math.min(60000, deadline - Date.now());
      ok(timeout > 0, titleTimeout);
      try {
        const r = await get('actions/runs/' + id, timeout);
        if (unseen.delete(id) && tries)
          report('- GitHub showed run ' + id + ' only at read ' + (tries + 1) + ' after its dispatch');
        return r;
      } catch (error) {
        const left = unseen.has(id) ? unseen.get(id) + settleLimit - Date.now() : 0;
        if (!missing(error) || tries >= settle.length || left <= 0) throw error;
        console.error('Run ' + id + ' cannot be read yet. Reading it again.');
        await rest(Math.min(settle[tries], left));
      }
    }
  }
  async function current(workflow, id, deadline, rest = pause) {
    ok(positive(id), 'Missing run ID');
    const r = await read(id, deadline, rest);
    ok(
      r.id === id &&
        r.repository.full_name === repository &&
        r.head_repository?.full_name === repository &&
        r.event === 'workflow_dispatch' &&
        r.path === '.github/workflows/' + workflow + '.yml' &&
        r.head_branch === 'main' &&
        r.head_sha === sha &&
        positive(r.run_attempt),
      'Unexpected workflow run',
    );
    return r;
  }
  async function jobs(r) {
    const list = complete(await get('actions/runs/' + r.id + '/attempts/' + r.run_attempt + '/jobs?per_page=100'), 'jobs');
    ok(
      list.every((j) => j.run_id === r.id && j.run_attempt === r.run_attempt && j.head_sha === sha && j.status === 'completed'),
      'Mixed or incomplete job attempts',
    );
    return list;
  }
  async function retry(r, list) {
    ok(r.run_attempt <= 3, 'Recovery limit reached');
    const decision = await planRetry(r, list, get);
    ok(positive(decision?.jobId), 'Run failed without a confirmed temporary cause');
    return decision;
  }
  async function waitForRun(workflow, id, mode, rDraftId) {
    report('- [' + mode + ' run ' + id + '](https://github.com/' + repository + '/actions/runs/' + id + ')');
    const title = mode === 'draft' ? 'Prepare private draft' : mode === 'publish' ? 'Promote draft ' + rDraftId : null;
    let titleDeadline = title ? Date.now() + 120000 : undefined;
    let titlePolls = 0;
    let expected = 1;
    for (;;) {
      const r = await current(workflow, id, titleDeadline);
      if (title) {
        ok(r.run_attempt === expected && controllerActor(r), 'Unexpected release actor or attempt');
        if (r.display_title !== title) {
          ok(titleDeadline !== undefined && pendingTitle(r.display_title), 'Unexpected release operation');
          // Poll only the exact dispatched ID. Never dispatch again to obtain a title.
          const left = titleDeadline - Date.now();
          ok(left > 0 && titlePolls < 24, titleTimeout);
          titlePolls++;
          await pause(Math.min(5000, left));
          continue;
        }
        ok(titleDeadline === undefined || Date.now() <= titleDeadline, titleTimeout);
        titleDeadline = undefined;
      }
      if (r.status !== 'completed') {
        if (mode === 'draft') await frozen();
        await pause(30000);
        continue;
      }
      await frozen();
      const list = await jobs(r);
      if (r.conclusion === 'success') {
        failures.delete(id);
        return { run: r, list };
      }
      failures.set(id, { mode, run: id, attempt: r.run_attempt, job: firstFailure(list, mode) });
      ok(mode === 'ci' || mode === 'draft', 'Release run failed. No automatic replay');
      const { jobId, jobIds, delaySeconds } = await retry(r, list);
      // GitHub sends no completion event for a run that the token of a workflow started, so the recovery
      // listener never hears of a CI run of a controller. The controller repeats it itself, as it does a draft.
      // The listener leaves every attempt of such a run alone, so two requests can never meet.
      if (mode === 'draft' || startedByToken(r)) {
        // Only the controller's own run may retry, before any write, on unchanged evidence.
        await pause(backoffSeconds(delaySeconds, random) * 1000);
        const fresh = await current(workflow, id);
        const samePlan = async () => {
          const again = await retry(fresh, await jobs(fresh));
          return again.jobId === jobId && again.jobIds?.join() === jobIds?.join();
        };
        ok(
          (title ? fresh.display_title === title && controllerActor(fresh) : startedByToken(fresh)) &&
            fresh.run_attempt === r.run_attempt &&
            fresh.status === 'completed' &&
            fresh.conclusion === r.conclusion &&
            (await samePlan()),
          'Recovery eligibility changed',
        );
        if (mode === 'draft') {
          const page = await get('actions/runs/' + id + '/artifacts?per_page=100');
          assertNoCollision(list, jobId, complete(page, 'artifacts'), r.run_attempt);
          ok(!(await release()), 'A release appeared before recovery');
        }
        ok((await runs(workflow))[0]?.id === id, 'A newer ' + workflow + ' run exists');
        await beforeWrite(workflow);
        // Several jobs that found no machine are repeated together. One request, never a second one.
        await post(jobIds ? 'actions/runs/' + id + '/rerun-failed-jobs' : 'actions/jobs/' + jobId + '/rerun', {});
      }
      // A CI run that a person started is owned by the workflow_run listener. Never race it with a second request.
      expected = r.run_attempt + 1;
      for (let n = 0; ; n++) {
        ok(n < 50, 'Timed out waiting for recovery');
        await pause(30000);
        const next = await current(workflow, id);
        if (title) ok(next.display_title === title && controllerActor(next), 'Unexpected release recovery');
        if (next.run_attempt === expected) break;
        ok(next.run_attempt === r.run_attempt, 'Unexpected recovery attempt');
      }
      failures.delete(id);
      report('- Recovery started for job ' + jobId + ' on attempt ' + expected);
    }
  }

  async function acceptCi(ci) {
    ok(fullCi(ci.run, sha), 'This CI run kept earlier results or has an unknown title. A release needs a full CI run');
    ok(
      [...requiredJobs('ci'), 'scope', 'website / verify'].every((name) => passed(ci.list, name)),
      'Missing mandatory production job',
    );
    production = ci.run;
  }
  async function cancel(workflow, id) {
    try {
      if ((await current(workflow, id, undefined, wait)).status === 'completed') return;
      await post('actions/runs/' + id + '/cancel', {});
      report('- Stopped run ' + id);
    } catch {
      // The reason why the release stopped matters more than this.
      report('- Could not stop run ' + id + '. Check it in Actions');
    }
  }
  // The installers are built while CI runs. Their run writes no draft before this CI run is green.
  async function together(ciId, draftId) {
    try {
      const both = [waitForRun('ci', ciId, 'ci').then(acceptCi), waitForRun('release', draftId, 'draft')];
      return (await Promise.all(both))[1];
    } catch (error) {
      stopped = true;
      // Only a verdict stops the other run. An unreadable answer says nothing about either.
      if (error instanceof AssertionError) {
        // After a green CI the release run may be writing its draft. Half a draft would block this version.
        const ci = await current('ci', ciId, undefined, wait).catch(() => null);
        if (ci && ci.conclusion !== 'success') await cancel('release', draftId);
        // After a failed installer CI goes on, and the next controller uses it. For a commit that main has
        // left, it is of no use. A run that the owner started is never stopped.
        if (moved && ci && controllerActor(ci)) await cancel('ci', ciId);
      }
      throw error;
    }
  }

  async function draftRun() {
    for (const candidate of await runs('release')) {
      const r = await current('release', candidate.id);
      if (r.status !== 'completed' || r.conclusion !== 'success' || r.display_title !== 'Prepare private draft') continue;
      const list = await jobs(r);
      if (passed(list, 'draft')) return { run: r, list };
    }
    throw new Error('No matching successful draft run. Refusing to rebuild');
  }
  async function verified(draft, r, accepted) {
    const { run, list } = draft;
    ok(
      requiredJobs('draft').every((name) => passed(list, name)),
      'Missing mandatory draft job',
    );
    const manifest = r.assets.find((a) => a.name === 'SHA256SUMS.txt')?.digest;
    ok(/^sha256:[0-9a-f]{64}$/.test(manifest), 'Missing checksum manifest');
    const values = {
      promote_run_id: String(run.id),
      promote_run_attempt: String(run.run_attempt),
      promote_sha: sha,
      promote_draft_id: String(r.id),
      promote_manifest_sha256: manifest.slice(7),
    };
    if (accepted)
      ok(
        !r.draft &&
          accepted.promote_draft_id === values.promote_draft_id &&
          accepted.promote_manifest_sha256 === values.promote_manifest_sha256,
        'Published release changed',
      );
    const proof = await verify({ run: String(run.id), sha, version, public: !r.draft, manifest: manifest.slice(7) });
    ok(
      Object.entries(values).every(([key, value]) => proof[key] === value),
      'Unexpected verification evidence',
    );
    const latest = await current('release', run.id);
    ok(
      latest.status === 'completed' && latest.conclusion === 'success' && latest.run_attempt === run.run_attempt,
      'Draft attempt changed',
    );
    report(
      '- Verified ' +
        (r.draft ? 'private draft ' : 'public release ') +
        r.id +
        ', draft run ' +
        run.id +
        ' attempt ' +
        run.run_attempt +
        ', manifest ' +
        manifest,
    );
    return values;
  }
  await frozen();
  const active = (await runs('release')).filter((r) => r.status !== 'completed');
  ok(active.length <= 1, 'Multiple release operations are in progress');
  if (active.length) await waitForRun('release', active[0].id, 'existing');
  let r = await release();
  let draft;
  if (!r || r.draft) {
    ok(env.GITHUB_RUN_ATTEMPT === '1', 'A new owner dispatch is required for a private release');
    if (r && publish) await noPriorPromotion(r.id);
    await checkDraft();
    const latest = (await runs('ci'))[0];
    // Said before anything is built. The owner starts CI on main again, without kept results.
    ok(!latest || !keptCi(latest), 'The newest CI run of this commit kept earlier results. A release needs a full CI run');
    const id = latest ? latest.id : await start('ci', { expected_sha: sha });
    // A finished run is judged first, so that a known failure never starts a build.
    const early = !r && latest?.status !== 'completed';
    if (!early) await acceptCi(await waitForRun('ci', id, 'ci'));
    if (!r) {
      ok(
        !(await release()) && (await runs('release')).every((run) => run.status === 'completed'),
        'Another release operation has started',
      );
      const draftId = await start('release', { draft: 'true', publish: 'false', expected_sha: sha, ci_run: String(id) });
      draft = early ? await together(id, draftId) : await waitForRun('release', draftId, 'draft');
      r = await release();
      ok(r?.draft, 'Expected a private draft');
    }
  }
  draft ??= await draftRun();
  const evidence = await verified(draft, r);
  await frozen();
  if (r.draft && publish) {
    const fresh = await release();
    ok(
      fresh?.id === r.id &&
        fresh.draft &&
        fresh.assets.find((a) => a.name === 'SHA256SUMS.txt')?.digest === 'sha256:' + evidence.promote_manifest_sha256,
      'Release changed before promotion',
    );
    await noPriorPromotion(r.id);
    const promotion = await start('release', { publish: 'true', draft: 'false', ...evidence });
    const { list } = await waitForRun('release', promotion, 'publish', r.id);
    ok(
      passed(list, 'publish') &&
        passed(list, 'plan') &&
        list.every((j) => ['plan', 'publish'].includes(j.name) || j.conclusion === 'skipped'),
      'Unexpected work in promotion',
    );
    r = await release();
    await verified(draft, r, evidence);
  }
  report(
    r.draft
      ? 'Draft verified. Publication is off.'
      : 'Verified [public release](https://github.com/' + repository + '/releases/tag/' + tag + ').',
  );
  return {
    version,
    sha,
    release_id: r.id,
    public: !r.draft,
    draft_run: draft.run.id,
    manifest: evidence.promote_manifest_sha256,
  };
}

const temporary = new Set([429, 500, 502, 503, 504]);
const interrupted =
  /connection (?:reset|refused|timed out)|error connecting to|network is unreachable|no such host|i\/o timeout|TLS handshake timeout|deadline exceeded|\bEOF\b/i;

// The server's verdict comes first. Without one, only a broken connection or a time limit may be tried again.
function mayPass(error) {
  const message = String(error.stderr ?? '');
  const status = message.match(/\bHTTP (\d{3})\b/)?.[1];
  return status ? temporary.has(Number(status)) : error.code === 'ETIMEDOUT' || interrupted.test(message);
}

// Reads are repeated twice within the time that one read may take. A write is never repeated, since an
// interrupted one may have arrived.
export function github({ run = execFileSync, pause = sleep, now = Date.now } = {}) {
  // All runs of the repository share 1,000 requests in an hour. Waiting for both runs takes about 600.
  let spare = 100;
  function send(path, timeout, body) {
    const args = ['api', '-H', 'X-GitHub-Api-Version: 2026-03-10', 'repos/' + repository + '/' + path];
    if (body) args.push('--method', 'POST', '--input', '-');
    let text;
    try {
      text = run('gh', args, {
        input: JSON.stringify(body),
        encoding: 'utf8',
        stdio: 'pipe',
        maxBuffer: 8 * 1024 * 1024,
        timeout,
      });
    } catch (error) {
      console.error(String(error.stderr ?? '').trim() || error.code || 'The request failed');
      // The report names the request that got no usable answer.
      error.request = path;
      throw error;
    }
    return text && JSON.parse(text);
  }
  return {
    async get(path, timeout = 60000) {
      const deadline = now() + timeout;
      for (const delay of [2000, 4000, null]) {
        try {
          // Three hanging tries and both pauses together take one minute.
          return send(path, Math.min(18000, deadline - now()));
        } catch (error) {
          if (delay === null || !mayPass(error) || now() + delay >= deadline || spare === 0) throw error;
          spare--;
          console.error('Reading again in ' + delay / 1000 + ' seconds');
          await pause(delay);
        }
      }
    },
    post: async (path, body) => send(path, 60000, body),
  };
}

const site = 'https://github.com/' + repository;
// One plain line for a report. A message may quote a server or a job, so nothing in it can form a link, a
// reference or a command.
const plain = (text, max = 300) =>
  String(text ?? '')
    .split('\n', 1)[0]
    .replace(/[^\w .,:;()/'=+-]|:\/\/|(?<=www)\./g, ' ')
    .replace(/ {2,}/g, ' ')
    .trim()
    .slice(0, max);

// What exists for this version now. It only reads. An unclear answer is called unknown and never guessed.
export async function releaseState(get, version) {
  if (!stable.test(version ?? '')) return 'unknown';
  try {
    const releases = await get('releases?per_page=100');
    if (!Array.isArray(releases) || releases.length >= 100) return 'unknown';
    const matches = releases.filter((r) => r.tag_name === 'v' + version);
    if (matches.some((r) => r.draft === false)) return 'public';
    if (!matches.every((r) => r.draft === true)) return 'unknown';
    return matches.length ? 'draft' : 'absent';
  } catch {
    return 'unknown';
  }
}

function describe(error) {
  if (error instanceof AssertionError)
    return error.generatedMessage ? 'A check failed. The log of the job prepare shows its values' : plain(error.message);
  if (error?.request) {
    const status = statusOf(error);
    const answer = status ? ' (HTTP ' + status + ')' : error.code ? ' (' + plain(error.code, 20) + ')' : '';
    return 'GitHub gave no usable answer' + answer + ' for ' + plain(error.request, 120);
  }
  return plain(error?.message) || 'The controller stopped without a message';
}

const again = 'start Prepare and Publish Release again';
function nextAction(state, error, where) {
  const message = error instanceof Error ? error.message : '';
  if (state === 'public')
    return (
      'Do not release this version again and replace none of its files. Read the failure above. While main has not ' +
      'moved, a new start of Prepare and Publish Release checks the public files again and builds nothing.'
    );
  if (where?.mode === 'publish' || /^Promotion already attempted/.test(message))
    return (
      'Publication is never repeated automatically. Look at the promotion run, the release page and the tag first. ' +
      'docs/signing.md describes the promotion by hand.'
    );
  if (/^Main moved/.test(message))
    return (
      'main has a new commit. If a private draft of the old commit exists, review and resolve it first. ' +
      'Check the version files on main, then ' +
      again +
      '.'
    );
  if (!(error instanceof AssertionError) && error?.request)
    return (
      'GitHub gave no clear answer, and nothing was sent a second time. Open the linked runs. A release run that this ' +
      'run started cannot write a draft now. Wait until it has ended or cancel it, then ' +
      again +
      ' for the same commit. A green ci run is used again.'
    );
  if (where?.job)
    return (
      'Open the job above and read its first error. If the code is at fault, fix it through a pull request and start ' +
      'again on the new commit. If GitHub was at fault, ' +
      again +
      ' for the same commit. A green ci run is used again.'
    );
  if (state === 'draft')
    return 'A private draft exists. Look at it and at its release run. A new start of Prepare and Publish Release checks that draft and builds nothing.';
  return 'Check the linked runs and the release page, then ' + again + '.';
}

const kinds = { ci: 'ci run', draft: 'release run (draft)', publish: 'release run (promotion)', existing: 'earlier release run' };

// The first lines of the summary and the values for the report job. They say what is true of the release now,
// also when this run failed after a publication or before it could build anything.
export function outcome({ env, state, error, where }) {
  const version = stable.test(env.RELEASE_VERSION ?? '') ? env.RELEASE_VERSION : null;
  const name = version ? 'QuireHut v' + version : 'The requested version';
  const link = site + '/releases' + (version ? '/tag/v' + version : '');
  const outputs = { outcome: state };
  if (!error) {
    const lines =
      state === 'public'
        ? ['## ' + name + ' is public', '', '- [Release page](' + link + '), checked again after publication']
        : [
            '## ' + name + ' is NOT public: a verified private draft is ready',
            '',
            '- Publication was not asked for in this run.',
            '- Next action: review the draft, then ' + again + ' with publication on. Nothing is built again.',
          ];
    return { lines, outputs };
  }
  const heading = {
    public: ' is public, but this run failed',
    draft: ' is NOT public: a private draft exists, and this run did not accept it',
    absent: ' is NOT public: no release and no draft exist',
  }[state];
  const failure = describe(error);
  const self = /^[1-9]\d*$/.test(env.GITHUB_RUN_ID ?? '') ? site + '/actions/runs/' + env.GITHUB_RUN_ID : site + '/actions';
  const failed = positive(where?.run) && kinds[where.mode];
  const job = failed && positive(where.job?.id) ? where.job : null;
  const failedJob = failed
    ? (job ? plain(job.name, 120) + (job.step ? ', step ' + plain(job.step, 120) : '') + ' in ' : '') + failed + ' ' + where.run
    : 'prepare in this run';
  const failedUrl = failed ? site + '/actions/runs/' + where.run + (job ? '/job/' + job.id : '') : self;
  const next = nextAction(state, error, failed ? where : null);
  Object.assign(outputs, { failure, failed_job: failedJob, failed_url: failedUrl, next_action: next });
  const lines = [
    '## ' + name + (heading ?? ' is NOT confirmed public: the releases could not be read'),
    '',
    ...(state === 'public' ? ['- [Release page](' + link + ')'] : []),
    ...(state === 'unknown' ? ['- Look at the [releases](' + site + '/releases) before anything else.'] : []),
    '- First failure: ' + failure,
    '- Affected job: [' + failedJob + '](' + failedUrl + ')',
    '- Next action: ' + next,
  ];
  return { lines, outputs };
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const { planRetry } = await import('./ci-recover.mjs');
  const { get, post } = github();
  const done = [];
  const report = (line) => {
    done.push(line);
    appendFileSync(process.env.GITHUB_STEP_SUMMARY, line + '\n');
    console.log(line);
  };
  const failures = new Map();
  let result;
  let failure;
  try {
    ok(execFileSync('git', ['rev-parse', 'HEAD'], { encoding: 'utf8' }).trim() === process.env.GITHUB_SHA);
    result = await prepare(process.env, {
      get: (path, timeout) => (path.endsWith('/logs') ? readJobLog(repository, path.split('/')[2]) : get(path, timeout)),
      post,
      report,
      planRetry,
      failures,
      wait: sleep,
      checkDraft: () => execFileSync('bash', ['scripts/publish.sh', '--check-draft'], { stdio: 'inherit' }),
      verify: async (options) => {
        const { inspect } = await import('./verify-release.mjs');
        return inspect(options);
      },
    });
  } catch (error) {
    failure = error ?? new Error('The controller stopped without a message');
  }
  // A failed run says what is true of the release now. One read, and no write.
  const state = failure ? await releaseState(get, process.env.RELEASE_VERSION) : result.public ? 'public' : 'draft';
  const verdict = outcome({ env: process.env, state, error: failure, where: failures.values().next().value });
  for (const line of verdict.lines) console.log(line);
  try {
    // The verdict comes first. What the run did follows it.
    const text = [...verdict.lines, '', '### What this run did', '', ...done, ''].join('\n');
    writeFileSync(process.env.GITHUB_STEP_SUMMARY, text);
  } catch {
    // The lines above are in the log as well.
  }
  for (const [key, value] of Object.entries({ ...result, ...verdict.outputs }))
    appendFileSync(process.env.GITHUB_OUTPUT, key + '=' + value + '\n');
  if (failure) throw failure;
}
