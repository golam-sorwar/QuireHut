import assert from 'node:assert/strict';
import subprocess from 'node:child_process';
import { createHash } from 'node:crypto';
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { syncBuiltinESMExports } from 'node:module';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { test } from 'node:test';
import * as release from './verify-release.mjs';

test('engine builds and site checks share the bounded download policy', () => {
  for (const script of ['scripts/setup.mjs', 'scripts/ffmpeg.mjs', 'scripts/tesseract.mjs', '.github/release-site.mjs']) {
    const source = readFileSync(script, 'utf8');
    assert.match(source, /import .* from '.*\/download\.mjs'/, script);
    assert.doesNotMatch(source, /'--retry'/, script);
  }
  assert.match(readFileSync('scripts/mac-build-tools.sh', 'utf8'), /node .*download\.mjs/);
  assert.match(readFileSync('scripts/ffmpeg.mjs', 'utf8'), /copyFileSync\(.*'download\.mjs'.*'download\.mjs'/);
});

test('release verification retries a reset from byte zero and checks exactly the new bytes', async (t) => {
  const dir = mkdtempSync(join(tmpdir(), 'trial asset & '));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  const target = join(dir, 'release.bin');
  const bytes = Buffer.from('new bytes');
  const asset = {
    name: 'release.bin',
    size: bytes.length,
    digest: 'sha256:' + createHash('sha256').update(bytes).digest('hex'),
  };
  const actions = [];
  const run = async (binary, args) => {
    assert.equal(binary, 'curl');
    assert.equal(args[args.indexOf('--max-filesize') + 1], String(bytes.length));
    const file = args[args.indexOf('-o') + 1];
    assert.equal(file, target);
    actions.push('fetch');
    if (actions.length === 1) {
      writeFileSync(file, 'interrupted transfer');
      throw Object.assign(new Error('Recv failure: Connection reset by peer'), { code: 56 });
    }
    writeFileSync(file, bytes);
  };
  await release.download(asset, target, 'https://example.invalid/release.bin', { run, pause: () => actions.push('wait') });
  assert.deepEqual(actions, ['fetch', 'wait', 'fetch']);
  assert.deepEqual(readFileSync(target), bytes);
});

test('neither a missing asset nor incorrect downloaded bytes trigger a fresh verification download', async (t) => {
  const dir = mkdtempSync(join(tmpdir(), 'trial asset '));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  for (const missing of [true, false]) {
    const target = join(dir, String(missing));
    const asset = { name: 'release.bin', size: 3, digest: 'sha256:' + '0'.repeat(64) };
    let count = 0;
    const run = async () => {
      count++;
      if (missing) throw Object.assign(new Error('Missing asset'), { code: 22, stdout: '404' });
      writeFileSync(target, 'bad');
    };
    await assert.rejects(
      release.download(asset, target, 'https://example.invalid/release.bin', { run }),
      missing ? /Missing asset/ : /Checksum mismatch/,
    );
    assert.equal(count, 1);
  }
});

test('model transfers retry network loss but a missing or damaged file fails on the first attempt', async () => {
  const { get } = await import('../scripts/models.mjs');
  const url = 'https://example.invalid/model';
  const actions = [];
  const pause = async () => actions.push('wait');
  const request = async () => {
    actions.push('get');
    if (actions.length === 1) throw Object.assign(new TypeError('fetch failed'), { cause: { code: 'ECONNRESET' } });
    return new Response('ok');
  };
  assert.equal((await get(url, request, pause)).toString(), 'ok');
  assert.deepEqual(actions, ['get', 'wait', 'get']);
  for (const response of [new Response(null, { status: 404 }), new Response(new Uint8Array([0x1f, 0x8b]))]) {
    actions.length = 0;
    await assert.rejects(
      get(
        url,
        async () => {
          actions.push('get');
          return response;
        },
        pause,
      ),
    );
    assert.deepEqual(actions, ['get']);
  }
});

test('a private installer interrupted mid-stream starts from zero without rerunning the draft', async (t) => {
  const dir = mkdtempSync(join(tmpdir(), 'private & download '));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  const target = join(dir, 'copy');
  const bytes = Buffer.from('new\x1b[32m');
  const asset = {
    id: 516,
    name: 'copy',
    size: bytes.length,
    digest: 'sha256:' + createHash('sha256').update(bytes).digest('hex'),
  };
  const { spawn } = subprocess;
  const calls = [];
  let reads = 0;
  const mock = t.mock.method(subprocess, 'spawn', (command, args, options) => {
    assert.equal(command, 'gh');
    calls.push(args.join(' '));
    const legacy = args.includes('--allow-escape-sequences');
    const interrupted = !legacy && ++reads === 1;
    const message = legacy ? 'unknown flag: --allow-escape-sequences' : interrupted ? 'read tcp: connection reset by peer' : '';
    const data = legacy ? '' : interrupted ? 'partial bytes of a different length' : bytes.toString();
    const child =
      'process.stdout.write(process.argv[1]); if (process.argv[2]) { console.error(process.argv[2]); process.exitCode = 1; }';
    return spawn(process.execPath, ['-e', child, data, message], options);
  });
  syncBuiltinESMExports();
  t.after(() => {
    mock.mock.restore();
    syncBuiltinESMExports();
  });
  const delays = [];
  await release.download(asset, target, false, { pause: (ms) => delays.push(ms) });
  assert.deepEqual(delays, [1000]);
  assert.deepEqual(readFileSync(target), bytes);
  assert.equal(calls.length, 4);
  for (const call of calls) {
    assert.match(
      call,
      /^api (?:--allow-escape-sequences )?-H Accept: application\/octet-stream repos\/golam-sorwar\/QuireHut\/releases\/assets\/516$/,
    );
  }
  await assert.rejects(release.download(asset, target, false), { code: 'EEXIST' });
  assert.deepEqual(readFileSync(target), bytes);
});

test('a gh that knows the raw output option downloads an asset with a single read', async (t) => {
  const dir = mkdtempSync(join(tmpdir(), 'new client '));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  const { downloadAsset } = await import('./download-asset.mjs');
  const target = join(dir, 'copy');
  const { spawn } = subprocess;
  const calls = [];
  const mock = t.mock.method(subprocess, 'spawn', (command, args, options) => {
    assert.equal(command, 'gh');
    calls.push(args);
    return spawn(process.execPath, ['-e', "process.stdout.write('new\\x1b[32m')"], options);
  });
  syncBuiltinESMExports();
  t.after(() => {
    mock.mock.restore();
    syncBuiltinESMExports();
  });
  await downloadAsset('asset', 7, target);
  assert.deepEqual(calls, [
    [
      'api',
      '--allow-escape-sequences',
      '-H',
      'Accept: application/octet-stream',
      'repos/golam-sorwar/QuireHut/releases/assets/7',
    ],
  ]);
  assert.equal(readFileSync(target, 'utf8'), 'new\x1b[32m');
  // The archive of an artifact is asked for in the ordinary way. GitHub answers HTTP 415 to a request for bytes.
  calls.length = 0;
  await downloadAsset('artifact', 8, join(dir, 'archive'));
  assert.deepEqual(calls, [
    [
      'api',
      '--allow-escape-sequences',
      '-H',
      'Accept: application/vnd.github+json',
      'repos/golam-sorwar/QuireHut/actions/artifacts/8/zip',
    ],
  ]);
});

test('a refused download names the number of the answer and nothing else of it', async (t) => {
  const dir = mkdtempSync(join(tmpdir(), 'refused '));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  const { downloadAsset } = await import('./download-asset.mjs');
  const { spawn } = subprocess;
  let said = "gh: Unsupported 'Accept' header: secret-looking text (HTTP 415)";
  const mock = t.mock.method(subprocess, 'spawn', (command, args, options) =>
    spawn(process.execPath, ['-e', 'process.stderr.write(' + JSON.stringify(said) + '); process.exit(1)'], options),
  );
  syncBuiltinESMExports();
  t.after(() => {
    mock.mock.restore();
    syncBuiltinESMExports();
  });
  await assert.rejects(downloadAsset('artifact', 9, join(dir, 'a')), (error) => {
    assert.equal(error.message, 'GitHub download failed (HTTP 415)');
    assert.equal(error.code, undefined);
    return true;
  });
  assert.equal(mock.mock.callCount(), 1);
  said = 'something went wrong';
  await assert.rejects(downloadAsset('artifact', 9, join(dir, 'b')), { message: 'GitHub download failed' });
});

test('the website check receives only the page and a failed fetch cannot offer partial data', async () => {
  const { curl, curlFile } = await import('../scripts/download.mjs');
  const html = '<p>Release version 200</p>';
  const run = (binary, args) => {
    assert.equal(binary, 'curl');
    assert.equal(args[args.indexOf('--write-out') + 1], '%{http_code}');
    return Buffer.from(html + '200');
  };
  assert.equal(curl(['https://example.invalid'], { run }).toString(), html);
  const delays = [];
  let attempts = 0;
  await assert.rejects(
    curlFile([], {
      run: async () => {
        attempts++;
        throw Object.assign(new Error('reset'), { code: 56 });
      },
      pause: (ms) => delays.push(ms),
    }),
    /reset/,
  );
  assert.deepEqual(delays, [1000, 2000, 4000]);
  assert.equal(attempts, 4);
});

test('GitHub transfers reject any operation other than an exact read', async () => {
  const { downloadAsset } = await import('./download-asset.mjs');
  for (const [kind, id] of [
    ['publish', 123],
    ['asset', -1],
    ['asset', 0],
    ['asset', '7?x=1'],
    ['asset', '../logs'],
    ['logs', 7],
    ['artifact', '1?query'],
    ['release', '--help'],
  ]) {
    await assert.rejects(async () => downloadAsset(kind, id, 'unused'), assert.AssertionError);
  }
});
