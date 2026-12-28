import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import test from 'node:test';
import { growth } from '../../scripts/growth.mjs';

const samples = (f) => Array.from({ length: 31 }, (_, i) => Math.round(f(i * 20)));
// Rises quickly at first and then by a few kilobytes at every sample, as measured on two Macs.
const settling = (cycle) => 200_000 - 32_000 * Math.exp(-cycle / 40) + cycle;

test('memory that levels off is no leak, although every sample is a little higher', () => {
  const rss = samples(settling);
  assert.ok(rss.every((value, i) => i === 0 || value > rss[i - 1]));
  assert.equal(growth(rss, 20).leaks, false);
});

test('one late step of a few megabytes is no leak', () => {
  assert.equal(growth(samples((cycle) => settling(cycle) + (cycle > 440 ? 5_300 : 0)), 20).leaks, false);
});

test('a small part of a page lost with every opening is a leak', () => {
  assert.equal(growth(samples((cycle) => settling(cycle) + cycle * 64), 20).leaks, true);
});

test('a leak is found although the memory falls now and then', () => {
  const rss = samples((cycle) => settling(cycle) + cycle * 100 - (cycle % 100 === 0 ? 6_000 : 0));
  assert.ok(rss.some((value, i) => i > 0 && value < rss[i - 1]));
  assert.equal(growth(rss, 20).leaks, true);
});

test('a missing sample is an error and not a pass', () => {
  assert.throws(() => growth([...samples(settling).slice(1), NaN], 20), /Missing/);
  assert.throws(() => growth([1, 2, 3], 20), /Missing/);
});

test('the long measurement uses this check', () => {
  const measure = readFileSync(new URL('../../scripts/measure.mjs', import.meta.url), 'utf8');
  assert.match(measure, /const cycles = long \? 600 : 30;/);
  assert.match(measure, /if \(leaks\)\s+throw Error/);
  const ci = readFileSync(new URL('../../.github/workflows/ci.yml', import.meta.url), 'utf8');
  assert.match(ci, /run: FF_PROFILE=debug node scripts\/measure\.mjs --long/);
});
