// Only GETs for the accepted inputs may be repeated. Never run a release
// command supplied by the caller or pass a downloaded byte to the terminal.
import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { once } from 'node:events';
import { closeSync, existsSync, fstatSync, mkdtempSync, openSync, renameSync, rmSync, unlinkSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { pathToFileURL } from 'node:url';
import { retryDownload } from '../scripts/download.mjs';

const repo = 'golam-sorwar/QuireHut';

async function read(args, fd = 'ignore') {
  const child = spawn('gh', args, { stdio: ['ignore', fd, 'pipe'], timeout: 900000 });
  let message = '';
  child.stderr.setEncoding('utf8');
  child.stderr.on('data', (text) => {
    if (message.length < 4096) message += text.slice(0, 4096 - message.length);
  });
  const [code] = await once(child, 'close');
  if (code === 0) return true;
  if (code && args.includes('--allow-escape-sequences') && /^unknown flag: --allow-escape-sequences(?:\r?\n|$)/.test(message))
    return false;
  // Only the number of the answer is passed on. It says why GitHub refused, and nothing of GitHub's text is shown.
  const status = message.match(/\bHTTP (\d{3})\b/)?.[1];
  const error = new Error('GitHub download failed' + (status ? ' (HTTP ' + status + ')' : ''));
  if (
    !/HTTP \d{3}|not found|checksum|certificate|permission denied/i.test(message) &&
    /connection reset by peer|ECONNRESET|unexpected EOF|i\/o timeout/i.test(message)
  )
    error.code = 'ECONNRESET';
  throw error;
}

async function file(endpoint, target, accept) {
  const fd = openSync(target, 'wx', 0o600);
  let complete = false;
  try {
    const args = ['-H', 'Accept: ' + accept, 'repos/' + repo + '/' + endpoint];
    if (!(await read(['api', '--allow-escape-sequences', ...args], fd))) {
      assert.equal(fstatSync(fd).size, 0, 'Unexpected partial response');
      await read(['api', ...args], fd);
    }
    complete = true;
  } finally {
    closeSync(fd);
    if (!complete) unlinkSync(target);
  }
}

async function release(tag, target) {
  assert.match(tag, /^v\d+\.\d+\.\d+$/);
  assert(!existsSync(target), 'Choose a new directory for the release');
  const temp = mkdtempSync(join(dirname(target), 'download-'));
  try {
    await read(['release', 'download', tag, '--dir', temp, '--repo', repo]);
    renameSync(temp, target);
  } finally {
    rmSync(temp, { recursive: true, force: true });
  }
}

export function downloadAsset(kind, id, target, { pause } = {}) {
  if (kind === 'release') return retryDownload(() => release(id, target), pause);
  assert(kind === 'artifact' || kind === 'asset');
  assert.match(String(id), /^[1-9]\d*$/);
  const endpoint = kind === 'artifact' ? 'actions/artifacts/' + id + '/zip' : 'releases/assets/' + id;
  // A file of a release is sent as bytes only when asked for bytes. The archive of an artifact is behind a
  // redirect, and GitHub answers HTTP 415 there to a request for bytes, so it gets the ordinary request.
  const accept = kind === 'artifact' ? 'application/vnd.github+json' : 'application/octet-stream';
  return retryDownload(() => file(endpoint, target, accept), pause);
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  assert.equal(process.env.GITHUB_REPOSITORY, repo);
  const [kind, id, target] = process.argv.slice(2);
  await downloadAsset(kind, id, target);
}
