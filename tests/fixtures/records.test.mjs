import { test } from 'node:test';
import { deepEqual } from 'node:assert/strict';
import { lost } from './records.mjs';

const told = (before, after) => lost(Buffer.from(JSON.stringify(before)), after && Buffer.from(JSON.stringify(after)));

test('additions and another order are no loss, and a dropped or changed field is named', () => {
  const before = {
    theme: 'dark',
    later: { items: [1, 2] },
    rows: [
      { id: 'a', n: 1 },
      { id: 'b', n: 2 },
    ],
  };
  deepEqual(told(before, { ...before, added: 1, rows: [{ id: 'c' }, { id: 'b', n: 2 }, { id: 'a', n: 1 }] }), []);
  deepEqual(told(before, { theme: 'light', rows: [{ id: 'a' }] }), ['theme', 'later', 'rows[0].n', 'rows[1]']);
  deepEqual(told(before, undefined), ['the file']);
  deepEqual(lost(Buffer.from('# a'), Buffer.from('# b')), ['its contents']);
});

test('one of two contradicting records cannot stand for both', () => {
  const one = { path: '/a', data: 1 };
  const two = { path: '/a', data: 2 };
  deepEqual(told([one, two], [two]), ['[0]']);
  deepEqual(told([one, two], [two, one]), []);
});
