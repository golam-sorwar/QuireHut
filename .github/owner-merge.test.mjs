import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { test } from 'node:test';
import { eligible, merge, refreshPause, repo, owner, squashMessage, squashTitle } from './owner-merge.mjs';
import { isPaused, squashFits } from './automation-policy.mjs';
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
  title: 'Keep the reader smooth',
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
    { title: 'Reduce gaps when scrolling scanned PDFs and release idle reader data' },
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
  assert(!squashFits(title, 19));
  assert(squashFits('Keep the reader smooth', 20));
  for (const bad of ['', ' ', 'a'.repeat(73), 'Fix\nbody', 'Fix\rbody', 'Fix the reader.', 'fix: read']) {
    assert.throws(() => squashTitle(bad, 19));
  }
});

test('a squash merge keeps a clean title and a clean message', () => {
  assert.equal(squashTitle('Keep the reader smooth', 21), 'Keep the reader smooth (#21)');
  assert(squashTitle('Keep the reader smooth', 21).length <= 72);
  assert.equal(
    squashMessage('Keep the reader smooth.\n\nCo-Authored-By: Ada Lovelace <ada@example.com>'),
    'Keep the reader smooth.\n\nCo-Authored-By: Ada Lovelace <ada@example.com>',
  );
  assert.equal(
    squashMessage('Keep the reader smooth.', [
      { commit: { message: 'Keep the reader smooth\n\nCo-Authored-By: Ada Lovelace <ada@example.com>' } },
    ]),
    'Keep the reader smooth.\n\nCo-Authored-By: Ada Lovelace <ada@example.com>',
  );
  assert.throws(() =>
    eligible(
      { ...pr, mergeable: true, body: 'Keep the reader smooth.\n\nCo-Authored-By: Cursor Agent <cursoragent@cursor.com>' },
      sha,
      base,
      decision,
      run,
      [check],
    ),
  );
});

test('a configured service identity can open a trusted work branch pull request', () => {
  const env = { QUIREHUT_SERVICE_IDENTITY: 'quirehut-bot[bot]' };
  const ready = (change = {}) =>
    eligible({ ...pr, mergeable: true, user: { login: 'quirehut-bot[bot]', type: 'Bot' }, ...change }, sha, base, decision, run, [check], env);
  assert(ready());
  assert.throws(() => ready({ user: { login: 'other[bot]', type: 'Bot' } }));
  assert(isPaused({ QUIREHUT_AUTOMATION_PAUSED: 'true' }));
  assert(!isPaused({ QUIREHUT_AUTOMATION_PAUSED: 'false' }));
});

test('a service-identity merge reads the live pause switch and stops when it cannot be confirmed', async () => {
  const service = {
    GITHUB_ACTOR: 'quirehut-bot[bot]',
    QUIREHUT_SERVICE_IDENTITY: 'quirehut-bot[bot]',
    QUIREHUT_AUTOMATION_PAUSED: 'false',
  };
  refreshPause({ ...service }, () => 'false');
  assert.throws(() => refreshPause({ ...service }, () => 'true'), /paused/);
  assert.throws(
    () =>
      refreshPause({ ...service }, () => {
        throw new Error('unreadable');
      }),
    /paused/,
  );
  refreshPause({ ...service, GITHUB_ACTOR: owner }, () => {
    throw new Error('owner emergency path');
  });

  const writes = [];
  const open = {
    ...pr,
    mergeable: true,
    commits: 1,
    body: 'Keep the reader smooth.',
    user: { login: 'quirehut-bot[bot]', type: 'Bot' },
  };
  const io = (live) => ({
    readPause: () => live,
    api: (path, body, method) => {
      if (method === 'PUT') writes.push(path);
      if (path === 'pulls/7') return open;
      throw new Error('Unexpected API query: ' + path);
    },
    gh: () => {
      throw new Error('Unexpected GitHub query');
    },
  });
  await assert.rejects(merge(7, sha, base, true, 1, { ...service }, io('true')), /paused/);
  await assert.rejects(
    merge(7, sha, base, true, 1, { ...service }, {
      ...io('false'),
      readPause: () => {
        throw new Error('unreadable');
      },
    }),
    /paused/,
  );
  assert.deepEqual(writes, []);
});

test('a service-identity merge rechecks the live pause switch immediately before writing', async () => {
  const service = {
    GITHUB_ACTOR: 'quirehut-bot[bot]',
    QUIREHUT_SERVICE_IDENTITY: 'quirehut-bot[bot]',
    QUIREHUT_AUTOMATION_PAUSED: 'false',
  };
  const writes = [];
  let reads = 0;
  const open = {
    ...pr,
    mergeable: true,
    commits: 1,
    body: 'Keep the reader smooth.',
    user: { login: 'quirehut-bot[bot]', type: 'Bot' },
  };
  await assert.rejects(
    merge(7, sha, base, true, 1, service, {
      readPause: () => (++reads === 1 ? 'false' : 'true'),
      api: (path, body, method) => {
        if (method === 'PUT') writes.push(path);
        if (path === 'pulls/7') return open;
        if (path.startsWith('actions/workflows/ci.yml/runs?')) return { workflow_runs: [run] };
        if (path === 'actions/runs/9/attempts/2/jobs?per_page=100') return { jobs: [check], total_count: 1 };
        if (path === 'pulls/7/commits?per_page=100')
          return [
            {
              author: { login: 'quirehut-bot[bot]' },
              committer: { login: 'quirehut-bot[bot]' },
              commit: { message: 'Keep the reader smooth\n\nCo-Authored-By: Ada Lovelace <ada@example.com>' },
            },
          ];
        if (path === 'commits/main') return { sha: base };
        throw new Error('Unexpected API query: ' + path);
      },
      gh: () =>
        JSON.stringify({
          data: { repository: { pullRequest: decision } },
        }),
    }),
    /paused/,
  );
  assert.equal(reads, 2);
  assert.deepEqual(writes, []);
});

test('a squash merge keeps human coauthor credits from the source commits', async () => {
  const writes = [];
  const open = {
    ...pr,
    mergeable: true,
    commits: 1,
    body: 'Keep the reader smooth.',
  };
  const merged = await merge(7, sha, base, true, 1, { GITHUB_ACTOR: owner }, {
    readPause: () => {
      throw new Error('owner emergency path');
    },
    api: (path, body, method) => {
      if (method === 'PUT') {
        writes.push(body);
        return { merged: true, sha: 'c'.repeat(40) };
      }
      if (path === 'pulls/7') return writes.length ? { ...open, merge_commit_sha: 'c'.repeat(40) } : open;
      if (path.startsWith('actions/workflows/ci.yml/runs?')) return { workflow_runs: [run] };
      if (path === 'actions/runs/9/attempts/2/jobs?per_page=100') return { jobs: [check], total_count: 1 };
      if (path === 'pulls/7/commits?per_page=100')
        return [
          {
            author: { login: owner },
            committer: { login: owner },
            commit: { message: 'Keep the reader smooth\n\nCo-Authored-By: Ada Lovelace <ada@example.com>' },
          },
        ];
      if (path === 'commits/main') return { sha: base };
      throw new Error('Unexpected API query: ' + path);
    },
    gh: () =>
      JSON.stringify({
        data: { repository: { pullRequest: decision } },
      }),
  });
  assert.equal(merged, 'c'.repeat(40));
  assert.equal(writes.length, 1);
  assert.equal(writes[0].commit_message, 'Keep the reader smooth.\n\nCo-Authored-By: Ada Lovelace <ada@example.com>');
});
