import assert from 'node:assert/strict';
import { spawn, spawnSync } from 'node:child_process';
import { copyFileSync, mkdtempSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { test } from 'node:test';
import { inspectTree, living, unixListeners } from '../../scripts/test-offline.mjs';

const has = (tool) => {
  try {
    return spawnSync('sh', ['-c', `command -v ${tool}`], { encoding: 'utf8' }).stdout.trim();
  } catch {
    return '';
  }
};
const skip = process.platform === 'win32' || !has('lsof') || !has('pgrep') || !has('sleep');

/** A helper that keeps running under the name a real worker reports. Its input stays readable, as the real worker's is. */
function spawnWorker(work) {
  const named = join(work, 'quirehut-worker');
  copyFileSync(has('sleep'), named);
  return spawn(named, ['30'], { stdio: ['pipe', 'ignore', 'ignore'] });
}

/** A parent that holds a child which has ended but was never reaped. */
function spawnZombieParent() {
  const parent = spawn('sh', ['-c', 'sleep 0 & exec sleep 30'], { stdio: 'ignore' });
  let zombie = 0;
  for (let waited = 0; waited < 2000 && !zombie; waited += 100) {
    spawnSync('sleep', ['0.1']);
    const children = spawnSync('pgrep', ['-P', String(parent.pid)], { encoding: 'utf8' });
    for (const pid of (children.stdout ?? '').trim().split(/\s+/).filter(Boolean)) {
      if (!living(Number(pid))) zombie = Number(pid);
    }
  }
  return { parent, zombie };
}

test('a listed helper that has fully gone does not fail the reading', { skip }, async (t) => {
  const work = mkdtempSync(join(tmpdir(), 'offline-socket-'));
  t.after(() => rmSync(work, { recursive: true, force: true }));
  const worker = spawnWorker(work);
  t.after(() => worker.kill('SIGKILL'));
  const helper = spawn('sleep', ['30'], { stdio: 'ignore' });
  helper.kill('SIGKILL');
  await new Promise((gone) => helper.once('exit', gone));
  assert.equal(living(helper.pid), false, 'the helper must have ended completely');

  const reading = inspectTree([worker.pid, helper.pid]);
  assert.ok(reading.left.includes(helper.pid), 'the ended helper is reported as left');
  assert.equal(reading.seen.get(worker.pid), 'quirehut-worker');
  assert.deepEqual(reading.listeners, []);
});

test('a listed helper that lingers as a zombie is left out of the reading', { skip }, (t) => {
  const work = mkdtempSync(join(tmpdir(), 'offline-socket-'));
  t.after(() => rmSync(work, { recursive: true, force: true }));
  const worker = spawnWorker(work);
  t.after(() => worker.kill('SIGKILL'));
  const { parent, zombie } = spawnZombieParent();
  t.after(() => parent.kill('SIGKILL'));
  assert.ok(zombie, 'the helper must have ended but stay listed');
  assert.equal(living(zombie), false, 'a zombie can hold no descriptor');

  const reading = inspectTree([worker.pid, zombie]);
  assert.ok(reading.left.includes(zombie), 'the zombie is reported as left');
  assert.equal(reading.seen.get(worker.pid), 'quirehut-worker');
  assert.deepEqual(reading.listeners, []);
});

test('a real tree with a zombie sibling still inspects its living worker', { skip }, (t) => {
  const work = mkdtempSync(join(tmpdir(), 'offline-socket-'));
  t.after(() => rmSync(work, { recursive: true, force: true }));
  const workerPath = join(work, 'quirehut-worker');
  copyFileSync(has('sleep'), workerPath);
  // One child ends at once and stays a zombie; the worker keeps running. The
  // shell replaces itself with a sleeper so nothing reaps the zombie.
  const root = spawn('sh', ['-c', 'sleep 0 & "$1" 30 & exec sleep 30', 'sh', workerPath], {
    stdio: ['pipe', 'ignore', 'ignore'],
  });
  t.after(() => root.kill('SIGKILL'));
  spawnSync('sleep', ['0.5']);

  assert.deepEqual(unixListeners(root.pid), []);
});
