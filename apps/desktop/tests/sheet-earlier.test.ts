import { flushPromises, mount } from '@vue/test-utils';
import { expect, it, vi } from 'vitest';
import { ref, shallowRef } from 'vue';
import SavedCopy from '@/components/SavedCopy.vue';
import { checkCopy, copyReport } from '@/spreadsheet/copyCheck';
import { earlierWorkbook, type Compared, type Difference } from '@/spreadsheet/earlier';
import EarlierPanel from '@/spreadsheet/EarlierPanel.vue';
import type { windowEditor } from '@/spreadsheet/windowEditor';

const call = vi.hoisted(() => vi.fn());
vi.mock('@/lib/bridge', async (real) => ({ ...(await real<typeof import('@/lib/bridge')>()), call }));

const file = (name: string) => ({ handle: name, revision: 'x', name, bytes: 100, info: null, error: null });
const cell = (id: number, sheet: string, at: string, was: string, now: string, more: Partial<Difference> = {}): Difference => ({
  id,
  sheet,
  cell: at,
  from: null,
  was: { text: was, formula: null },
  now: { text: now, formula: null },
  stop: null,
  ...more,
});
const sheet = (name: string, count: number, free: number, more = {}) => ({
  name,
  ...{ count, listed: count, free, results: 0, values: 0, added: 0, removed: 0, addedRows: [], removedRows: [] },
  ...{ addedColumns: 0, removedColumns: 0 },
  ...more,
});
const rows = [
  cell(0, 'Data', 'B2', '4', '5'),
  cell(1, 'Data', 'C2', '8', '9', { was: { text: '8', formula: 'B2*2' }, stop: 'formula' }),
  cell(2, 'Notes', 'A1', 'Kept', ''),
];
const found: Compared = {
  name: 'old.xlsx',
  sheets: [sheet('Data', 2, 1, { added: 1, addedRows: [7] }), sheet('Notes', 1, 1)],
  onlyNow: [],
  onlyThen: ['Plan'],
  unread: [],
  ...{ count: 3, listed: 3, total: 3, rows, whole: true },
};

function panel(whole = true) {
  const state = shallowRef({ revision: 1 });
  const ask = vi.fn(async (_: string, p?: Record<string, unknown>) =>
    p?.operation === 'earlier' ? { ...found, whole } : { ...found, whole, rows: [rows[2]], total: 1 },
  );
  const update = vi.fn(async () => void (state.value = { revision: 2 }));
  const editor = {
    state,
    update,
    run: async (act: () => Promise<unknown>) => (await act(), true),
  } as unknown as ReturnType<typeof windowEditor>;
  const said = ref('');
  const work = earlierWorkbook({
    ask: ask as Parameters<typeof earlierWorkbook>[0]['ask'],
    editor,
    sheet: () => 'Data',
    say: (text) => (said.value = text),
  });
  const w = mount(EarlierPanel, { props: { work, busy: false, editable: true } });
  const press = async (text: string) => {
    await w
      .findAll('button')
      .find((b) => b.text().startsWith(text))!
      .trigger('click');
    await flushPromises();
  };
  return { w, press, ask, update, state, said };
}

it('puts back only the chosen cells, says why others stay, and compares again', async () => {
  call.mockReset().mockResolvedValue([file('old.xlsx')]);
  const { w, press, ask, update, said } = panel();
  await press('Choose the earlier file');
  expect(ask).toHaveBeenCalledWith('change', { operation: 'earlier' }, undefined, ['old.xlsx']);
  expect(w.text()).toContain('3 cells differ.');
  expect(w.text()).toContain('Only in the earlier file: “Plan”');
  expect(w.text()).toContain('It belongs to a formula for several cells.');
  const boxes = w.findAll<HTMLInputElement>('input[type=checkbox]');
  expect(boxes.map((b) => b.element.disabled)).toEqual([false, true, false]);
  await boxes[0]!.setValue(true);
  await boxes[2]!.setValue(true);
  await press('Put back 2 cells');
  expect(update).toHaveBeenCalledWith('change', { operation: 'putBack', ids: [0, 2] });
  expect(said.value).toContain('Undo takes them all away again');
  expect(ask).toHaveBeenCalledTimes(2);
  w.unmount();
});

it('puts nothing back from a list that is out of date, and only the open sheet where one is changed at a time', async () => {
  call.mockReset().mockResolvedValue([file('old.csv')]);
  const { w, press, update, state } = panel(false);
  await press('Choose the earlier file');
  expect(w.findAll<HTMLInputElement>('input[type=checkbox]').map((b) => b.element.disabled)).toEqual([false, true, true]);
  await press('Put back all 1');
  expect(update).toHaveBeenCalledWith('change', { operation: 'putBack', all: true, only: 0 });
  state.value = { revision: 9 };
  await flushPromises();
  expect(w.text()).toContain('The workbook changed since');
  expect(
    w
      .findAll('button')
      .find((b) => b.text().startsWith('Put back all'))!
      .attributes('disabled'),
  ).toBeDefined();
  w.unmount();
});

it('tells what a saved copy kept, changed and left out, and lets go of the copy', async () => {
  const checked: Compared = {
    ...found,
    sheets: [sheet('Data', 2, 0, { values: 1, removed: 2 })],
    rows: [rows[0]!, cell(1, 'Data', 'C2', '8', '8', { was: { text: '8', formula: 'B2*2' } })],
    count: 2,
    parts: [
      { what: 'charts', now: 1, then: 3 },
      { what: 'comments', now: 1, then: 1 },
    ],
  };
  const report = copyReport(checked);
  expect(report.left).toEqual(['2 charts', 'The sheet “Plan”', '2 rows', '1 formula. Only the results are in the copy.']);
  expect(report.changed).toEqual(['B2: 4 → 5']);
  expect(report.kept).toEqual(['1 sheet', '1 chart', 'Comments on 1 sheet']);
  call.mockReset().mockImplementation(async (_, { kind }) => {
    if (kind === 'table.open') return { state: { revision: 4 } };
    if (kind === 'table.change') throw Error('no');
    return {};
  });
  await expect(checkCopy(file('copy.xlsx'), file('plan.xlsx'))).rejects.toThrow('no');
  const kinds = call.mock.calls.map(([, p]) => [p.kind, p.handles]);
  expect(kinds).toEqual([
    ['table.open', ['copy.xlsx']],
    ['table.change', ['copy.xlsx', 'plan.xlsx']],
    ['table.close', ['copy.xlsx']],
  ]);
  const w = mount(SavedCopy, { props: { name: 'copy.xlsx', report }, global: { stubs: { teleport: true } } });
  expect(document.body.textContent! + w.text()).toContain('Only the results are in the copy');
  w.unmount();
});
