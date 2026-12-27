import { it, expect } from 'vitest';
import { fit, numeric, covers, rememberSample } from '@/spreadsheet/presentation';
it('measures bounded cells and reserves a filter button for long headings', () => {
  expect(
    fit([
      ['A', 'Customer number', 'B'],
      ['1', '012', 'x'.repeat(10000)],
    ]),
  ).toEqual([60, 160, 280]);
  expect(numeric('0012')).toBe(false);
  expect(numeric('123.50')).toBe(true);
  expect(numeric('12 Jan 2027')).toBe(false);
});
it('keeps only small session previews, excluding password and token columns', () => {
  rememberSample('one', [
    ['user', 'Password', 'token'],
    ['az', 'hidden', 'secret'],
  ]);
  expect(covers.get('one')?.[1]).toEqual(['az', '•••', '•••']);
  for (let i = 0; i < 60; i++) rememberSample(String(i), [['a']]);
  expect(covers.size).toBeLessThanOrEqual(24);
});
