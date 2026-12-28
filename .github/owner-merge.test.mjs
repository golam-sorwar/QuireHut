import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { test } from 'node:test';
import {
  currentCiResult,
  eligible,
  emergencyOverride,
  releaseFrozen,
  repo,
  owner,
  selectCiRun,
  squashTitle,
} from './owner-merge.mjs';
import { onSite, sizes } from './release-site.mjs';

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
  path: '.github/workflows/ci.yml',
  conclusion: 'success',
};
const check = { name: 'CI result', run_id: 9, run_attempt: 2, head_sha: sha, conclusion: 'success' };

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

test('merge looks past skipped CI runs and still requires a green result on the exact head', () => {
  const skipped = { ...run, id: 11, conclusion: 'skipped', display_title: 'PR #7 against ' + base };
  const stale = { ...run, id: 10, conclusion: 'success', display_title: 'PR #7 against ' + sha };
  const green = { ...run, conclusion: 'success' };
  assert.equal(selectCiRun([skipped, green], sha, base, 7), green);
  assert.equal(selectCiRun([skipped], sha, base, 7), undefined);
  assert.equal(selectCiRun([stale], sha, base, 7), undefined);
  assert.equal(selectCiRun([{ ...green, head_sha: base }], sha, base, 7), undefined);
  const source = readFileSync('.github/owner-merge.mjs', 'utf8');
  assert.match(source, /runs\?event=pull_request&head_sha=' \+ sha \+ '&per_page=10'/);
  assert(!/per_page=1'/.test(source));
});

test('a skipped, pending or missing CI result never counts as a successful required check', () => {
  const ready = { id: 3, name: 'CI result', head_sha: sha, status: 'completed', conclusion: 'success' };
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
  const workflow = readFileSync('.github/workflows/owner-merge.yml', 'utf8');
  assert.match(workflow, /group: merge-main-serial/);
  assert.match(workflow, /emergency_override:/);
  assert.match(workflow, /override_reason:/);
  assert.match(workflow, /sparse-checkout: \.github\/owner-merge\.mjs/);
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
  for (const bad of ['', ' ', 'a'.repeat(73), 'Fix\nbody', 'Fix\rbody', 'Fix the reader.', 'fix: read']) {
    assert.throws(() => squashTitle(bad, 19));
  }
});
