import assert from 'node:assert/strict';
import { spawn, spawnSync } from 'node:child_process';
import { copyFileSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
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

// A Mac ends a copy of its own programs at once, so the stand-in there is a copy of Node.
const [program, wait] = process.platform === 'darwin' ? [process.execPath, '--eval=setTimeout(() => {}, 30000)'] : [has('sleep'), '30'];

/** A helper that keeps running under the name a real worker reports. Its input stays readable, as the real worker's is. */
function spawnWorker(work) {
  const named = join(work, 'quirehut-worker');
  copyFileSync(program, named);
  return spawn(named, [wait], { stdio: ['pipe', 'ignore', 'ignore'] });
}

/** A parent that holds a child which has ended but was never reaped. */
function spawnZombieParent() {
  const parent = spawn('sh', ['-c', 'sleep 0 & exec sleep 30'], { stdio: 'ignore' });
  let zombie = 0;
  for (let waited = 0; waited < 2000 && !zombie; waited += 100) {
    spawnSync('sleep', ['0.1']);
    // `pgrep` of a Mac leaves out what has ended.
    const all = spawnSync('ps', ['-A', '-o', 'pid=,ppid='], { encoding: 'utf8' }).stdout ?? '';
    for (const [pid, of] of all.trim().split('\n').map((line) => line.trim().split(/\s+/).map(Number))) {
      if (of === parent.pid && !living(pid)) zombie = pid;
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
  copyFileSync(program, workerPath);
  // One child ends at once and stays a zombie; the worker keeps running. The
  // shell replaces itself with a sleeper so nothing reaps the zombie.
  const root = spawn('sh', ['-c', 'sleep 0 & "$1" "$2" & exec sleep 30', 'sh', workerPath, wait], {
    stdio: ['pipe', 'ignore', 'ignore'],
  });
  t.after(() => root.kill('SIGKILL'));
  spawnSync('sleep', ['0.5']);

  assert.deepEqual(unixListeners(root.pid), []);
});

// A sandboxed Linux worker marks itself nondumpable, which hides its
// descriptors from an ordinary observer even of the same user.
const hiddenSkip = process.platform !== 'linux' || !has('python3');
function spawnHiddenHelper() {
  return spawn(
    'python3',
    ['-c', 'import ctypes, time; ctypes.CDLL(None).prctl(4, 0); time.sleep(30)'],
    { stdio: ['pipe', 'ignore', 'ignore'] },
  );
}

test('a living helper with hidden descriptors fails the reading without the right to read them', {
  skip: hiddenSkip,
}, (t) => {
  const helper = spawnHiddenHelper();
  t.after(() => helper.kill('SIGKILL'));
  spawnSync('sleep', ['0.3']);
  assert.equal(living(helper.pid), true, 'the helper must still be running');

  // Without the administrator's right to read, and without a user namespace
  // to gain it, the check must say so plainly instead of passing.
  const noSudo = mkdtempSync(join(tmpdir(), 'offline-socket-'));
  t.after(() => rmSync(noSudo, { recursive: true, force: true }));
  writeFileSync(join(noSudo, 'sudo'), '#!/bin/sh\nexit 1\n', { mode: 0o755 });
  const path = process.env.PATH;
  process.env.PATH = `${noSudo}:${path}`;
  t.after(() => {
    process.env.PATH = path;
  });
  assert.throws(() => inspectTree([helper.pid]), /Cannot inspect descriptors for process \d+; run the check with passwordless sudo or inside a user namespace/);
});

test('a living helper with hidden descriptors is read again as the administrator', {
  skip: hiddenSkip || spawnSync('sudo', ['-n', 'true'], { stdio: 'ignore' }).status !== 0,
}, (t) => {
  const helper = spawnHiddenHelper();
  t.after(() => helper.kill('SIGKILL'));
  spawnSync('sleep', ['0.3']);

  const reading = inspectTree([helper.pid]);
  assert.equal(reading.seen.get(helper.pid), 'python3');
  assert.deepEqual(reading.listeners, []);
  assert.deepEqual(reading.left, []);
});
