import { mount } from '@vue/test-utils';
import { expect, it, vi } from 'vitest';
import SheetLayout from '@/spreadsheet/SheetLayout.vue';

it.each(['merge', 'unmerge', 'choiceList', 'colourRule'])('%s waits until the last selected row is known', async (initial) => {
  const editor = { state: { value: undefined }, run: vi.fn(), update: vi.fn() };
  const w = mount(SheetLayout, {
    props: {
      initial,
      editor: editor as never,
      sheet: 'List',
      selection: { firstRow: 2, lastRow: 500, firstColumn: 1, lastColumn: 1 },
      address: '',
      source: 2,
      column: 1,
      sourceLast: 0,
      columnLast: 1,
      filtered: false,
      locked: false,
      streaming: false,
    },
  });
  const apply = () => w.get('form button.primary, form button[type=submit], form button:not([type=button])');
  expect(apply().attributes('disabled')).toBeDefined();
  await w.setProps({ sourceLast: 500, address: 'A2:A500' });
  expect(apply().attributes('disabled')).toBeUndefined();
  w.unmount();
});
