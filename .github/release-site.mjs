// Builds the website again after a release and checks the page that people see. The build reads the public
// release itself, so nothing is written to main and no personal token is needed.
import { requireActive } from './automation.mjs';
import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { execFileSync } from 'node:child_process';
import { appendFileSync, mkdtempSync, readFileSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { setTimeout as sleep } from 'node:timers/promises';
import { pathToFileURL } from 'node:url';
import { curl } from '../scripts/download.mjs';
import { checkAssets, files } from './verify-release.mjs';
import { owner, repo } from './owner-merge.mjs';
import { github } from './prepare-release.mjs';

const prefix = 'https://github.com/' + repo + '/releases/latest/download/';

/** What the website shows of a release, made by the script that its build uses. */
export function describe(release) {
  const folder = mkdtempSync(join(tmpdir(), 'release-site-'));
  try {
    const out = join(folder, 'release-assets.json');
    execFileSync(process.execPath, ['scripts/release-meta.mjs', '--gh-json', '-', '--out', out], { input: JSON.stringify(release) });
    return JSON.parse(readFileSync(out, 'utf8'));
  } finally {
    rmSync(folder, { recursive: true });
  }
}

export function onSite(html, shown) {
  return (
    html.includes(shown.tag) &&
    html.includes(shown.checksumsUrl) &&
    Object.values(shown.assets).every((a) => html.includes('href="' + prefix + a.filename + '"') && html.includes(a.size))
  );
}

// The release may have changed while the website job was waiting for a runner.
export function checkManifest(release, version, sha, manifest, notes) {
  const assets = checkAssets(release, version, sha, true, notes);
  assert.equal(assets['SHA256SUMS.txt'].digest, 'sha256:' + manifest);
  const hash = createHash('sha256');
  for (const name of files) {
    if (name !== 'SHA256SUMS.txt') hash.update(assets[name].digest.slice(7) + '  ' + name + '\n');
  }
  assert.equal(hash.digest('hex'), manifest, 'Public assets changed since verification');
}

/** Starts one build of the website and waits until the public page shows the release. */
export async function refresh({ shown, get, post, page, wait, report, tries = 60 }) {
  requireActive('prepare-release', await get('actions/workflows/prepare-release.yml'));
  requireActive('pages', await get('actions/workflows/pages.yml'));
  const id = (await post('actions/workflows/pages.yml/dispatches', { ref: 'main' }))?.workflow_run_id;
  assert(Number.isSafeInteger(id) && id > 0, 'Ambiguous dispatch. Inspect Actions before continuing');
  report('- Started website build ' + id);
  for (let i = 0; i < tries; i++) {
    await wait(20000);
    // A later change to the documents replaces this build. It reads the same release, so only the page counts.
    // An unreadable page is read again.
    if (onSite(await Promise.resolve().then(page).catch(() => ''), shown)) return id;
    // GitHub may show a new run a little late.
    const run = await get('actions/runs/' + id).catch(() => null);
    assert(!['failure', 'timed_out', 'startup_failure'].includes(run?.conclusion), 'The website build ' + id + ' failed. Read its log, then run this job again');
  }
  throw new Error('The public download page does not show ' + shown.tag + ' yet');
}

async function publishSite(env) {
  const { RELEASE_VERSION: version, RELEASE_SHA: sha, RELEASE_ID: id, RELEASE_MANIFEST: manifest } = env;
  assert.equal(env.GITHUB_REPOSITORY, repo);
  assert.equal(env.GITHUB_SHA, sha);
  assert.equal(env.GITHUB_REF, 'refs/heads/main');
  assert.equal(env.GITHUB_EVENT_NAME, 'workflow_dispatch');
  assert.equal(env.GITHUB_ACTOR, owner);
  assert.equal(env.GITHUB_TRIGGERING_ACTOR, owner);
  assert.match(version, /^\d+\.\d+\.\d+$/);
  assert.match(manifest, /^[a-f0-9]{64}$/);
  const { get, post } = github();
  async function verifiedRelease() {
    const release = await get('releases/latest');
    assert.equal(String(release.id), id);
    checkManifest(release, version, sha, manifest, readFileSync('docs/release-notes.md', 'utf8'));
    return release;
  }
  const report = (line) => {
    console.log(line);
    appendFileSync(env.GITHUB_STEP_SUMMARY, line + '\n');
  };
  const shown = describe(await verifiedRelease());
  await refresh({
    shown,
    get,
    post,
    wait: sleep,
    report,
    page: () => curl(['--max-time', '60', 'https://quirehut.golamsorwar.com/start.html']).toString('utf8'),
  });
  await verifiedRelease();
  report('- The download page shows ' + shown.tag + ' with ' + Object.keys(shown.assets).length + ' download links');
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) await publishSite(process.env);
