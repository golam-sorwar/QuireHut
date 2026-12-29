import { flushPromises, mount } from '@vue/test-utils';
import { beforeEach, expect, it, vi } from 'vitest';
import LargeWorkbook from '@/spreadsheet/LargeWorkbook.vue';
import FileSettings from '@/spreadsheet/FileSettings.vue';
import { usual } from '@/spreadsheet/numbers';

const call = vi.hoisted(() => vi.fn());
vi.mock('@/lib/bridge', async (real) => ({ ...(await real<typeof import('@/lib/bridge')>()), call }));
const copyText = vi.hoisted(() => vi.fn().mockResolvedValue(true));
vi.mock('@/lib/clipboard', async (real) => ({ ...(await real<typeof import('@/lib/clipboard')>()), copyText }));
const comma = { decimal: ',', group: '.', dates: 'd.m.y' };
const styles = [
  ['number', 0],
  ['date', 0],
  ['text', 0],
];
interface Asked {
  kind: string;
  params: Record<string, unknown> & { version: number };
}
/** One row with a number, a date and a text. */
async function open(data: Record<string, unknown>, manual = false, name = 'List.xlsx') {
  let waiting = 0,
    revision = 0;
  const state = () => ({
    revision,
    changes: revision,
    canUndo: false,
    canRedo: false,
    dirty: !!revision,
    changedSheets: [],
    rows: 1,
    columns: 3,
    heading: 0,
    waiting,
    aside: { manual, protected: false, password: false, page: null, names: [], rules: [], checks: [] },
  });
  call.mockReset().mockImplementation(async (name: string, { kind, params }: Asked) => {
    if (name === 'pickSave') return { grant: 'g' };
    const { version } = params;
    if (kind === 'sheet.kept') return { kept: true, data };
    if (['table.open', 'table.preview'].includes(kind))
      return {
        version,
        ...state(),
        name: 'List',
        sourceColumns: [1, 2, 3],
        book: { sheets: [{ name: 'List' }], notices: [] },
        widths: [],
        notices: [],
        looks: [],
        ...(kind === 'table.open' ? { state: state() } : {}),
      };
    if (kind === 'table.change') {
      revision++;
      waiting = manual && params.operation !== 'calculate' ? 1 : 0;
      return { version, ...state() };
    }
    if (kind === 'table.history') return { version, ...state() };
    if (kind === 'table.save') return { version, bytes: 9 };
    if (kind === 'table.cell')
      return { version, source: 1, cell: { text: '1,234.56', raw: '1234.56', kind: 'number', formula: null } };
    if (kind === 'table.window')
      return { version, data: [{ row: 1, source: 1, values: ['1,234.56', '2024-03-15', '1.5'], styles }] };
    return { version };
  });
  const w = mount(LargeWorkbook, {
    attachTo: document.body,
    props: { file: { name, bytes: 900, handle: 'one', revision: 'x', info: null, error: null } },
  });
  await flushPromises();
  const asked = (kind: string) =>
    call.mock.calls.filter(([, p]) => p?.kind === kind).map(([, p]) => (p as Asked).params as Record<string, unknown>);
  return { w, asked };
}
beforeEach(() => copyText.mockClear());

it('shows, types and copies numbers in the form that was chosen for the file', async () => {
  const { w, asked } = await open({ numbers: comma });
  await new Promise((r) => setTimeout(r, 100));
  await flushPromises();
  expect(w.get('[role=grid]').text()).toContain('1.234,56');
  expect(w.get('[role=grid]').text()).toContain('15.03.2024');
  expect(w.get('[role=grid]').text()).toContain('1.5');
  const line = w.get<HTMLTextAreaElement>('[aria-label="Value or formula"]');
  expect(line.element.value).toBe('1.234,56');
  await line.trigger('click');
  await flushPromises();
  expect(line.element.value).toBe('1234,56');
  await line.setValue('2.234,56');
  await line.trigger('keydown', { key: 'Enter' });
  await flushPromises();
  expect(asked('table.change').at(-1)).toMatchObject({
    edits: [{ row: 1, column: 1, kind: 'number', value: '2234.56' }],
  });
  await w.get('[role=grid]').trigger('keydown', { key: 'c', ctrlKey: true });
  await flushPromises();
  expect(copyText).toHaveBeenLastCalledWith('1.234,56');
  w.unmount();
});
it('calculates with F9 and before a copy is saved', async () => {
  const { w, asked } = await open({}, true);
  const calculated = () => asked('table.change').filter((p) => p.operation === 'calculate').length;
  const change = async (text: string) => {
    const line = w.get('[aria-label="Value or formula"]');
    await line.trigger('click');
    await flushPromises();
    await line.setValue(text);
    await line.trigger('keydown', { key: 'Enter' });
    await flushPromises();
  };
  await change('5');
  expect(w.text()).toContain('1 formula to calculate');
  await w.get('[role=grid]').trigger('keydown', { key: 'F9' });
  await flushPromises();
  expect(calculated()).toBe(1);
  expect(w.text()).not.toContain('to calculate');
  await change('6');
  await w
    .findAll('button')
    .find((b) => b.text() === 'Save a copy')!
    .trigger('click');
  await flushPromises();
  const kinds = call.mock.calls.map(([, p]) => (p?.params?.operation === 'calculate' ? 'calculate' : p?.kind));
  expect(calculated()).toBe(2);
  expect(kinds.lastIndexOf('calculate')).toBeLessThan(kinds.indexOf('table.save'));
  w.unmount();
});
it('has no button to calculate in a workbook that does it by itself', async () => {
  const { w, asked } = await open({});
  await w.get('[role=grid]').trigger('keydown', { key: 'F9' });
  await flushPromises();
  expect(asked('table.change')).toEqual([]);
  w.unmount();
});
it('never lets one sign mean both, and says why a file can not be changed', async () => {
  const w = mount(FileSettings, {
    props: { numbers: usual, manual: false, why: 'Only an Excel file keeps this.', lasting: true },
    global: { stubs: { ModalDialog: { template: '<div><slot /></div>' } } },
  });
  const [decimal, group, dates] = w.findAll('select');
  await decimal!.setValue(',');
  expect((group!.element as HTMLSelectElement).value).toBe('.');
  expect(group!.get('option[value=","]').attributes('disabled')).toBeDefined();
  await dates!.setValue('d.m.y');
  expect(w.text()).toContain('1.234,56 · 15.03.2024');
  expect(w.findAll('input[type=radio]').every((r) => r.attributes('disabled') !== undefined)).toBe(true);
  expect(w.text()).toContain('Only an Excel file keeps this.');
  await w.get('form').trigger('submit');
  expect(w.emitted('save')).toEqual([[comma, false]]);
});
