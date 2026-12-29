import { test } from 'node:test';
import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { basename, dirname, join, resolve } from 'node:path';
import { curl } from '../../scripts/download.mjs';
import { downloadInstaller } from '../../scripts/installer-download.mjs';
import { manifests } from './upgrade.mjs';

const url = 'https://example.invalid/QuireHut-linux-x64.deb';
const args = ['-fsSL', '-o', 'previous installer.deb', url];
const failure = (status, http = '000') =>
  Object.assign(new Error(status === 56 ? 'curl: (56) Connection reset by peer' : 'curl failed'), {
    status,
    stdout: Buffer.from(String(http)),
  });

function recorded(...answers) {
  const events = [];
  const pause = (ms) => {
    assert.ok(ms > 0 && Number.isFinite(ms));
    events.push('pause');
  };
  function run(binary, request) {
    assert.equal(binary, 'curl');
    assert.ok(request.includes(url));
    assert.ok(!request.includes('--retry') && !request.includes('--retry-all-errors'), 'only one retry budget');
    events.push('get');
    assert.ok(answers.length, 'unexpected extra request');
    const answer = answers.shift();
    if (answer instanceof Error) throw answer;
    return Buffer.from(answer);
  }
  return { run, pause, events };
}

test('a connection reset, a partial transfer and a server outage share three delayed retries', () => {
  const replies = recorded(failure(56), failure(18), failure(22, 503), '200');
  curl(args, replies);
  assert.deepEqual(replies.events, ['get', 'pause', 'get', 'pause', 'get', 'pause', 'get']);
});

test('each persistent connection failure stops after the fourth attempt', () => {
  for (const status of [5, 6, 7, 18, 28, 52, 55, 56, 92]) {
    const replies = recorded(...Array.from({ length: 4 }, () => failure(status)));
    assert.throws(() => curl(args, replies), { status });
    assert.deepEqual(replies.events, ['get', 'pause', 'get', 'pause', 'get', 'pause', 'get']);
  }
});

test('a certificate check that Windows could not reach is asked again, and the check stays on', () => {
  const offline = () =>
    Object.assign(failure(35), {
      stderr: Buffer.from('curl: (35) schannel: next InitializeSecurityContext failed: CRYPT_E_REVOCATION_OFFLINE (0x80092013)'),
    });
  const replies = recorded(offline(), '200');
  curl(args, replies);
  assert.deepEqual(replies.events, ['get', 'pause', 'get']);
  const persistent = recorded(...Array.from({ length: 4 }, offline));
  assert.throws(() => curl(args, persistent), { status: 35 });
  assert.deepEqual(persistent.events, ['get', 'pause', 'get', 'pause', 'get', 'pause', 'get']);
  // No request turns the check off.
  const asked = [];
  curl(args, { run: (_, request) => (asked.push(...request), Buffer.from('200')), pause: () => {} });
  assert.ok(!asked.some((a) => /no-revoke|insecure|^-k$/.test(a)));
});

test('missing files, denied access, invalid certificates and local failures stop at once', () => {
  for (const error of [
    failure(22, 404),
    failure(22, 403),
    failure(22, 401),
    failure(22),
    failure(60),
    failure(35),
    Object.assign(failure(35), { stderr: Buffer.from('curl: (35) schannel: SEC_E_ILLEGAL_MESSAGE') }),
    failure(63),
    failure(23),
    Object.assign(new Error('missing program'), { code: 'ENOENT' }),
  ]) {
    const replies = recorded(error);
    assert.throws(() => curl(args, replies), error);
    assert.deepEqual(replies.events, ['get']);
  }
});

const digest = (data) => createHash('sha256').update(data).digest('hex');
const name = 'QuireHut-linux-x64.deb';
const bytes = Buffer.from('synthetic Linux installer');
const sums = digest(bytes) + '  ' + name + '\n';

function installer(t, ...answers) {
  // A synthetic version lets the real verifier check both pins without using any released files.
  const version = '9.9.9';
  assert.ok(!Object.hasOwn(manifests, version));
  manifests[version] = digest(sums);
  t.after(() => delete manifests[version]);
  const events = [];
  let dir;
  function run(binary, request) {
    assert.equal(binary, 'curl');
    const value = (key) => request[request.indexOf(key) + 1];
    const target = value('-o');
    const file = basename(target);
    if (!dir) {
      dir = dirname(target);
      assert.equal(dirname(resolve(dir)), resolve(tmpdir()));
      assert.match(basename(dir), /^ff-old-/);
      t.after(() => rmSync(dir, { recursive: true, force: true }));
    }
    assert.equal(target, join(dir, file));
    assert.equal(value('--proto'), '=https');
    assert.equal(value('--proto-redir'), '=https');
    assert.equal(value('--max-filesize'), String(file === name ? 1 << 30 : 1 << 20));
    assert.ok(request.includes('https://github.com/golam-sorwar/QuireHut/releases/download/v' + version + '/' + file));
    events.push(file);
    assert.ok(answers.length, 'unexpected extra request');
    const answer = answers.shift();
    if (answer instanceof Error) {
      writeFileSync(target, 'partial transfer');
      throw answer;
    }
    writeFileSync(target, answer);
    return Buffer.from('200');
  }
  const download = () => downloadInstaller('linux-x64', version, '.deb', { run, pause: () => events.push('pause') });
  return { download, events };
}

test('a reset during an installer download repeats only that file and verifies the replacement', async (t) => {
  const { download, events } = installer(t, sums, failure(56), bytes);
  assert.deepEqual(readFileSync(await download()), bytes);
  assert.deepEqual(events, ['SHA256SUMS.txt', name, 'pause', name]);
});

test('a changed installer fails its checksum without a second request', async (t) => {
  const { download, events } = installer(t, sums, Buffer.from('other bytes'));
  await assert.rejects(download(), /not the published file/);
  assert.deepEqual(events, ['SHA256SUMS.txt', name]);
});

test('a replaced checksum list stops the upgrade before even requesting the installer', async (t) => {
  const { download, events } = installer(t, sums + 'changed\n');
  await assert.rejects(download(), /published checksum list changed/);
  assert.deepEqual(events, ['SHA256SUMS.txt']);
});
