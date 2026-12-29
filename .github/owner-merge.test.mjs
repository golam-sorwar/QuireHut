import assert from 'node:assert/strict';
import subprocess, { spawnSync } from 'node:child_process';
import { syncBuiltinESMExports } from 'node:module';
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { test } from 'node:test';
import {
  completeReleases,
  completeRuns,
  currentCiResult,
  eligible,
  emergencyOverride,
  merge,
  metadataBranch,
  newestCiRun,
  releaseFrozen,
  repo,
  owner,
  squashDetails,
  squashMessage,
  squashTitle,
} from './owner-merge.mjs';
import { metadataRevision, onSite, sizes } from './release-site.mjs';

const sha = 'a'.repeat(40);
const base = 'b'.repeat(40);
const source = { full_name: repo };
const pr = {
  number: 7,
  user: { login: owner, type: 'User' },
  head: { repo: source, ref: 'work/change', sha },
  base: { repo: source, ref: 'main', sha: base },
  state: 'open',
  draft: false,
};
const decision = { headRefOid: sha, baseRefOid: base, reviewDecision: 'APPROVED', mergeStateStatus: 'CLEAN' };
const run = {
  id: 9,
  run_attempt: 2,
  display_title: 'PR #7 against ' + base,
  status: 'completed',
  head_repository: source,
  head_sha: sha,
  head_branch: 'work/change',
  event: 'pull_request',
  path: '.github/workflows/pull-request.yml',
  conclusion: 'success',
};
const check = { name: 'Pull request checks', run_id: 9, run_attempt: 2, head_sha: sha, conclusion: 'success' };

test('a PR without required reviews can merge only when GitHub and CI agree', () => {
  const ready = (reviewDecision, mergeStateStatus = 'CLEAN', mergeable = true, jobs = [check]) =>
    eligible({ ...pr, mergeable }, sha, base, { ...decision, reviewDecision, mergeStateStatus }, run, jobs);
  assert(ready(null));
  assert(!ready(null, 'BLOCKED'));
  assert(!ready(null, 'CLEAN', false));
  assert(!ready(null, 'CLEAN', true, []));
  for (const review of ['REVIEW_REQUIRED', 'CHANGES_REQUESTED', 'UNKNOWN', undefined]) assert(!ready(review));
});

test('a designated owner PR must still have its exact approved head, base and successful checks', () => {
  const ready = (change = {}, state = {}, ci = {}, checks = [check]) =>
    eligible({ ...pr, mergeable: true, ...change }, sha, base, { ...decision, ...state }, { ...run, ...ci }, checks);
  assert(ready());
  for (const change of [
    { user: { login: 'dependabot[bot]', type: 'Bot' } },
    { user: { login: 'other', type: 'User' } },
    { head: { ...pr.head, repo: { full_name: 'other/QuireHut' } } },
    { head: { ...pr.head, sha: base } },
    { head: { ...pr.head, ref: 'dependabot/npm' } },
    { base: { ...pr.base, sha } },
    { draft: true },
    { state: 'closed' },
  ])
    assert.throws(() => ready(change));
  for (const change of [{ reviewDecision: 'REVIEW_REQUIRED' }, { mergeStateStatus: 'BLOCKED' }, { mergeStateStatus: 'BEHIND' }])
    assert(!ready({}, change));
  for (const change of [
    { display_title: 'PR #8 against ' + base },
    { display_title: 'PR #7 against ' + sha },
    { status: 'in_progress' },
    { display_title: undefined },
    { conclusion: 'failure' },
    { head_sha: base },
    { event: 'push' },
    { path: 'other.yml' },
  ])
    assert(!ready({}, {}, change));
  for (const checks of [[], [check, check], [{ ...check, run_attempt: 1 }], [{ ...check, conclusion: 'skipped' }]])
    assert(!ready({}, {}, {}, checks));
  for (const conclusion of ['pending', 'cancelled', 'neutral', 'failure'])
    assert(!ready({}, {}, {}, [{ ...check, conclusion }]));
});

test('the newest run for the exact head and base decides the merge', () => {
  const failed = { ...run, id: 11, conclusion: 'failure' };
  assert.equal(newestCiRun([run, failed], sha, base, 7), failed);
  assert.equal(newestCiRun([{ ...run, id: 12, status: 'in_progress', conclusion: null }, run], sha, base, 7).id, 12);
  for (const other of [{ head_sha: base }, { display_title: 'PR #7 against ' + sha }, { path: '.github/workflows/ci.yml' }])
    assert.equal(newestCiRun([{ ...run, id: 13, ...other }, run], sha, base, 7), run);
  assert.equal(newestCiRun([], sha, base, 7), undefined);
});

test('a renamed pull request cannot reuse the title checked before the edit', () => {
  const pr = { title: 'Improve local previews', number: 7 };
  const messages = ['Fix previews\n\nKeep this explanation.\nWork-Session: example'];
  assert.deepEqual(squashDetails(pr, pr, messages), {
    commit_title: 'Improve local previews (#7)',
    commit_message: 'Keep this explanation.',
  });
  assert.throws(() => squashDetails(pr, { ...pr, title: 'Choose a different title' }, messages), /title changed/);
});

test('the merged commit keeps every message without the lines that tools add', () => {
  const traces = '\n\nSome-Thread-ID: https://example.com/1\nCo-Authored-By: A <a@example.com>\n';
  assert.equal(squashMessage(['Read pages faster\n\nThe session: opened once.' + traces]), 'The session: opened once.');
  assert.equal(squashMessage(['Read pages faster' + traces]), '');
  assert.equal(squashMessage(['One' + traces, 'Two\n\nWhy two.\n']), '* One\n\n* Two\n\nWhy two.');
  assert.throws(() => squashMessage([]));
  assert.equal(squashMessage(['Fix layout\r\rKeep this\rCo-Authored-By: A <a@example.com>']), 'Keep this');
  assert.throws(() => squashTitle('Co-Authored-By: A <a@example.com>', 7));
  assert.throws(() => squashTitle('Work-Thread-ID: 8', 7));
});

test('a filtered subject never consumes the first line of the squash body', () => {
  assert.equal(squashMessage(['Work-Session: 42\n\nKeep this.\nAnd this.']), 'Keep this.\nAnd this.');
});

test('the title, squash message and commit hook agree on trailers and session links', (t) => {
  const dir = mkdtempSync(join(tmpdir(), 'commit-hook-'));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  const file = join(dir, 'message');
  const hook = (message) => {
    writeFileSync(file, message);
    return spawnSync(process.execPath, ['scripts/rules.mjs', '--message', file], { encoding: 'utf8' });
  };
  const trailers = [
    'Co-Authored-By : A <a@example.com>',
    'Work-Session : 42',
    'Generated-with: tool',
    '[Open session](https://cursor.com/agents/123)',
    'https://chatgpt.com/codex/tasks/123',
  ];
  for (const trailer of trailers) assert.throws(() => squashTitle(trailer, 7), trailer);
  const body = 'Keep the cursor position.\nRead a file generated by the worker.';
  const message = 'Keep the session open\n\n' + body + '\r' + trailers.join('\r');
  assert.equal(squashMessage([message]), body);
  const result = hook(message);
  assert.equal(result.status, 0, result.stderr);
  assert.equal(readFileSync(file, 'utf8'), 'Keep the session open\n\n' + body + '\n');
  const empty = hook(trailers.join('\n') + '\n# comment');
  assert.equal(empty.status, 1);
  assert.match(empty.stderr, /needs a subject/);
});

test('a skipped, pending or missing check never counts as a successful required check', () => {
  const ready = { id: 3, name: 'Pull request checks', head_sha: sha, status: 'completed', conclusion: 'success' };
  assert(currentCiResult([ready], sha));
  assert(!currentCiResult([], sha));
  for (const conclusion of ['skipped', 'pending', 'cancelled', 'neutral', 'failure', null])
    assert(!currentCiResult([{ ...ready, conclusion }], sha));
  assert(!currentCiResult([{ ...ready, status: 'in_progress', conclusion: null }], sha));
  assert(!currentCiResult([{ ...ready, head_sha: base }], sha));
  assert(!currentCiResult([{ ...ready, id: 4, conclusion: 'skipped' }, ready], sha));
});

test('an active release freezes merges unless the owner records an emergency reason', () => {
  assert(!releaseFrozen({}));
  assert(releaseFrozen({ prepareRuns: [{ status: 'in_progress' }] }));
  assert(releaseFrozen({ prepareRuns: [{ status: 'queued' }] }));
  assert(releaseFrozen({ releaseRuns: [{ status: 'waiting', display_title: 'Prepare private draft' }] }));
  assert(!releaseFrozen({ releaseRuns: [{ status: 'in_progress', display_title: 'Try installers' }] }));
  assert(releaseFrozen({ releases: [{ draft: true }] }));
  assert(!releaseFrozen({ releases: [{ draft: false }] }));
  assert(!emergencyOverride(owner, owner, false, ''));
  assert(emergencyOverride(owner, owner, true, 'Release controller is stuck'));
  assert.throws(() => emergencyOverride('other', owner, true, 'Need to merge'));
  assert.throws(() => emergencyOverride(owner, 'other', true, 'Need to merge'));
  assert.throws(() => emergencyOverride(owner, owner, true, '  '));
  assert.throws(() => emergencyOverride(undefined, owner, true, 'Need to merge'));
  assert.throws(() => emergencyOverride(owner, undefined, true, 'Need to merge'));
  assert.throws(() => emergencyOverride('', owner, true, 'Need to merge'));
  const source = readFileSync('.github/owner-merge.mjs', 'utf8');
  assert(!/options\.actor \?\? owner/.test(source));
  assert(!/options\.triggering \?\? owner/.test(source));
  const workflow = readFileSync('.github/workflows/owner-merge.yml', 'utf8');
  assert.match(workflow, /group: merge-main-serial/);
  assert.match(workflow, /emergency_override:/);
  assert.match(workflow, /override_reason:/);
  assert.match(workflow, /sparse-checkout:\s*\|\s*\.github\/owner-merge\.mjs\s+\.github\/automation\.mjs\s+sparse-checkout-cone-mode: false/);
});

test('a truncated freeze page or a full release list stops the merge', () => {
  assert.deepEqual(completeRuns({ workflow_runs: [{ id: 1 }], total_count: 1 }), [{ id: 1 }]);
  assert.throws(() => completeRuns({ workflow_runs: [{ id: 1 }], total_count: 2 }));
  assert.throws(() => completeRuns({ workflow_runs: [], total_count: 1 }));
  assert.throws(() =>
    completeRuns({
      workflow_runs: Array.from({ length: 100 }, (_, id) => ({ id, status: 'in_progress' })),
      total_count: 100,
    }),
  );
  assert.equal(completeReleases(Array.from({ length: 99 }, () => ({ draft: false }))).length, 99);
  assert.throws(() => completeReleases(Array.from({ length: 100 }, () => ({ draft: false }))));
  const source = readFileSync('.github/owner-merge.mjs', 'utf8');
  assert.match(source, /actions\/workflows\/' \+ workflow \+ '\/runs\?status=' \+ status \+ '&per_page=100'/);
  assert(!/workflowHistory/.test(source));
  assert.match(source, /releases\?per_page=100/);
});

test('more than 100 completed release runs do not freeze a merge', () => {
  const completed = Array.from({ length: 101 }, (_, id) => ({
    id,
    status: 'completed',
    conclusion: 'success',
    display_title: 'Prepare private draft',
  }));
  assert(!releaseFrozen({ prepareRuns: [], releaseRuns: [], releases: [] }));
  assert(!releaseFrozen({ releaseRuns: completed.filter((run) => run.status !== 'completed') }));
  const source = readFileSync('.github/owner-merge.mjs', 'utf8');
  for (const status of ['in_progress', 'queued', 'waiting', 'pending', 'requested'])
    assert.match(source, new RegExp("'" + status + "'"));
});

test('truncated active runs fail closed even when the visible run is the allowed release', () => {
  const allowed = {
    id: 44,
    status: 'in_progress',
    path: '.github/workflows/prepare-release.yml',
  };
  assert.throws(() => completeRuns({ workflow_runs: [allowed], total_count: 2 }));
  assert.throws(() =>
    completeRuns({
      workflow_runs: [allowed, ...Array.from({ length: 99 }, (_, id) => ({ id: id + 100, status: 'in_progress' }))],
      total_count: 100,
    }),
  );
});

test('only the active release metadata pull request may ignore its own prepare-release run', () => {
  const prepare = {
    id: 44,
    status: 'in_progress',
    path: '.github/workflows/prepare-release.yml',
  };
  assert(metadataBranch('work/downloads-v1.2.3'));
  assert(!metadataBranch('work/change'));
  assert(!metadataBranch('work/downloads-v1.2'));
  assert(
    !releaseFrozen({
      prepareRuns: [prepare],
      allowReleaseRunId: '44',
      metadata: true,
    }),
  );
  assert(
    releaseFrozen({
      prepareRuns: [prepare],
      allowReleaseRunId: '44',
      metadata: false,
    }),
  );
  assert(
    releaseFrozen({
      prepareRuns: [prepare],
      allowReleaseRunId: '45',
      metadata: true,
    }),
  );
  assert(
    releaseFrozen({
      prepareRuns: [prepare, { ...prepare, id: 45 }],
      allowReleaseRunId: '44',
      metadata: true,
    }),
  );
  assert(
    releaseFrozen({
      prepareRuns: [prepare],
      releaseRuns: [{ status: 'in_progress', display_title: 'Prepare private draft' }],
      allowReleaseRunId: '44',
      metadata: true,
    }),
  );
  assert(
    releaseFrozen({
      prepareRuns: [prepare],
      releases: [{ draft: true }],
      allowReleaseRunId: '44',
      metadata: true,
    }),
  );
});

test('the README and public site must account for every download', () => {
  const metadata = JSON.parse(readFileSync('docs/.vitepress/release-assets.json'));
  const readme = readFileSync('README.md', 'utf8');
  assert.equal(sizes(readme, metadata), readme);
  assert.throws(() => sizes(readme.replace('intel.dmg)', 'intel.other)'), metadata));
  const html = [
    metadata.tag,
    metadata.checksumsUrl,
    ...Object.values(metadata.assets).map(
      (a) => 'href="https://github.com/' + repo + '/releases/latest/download/' + a.filename + '" ' + a.size,
    ),
  ].join('\n');
  assert(onSite(html, metadata));
  assert(!onSite(html.replace('.dmg"', '.old"'), metadata));
  assert(!onSite(html.replace(metadata.tag, 'obsolete'), metadata));
});

test('the README gets a row for the Standard Windows installer as soon as a release has one', () => {
  const metadata = JSON.parse(readFileSync('docs/.vitepress/release-assets.json'));
  const standard = 'QuireHut-windows-x64-standard-setup.exe';
  const row = (line) => line.includes('/latest/download/' + standard + ')');
  // The published page may have the row already.
  const readme = readFileSync('README.md', 'utf8')
    .split('\n')
    .filter((line) => !row(line))
    .join('\n');
  delete metadata.assets[standard];
  const before = sizes(readme, metadata);
  assert(!before.includes(standard));

  metadata.assets[standard] = { filename: standard, bytes: 170_000_000, size: '170 MB' };
  const lines = sizes(readme, metadata).split('\n');
  const at = lines.findIndex(row);
  assert.equal(
    lines[at],
    '| **Windows** · PC with WebView2 | [Standard setup (.exe)](https://github.com/' +
      repo +
      '/releases/latest/download/' +
      standard +
      ') | 170 MB |',
  );
  assert(lines[at + 1].includes('/latest/download/QuireHut-windows-x64-setup.exe)'));
  assert.equal(lines.filter((_, i) => i !== at).join('\n'), before, 'Nothing else changes');

  // The next release only updates the size.
  metadata.assets[standard].size = '171 MB';
  const again = sizes(lines.join('\n'), metadata).split('\n');
  assert.equal(again.filter(row).length, 1);
  assert(again[at].endsWith(' 171 MB |'));

  // A download that the README does not show, or that the release does not have, stops the update.
  assert.throws(() => sizes(readme, { ...metadata, assets: { ...metadata.assets, 'QuireHut-other.exe': { size: '1 MB' } } }));
  delete metadata.assets[standard];
  assert.throws(() => sizes(lines.join('\n'), metadata));
});

test('the squash subject fits the repository limit including any pull request number', () => {
  const title = 'Reduce gaps when scrolling scanned PDFs and release idle reader data';
  assert.equal((title + ' (#19)').length, 74);
  assert.equal(squashTitle(title, 19), title);
  assert.equal(squashTitle('Keep the reader smooth', 20), 'Keep the reader smooth (#20)');
  assert.equal(squashTitle('a'.repeat(65), 100).length, 72);
  assert.equal(squashTitle('a'.repeat(72), 100).length, 72);
  assert.equal(squashTitle('Fix the reader (#21)', 21), 'Fix the reader (#21)');
  // A subject too long for the number is used as-is. The commit hook strips the skip marker.
  assert.throws(() => squashTitle('x'.repeat(61) + '. [skip ci]', 19));
  for (const bad of ['', ' ', 'a'.repeat(73), 'Fix\nbody', 'Fix\rbody', 'Fix the reader.', 'fix: read']) {
    assert.throws(() => squashTitle(bad, 19));
  }
});

test('a live stop blocks a verified owner merge even with a freeze override and stops later metadata writes', async (t) => {
  const writes = [];
  let reads = 0;
  const mock = t.mock.method(subprocess, 'execFileSync', (command, args) => {
    assert.equal(command, 'gh');
    if (args[1] === 'graphql') return JSON.stringify({ data: { repository: { pullRequest: decision } } });
    const path = args[1].slice(('repos/' + repo + '/').length);
    if (args[3] !== 'GET') writes.push(path);
    if (path === 'pulls/7') return JSON.stringify({ ...pr, mergeable: true, commits: 1, title: 'Update the download page' });
    if (path.startsWith('actions/workflows/pull-request.yml/runs?')) return JSON.stringify({ workflow_runs: [run] });
    if (path.includes('/jobs?')) return JSON.stringify({ total_count: 1, jobs: [check] });
    if (path.includes('/check-runs?')) return JSON.stringify({ check_runs: [check] });
    if (path.includes('/commits?')) return JSON.stringify([{ author: { login: owner }, commit: { message: 'Update sizes' } }]);
    if (path === 'commits/main') return JSON.stringify({ sha: base, commit: { tree: { sha } } });
    if (path === 'actions/workflows/owner-merge.yml')
      return JSON.stringify({ path: '.github/workflows/owner-merge.yml', state: 'disabled_manually' });
    if (path === 'actions/workflows/prepare-release.yml')
      return JSON.stringify({ path: '.github/workflows/prepare-release.yml', state: ++reads === 1 ? 'active' : 'disabled_manually' });
    if (path === 'git/trees') return JSON.stringify({ sha: 'c'.repeat(40) });
    if (path.startsWith('git/matching-refs/')) return '[]';
    assert.fail('Unexpected request ' + path);
  });
  syncBuiltinESMExports();
  t.after(() => {
    mock.mock.restore();
    syncBuiltinESMExports();
  });
  await assert.rejects(
    merge(7, sha, base, true, 1, { actor: owner, triggering: owner, override: true, reason: 'Release interrupted' }),
    /owner-merge.yml is enabled/,
  );
  assert.deepEqual(writes, []);
  await assert.rejects(
    metadataRevision({ sha: base, version: '1.2.3', data: { 'README.md': 'Sizes' } }),
    /prepare-release.yml is enabled/,
  );
  assert.deepEqual(writes, ['git/trees']);
});
