// Write only the two files derived from the verified public release. Never push to main.
import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { execFileSync } from 'node:child_process';
import { appendFileSync, readFileSync } from 'node:fs';
import { setTimeout as sleep } from 'node:timers/promises';
import { pathToFileURL } from 'node:url';
import { curl } from '../scripts/download.mjs';
import { checkAssets, files } from './verify-release.mjs';
import { currentPolicyRevision, isOwnerLogin, isPaused, isTrustedLogin, repo } from './automation-policy.mjs';
import { api, gh, merge, owner } from './owner-merge.mjs';

const index = 'docs/.vitepress/release-assets.json';
const read = (file) => readFileSync(file, 'utf8');
const prefix = 'https://github.com/' + repo + '/releases/latest/download/';

const standard = 'QuireHut-windows-x64-standard-setup.exe';

export function sizes(readme, metadata) {
  const title = /Size \(v\d+\.\d+\.\d+\)/g;
  assert.equal(readme.match(title)?.length, 1);
  const seen = new Set();
  const lines = readme.split('\n');
  const row = (name) => lines.findIndex((line) => line.startsWith('|') && line.includes(prefix + name + ')'));
  // A link to this installer leads nowhere until a release has it, so its row comes with the first one.
  if (metadata.assets[standard] && row(standard) < 0) {
    const full = row('QuireHut-windows-x64-setup.exe');
    assert(full >= 0, 'The README has no row for the full Windows installer');
    lines.splice(full, 0, '| **Windows** · PC with WebView2 | [Standard setup (.exe)](' + prefix + standard + ') | 0 MB |');
  }
  const result = lines
    .join('\n')
    .replace(title, 'Size (' + metadata.tag + ')')
    .split('\n')
    .map((line) => {
      if (!line.includes(prefix) || !line.startsWith('|')) return line;
      const name = line.split(prefix)[1].split(')')[0];
      const asset = metadata.assets[name];
      assert(asset && !seen.has(name) && / \d+ MB \|$/.test(line));
      seen.add(name);
      return line.replace(/ \d+ MB \|$/, ' ' + asset.size + ' |');
    });
  assert.deepEqual([...seen].sort(), Object.keys(metadata.assets).sort(), 'The README and the release show other installers');
  return result.join('\n');
}

export function render(release) {
  execFileSync(process.execPath, ['scripts/release-meta.mjs', '--gh-json', '-'], { input: JSON.stringify(release) });
  const metadata = read(index);
  return { [index]: metadata, 'README.md': sizes(read('README.md'), JSON.parse(metadata)) };
}

export function onSite(html, metadata) {
  return (
    html.includes(metadata.tag) &&
    html.includes(metadata.checksumsUrl) &&
    Object.values(metadata.assets).every((a) => html.includes('href="' + prefix + a.filename + '"') && html.includes(a.size))
  );
}

// The release may have changed while the website job was waiting for a runner or review.
export function checkManifest(release, version, sha, manifest, notes) {
  const assets = checkAssets(release, version, sha, true, notes);
  assert.equal(assets['SHA256SUMS.txt'].digest, 'sha256:' + manifest);
  const hash = createHash('sha256');
  for (const name of files) {
    if (name !== 'SHA256SUMS.txt') hash.update(assets[name].digest.slice(7) + '  ' + name + '\n');
  }
  assert.equal(hash.digest('hex'), manifest, 'Public assets changed since verification');
}

export function metadataPullsPath(ref) {
  assert.match(ref, /^work\/downloads-v\d+\.\d+\.\d+$/);
  return 'pulls?state=all&base=main&head=' + owner + ':' + ref;
}

async function updateMetadata(main, ref, { sha, version, data, author, manifest, report }) {
  const title = 'Show download sizes for QuireHut ' + version;
  const tree = api('git/trees', {
    base_tree: main.commit.tree.sha,
    tree: Object.entries(data).map(([path, content]) => ({ path, content, type: 'blob', mode: '100644' })),
  });
  if (tree.sha === main.commit.tree.sha) return sha;
  const existing = api('git/matching-refs/heads/' + ref).find((r) => r.ref === 'refs/heads/' + ref);
  let head;
  if (existing) {
    head = api('git/commits/' + existing.object.sha);
    assert.equal(head.tree.sha, tree.sha);
    assert.deepEqual(
      head.parents.map((p) => p.sha),
      [sha],
    );
  } else {
    head = api('git/commits', { tree: tree.sha, parents: [sha], message: title, author, committer: author });
    api('git/refs', { ref: 'refs/heads/' + ref, sha: head.sha });
  }
  const prs = api(metadataPullsPath(ref));
  assert(prs.length <= 1);
  const pr =
    prs[0] ??
    api('pulls', {
      base: 'main',
      head: ref,
      title,
      body: [
        '## What changes for people who use it',
        'The download page and README show sizes for v' + version + '.',
        '## How it was tested',
        'Verified all public files against SHA256SUMS.txt (' + manifest + ').',
        '## Checklist',
        '- [x] Release checks passed',
        '- [x] No personal files',
        '- [x] Sizes come from the public release',
        '## Related issue and limitations',
        'Confirm Pages deployment after merge.',
      ].join('\n\n'),
    });
  assert(isTrustedLogin(pr.user.login));
  assert(['User', 'Bot'].includes(pr.user.type));
  assert.equal(pr.head.sha, head.sha);
  assert.equal(pr.head.repo.full_name, repo);
  assert.equal(pr.base.ref, 'main');
  report('Download metadata PR https://github.com/' + repo + '/pull/' + pr.number);
  return merge(pr.number, head.sha, sha, true, 100);
}

// A Pages retry may run after the metadata PR has merged and its branch has been deleted.
// Only that exact change on top of frozen main can resume without a new PR.
export async function metadataRevision(options, get = api, update = updateMetadata) {
  const { sha, version, data, report } = options;
  const ref = 'work/downloads-v' + version;
  const main = get('commits/main');
  let merged;
  if (main.sha === sha) {
    merged = await update(main, ref, options);
  } else {
    merged = main.sha;
    assert.equal(main.parents[0].sha, sha, 'Unrelated changes on main');
    assert(
      main.files.length > 0 && main.files.every((f) => f.status === 'modified' && Object.hasOwn(data, f.filename)),
      'Unexpected files in the metadata change',
    );
    const associated = get('commits/' + merged + '/pulls');
    assert.equal(associated.length, 1, 'Expected one merged metadata PR');
    const [pr] = associated;
    assert(isTrustedLogin(pr.user.login));
    assert(['User', 'Bot'].includes(pr.user.type));
    assert.equal(pr.head.repo.full_name, repo);
    assert.equal(pr.head.ref, ref);
    assert.equal(pr.base.repo.full_name, repo);
    assert.equal(pr.base.ref, 'main');
    assert(pr.merged_at && pr.merge_commit_sha === merged, 'Expected the merged metadata PR');
  }
  for (const [path, content] of Object.entries(data)) {
    const file = get('contents/' + path + '?ref=' + merged);
    assert.equal(file.type, 'file');
    assert.equal(file.encoding, 'base64');
    assert(Buffer.from(file.content, 'base64').equals(Buffer.from(content)), 'Unexpected metadata in ' + path);
  }
  assert.equal(get('commits/main').sha, merged, 'Main moved during metadata verification');
  report('Verified metadata at ' + merged);
  return merged;
}

async function publishSite(env) {
  const { RELEASE_VERSION: version, RELEASE_SHA: sha, RELEASE_ID: id, RELEASE_MANIFEST: manifest } = env;
  assert.equal(env.GITHUB_REPOSITORY, repo);
  assert.equal(env.GITHUB_SHA, sha);
  assert.equal(env.GITHUB_REF, 'refs/heads/main');
  assert.equal(env.GITHUB_EVENT_NAME, 'workflow_dispatch');
  currentPolicyRevision(env);
  assert(isTrustedLogin(env.GITHUB_ACTOR, env));
  assert.equal(env.GITHUB_TRIGGERING_ACTOR, env.GITHUB_ACTOR);
  if (!isOwnerLogin(env.GITHUB_ACTOR)) assert(!isPaused(env), 'Automation is paused');
  assert.match(version, /^\d+\.\d+\.\d+$/);
  assert.match(manifest, /^[a-f0-9]{64}$/);
  assert(env.GH_TOKEN, 'Set RELEASE_PR_TOKEN in the release-metadata environment before opening a metadata PR');
  const account = JSON.parse(gh('api', 'user'));
  assert(isTrustedLogin(account.login, env));
  assert(['User', 'Bot'].includes(account.type));
  assert(Number.isSafeInteger(account.id));
  const author = { name: account.login, email: account.id + '+' + account.login + '@users.noreply.github.com' };
  function verifiedRelease() {
    const release = api('releases/latest');
    assert.equal(String(release.id), id);
    checkManifest(release, version, sha, manifest, read('docs/release-notes.md'));
    return release;
  }
  const release = verifiedRelease();
  const data = render(release);
  const report = (line) => {
    console.log(line);
    appendFileSync(env.GITHUB_STEP_SUMMARY, line + '\n');
  };
  const merged = await metadataRevision({ sha, version, data, author, manifest, report });
  for (let i = 0; i < 30; i++) {
    const [run] = api('actions/workflows/pages.yml/runs?head_sha=' + merged + '&branch=main&per_page=1').workflow_runs;
    if (run?.conclusion === 'success' && run.head_sha === merged) {
      const html = curl(['--max-time', '60', 'https://quirehut.golamsorwar.com/start.html']).toString('utf8');
      if (onSite(html, JSON.parse(data[index]))) {
        verifiedRelease();
        assert.equal(api('commits/main').sha, merged);
        const links = Object.keys(JSON.parse(data[index]).assets).length;
        report('Verified Pages deployment ' + run.id + ' and ' + links + ' download links for ' + release.tag_name);
        return;
      }
    }
    await sleep(30000);
  }
  throw new Error('Public metadata or Pages deployment not confirmed');
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) await publishSite(process.env);
