import { expect, it, vi } from 'vitest';
import { openLinked, selectedLocation, usePlace, backToNote } from '@/notes/jump';
import { effectScope, nextTick } from 'vue';
const stubs = vi.hoisted(() => ({ call: vi.fn(), openFiles: vi.fn(), openReminder: vi.fn(), tabs: [] as unknown[] }));
vi.mock('@/lib/bridge', () => ({ call: stubs.call }));
vi.mock('@/lib/store', () => stubs);
const file = { handle: 'returned', name: 'Grades.xlsx', revision: 'stamp' };
const place = { id: 'abc', key: 'bookmark', name: file.name, sheet: 'Class', cells: 'B7' };
it('resolves a reference before opening a tab, including a viewer mounted later', async () => {
  stubs.call.mockResolvedValue(file);
  await openLinked(place, 'note');
  expect(stubs.call).toHaveBeenCalledWith('openPlace', { id: 'abc' });
  expect(stubs.openFiles).toHaveBeenCalledWith([file]);
  const scope = effectScope(),
    arrive = vi.fn();
  scope.run(() => usePlace(() => file.handle, arrive));
  await nextTick();
  expect(arrive).toHaveBeenCalledWith(place);
  backToNote(file.handle);
  expect(stubs.openReminder).toHaveBeenCalledWith('note');
  scope.stop();
});
it('does not open a namesake on a failed lookup', async () => {
  stubs.call.mockRejectedValue(new Error('Moved'));
  stubs.openFiles.mockClear();
  await expect(openLinked(place, 'note')).rejects.toThrow();
  expect(stubs.openFiles).not.toHaveBeenCalled();
});
it('maps source ranges through hidden rows and columns without silently selecting neighbours', () => {
  expect(selectedLocation('B7:AA10', [1, 7, 10], [2, 27])).toEqual([2, 1, 3, 2]);
  expect(selectedLocation('C8', [1, 7, 10], [2, 27])).toBeUndefined();
});
