// Trusted controller. Signing and publication stay in the protected release workflow.
import { AssertionError, ok } from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { appendFileSync, readFileSync } from 'node:fs';
import { setTimeout as sleep } from 'node:timers/promises';
import { pathToFileURL } from 'node:url';
import {
  automaticPublicationAllowed,
  currentPolicyRevision,
  isOwnerLogin,
  isPaused,
  isTrustedLogin,
  repo as repository,
} from './automation-policy.mjs';
import { readJobLog } from './job-log.mjs';
// Before GitHub expands run-name, a new run may only have the workflow's name.
const pendingTitle = (title) => title == null || title === '' || title === 'release';
const titleTimeout = 'Timed out waiting for the release operation';
const controllerActor = (run) => run.actor?.login === 'github-actions[bot]' && run.triggering_actor?.login === run.actor.login;
const positive = (n) => Number.isSafeInteger(n) && n > 0;
const read = (file) => readFileSync(file, 'utf8');
const number = '(0|[1-9][0-9]*)';
const stable = new RegExp('^' + [number, number, number].join('\\.') + '$');

function listedFiles(env) {
  return (env.QUIREHUT_CHANGED_FILES ?? '')
    .split('\n')
    .map((file) => file.trim())
    .filter(Boolean);
}

export function publicationAllowed(env, { existingDraft = false, inFlight = false } = {}) {
  if (isOwnerLogin(env.GITHUB_ACTOR) || env.AUTHORIZE_PUBLICATION !== 'true') return true;
  return (
    !isPaused(env) &&
    automaticPublicationAllowed({
      files: listedFiles(env),
      paused: isPaused(env),
      historical: env.QUIREHUT_HISTORICAL_RELEASE === 'true',
      existingDraft,
      inFlight,
    })
  );
}

export async function resolveChangedFiles(env, { git, get } = {}) {
  if (env.QUIREHUT_CHANGED_FILES) return env.QUIREHUT_CHANGED_FILES;
  const runGit = git ?? ((args) => execFileSync('git', args, { encoding: 'utf8' }).trim());
  try {
    const previous = runGit(['describe', '--tags', '--abbrev=0', '--match', 'v*']);
    ok(previous, 'No previous release tag');
    return runGit(['diff', '--name-only', previous, 'HEAD']);
  } catch {
    ok(typeof get === 'function', 'Cannot read the files changed since the last release');
    const releases = await get('releases?per_page=100');
    ok(Array.isArray(releases) && releases.length < 100, 'Incomplete release history');
    const previous = releases.find((release) => release.draft === false && typeof release.tag_name === 'string' && /^v\d/.test(release.tag_name));
    ok(previous, 'Cannot read the previous release');
    const compare = await get('compare/' + previous.tag_name + '...' + env.GITHUB_SHA);
    ok(Array.isArray(compare?.files), 'Cannot compare the previous release');
    return compare.files.map((file) => file.filename).filter(Boolean).join('\n');
  }
}

export function prerequisites(env) {
  const { RELEASE_VERSION: version, GITHUB_SHA: sha } = env;
  currentPolicyRevision(env);
  ok(
    env.GITHUB_REPOSITORY === repository &&
      env.GITHUB_REF === 'refs/heads/main' &&
      env.GITHUB_EVENT_NAME === 'workflow_dispatch' &&
      isTrustedLogin(env.GITHUB_ACTOR, env) &&
      env.GITHUB_TRIGGERING_ACTOR === env.GITHUB_ACTOR,
    'Only a trusted identity may dispatch on main',
  );
  ok(isOwnerLogin(env.GITHUB_ACTOR) || !isPaused(env), 'Automation is paused');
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
  ok(names?.every(Boolean) && names.length >= (kind === 'ci' ? 7 : 10), 'Cannot read the release gates');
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

export async function prepare(env, { get, post, verify, checkDraft, wait, planRetry, report }) {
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
      'The release dispatch is no longer active or its authorisation changed',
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
  async function beforeWrite() {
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
  }
  async function start(workflow, inputs) {
    await beforeWrite();
    // Require GitHub's exact dispatch result. Never infer identity from the newest run or replay a POST.
    if (workflow === 'release') inputs.controller = env.GITHUB_RUN_ID;
    const response = await post('actions/workflows/' + workflow + '.yml/dispatches', { ref: 'main', inputs });
    ok(positive(response?.workflow_run_id), 'Ambiguous dispatch. Inspect Actions before continuing');
    return response.workflow_run_id;
  }
  async function current(workflow, id, deadline) {
    ok(positive(id), 'Missing run ID');
    const timeout = deadline === undefined ? 60000 : Math.min(60000, deadline - Date.now());
    ok(timeout > 0, titleTimeout);
    const r = await get('actions/runs/' + id, timeout);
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
      if (r.conclusion === 'success') return { run: r, list };
      ok(mode === 'ci' || mode === 'draft', 'Release run failed. No automatic replay');
      const { jobId, delaySeconds } = await retry(r, list);
      if (mode === 'draft') {
        // Only the controller's own draft may retry, before any write, on unchanged evidence.
        await pause(delaySeconds * 1000);
        const fresh = await current(workflow, id);
        ok(
          fresh.display_title === title &&
            controllerActor(fresh) &&
            fresh.run_attempt === r.run_attempt &&
            fresh.status === 'completed' &&
            fresh.conclusion === r.conclusion &&
            (await retry(fresh, await jobs(fresh))).jobId === jobId,
          'Recovery eligibility changed',
        );
        const page = await get('actions/runs/' + id + '/artifacts?per_page=100');
        assertNoCollision(list, jobId, complete(page, 'artifacts'), r.run_attempt);
        ok(!(await release()), 'A release appeared before recovery');
        ok((await runs(workflow))[0]?.id === id, 'A newer release run exists');
        await beforeWrite();
        await post('actions/jobs/' + jobId + '/rerun', {});
      }
      // CI recovery is owned by its workflow_run listener. Never race it with a second request.
      expected = r.run_attempt + 1;
      for (let n = 0; ; n++) {
        ok(n < 50, 'Timed out waiting for recovery');
        await pause(30000);
        const next = await current(workflow, id);
        if (title) ok(next.display_title === title && controllerActor(next), 'Unexpected release recovery');
        if (next.run_attempt === expected) break;
        ok(next.run_attempt === r.run_attempt, 'Unexpected recovery attempt');
      }
      report('- Recovery started for job ' + jobId + ' on attempt ' + expected);
    }
  }

  async function acceptCi(ci) {
    ok(
      [...requiredJobs('ci'), 'scope', 'website / verify'].every((name) => passed(ci.list, name)),
      'Missing mandatory production job',
    );
    production = ci.run;
  }
  async function cancel(workflow, id) {
    try {
      if ((await current(workflow, id)).status === 'completed') return;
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
        const ci = await current('ci', ciId).catch(() => null);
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
  const observedInFlight = active.length > 0;
  const initial = await release();
  const observedExistingDraft = Boolean(initial?.draft);
  if (publish && !isOwnerLogin(env.GITHUB_ACTOR))
    ok(
      publicationAllowed(env, { existingDraft: observedExistingDraft, inFlight: observedInFlight }),
      'This change is excluded from automatic publication',
    );
  if (active.length) await waitForRun('release', active[0].id, 'existing');
  let r = await release();
  let draft;
  if (!r || r.draft) {
    ok(env.GITHUB_RUN_ATTEMPT === '1', 'A new trusted dispatch is required for a private release');
    if (r && publish) await noPriorPromotion(r.id);
    await checkDraft();
    const latest = (await runs('ci'))[0];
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
    ok(isOwnerLogin(env.GITHUB_ACTOR) || !isPaused(env), 'Automation is paused');
    if (!isOwnerLogin(env.GITHUB_ACTOR))
      ok(
        publicationAllowed(env, { existingDraft: observedExistingDraft, inFlight: observedInFlight }),
        'This change is excluded from automatic publication',
      );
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

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const { planRetry } = await import('./ci-recover.mjs');
  const { get, post } = github();
  const report = (line) => {
    appendFileSync(process.env.GITHUB_STEP_SUMMARY, line + '\n');
    console.log(line);
  };
  try {
    ok(execFileSync('git', ['rev-parse', 'HEAD'], { encoding: 'utf8' }).trim() === process.env.GITHUB_SHA);
    if (!process.env.QUIREHUT_CHANGED_FILES) process.env.QUIREHUT_CHANGED_FILES = await resolveChangedFiles(process.env, { get });
    const outputs = await prepare(process.env, {
      get: (path, timeout) => (path.endsWith('/logs') ? readJobLog(repository, path.split('/')[2]) : get(path, timeout)),
      post,
      report,
      planRetry,
      wait: sleep,
      checkDraft: () => execFileSync('bash', ['scripts/publish.sh', '--check-draft'], { stdio: 'inherit' }),
      verify: async (options) => {
        const { inspect } = await import('./verify-release.mjs');
        return inspect(options);
      },
    });
    for (const [key, value] of Object.entries(outputs)) appendFileSync(process.env.GITHUB_OUTPUT, key + '=' + value + '\n');
  } catch (error) {
    report('Stopped. Check the linked runs and current release state before a new dispatch.');
    throw error;
  }
}
