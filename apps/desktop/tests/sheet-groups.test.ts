import { expect, it } from 'vitest';
import { depth, groupAt, railOf } from '@/spreadsheet/groups';

const group = (first: number, last: number, level = 1, folded = false) => ({ first, last, level, folded });

it('puts the button of a group beside it, or at the next row that can be seen', () => {
  const list = [group(2, 4), group(3, 3, 2, true)];
  expect(depth(list)).toBe(2);
  expect(railOf(list, false, 2, 1, 4)).toEqual({ lines: [1], buttons: [] });
  expect(railOf(list, false, 4, 2, 5)).toEqual({ lines: [1], buttons: [list[1]] });
  expect(railOf(list, false, 5, 4, 6).buttons).toEqual([list[0]]);
  // The row beside it is hidden too, or there is none.
  expect(railOf(list, false, 8, 1, 9).buttons).toEqual(list);
  expect(railOf([group(2, 4, 1, true)], false, 1, 0, undefined).buttons).toHaveLength(1);
  // Some sheets sum up above.
  expect(railOf([group(2, 4)], true, 1, 0, 2).buttons).toHaveLength(1);
  expect(railOf([group(1, 4)], true, 1, 0, 2).buttons).toHaveLength(1);
});
it('finds the group that a person means', () => {
  const list = [group(2, 9), group(3, 5, 2), group(12, 14, 1, true)];
  expect(groupAt(list, false, 4, 4)).toBe(list[1]);
  expect(groupAt(list, false, 3, 7)).toBe(list[0]);
  expect(groupAt(list, false, 10, 10)).toBe(list[0]);
  expect(groupAt(list, false, 11, 11)).toBe(list[2]);
  expect(groupAt(list, false, 20, 20)).toBeUndefined();
  expect(groupAt(list, true, 1, 1)).toBe(list[0]);
});
