// Dry-run release rehearsal. Public writes stay disabled; the stand-in records simulated promotions only.
import { readFileSync } from 'node:fs';
import { prepare, requiredJobs } from './prepare-release.mjs';
import { automaticPublicationAllowed, isPaused, isTrustedLogin, owner, policyRevision, repo } from './automation-policy.mjs';

const sha = 'a'.repeat(40);
const digest = 'b'.repeat(64);
const version = JSON.parse(readFileSync('apps/desktop/package.json', 'utf8')).version;
const evidence = {
  promote_run_id: '2',
  promote_run_attempt: '1',
  promote_draft_id: '4',
  promote_sha: sha,
  promote_manifest_sha256: digest,
};

function fixture(scenario = {}) {
  const publicWrites = [];
  const calls = [];
  const runs = [];
  const env = {
    GITHUB_EVENT_NAME: 'workflow_dispatch',
    GITHUB_ACTOR: scenario.actor ?? owner,
    GITHUB_TRIGGERING_ACTOR: scenario.actor ?? owner,
    GITHUB_RUN_ID: '99',
    GITHUB_RUN_ATTEMPT: '1',
    GITHUB_SHA: sha,
    GITHUB_REF: 'refs/heads/main',
    GITHUB_REPOSITORY: repo,
    RELEASE_VERSION: version,
    AUTHORIZE_PUBLICATION: scenario.publish === false ? 'false' : 'true',
    QUIREHUT_SERVICE_IDENTITY: scenario.service ?? '',
    QUIREHUT_AUTOMATION_PAUSED: scenario.paused ? 'true' : 'false',
    QUIREHUT_POLICY_REVISION: scenario.revision ?? policyRevision,
    QUIREHUT_CHANGED_FILES: (scenario.files ?? ['crates/pdf/src/reflow.rs']).join('\n'),
    QUIREHUT_HISTORICAL_RELEASE: scenario.historical ? 'true' : '',
  };
  const state = { sha: scenario.mainSha ?? sha, release: null, artifacts: scenario.artifacts ?? [] };
  function add(id) {
    const run = {
      id,
      status: 'completed',
      conclusion: id === 1 && scenario.ci === 'failure' ? 'failure' : 'success',
      run_attempt: 1,
      repository: { full_name: repo },
      path: '.github/workflows/' + (id === 1 ? 'ci' : 'release') + '.yml',
      head_branch: 'main',
      head_sha: sha,
      event: 'workflow_dispatch',
      head_repository: { full_name: repo },
      actor: { login: 'github-actions[bot]' },
      triggering_actor: { login: 'github-actions[bot]' },
      display_title: id === 1 ? 'ci' : id === 2 ? 'Prepare private draft' : 'Promote draft 4',
    };
    runs.unshift(run);
    if (id === 2)
      state.release = {
        id: 4,
        tag_name: 'v' + version,
        draft: true,
        target_commitish: sha,
        assets: [{ name: 'SHA256SUMS.txt', digest: 'sha256:' + digest }],
      };
    if (id === 3 && !scenario.lostPromotion) state.release.draft = false;
    return run;
  }
  if (scenario.existingCi !== false) add(1);
  if (scenario.existingDraft) add(2);
  if (scenario.inFlight) {
    const run = add(2);
    run.status = 'in_progress';
    run.conclusion = null;
  }
  if (scenario.duplicatePromotion) {
    add(2);
    const promotion = add(3);
    promotion.display_title = 'Promote draft 4';
    state.release.draft = true;
  }
  function get(path) {
    if (path === 'commits/main') return { sha: state.sha };
    if (path.startsWith('releases?')) return state.release ? [state.release] : [];
    if (path.startsWith('actions/workflows/')) {
      const workflow_runs = runs.filter((r) => path.includes(r.path.split('/').pop()));
      return { workflow_runs, total_count: workflow_runs.length };
    }
    if (path.includes('/artifacts?')) return { artifacts: state.artifacts, total_count: state.artifacts.length };
    const id = Number(path.split('/')[2]);
    if (id === 99)
      return {
        id,
        status: 'in_progress',
        run_attempt: 1,
        repository: { full_name: repo },
        head_repository: { full_name: repo },
        head_sha: sha,
        event: 'workflow_dispatch',
        head_branch: 'main',
        path: '.github/workflows/prepare-release.yml',
        actor: { login: env.GITHUB_ACTOR },
        triggering_actor: { login: env.GITHUB_TRIGGERING_ACTOR },
        display_title: 'Prepare v' + version + ' / publish ' + env.AUTHORIZE_PUBLICATION,
      };
    const run = runs.find((item) => item.id === id);
    if (!run) throw new Error('Unknown call ' + path);
    if (!path.includes('/jobs?')) return structuredClone(run);
    const names = id === 1 ? [...requiredJobs('ci'), 'scope', 'website / verify'] : [...requiredJobs('draft'), 'publish'];
    const jobs = names.map((name, i) => ({
      name,
      id: i + 10,
      run_id: id,
      run_attempt: run.run_attempt,
      head_sha: sha,
      status: 'completed',
      steps: [],
      conclusion: (id === 2 && name === 'publish') || (id === 3 && !['plan', 'publish'].includes(name)) ? 'skipped' : 'success',
    }));
    return { jobs, total_count: jobs.length };
  }
  function post(path, body) {
    calls.push({ path, ...body });
    if (scenario.lostPromotion && path.includes('release.yml') && body?.inputs?.publish === 'true') {
      throw new Error('Ambiguous dispatch. Inspect Actions before continuing');
    }
    const run = add(path.includes('ci.yml') ? 1 : body.inputs.publish === 'true' ? 3 : 2);
    if (path.includes('release.yml') && body?.inputs?.publish === 'true') publicWrites.push({ path, ...body });
    return { workflow_run_id: run.id };
  }
  return {
    env,
    publicWrites,
    calls,
    execute: () =>
      prepare(env, {
        get,
        post,
        wait: async () => {},
        report: () => {},
        checkDraft: () => {},
        planRetry: async () => null,
        verify: () => {
          if (scenario.signature === 'missing') throw new Error('missing signature');
          if (scenario.artifact === 'expired') throw new Error('expired artifact');
          return evidence;
        },
      }),
  };
}

export async function rehearse(scenario = {}) {
  if (scenario.untrusted) {
    const env = {
      GITHUB_REPOSITORY: repo,
      GITHUB_ACTOR: 'stranger',
      GITHUB_TRIGGERING_ACTOR: 'stranger',
      QUIREHUT_SERVICE_IDENTITY: scenario.service ?? '',
    };
    if (!isTrustedLogin(env.GITHUB_ACTOR, env)) return { publicWrites: [], error: 'untrusted trigger' };
  }
  if (scenario.paused && isPaused({ QUIREHUT_AUTOMATION_PAUSED: 'true' }) && scenario.actor && scenario.actor !== owner) {
    return { publicWrites: [], error: 'paused automation' };
  }
  if (
    scenario.exclude &&
    !automaticPublicationAllowed({
      files: scenario.files,
      paused: Boolean(scenario.paused),
      historical: Boolean(scenario.historical),
      existingDraft: Boolean(scenario.existingDraft),
      inFlight: Boolean(scenario.inFlight),
    })
  ) {
    return { publicWrites: [], error: 'excluded from automatic publication' };
  }
  const run = fixture(scenario);
  try {
    const result = await run.execute();
    return { ...result, publicWrites: run.publicWrites, calls: run.calls };
  } catch (error) {
    return { publicWrites: run.publicWrites, calls: run.calls, error: String(error.message ?? error) };
  }
}

export { fixture, sha, version };
