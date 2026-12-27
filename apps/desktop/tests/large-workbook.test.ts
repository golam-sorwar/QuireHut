import { mount, flushPromises } from '@vue/test-utils';
import { it, expect, vi } from 'vitest';
import LargeWorkbook from '@/spreadsheet/LargeWorkbook.vue';
const call = vi.hoisted(() => vi.fn());
vi.mock('@/lib/bridge', async (real) => ({ ...(await real<typeof import('@/lib/bridge')>()), call }));
it('reads the first window and the full index in order without ever asking for every row', async () => {
  call.mockImplementation(async (_, { kind, params }) => {
    const version = params.version;
    if (['table.open', 'table.preview'].includes(kind))
      return {
        version,
        rows: kind === 'table.open' ? 1000001 : 128,
        columns: 2,
        name: 'List',
        heading: 1,
        sourceColumns: [1, 2],
        book: { sheets: [{ name: 'List' }] },
        widths: [],
        notices: [],
        looks: [],
      };
    if (kind === 'table.position') return { version, row: 800000, column: 2 };
    if (kind === 'table.window')
      return {
        version,
        data: params.rows.map((r: number) => ({
          row: r,
          source: r,
          values: [r === 1 ? 'Order' : '000127', r === 1 || r === 800000 ? 'Cork' : ''],
          styles: [],
        })),
      };
    return { version };
  });
  const w = mount(LargeWorkbook, {
    props: { file: { name: 'List.csv', bytes: 90000000, handle: 'one', revision: 'x', info: null, error: null } },
  });
  await flushPromises();
  expect(w.get('[role=grid]').attributes('aria-rowcount')).toBe('1000002');
  expect(w.text()).toContain('000127');
  const commands = call.mock.calls.map(([, p]) => p.kind);
  expect(commands.indexOf('table.window')).toBeLessThan(commands.indexOf('table.open'));
  expect(commands).not.toContain('sheet.content');
  expect(call.mock.calls.filter(([, p]) => p.kind === 'table.window').every(([, p]) => p.params.rows.length < 100)).toBe(true);
  await w.get('[role=grid]').trigger('keydown', { key: 'ArrowRight' });
  await w.get('[role=grid]').trigger('keydown', { key: 'ArrowDown', ctrlKey: true });
  await flushPromises();
  expect(call.mock.calls.find(([, p]) => p.kind === 'table.position')?.[1].params).toMatchObject({
    row: 1,
    column: 2,
    direction: 'down',
  });
  expect(w.get('[role=row][aria-rowindex="800001"] [aria-colindex="3"]').attributes('aria-selected')).toBe('true');
  w.unmount();
  expect(call.mock.calls.at(-1)?.[1].kind).toBe('table.close');
});

const copyText = vi.hoisted(() => vi.fn().mockResolvedValue(true));
vi.mock('@/lib/clipboard', async (real) => ({ ...(await real<typeof import('@/lib/clipboard')>()), copyText }));
async function openCell(text: string, formula: string | null = null) {
  call.mockReset().mockImplementation(async (_, { kind, params }) => {
    const { version } = params;
    if (['table.open', 'table.preview'].includes(kind))
      return {
        version,
        rows: 1,
        columns: 1,
        name: 'List',
        heading: 1,
        sourceColumns: [1],
        book: { sheets: [{ name: 'List' }], notices: ['Macros are not run.'] },
        widths: [],
        notices: ['Saved results only.'],
        looks: [],
      };
    if (kind === 'table.cell') return { version, source: 1, cell: { text, formula, doubtful: formula !== null && !text } };
    if (kind === 'table.window')
      return {
        version,
        data: [
          { row: 1, source: 1, values: [!params.copy && text.length > 4096 ? text.slice(0, 4096) + '…' : text], styles: [] },
        ],
      };
    return { version };
  });
  const w = mount(LargeWorkbook, {
    props: { file: { name: 'List.xlsm', bytes: 900000, handle: 'one', revision: 'x', info: null, error: null } },
  });
  await flushPromises();
  return w;
}
it('copies full values without the clipped grid preview', async () => {
  const text = 'S'.repeat(5000);
  const w = await openCell(text);
  try {
    await w.get('[role=grid]').trigger('keydown', { key: 'c', ctrlKey: true });
    await flushPromises();
    expect(copyText).toHaveBeenCalledWith(text);
  } finally {
    w.unmount();
  }
});
it('leaves the clipboard unchanged if the complete selection exceeds the worker limit', async () => {
  const w = await openCell('Long text');
  copyText.mockClear();
  try {
    call.mockRejectedValueOnce({ code: 'invalidRequest', detail: 'Select a smaller part of the sheet.' });
    await w.get('[role=grid]').trigger('keydown', { key: 'c', metaKey: true });
    await flushPromises();
    expect(copyText).not.toHaveBeenCalled();
    expect(w.get('[role=alert]').text()).toContain('Select a smaller part of the sheet.');
  } finally {
    w.unmount();
  }
});
it('preserves line breaks and displays both file and sheet notices', async () => {
  const w = await openCell('First line\nSecond line');
  try {
    const full = w.get<HTMLTextAreaElement>('textarea[aria-label="Value or formula"]').element;
    expect(full.value).toBe('First line\nSecond line');
    expect(Number(full.rows)).toBe(2);
    expect(full.readOnly).toBe(true);
    expect(w.text()).toContain('Macros are not run.');
    expect(w.text()).toContain('Saved results only.');
  } finally {
    w.unmount();
  }
});
it.each([
  ['', '', '', true],
  ['0', '', '0', false],
  ['', 'SUM(A2:A3)', '=SUM(A2:A3)', true],
  ['', null, '', false],
] as const)('shows saved value %s and formula %s without inventing a missing result', async (text, formula, value, missing) => {
  const w = await openCell(text, formula);
  try {
    expect(w.get<HTMLTextAreaElement>('[aria-label="Value or formula"]').element.value).toBe(value);
    expect(w.text().includes('This formula has no saved result.')).toBe(missing);
  } finally {
    w.unmount();
  }
});

it('restores a large sheet’s range, zoom, ordering and filters without applying them to its neighbour', async () => {
  call.mockReset().mockImplementation(async (_, { kind, params }) => {
    const { version, query, sheet } = params;
    if (['table.open', 'table.preview', 'table.view'].includes(kind))
      return {
        version,
        rows: kind === 'table.preview' ? 8 : query.filters.length ? 51 : 1000001,
        columns: 2,
        name: sheet || 'January',
        heading: 1,
        sourceColumns: [1, 2],
        headings: ['Order', 'Campus'],
        book: { sheets: [{ name: 'January' }, { name: 'February' }], notices: [] },
        widths: [],
        notices: [],
        looks: [],
      };
    if (kind === 'table.window')
      return { version, data: params.rows.map((r: number) => ({ row: r, source: r, values: ['000127', 'Cork'], styles: [] })) };
    return { version };
  });
  const w = mount(LargeWorkbook, {
    props: { file: { name: 'year.xlsx', handle: 'year', revision: 'x', bytes: 98000000, info: null, error: null } },
  });
  try {
    const click = async (label: string) => {
      await w
        .findAll('button')
        .find((b) => b.text().trim() === label)!
        .trigger('click');
      await flushPromises();
    };
    await flushPromises();
    await w.get('[aria-label="Zoom in"]').trigger('click');
    await w.get('[role=grid]').trigger('keydown', { key: 'ArrowRight' });
    await click('Filter');
    await w.get('aside input:not([type=checkbox])').setValue('Cork');
    await click('Apply filter');
    await click('Sort descending');
    await w.get('[role=grid]').trigger('keydown', { key: 'End', ctrlKey: true });
    await flushPromises();
    const top = (w.get('[role=grid]').element as HTMLElement).scrollTop;
    expect(top).toBeGreaterThan(0);
    await click('February');
    expect(w.text()).toContain('100%');
    expect(w.get('[role=grid]').attributes('aria-rowcount')).toBe('1000002');
    await click('January');
    expect(w.text()).toContain('110%');
    expect(w.get('[role=grid]').attributes('aria-rowcount')).toBe('52');
    expect(w.get('[role=row][aria-rowindex="52"] [aria-colindex="3"]').attributes('aria-selected')).toBe('true');
    expect((w.get('[role=grid]').element as HTMLElement).scrollTop).toBe(top);
    expect(call.mock.calls.filter(([, p]) => p.kind === 'table.open').at(-1)?.[1].params.query).toMatchObject({
      filters: [{ col: 2, value: 'Cork' }],
      sort: [{ desc: true }],
    });
  } finally {
    w.unmount();
  }
});
