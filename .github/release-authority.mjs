// An automated promotion must come from a live owner dispatch that explicitly requested publication.
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { readFileSync } from 'node:fs';
import { pathToFileURL } from 'node:url';

const repo = 'golam-sorwar/QuireHut';
const owner = 'golam-sorwar';

export function authorize(env, version, get) {
  const sha = env.GITHUB_SHA;
  assert.equal(env.GITHUB_REPOSITORY, repo);
  assert.match(sha, /^[a-f0-9]{40}$/);
  assert.match(version, /^\d+\.\d+\.\d+$/);
  if (env.DRAFT === 'false' && env.PUBLISH === 'false') {
    assert.equal(env.GITHUB_EVENT_NAME, 'workflow_dispatch');
    assert.equal(env.GITHUB_ACTOR, owner);
    const retry = ['2', '3', '4'].includes(env.GITHUB_RUN_ATTEMPT) && env.GITHUB_TRIGGERING_ACTOR === 'github-actions[bot]';
    assert(env.GITHUB_TRIGGERING_ACTOR === owner || retry);
    assert(!env.CONTROLLER && !env.EXPECTED_SHA && !env.CI_RUN);
    assert.match(env.GITHUB_REF, /^refs\/heads\/(?:main|work\/[\w-][\w.-]*(?:\/[\w-][\w.-]*)*)$/);
    assert.equal(get('git/ref/' + env.GITHUB_REF.slice(5)).object.sha, sha, 'Trial branch moved');
    return;
  }
  assert.equal(env.GITHUB_REF, 'refs/heads/main');
  assert.equal(env.GITHUB_TRIGGERING_ACTOR, env.GITHUB_ACTOR);
  assert.equal(get('commits/main').sha, sha, 'Main moved');
  if (env.EXPECTED_SHA) assert.equal(env.EXPECTED_SHA, sha);
  if (env.PUBLISH !== 'true') {
    const releases = get('releases?per_page=100');
    assert(releases.length < 100 && !releases.some((r) => r.tag_name === 'v' + version), 'A release already exists');
  }
  if (!env.CONTROLLER) {
    assert.equal(env.GITHUB_ACTOR, owner);
    return;
  }
  assert.equal(env.GITHUB_ACTOR, 'github-actions[bot]');
  assert.match(env.CONTROLLER, /^[1-9]\d*$/);
  const run = get('actions/runs/' + env.CONTROLLER);
  assert.equal(String(run.id), env.CONTROLLER);
  assert.equal(run.repository.full_name, repo);
  assert.equal(run.head_repository.full_name, repo);
  assert.equal(run.path, '.github/workflows/prepare-release.yml');
  assert.equal(run.actor.login, owner);
  assert.equal(run.triggering_actor.login, owner);
  assert.equal(run.event, 'workflow_dispatch');
  const controller = 'Release controller run ' + env.CONTROLLER;
  const restart = '. What it started may not go on. Start Prepare and Publish Release again';
  assert.equal(run.run_attempt, 1, controller + ' was repeated. Only its first attempt may release' + restart);
  // A controller that has ended, was cancelled or still waits gives no authority.
  const status = /^[a-z_]{1,20}$/.test(run.status) ? run.status : 'unknown';
  assert.equal(run.status, 'in_progress', controller + ' is not in progress (' + status + ')' + restart);
  assert.equal(run.head_branch, 'main');
  assert.equal(run.head_sha, sha, controller + ' belongs to another commit' + restart);
  const prefix = 'Prepare v' + version + ' / publish ';
  if (env.PUBLISH === 'true') assert.equal(run.display_title, prefix + 'true');
  else {
    assert.equal(env.EXPECTED_SHA, sha);
    assert.match(env.CI_RUN ?? '', /^[1-9]\d*$/, 'Name the CI run that must be green');
    assert([prefix + 'false', prefix + 'true'].includes(run.display_title));
  }
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  try {
    authorize(process.env, JSON.parse(readFileSync('apps/desktop/package.json')).version, (path) =>
      JSON.parse(execFileSync('gh', ['api', 'repos/' + repo + '/' + path], { maxBuffer: 8 << 20 })),
    );
  } catch (error) {
    // One plain line at the top of the run says why it may not go on. The whole error follows.
    if (error?.code === 'ERR_ASSERTION' && !error.generatedMessage)
      console.log('::error::' + error.message.split('\n', 1)[0] + '.');
    throw error;
  }
}
