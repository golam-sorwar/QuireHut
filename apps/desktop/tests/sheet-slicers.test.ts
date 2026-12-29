import { flushPromises, mount } from '@vue/test-utils';
import { expect, it, vi } from 'vitest';
import SlicerStrip from '@/spreadsheet/SlicerStrip.vue';
import { clicked, placeOf } from '@/spreadsheet/slicers';
import type { Filter } from '@/spreadsheet/views';

const size: Filter = { col: 2, op: 'greater', value: '5' };
it('chooses one value with a click, takes it back with another, and adds with the switch', () => {
  const one = clicked([size], 1, 'Rome', false);
  expect(one).toEqual([size, { col: 1, op: 'any', values: ['Rome'] }]);
  expect(clicked(one, 1, 'rome', false)).toEqual([size]);
  const two = clicked(one, 1, 'Cork', true);
  expect(two[1]!.values).toEqual(['Rome', 'Cork']);
  expect(clicked(two, 1, 'Rome', true)[1]!.values).toEqual(['Cork']);
  expect(clicked(two, 1, 'Berlin', false)[1]!.values).toEqual(['Berlin']);
});
it('stays with its column when another one is added before it', () => {
  const slicer = { col: 2, name: 'City' };
  expect(placeOf(slicer, [1, 2], ['Day', 'City'])).toBe(2);
  expect(placeOf(slicer, [1, 2, 3], ['Day', 'New', 'City'])).toBe(3);
  expect(placeOf(slicer, [1, 3], ['Day', 'Size'])).toBe(0);
  // A new heading alone is still the same column.
  expect(placeOf(slicer, [1, 2], ['Day', 'Town'])).toBe(2);
});
const many = Array.from({ length: 14 }, (_, i): [string, number] => ['Value ' + i, i]);
function open(props: Record<string, unknown> = {}) {
  const read = vi.fn(async (columns: number[]) => ({ slices: columns.map((c) => (c === 3 ? null : c === 2 ? many : cities)) }));
  const w = mount(SlicerStrip, {
    attachTo: document.body,
    props: {
      modelValue: [{ col: 1, name: 'City' }],
      'onUpdate:modelValue': (v: unknown) => void w.setProps({ modelValue: v as never }),
      filters: [],
      columns: [1, 2, 3],
      headings: ['City', 'Kind', 'Order'],
      scope: 1,
      busy: false,
      read,
      ...props,
    },
  });
  return { w, read };
}
const cities: [string, number][] = [
  ['Cork', 0],
  ['Rome', 2],
  ['', 1],
];
it('shows values without rows pale, and filters with one click or several', async () => {
  const { w, read } = open();
  await flushPromises();
  const button = (name: string) => w.get(`button[aria-label^="${name}"]`);
  expect(button('Cork, 0 rows').classes()).toContain('pale');
  expect(button('Empty, 1 row').text()).toContain('(Empty)');
  await button('Rome').trigger('click');
  expect(w.emitted('apply')?.at(-1)).toEqual([[{ col: 1, op: 'any', values: ['Rome'] }]]);
  await w.setProps({ filters: [{ col: 1, op: 'any', values: ['Rome', 'Gone'] }], scope: 2 });
  await flushPromises();
  expect(read).toHaveBeenCalledTimes(2);
  expect(button('Rome').attributes('aria-pressed')).toBe('true');
  // A value that is gone from the cells can still be taken back.
  await button('Gone, 0 rows').trigger('click', { ctrlKey: true });
  expect(w.emitted('apply')?.at(-1)).toEqual([[{ col: 1, op: 'any', values: ['Rome'] }]]);
  await button('Choose several').trigger('click');
  await button('Cork').trigger('click');
  expect((w.emitted('apply')?.at(-1)?.[0] as Filter[])[0]!.values).toEqual(['Rome', 'Gone', 'Cork']);
  await button('Show all of City').trigger('click');
  expect(w.emitted('apply')?.at(-1)).toEqual([[]]);
  await button('Close slicer City').trigger('click');
  expect(w.emitted('apply')?.at(-1)).toEqual([[]]);
  w.unmount();
});
it('searches a long list and says when a column has too many values', async () => {
  const { w } = open();
  await flushPromises();
  expect(w.find('input[type=search]').exists()).toBe(false);
  await w.get('select').setValue('2');
  await w.get('select').setValue('3');
  await flushPromises();
  await w.get('input[type=search]').setValue('value 13');
  expect(w.findAll('[aria-label="Slicer Kind"] .value')).toHaveLength(1);
  expect(w.get('[aria-label="Slicer Order"]').text()).toContain('more than 1,000 different values');
  expect(w.find('select').exists()).toBe(false);
  w.unmount();
});
it('does nothing while the table is busy', async () => {
  const { w } = open({ busy: true });
  await flushPromises();
  await w.get('button[aria-label^="Rome"]').trigger('click');
  expect(w.emitted('apply')).toBeUndefined();
  w.unmount();
});
