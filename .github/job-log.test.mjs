import assert from 'node:assert/strict';
import subprocess from 'node:child_process';
import { readFileSync } from 'node:fs';
import { syncBuiltinESMExports } from 'node:module';
import { test } from 'node:test';
import { readJobLog } from './job-log.mjs';
import { files, loggedManifest } from './verify-release.mjs';

const repo = 'golam-sorwar/QuireHut';
const flag = '--allow-escape-sequences';
const endpoint = 'repos/' + repo + '/actions/jobs/101/logs';
const stamp = '2026-12-27T09:30:01.1234567Z ';
const lines = files.filter((name) => name !== 'SHA256SUMS.txt').map((name) => stamp + 'a'.repeat(64) + '  ' + name);
const colour = (line) => '\x1b[32m' + line + '\x1b[0m';

// Use a real child for byte limits, without resolving an installed or authenticated client.
function recorded(t, mode, text) {
  const calls = [];
  const { spawnSync } = subprocess;
  const mock = t.mock.method(subprocess, 'spawnSync', (command, args, options) => {
    assert.equal(command, 'gh');
    assert.equal(args[0], 'api');
    assert.ok(args.includes(endpoint));
    assert.deepEqual(options.stdio, ['ignore', 'pipe', 'pipe']);
    assert.ok(!options.shell && options.timeout > 0 && options.maxBuffer <= 8 << 20);
    const allowed = args.includes(flag);
    calls.push(allowed);
    let error = '';
    if (mode === 'old' && allowed) error = 'unknown flag: --allow-escape-sequences\n\nUsage:  gh api <endpoint> [flags]';
    if (mode === 'new' && !allowed) error = 'the response contains terminal escape sequences; pass --allow-escape-sequences';
    if (mode === 'failure') error = 'HTTP 403\n::error::untrusted diagnostic';
    const child = `
      process.stdout.write(process.env.ANSWER);
      if (process.env.ERROR) {
        console.error(process.env.ERROR);
        process.exitCode = 1;
      }
    `;
    const env = { ANSWER: !error || mode === 'failure' ? text : '', ERROR: error };
    return spawnSync(process.execPath, ['-e', child], { ...options, env });
  });
  syncBuiltinESMExports();
  t.after(() => {
    mock.mock.restore();
    syncBuiltinESMExports();
  });
  return calls;
}

for (const mode of ['new', 'old']) {
  test(mode + ' gh reads a coloured draft log without changing its manifest', (t) => {
    const data = stamp + '::warning::This stays in the log';
    const calls = recorded(t, mode, [data, ...lines.map(colour)].join('\r\n'));
    const log = readJobLog(repo, 101);
    assert.equal(log, [data, ...lines].join('\r\n'));
    assert.equal(loggedManifest(log), loggedManifest(lines.join('\n')));
    assert.throws(() => loggedManifest(log + '\n' + lines[0]), /complete frozen manifest/);
    assert.deepEqual(calls, mode === 'new' ? [true] : [true, false]);
  });
}

for (const mode of ['oversize', 'failure']) {
  test(mode + ' cannot return partial log evidence or trigger the compatibility fallback', (t) => {
    const calls = recorded(t, mode, '::error::untrusted diagnostic\n' + 'x'.repeat(8192));
    assert.throws(
      () => readJobLog(repo, 101, { maxBytes: mode === 'oversize' ? 4096 : 16384 }),
      (error) => !String(error.stack).includes('untrusted diagnostic'),
    );
    assert.deepEqual(calls, [true]);
  });
}

test('invalid destinations and sizes are refused without asking gh for a log', (t) => {
  const calls = recorded(t, 'new', '');
  for (const id of [-1, 0, '101?x', '1/logs', '10.5', Number.MAX_SAFE_INTEGER + 1]) assert.throws(() => readJobLog(repo, id));
  assert.throws(() => readJobLog('another/owner', 101));
  assert.throws(() => readJobLog(repo, '101', { maxBytes: (8 << 20) + 1 }));
  assert.deepEqual(calls, []);
});

test('release checks and recovery use the same log reader, including the trusted sparse checkout', () => {
  for (const file of ['verify-release', 'prepare-release', 'ci-recover']) {
    const source = readFileSync(new URL('./' + file + '.mjs', import.meta.url), 'utf8');
    assert.match(source, /from '.\/job-log\.mjs'/, file);
    assert.match(source, /\breadJobLog\(/, file);
  }
  const workflow = readFileSync(new URL('./workflows/recover.yml', import.meta.url), 'utf8');
  assert.match(
    workflow,
    /sparse-checkout:\s*\|\s*\.github\/ci-recover\.mjs\s+\.github\/job-log\.mjs\s+\.github\/automation-policy\.mjs\s+sparse-checkout-cone-mode: false/,
  );
  assert.match(workflow, /ref: \$\{\{ github\.sha \}\}/);
});
