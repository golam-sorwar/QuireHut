import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import test from 'node:test';
import { blocks, kept, resident } from '../../scripts/growth.mjs';

const samples = (f) => Array.from({ length: 31 }, (_, i) => Math.round(f(i * 20)));
// Rises quickly at first and then by a few kilobytes at every sample, as measured on two Macs.
const settling = (cycle) => 200_000 - 32_000 * Math.exp(-cycle / 40) + cycle;

test('memory that levels off is no leak, although every sample is a little higher', () => {
  const rss = samples(settling);
  assert.ok(rss.every((value, i) => i === 0 || value > rss[i - 1]));
  assert.equal(resident(rss, 20).leaks, false);
});

test('reserves that come in one late step are no leak', () => {
  // Measured on a Mac whose viewer had no more blocks in use at the end than at the start.
  const mib = [162, 176, 179, 183, 187, 188, 194, 194, 195, 195, 198, 198, 204, 204, 204, 204];
  mib.push(...Array(8).fill(205), 211, ...Array(6).fill(225));
  assert.equal(mib.length, 31);
  assert.equal(resident(mib.map((value) => value * 1024), 20).leaks, false);
});

test('a part of a page lost with every opening is a leak, also when the memory falls now and then', () => {
  const rss = samples((cycle) => settling(cycle) + cycle * 1024 - (cycle % 100 === 0 ? 30_000 : 0));
  assert.ok(rss.some((value, i) => i > 0 && value < rss[i - 1]));
  assert.equal(resident(rss, 20).leaks, true);
});

test('one small block lost with every opening is a leak', () => {
  assert.equal(kept(1489, 1489, 580).leaks, false);
  assert.equal(kept(1489, 1500, 580).leaks, false);
  assert.equal(kept(1489, 1489 + 580, 580).leaks, true);
  assert.equal(kept(1489, 1489 + 100, 580).leaks, true);
  assert.equal(kept(1489, NaN, 580).leaks, true);
});

test('the blocks in use are read from the output of both kinds of heap', () => {
  assert.equal(blocks('Zone x: 3 nodes\nAll zones: 1489 nodes malloced - Sizes: 12KB[2]\n'), 1489);
  assert.equal(blocks('All zones: 12,034 nodes (1693200 bytes)\n'), 12034);
  assert.throws(() => blocks('heap: cannot examine process'), /did not report/);
});

test('a missing sample is an error and not a pass', () => {
  assert.throws(() => resident([...samples(settling).slice(1), NaN], 20), /Missing/);
  assert.throws(() => resident([1, 2, 3], 20), /Missing/);
});

test('the long measurement uses both checks', () => {
  const measure = readFileSync(new URL('../../scripts/measure.mjs', import.meta.url), 'utf8');
  assert.match(measure, /const cycles = long \? 600 : 30;/);
  assert.equal(measure.match(/\.leaks\)\s+throw Error/g)?.length, 2);
  const ci = readFileSync(new URL('../../.github/workflows/ci.yml', import.meta.url), 'utf8');
  // The measurement now runs from the parallel runner, which the test job calls.
  assert.match(ci, /node \.github\/ci-parallel-runner\.mjs tests/);
  const parallel = readFileSync(new URL('../../.github/ci-parallel-runner.mjs', import.meta.url), 'utf8');
  assert.match(parallel, /run\(process\.execPath, \[\s*'scripts\/measure\.mjs',\s*'--long',?\s*\], \{ FF_PROFILE: 'debug' \}\)/);
});
