import assert from 'node:assert/strict';
import { generateKeyPairSync, sign } from 'node:crypto';
import { test } from 'node:test';
import { authorize } from './release-authority.mjs';
import { files, loggedManifest, checkAssets, checkJobs, checkSignature } from './verify-release.mjs';

const sha = 'a'.repeat(40);
const repo = 'golam-sorwar/QuireHut';
const owner = 'golam-sorwar';
const version = '1.0.0';

test('manual promotion is owner-only and automation must have explicit live authority on frozen main', () => {
  const env = {
    GITHUB_SHA: sha,
    GITHUB_REF: 'refs/heads/main',
    GITHUB_REPOSITORY: repo,
    GITHUB_ACTOR: owner,
    GITHUB_TRIGGERING_ACTOR: owner,
    PUBLISH: 'true',
  };
  const controller = {
    id: 9,
    path: '.github/workflows/prepare-release.yml',
    actor: { login: owner },
    triggering_actor: { login: owner },
    event: 'workflow_dispatch',
    run_attempt: 1,
    head_branch: 'main',
    head_sha: sha,
    status: 'in_progress',
    repository: { full_name: repo },
    head_repository: { full_name: repo },
    display_title: 'Prepare v1.0.0 / publish true',
  };
  let releases = [];
  const get = (path) => ({ 'commits/main': { sha }, 'actions/runs/9': controller, 'releases?per_page=100': releases })[path];
  authorize(env, version, get);
  const service = 'quirehut-bot[bot]';
  env.QUIREHUT_SERVICE_IDENTITY = service;
  env.GITHUB_ACTOR = env.GITHUB_TRIGGERING_ACTOR = service;
  assert.throws(() => authorize(env, version, get));
  env.GITHUB_ACTOR = env.GITHUB_TRIGGERING_ACTOR = owner;
  authorize(env, version, get);
  env.GITHUB_ACTOR = env.GITHUB_TRIGGERING_ACTOR = 'github-actions[bot]';
  assert.throws(() => authorize(env, version, get));
  env.CONTROLLER = '9';
  authorize(env, version, get);
  env.QUIREHUT_SERVICE_IDENTITY = service;
  env.GITHUB_ACTOR = env.GITHUB_TRIGGERING_ACTOR = 'github-actions[bot]';
  const serviceRun = (path) =>
    path === 'actions/runs/9' ? { ...controller, actor: { login: service }, triggering_actor: { login: service } } : get(path);
  authorize(env, version, serviceRun, () => 'false');
  env.QUIREHUT_AUTOMATION_PAUSED = 'false';
  assert.throws(() => authorize(env, version, serviceRun, () => 'true'), /paused/);
  assert.throws(
    () =>
      authorize(env, version, serviceRun, () => {
        throw new Error('unreadable');
      }),
    /paused/,
  );
  env.QUIREHUT_AUTOMATION_PAUSED = 'true';
  assert.throws(() => authorize(env, version, serviceRun, () => 'true'), /paused/);
  delete env.QUIREHUT_AUTOMATION_PAUSED;
  delete env.QUIREHUT_PAUSE_UNREADABLE;
  authorize(env, version, get, () => {
    throw new Error('owner emergency path');
  });
  delete env.QUIREHUT_SERVICE_IDENTITY;
  for (const change of [
    { status: 'completed' },
    { run_attempt: 2 },
    { head_sha: 'b'.repeat(40) },
    { event: 'pull_request' },
    { actor: { login: 'other' } },
    { triggering_actor: { login: 'other' } },
    { display_title: 'Prepare v1.0.0 / publish false' },
  ]) {
    assert.throws(() =>
      authorize(env, version, (path) => (path === 'actions/runs/9' ? { ...controller, ...change } : get(path))),
    );
  }
  env.EXPECTED_SHA = sha;
  env.PUBLISH = 'false';
  for (const run of [undefined, '', '0', '4 or 5']) assert.throws(() => authorize({ ...env, CI_RUN: run }, version, get));
  env.CI_RUN = '4';
  authorize(env, version, get);
  releases = [{ tag_name: 'v1.0.0', draft: true }];
  assert.throws(() => authorize(env, version, get));
  assert.throws(() => authorize(env, version, () => ({ sha: 'b'.repeat(40) })));
});

test('both the updater payload and the version comment must be signed by the pinned key', () => {
  const { publicKey, privateKey } = generateKeyPairSync('ed25519');
  const encode = (...bytes) => Buffer.concat(bytes).toString('base64');
  const wrap = (lines) => Buffer.from(lines.join('\n')).toString('base64');
  const id = Buffer.alloc(8, 3);
  const pub = wrap([
    'untrusted comment: key',
    encode(Buffer.from('Ed'), id, publicKey.export({ format: 'der', type: 'spki' }).subarray(-32)),
  ]);
  const digest = Buffer.alloc(64, 1);
  const signature = sign(null, digest, privateKey);
  const comment = 'timestamp:123\tfile:installer\tversion:1.0.0';
  const lines = [
    'untrusted comment: file',
    encode(Buffer.from('ED'), id, signature),
    'trusted comment: ' + comment,
    encode(sign(null, Buffer.concat([signature, Buffer.from(comment)]), privateKey)),
  ];
  checkSignature(pub, wrap(lines), digest, version);
  assert.throws(() => checkSignature(pub, wrap(lines), Buffer.alloc(64), version));
  assert.throws(() => checkSignature(pub, wrap(lines), digest, '2.0.0'));
  lines[2] = lines[2].replace('123', '124');
  assert.throws(() => checkSignature(pub, wrap(lines), digest, version));
});

test('draft inventory must contain exactly the expected files and release notes', () => {
  const assets = files.map((name, i) => ({ name, id: i + 1, state: 'uploaded', size: 50, digest: 'sha256:' + '1'.repeat(64) }));
  const draft = {
    draft: true,
    prerelease: false,
    target_commitish: sha,
    name: 'QuireHut 1.0.0',
    tag_name: 'v1.0.0',
    body: 'notes',
    assets,
  };
  assert.equal(files.length, 18);
  checkAssets(draft, version, sha, false, 'notes');
  for (const invalid of [
    { assets: assets.slice(1) },
    { assets: [...assets, assets[0]] },
    { body: 'changed' },
    { draft: false },
    { target_commitish: 'main' },
  ])
    assert.throws(() => checkAssets({ ...draft, ...invalid }, version, sha, false, 'notes'));
});

test('each installer needs a successful launch and signing step in the accepted run attempt', () => {
  const jobs = [
    'plan',
    'media',
    'build (ubuntu-24.04, linux-x64)',
    'build (macos-15, macos-apple-silicon)',
    'build-intel (macos-15-intel, macos-intel)',
    'build-windows (windows-2022, windows-x64)',
    'try-linux (ubuntu-24.04, linux-x64)',
    'try-windows (windows-2022, windows-x64)',
    'wait-for-ci',
    'draft',
  ].map((name) => {
    const sign = ['Sign the Tauri updater package'];
    const attempt = ['Install it and try it', 'Exercise local tools with the installed worker'];
    const steps = name.startsWith('try-')
      ? ['Check the downloaded files against the checksums of the build', ...attempt]
      : name.includes('macos')
        ? [...sign, ...attempt]
        : name.startsWith('build')
          ? sign
          : [];
    if (name.startsWith('try-linux')) steps.push('Test the Linux setup wizard');
    return { name, run_attempt: 2, conclusion: 'success', steps: steps.map((name) => ({ name, conclusion: 'success' })) };
  });
  checkJobs(jobs, 2);
  for (const { name } of jobs)
    assert.throws(() =>
      checkJobs(
        jobs.filter((job) => job.name !== name),
        2,
      ),
    );
  assert.throws(() => checkJobs([...jobs, jobs[0]], 2));
  jobs[2].run_attempt = 1;
  assert.throws(() => checkJobs(jobs, 2));
  jobs[2].run_attempt = 2;
  checkJobs(jobs, 2);
  // Every one of these steps counts, in the job where it belongs.
  for (const job of jobs)
    for (const step of job.steps) {
      step.conclusion = 'skipped';
      assert.throws(() => checkJobs(jobs, 2), new RegExp(step.name), job.name);
      step.conclusion = 'success';
    }
});

test('the draft log must record every digest exactly once in checksum order', () => {
  const lines = files
    .filter((name) => name !== 'SHA256SUMS.txt')
    .map((name) => '2026-01-01T04:05:06.112Z ' + 'a'.repeat(64) + '  ' + name);
  assert.match(loggedManifest(lines.join('\r\n')), /^[a-f0-9]{64}$/);
  assert.throws(() => loggedManifest(lines.slice(1).join('\n')));
  assert.throws(() => loggedManifest([...lines, lines[0]].join('\n')));
});

test('installer trials must be requested by the owner on the current main or a work branch', () => {
  const env = {
    GITHUB_SHA: sha,
    GITHUB_REF: 'refs/heads/work/upgrade',
    GITHUB_REPOSITORY: repo,
    GITHUB_ACTOR: owner,
    GITHUB_TRIGGERING_ACTOR: owner,
    GITHUB_EVENT_NAME: 'workflow_dispatch',
    GITHUB_RUN_ATTEMPT: '1',
    DRAFT: 'false',
    PUBLISH: 'false',
  };
  const get = (path) => {
    assert(['git/ref/heads/work/upgrade', 'git/ref/heads/main'].includes(path));
    return { object: { sha } };
  };
  authorize(env, version, get);
  authorize({ ...env, GITHUB_REF: 'refs/heads/main' }, version, get);
  for (const change of [
    { GITHUB_ACTOR: 'other', GITHUB_TRIGGERING_ACTOR: 'other' },
    { GITHUB_TRIGGERING_ACTOR: 'other' },
    { GITHUB_TRIGGERING_ACTOR: 'github-actions[bot]' },
    { GITHUB_REPOSITORY: 'fork/QuireHut' },
    { GITHUB_EVENT_NAME: 'pull_request' },
    { GITHUB_REF: 'refs/tags/work/upgrade' },
    { GITHUB_REF: 'refs/heads/external' },
    { GITHUB_SHA: 'b'.repeat(40) },
    { CONTROLLER: '23' },
    { CI_RUN: '23' },
  ]) assert.throws(() => authorize({ ...env, ...change }, version, get));
  authorize({ ...env, GITHUB_TRIGGERING_ACTOR: 'github-actions[bot]', GITHUB_RUN_ATTEMPT: '2' }, version, get);
});
