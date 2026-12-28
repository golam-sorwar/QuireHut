import { flushPromises, mount } from '@vue/test-utils';
import { expect, it, vi } from 'vitest';
import PrintSheet from '@/spreadsheet/PrintSheet.vue';
import TidyPanel from '@/spreadsheet/TidyPanel.vue';
import { plainPage, type Page } from '@/spreadsheet/aside';

const press = async (panel: ReturnType<typeof mount>, name: string) => {
  const button = panel.findAll('button').find((b) => b.text() === name)!;
  await button.trigger(button.attributes('type') === 'button' ? 'click' : 'submit');
  await flushPromises();
};
const texts = [
  ['1', 'Cork'],
  ['2', 'Kerry'],
  ['1', 'Cork'],
];
const panel = (mode: 'Split text' | 'Remove duplicates', columns: number, hidden = false) => {
  const put = vi.fn(() => Promise.resolve(true)),
    change = vi.fn(() => Promise.resolve(true));
  const read = vi.fn((_row: number, column: number, rows: number, wide: number) =>
    Promise.resolve(
      texts
        .slice(0, rows)
        .map((line): [string, string, null][] =>
          mode === 'Split text'
            ? Array.from({ length: wide }, () => ['text', column === 1 ? line.join(',') : '', null])
            : line.map((text) => ['text', text, null]),
        ),
    ),
  );
  const at = { row: 2, column: 1 };
  const names = ['Id', 'City'];
  const props = { mode, address: 'A2:B4', rows: 3, columns, at, heading: 1, names, busy: false, read, put, change };
  return { put, change, read, panel: mount(TidyPanel, { props: { ...props, revision: 4, hidden } }) };
};
it('forgets what it read when the workbook changes before it is applied', async () => {
  for (const [mode, columns, go] of [
    ['Split text', 1, 'Split'],
    ['Remove duplicates', 2, 'Remove'],
  ] as const) {
    const made = panel(mode, columns);
    await press(made.panel, 'Preview');
    expect(made.panel.text()).toContain(go);
    // Undo fills a cell again that was empty when the panel looked.
    await made.panel.setProps({ revision: 5 });
    expect(made.panel.findAll('button').some((b) => b.text() === go)).toBe(false);
    await press(made.panel, 'Preview');
    await press(made.panel, go);
    expect(made.put.mock.calls.length + made.change.mock.calls.length).toBe(1);
  }
});
it('keeps rows together by refusing a selection with hidden columns', async () => {
  const made = panel('Remove duplicates', 2, true);
  await press(made.panel, 'Preview');
  expect(made.panel.get('[role=alert]').text()).toContain('Show the hidden columns first');
  expect(made.read).not.toHaveBeenCalled();
  expect(made.change).not.toHaveBeenCalled();
});
it('keeps a paper size of the workbook that has no name here', async () => {
  const page: Page = { ...plainPage(), paper: null };
  const keep = vi.fn((_: Page) => Promise.resolve(true));
  const data = { rows: [], columns: [], titleRows: [], titleColumns: [], most: 0, file: 'a.xlsx', sheet: 'Data' };
  const print = mount(PrintSheet, {
    props: { page, address: 'A1', keeps: true, busy: false, read: () => Promise.resolve([{ data, page: null }]), keep },
    global: { stubs: { teleport: true } },
  });
  await flushPromises();
  expect(
    print
      .findAll('select')
      .map((s) => s.text())
      .join(),
  ).toContain('As in the workbook');
  await press(print, 'Keep with the workbook');
  expect(keep.mock.calls[0]![0].paper).toBeNull();
});
