import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { readFileSync } from 'node:fs';
import { test } from 'node:test';
import { repo } from './owner-merge.mjs';
import { files } from './verify-release.mjs';
import { checkManifest, describe, onSite, refresh } from './release-site.mjs';

const version = '1.2.3';
const sha = 'a'.repeat(40);
const checksum = 'SHA256SUMS.txt';
const digest = (value) => createHash('sha256').update(value).digest('hex');

const website = () =>
  readFileSync('.github/workflows/prepare-release.yml', 'utf8').split('\n  website:\n')[1].split('\n  report:\n')[0];

test('the download page needs no personal token and its job cannot write to the repository', () => {
  assert(!website().includes('secrets.'));
  assert.match(website(), /^          GH_TOKEN: \$\{\{ github\.token \}\}$/m);
  assert.match(website(), /^      contents: read$/m);
  assert(!/contents: write|pull-requests:/.test(website()));
});

test('the published website reads the public release, and other builds use the copy in the repository', () => {
  const steps = readFileSync('.github/workflows/site.yml', 'utf8').split('\n      - name: ');
  const at = (name) => steps.findIndex((step) => step.startsWith(name));
  const step = steps[at('Read the latest public release')];
  assert.match(step, /^        if: inputs\.package$/m);
  assert.match(step, /releases\/latest" \| node scripts\/release-meta\.mjs --gh-json -/);
  assert(at('Read the latest public release') < at('Build and verify documentation'));
  assert.match(readFileSync('.github/workflows/pages.yml', 'utf8'), /site\.yml\n    with:\n      package: true\n/);
});

test('the update of the page rejects an installer changed after verification even if the manifest itself is unchanged', () => {
  const expected = files
    .filter((name) => name !== checksum)
    .sort()
    .map((name) => digest(name) + '  ' + name + '\n')
    .join('');
  const manifest = digest(expected);
  const release = {
    draft: false,
    prerelease: false,
    target_commitish: sha,
    name: 'QuireHut ' + version,
    tag_name: 'v' + version,
    body: 'notes',
    assets: files
      .map((name, i) => ({
        name,
        id: i + 1,
        state: 'uploaded',
        size: 50,
        digest: 'sha256:' + (name === checksum ? manifest : digest(name)),
        browser_download_url: 'https://github.com/' + repo + '/releases/download/v' + version + '/' + name,
      }))
      .reverse(),
  };
  const verify = () => checkManifest(release, version, sha, manifest, 'notes');
  verify();
  release.assets.find((asset) => asset.name.endsWith('.dmg')).digest = 'sha256:' + digest('replacement');
  assert.throws(verify, /assets changed/);
  release.assets.pop();
  assert.throws(verify);
});

const release = {
  tag_name: 'v' + version,
  published_at: '2026-01-02T03:04:05Z',
  assets: files.map((name) => ({ name, size: 142_000_000 })),
};
const pageFor = (shown) =>
  [
    shown.tag,
    shown.checksumsUrl,
    ...Object.values(shown.assets).map(
      (a) => 'href="https://github.com/' + repo + '/releases/latest/download/' + a.filename + '" ' + a.size,
    ),
  ].join('\n');

test('the page must show the version and the one download for each system', () => {
  const shown = describe(release);
  assert.equal(shown.tag, 'v' + version);
  assert.equal(Object.keys(shown.assets).length, 4);
  const html = pageFor(shown);
  assert(onSite(html, shown));
  assert(!onSite(html.replace('.dmg"', '.old"'), shown));
  assert(!onSite(html.replace(shown.tag, 'obsolete'), shown));
});

test('the README links every installer that the website shows', () => {
  const shown = JSON.parse(readFileSync('docs/.vitepress/release-assets.json', 'utf8'));
  const linked = [...readFileSync('README.md', 'utf8').matchAll(/^\|.*\/releases\/latest\/download\/([^)]+)\).* \d+ MB \|$/gm)];
  assert.deepEqual(linked.map((m) => m[1]).sort(), Object.keys(shown.assets).sort());
});

function build({ pages, conclusion = null, workflow = 'active', answer = { workflow_run_id: 7 } }) {
  const shown = describe(release);
  const posts = [];
  const run = refresh({
    shown,
    tries: 4,
    wait: async () => {},
    report: () => {},
    page: () => {
      const next = pages.shift();
      if (next === 'unreadable') throw new Error('HTTP 404');
      return next ? pageFor(shown) : 'v0.0.1';
    },
    get: async (path) => {
      const name = path.match(/^actions\/workflows\/(.+)\.yml$/)?.[1];
      if (name) return { path: '.github/workflows/' + name + '.yml', state: name === 'pages' ? workflow : 'active' };
      assert.equal(path, 'actions/runs/7');
      if (conclusion === 'missing') throw new Error('HTTP 404');
      return { conclusion };
    },
    post: async (path, body) => {
      posts.push([path, body]);
      return answer;
    },
  });
  return { posts, run };
}

test('the website is built once and the job waits until people see the release', async () => {
  for (const conclusion of [null, 'success', 'cancelled', 'missing']) {
    const { posts, run } = build({ pages: [false, 'unreadable', true], conclusion });
    assert.equal(await run, 7);
    assert.deepEqual(posts, [['actions/workflows/pages.yml/dispatches', { ref: 'main' }]]);
  }
});

test('a failed build, an old page and a stopped workflow are reported and nothing is started twice', async () => {
  for (const [options, reason, started] of [
    [{ pages: [], conclusion: 'failure' }, /website build 7 failed/, 1],
    [{ pages: [], conclusion: 'timed_out' }, /website build 7 failed/, 1],
    [{ pages: [], conclusion: 'startup_failure' }, /website build 7 failed/, 1],
    [{ pages: [], conclusion: 'success' }, /does not show v1\.2\.3 yet/, 1],
    [{ pages: [], answer: '' }, /Ambiguous dispatch/, 1],
    [{ pages: [true], workflow: 'disabled_manually' }, /pages.yml is enabled/, 0],
  ]) {
    const { posts, run } = build(options);
    await assert.rejects(run, reason);
    assert.equal(posts.length, started);
  }
});
