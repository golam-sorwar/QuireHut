import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { mkdirSync, readdirSync, readFileSync, statSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';

/**
 * One damaged file among good ones, then the same run again after it was repaired. The installed program must name
 * the failure, keep the finished result, repeat only what failed, and leave every input as it was.
 */
export function failAndRetry(cli, page, folder) {
  mkdirSync(folder);
  const [good, bad, out, state] = ['good.pdf', 'bad.pdf', 'out', 'state.json'].map((name) => join(folder, name));
  const whole = readFileSync(page);
  const cut = whole.subarray(0, 300);
  writeFileSync(good, whole);
  writeFileSync(bad, cut);
  const run = (...more) => {
    const { status, stdout, stderr, error } = spawnSync(cli, ['compress', good, bad, '-o', out, ...more], {
      encoding: 'utf8',
      timeout: 120000,
    });
    assert.equal(error, undefined);
    return { status, said: stdout + stderr };
  };
  const first = run('--state', state);
  assert.equal(first.status, 1, `A damaged file must end with 1: ${first.said}`);
  assert.match(first.said, /bad\.pdf: .*damaged/);
  assert.deepEqual(readdirSync(out), ['good-compressed.pdf'], 'A failed file left something behind');
  assert.ok(readFileSync(bad).equals(cut), 'The damaged original changed');
  const finished = join(out, 'good-compressed.pdf');
  const [bytes, time] = [readFileSync(finished), statSync(finished).mtimeMs];
  writeFileSync(bad, whole);
  const again = run('--retry-failed', state);
  assert.equal(again.status, 0, `The retry failed: ${again.said}`);
  assert.deepEqual(readdirSync(out).sort(), ['bad-compressed.pdf', 'good-compressed.pdf'], 'The retry made a double');
  assert.ok(readFileSync(finished).equals(bytes) && statSync(finished).mtimeMs === time, 'The retry repeated a finished file');
  assert.ok(readFileSync(good).equals(whole) && readFileSync(bad).equals(whole), 'An original changed');
  console.log('A damaged file failed alone, and the retry finished only that file.');
}
