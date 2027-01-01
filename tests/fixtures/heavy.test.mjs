import assert from 'node:assert/strict';
import { execFileSync, spawn } from 'node:child_process';
import { mkdtempSync, readFileSync, rmSync, symlinkSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { test } from 'node:test';
import { fileURLToPath } from 'node:url';

const heavy = fileURLToPath(new URL('../../scripts/heavy', import.meta.url));
const has = (tool) => {
  try {
    return execFileSync('sh', ['-c', `command -v ${tool}`], { encoding: 'utf8' }).trim();
  } catch {
    return '';
  }
};
const skip = process.platform === 'win32';

/** A home and a log of its own, so a real queue on this computer is not touched. */
function queue(t, path = process.env.PATH) {
  const home = mkdtempSync(join(tmpdir(), 'heavy-'));
  t.after(() => rmSync(home, { recursive: true, force: true }));
  const log = join(home, 'log');
  writeFileSync(log, '');
  const env = { ...process.env, QHEAVY_HELD: undefined, HOME: home, PATH: path, QHEAVY_MIN_FREE_MB: '1', QHEAVY_MAX_WAIT_S: '0' };
  const lines = () => readFileSync(log, 'utf8').split('\n').filter(Boolean);
  const start = (words) => {
    const job = spawn(has('bash'), [heavy, 'sh', '-c', words, log], { env, stdio: ['ignore', 'ignore', 'pipe'] });
    let said = '';
    job.stderr.on('data', (part) => (said += part));
    const done = new Promise((resolve) => job.on('close', (code) => resolve({ code, said })));
    t.after(() => job.kill('SIGKILL'));
    return { job, done };
  };
  const seen = async (line) => {
    for (let i = 0; i < 200 && !lines().includes(line); i++) await new Promise((r) => setTimeout(r, 25));
    assert.ok(lines().includes(line), `${line} did not happen`);
  };
  return { home, lines, start, seen };
}

async function waits(t, path) {
  const { lines, start, seen } = queue(t, path);
  const first = start('echo first starts >>"$0"; sleep 1; echo first ends >>"$0"');
  await seen('first starts');
  const second = start('echo second starts >>"$0"');
  const results = await Promise.all([first.done, second.done]);
  assert.deepEqual(results.map((r) => r.code), [0, 0]);
  assert.doesNotMatch(results[0].said + results[1].said, /without the shared queue/);
  assert.deepEqual(lines(), ['first starts', 'first ends', 'second starts']);
}

test('a_second_job_waits_for_the_first', { skip }, (t) => waits(t));

test('a_second_job_also_waits_where_flock_is_missing', { skip: skip || !has('perl') }, (t) => {
  const bin = mkdtempSync(join(tmpdir(), 'heavy-bin-'));
  t.after(() => rmSync(bin, { recursive: true, force: true }));
  for (const tool of ['awk', 'bash', 'df', 'mkdir', 'perl', 'sh', 'sleep']) symlinkSync(has(tool), join(bin, tool));
  return waits(t, bin);
});

test('a_job_that_was_killed_lets_the_next_one_start', { skip }, async (t) => {
  const { lines, start, seen } = queue(t);
  const first = start('echo first starts >>"$0"; exec sleep 30');
  await seen('first starts');
  first.job.kill('SIGKILL');
  assert.equal((await start('echo second starts >>"$0"; exit 3').done).code, 3);
  assert.deepEqual(lines(), ['first starts', 'second starts']);
});
