import { flushPromises, mount } from '@vue/test-utils';
import { expect, it, vi } from 'vitest';
import LargeWorkbook from '@/spreadsheet/LargeWorkbook.vue';
import WorkbookScreen from '@/spreadsheet/WorkbookScreen.vue';
import TracePanel from '@/spreadsheet/TracePanel.vue';
import { audit, type InspectionRow } from '@/spreadsheet/audit';
import { precedents, steps, traceInputs } from '@/spreadsheet/trace';
import { sheetView } from '@/spreadsheet/view';
import { book, sheet } from './workspace-examples';

const call = vi.hoisted(() => vi.fn());
vi.mock('@/lib/bridge', async (real) => ({ ...(await real<typeof import('@/lib/bridge')>()), call }));

it('keeps workbook warnings visible behind other sheet notices and while editing a small sheet', async () => {
  call.mockReset().mockResolvedValue(null);
  const file = { handle: 'file', revision: 'one', name: book.name, bytes: 1024, info: null, error: null };
  const warning = 'External links are not updated.';
  const view = sheetView('test', file, { ...book, notices: [warning] }, book.sheets[0]!, {
    ...sheet,
    notices: ['Check formulas.', warning],
  });
  const w = mount(WorkbookScreen, { props: { view } });
  try {
    await flushPromises();
    expect(w.text().split(warning)).toHaveLength(2);
    expect(w.text()).toContain('Check formulas.');
    await w
      .findAll('button')
      .find((b) => b.text().trim() === 'Save a copy')!
      .trigger('click');
    expect(w.get('aside').text()).toContain('This copy leaves out external links.');
    await w.get('[role=grid]').trigger('keydown', { key: 'ArrowDown' });
    await w.get('[role=grid]').trigger('keydown', { key: 'X' });
    expect(w.text()).toContain(warning);
    expect(w.text()).toContain('The edited workbook keeps external links.');
    expect(w.text()).not.toMatch(/macros|data connections/i);
  } finally {
    w.unmount();
  }
});

function openWithNotices(name: string, notices: string[]) {
  const state = { revision: 1, rows: 1, heading: 1, changes: 1, dirty: true, changedSheets: ['List'] };
  call.mockReset().mockImplementation(async (command, { kind, params }) => {
    if (command === 'pickSave') return { grant: 'copy' };
    const version = params.version;
    if (kind === 'table.preview' || kind === 'table.open')
      return {
        version,
        rows: 1,
        columns: 1,
        name: 'List',
        heading: 1,
        sourceColumns: [1],
        book: { sheets: [{ name: 'List' }], notices },
        widths: [],
        notices: [...notices.slice(0, 1), 'Saved results only.'],
        looks: [],
        state: { ...state, changes: 0, dirty: false },
      };
    if (kind === 'table.window') return { version, data: [{ row: 1, source: 1, values: ['Order'], styles: [] }] };
    if (kind === 'table.change') return { version, ...state };
    if (kind === 'table.save') return { version, bytes: 500 };
    if (kind === 'table.history') return { version, ...state, dirty: false };
    return { version };
  });
  const w = mount(LargeWorkbook, {
    props: { file: { name, bytes: 2000, handle: 'one', revision: 'x', info: null, error: null } },
  });
  const click = async (label: string) => {
    await w
      .findAll('button')
      .find((b) => b.text().trim() === label || b.attributes('aria-label') === label)!
      .trigger('click');
    await flushPromises();
  };
  return { w, click };
}

it('does not claim a macro is present from the file extension alone', async () => {
  const { w, click } = openWithNotices('List.xlsm', []);
  try {
    await flushPromises();
    await click('Save a copy');
    expect(w.text()).not.toMatch(/macros|external links|data connections/i);
  } finally {
    w.unmount();
  }
});

it('warns that even edited ODS copies leave out macros', async () => {
  const { w, click } = openWithNotices('List.ods', ['Macros are not run. Check the saved values.']);
  try {
    await flushPromises();
    expect(w.text()).toContain('This workbook contains macros.');
    await w.get('[role=grid]').trigger('keydown', { key: 'X' });
    await w.get('textarea[aria-label="Value or formula"]').trigger('keydown', { key: 'Enter' });
    await flushPromises();
    expect(w.text()).toContain('This copy leaves out macros.');
    await click('Save a copy');
    expect(call).toHaveBeenCalledWith('pickSave', { name: 'List-copy.xlsx' });
    expect(w.text()).not.toContain('keeps macros');
  } finally {
    w.unmount();
  }
});

it('distinguishes a values copy from an edited workbook in the save panel, export and replacement', async () => {
  const notices = [
    'Macros are not run. Check the saved values.',
    'External links are not updated.',
    'Data connections are not refreshed.',
  ];
  const { w, click } = openWithNotices('List.xlsm', notices);
  try {
    await flushPromises();
    for (const notice of notices) expect(w.text().split(notice)).toHaveLength(2);
    expect(w.text()).toContain('This workbook contains macros, external links and data connections.');
    expect(w.text()).toContain('Saved results only.');
    const omitted = 'This copy leaves out macros, external links and data connections.';
    await click('Save a copy');
    expect(w.get('aside').text()).toContain(omitted);
    await click('Close Save a copy');
    await click('Export');
    expect(document.body.textContent).toContain(omitted);
    document.querySelector<HTMLButtonElement>('[role=dialog] button[type=button]')!.click();
    await flushPromises();
    await w.get('[role=grid]').trigger('keydown', { key: 'X' });
    await w.get('textarea[aria-label="Value or formula"]').trigger('keydown', { key: 'Enter' });
    await flushPromises();
    const kept = 'The edited workbook keeps macros, external links and data connections.';
    expect(w.text()).toContain(kept);
    await click('Save a copy');
    expect(call).toHaveBeenCalledWith('pickSave', { name: 'List-copy.xlsm' });
    expect(w.text()).toContain('Saved a checked workbook copy.');
    expect(w.text()).toContain(kept);
    await click('File');
    await click('Replace this file…');
    expect(w.get('[role=dialog]').text()).toContain(kept);
  } finally {
    w.unmount();
  }
});

it('checks the visible rows and traces a formula using source addresses without changing the workbook', async () => {
  const source = [1, 8, 4];
  const cells = [
    [
      ['number', '15', 'SUM(C4,C8)*3'],
      ['text', 'Price', null],
    ],
    [
      ['text', ' 0012 ', null],
      ['number', '2', null],
    ],
    [
      ['text', ' 0012 ', null],
      ['number', '3', null],
    ],
  ];
  call.mockReset().mockImplementation(async (_, { kind, params }) => {
    const { version } = params;
    if (kind === 'table.preview' || kind === 'table.open')
      return {
        version,
        rows: 3,
        columns: 2,
        name: 'List',
        heading: 1,
        headings: ['Order', 'Price'],
        sourceColumns: [1, 3],
        book: { sheets: [{ name: 'List' }, { name: 'Old', hidden: true }], notices: ['Macros are not run.'] },
        widths: [],
        notices: [],
        looks: [],
      };
    if (kind === 'table.position') return { version, row: source.indexOf(params.source) + 1 || null };
    if (kind === 'table.cell') {
      const [type, raw, formula] = cells[params.row - 1]![params.column - 1]!;
      return { version, source: source[params.row - 1], cell: { kind: type, raw, text: raw, formula, doubtful: false } };
    }
    if (kind === 'table.window')
      return {
        version,
        data: params.rows.map((row: number) => {
          const line = params.columns.map((column: number) => cells[row - 1]![column - 1]!);
          return {
            row,
            source: source[row - 1],
            cells: params.full ? line : [],
            values: line.map((c: string[]) => c[1]),
            styles: line.map((c: string[]) => [c[0], 0, false]),
          };
        }),
      };
    return { version };
  });
  const w = mount(LargeWorkbook, {
    props: { file: { name: 'List.xlsx', bytes: 2000, handle: 'one', revision: 'x', info: null, error: null } },
  });
  const click = async (label: string) => {
    const button = w.findAll('button').find((b) => b.text().trim() === label || b.attributes('aria-label') === label);
    expect(button, label).toBeDefined();
    await button!.trigger('click');
    await flushPromises();
  };
  try {
    await flushPromises();
    await click('Data');
    await click('Check workbook');
    const audit = w.get('aside');
    expect(audit.text()).toContain('1 hidden');
    expect(audit.text()).toContain('Macros are not run.');
    expect(audit.text()).toContain('1 repeat');
    expect(audit.text()).toContain('2 with extra spaces');
    expect(audit.text()).toContain('A8');
    expect(audit.text()).toContain('C · Price');
    expect(audit.text()).toContain('2 to 3');
    await click('Open Clean for column A');
    expect(w.get('aside').text()).toContain('Preview changes');
    expect(call.mock.calls.some(([, p]) => p.kind === 'table.change')).toBe(false);
    await w.get('[role=grid]').trigger('keydown', { key: 'ArrowUp' });
    await vi.waitFor(() =>
      expect(w.get('textarea[aria-label="Value or formula"]').element).toHaveProperty('value', '=SUM(C4,C8)*3'),
    );
    await click('Data');
    await click('Trace formula');
    expect(w.get('aside').text()).toContain('SUM(3, 2) = 5');
    expect(w.get('aside').text()).toContain('5 × 3 = 15');
    expect(w.get('[role=row][aria-rowindex="4"] [aria-colindex="3"] .entry').attributes('style')).toContain('--ref-0');
    await click('C4');
    expect(w.get('[role=row][aria-rowindex="4"] [aria-colindex="3"]').attributes('aria-selected')).toBe('true');
    expect(call.mock.calls.some(([, p]) => p.kind === 'table.change')).toBe(false);
  } finally {
    w.unmount();
  }
});

function line(row: number, kind: string, raw: string, formula: string | null = null, doubtful = false): InspectionRow {
  return { row, source: row, cells: [[kind, raw, formula]], styles: [[kind, 0, doubtful]] };
}

it('keeps text codes, typed numbers, errors, blanks and unconfirmed formulas distinct', async () => {
  const view = { heading: 2, rows: 11, sourceColumns: [3] };
  const result = await audit(
    view,
    1,
    async () => [
      line(3, 'number', '1'),
      line(4, 'text', '1'),
      line(5, 'text', '001'),
      line(6, 'number', '1', '1+0'),
      line(7, 'error', '#REF!', '#REF!'),
      line(8, 'number', '900', 'FORECAST()', true),
      line(9, 'number', '', 'UNKNOWN()', true),
      line(10, 'text', ''),
      line(11, 'text', '', 'IF(1,"","OK")'),
    ],
    () => true,
  );
  expect(result?.report[0]).toMatchObject({
    letter: 'C',
    distinct: 3,
    min: 1,
    max: 1,
    numbers: 2,
    text: 2,
    formulas: 5,
    examples: {
      codes: { row: 5 },
      repeats: { row: 6, count: 1 },
      errors: { row: 7 },
      doubtful: { row: 8, count: 2 },
      empty: { row: 10, count: 1 },
      blankResult: { row: 11, count: 1 },
    },
  });
});

it('bounds a wide audit to the selected column and stops between windows without reporting partial results', async () => {
  const view = { heading: 1, rows: 1_000_001, sourceColumns: Array.from({ length: 100 }, (_, i) => i + 1) };
  const read = vi.fn(async (rows: number[], columns: number[]) => {
    expect(columns).toEqual([99]);
    expect(rows.length).toBeLessThanOrEqual(256);
    return rows.map((r) => line(r, 'number', String(r)));
  });
  expect(await audit(view, 99, read, () => false)).toBeUndefined();
  expect(read).toHaveBeenCalledOnce();
  const result = await audit(view, 99, read, () => true);
  expect(result).toMatchObject({ total: 1_000_000, count: 50_000, report: [{ min: 2, max: 50_001 }] });
  await expect(
    audit(
      view,
      99,
      async () => [],
      () => true,
    ),
  ).rejects.toThrow('view changed');
});

const tabs = [
  { name: 'List', source: 'List', hidden: false },
  { name: "Sue's sales", source: 'Sales', hidden: false },
  { name: 'Old', source: 'Old', hidden: true },
];
const trace = (formula: string) => precedents(formula, 'List', tabs)!;

it('links direct references only and does not turn other workbooks or quoted text into local cells', () => {
  expect(trace(`=IF(A1="B3",'Sue''s sales'!$B$4:C8,Old!A9)`).inputs).toMatchObject([
    { text: 'A1', target: "'List'!A1", local: true },
    { text: "'Sue''s sales'!$B$4:C8", target: "'Sue''s sales'!B4", local: false },
    { text: 'Old!A9', target: undefined, local: false },
  ]);
  for (const formula of ['=[Sales.xlsx]List!C8', '=Table1[A2]', '=List:Old!A1', '=XFE1', '=' + '1'.repeat(1024)])
    expect(trace(formula)).toBeUndefined();
});

it('explains numeric operations in order only if they reproduce the workbook result', () => {
  const f = trace('=(AVERAGE($B$2:B4)+MAX(C2,3)*2)/COUNT($B$2:B4)-MIN(-1,0)');
  const inputs = new Map([
    ['$B$2:B4', [5, 7, 9]],
    ['C2', [4]],
  ]);
  expect(steps(f, inputs, 6).slice(-8)).toEqual([
    'AVERAGE(5, 7, 9) = 7',
    'MAX(4, 3) = 4',
    '4 × 2 = 8',
    '7 + 8 = 15',
    'COUNT(5, 7, 9) = 3',
    '15 ÷ 3 = 5',
    'MIN(-1, 0) = -1',
    '5 − -1 = 6',
  ]);
  expect(() => steps(f, inputs, 9)).toThrow('do not match');
  for (const formula of ['=1/0', '=2^3', '=UNKNOWN(8)', '=8+"0"', '=8)'])
    expect(() => steps(trace(formula), new Map(), 8)).toThrow('Steps support');
  expect(() => steps(trace('=' + '-'.repeat(128) + '8'), new Map(), 8)).toThrow('too many parts');
});

it('does not expand a whole column or use missing, stale or hidden input cells', async () => {
  const position = vi.fn(async () => 3);
  const read = vi.fn(async () => [line(3, 'number', '10', 'UNKNOWN()', true)]);
  const check = (source: string) => traceInputs(trace(source).inputs, [1, 3], position, read, () => true);
  await expect(check('=SUM(A1:A1048576)')).rejects.toThrow('64');
  await expect(check('=Old!A3')).rejects.toThrow('visible inputs');
  expect(position).not.toHaveBeenCalled();
  await expect(check('=B3')).rejects.toThrow('hidden');
  expect(read).not.toHaveBeenCalled();
  await expect(check('=C3')).rejects.toThrow('confirmed number');
  await expect(check('=C4')).rejects.toThrow('view changed');
});

it('drops a late input after another cell is selected and never recalculates an unconfirmed formula', async () => {
  let finish!: (n: number) => void;
  const pending = new Promise<number>((resolve) => {
    finish = resolve;
  });
  const read = vi.fn(async () => [line(1, 'number', '4')]);
  const cell = { column: 2, raw: '8', kind: 'number' as const, text: '8', look: 0, formula: 'A1*2', doubtful: false };
  const w = mount(TracePanel, {
    props: {
      address: 'B1',
      cell,
      trace: trace('=A1*2'),
      sheet: 'List',
      scope: { sourceColumns: [1, 2] },
      read,
      position: () => pending,
      busy: false,
    },
  });
  try {
    await w.setProps({ address: 'B2', trace: trace('=A2+7'), cell: { ...cell, formula: 'A2+7', doubtful: true } });
    finish(1);
    await flushPromises();
    expect(read).not.toHaveBeenCalled();
    expect(w.text()).toContain('=A2+7');
    expect(w.text()).toContain('unconfirmed');
    expect(w.text()).not.toContain('Matches');
    await w.setProps({ trace: trace('=1/0'), cell: { ...cell, formula: '1/0', kind: 'error', text: '#DIV/0!' } });
    expect(w.text()).toContain('divides by zero');
    await w.setProps({ trace: trace('=SUM(B1:B3)'), cell: { ...cell, formula: 'SUM(B1:B3)' } });
    expect(w.text()).toContain('its own cell');
    expect(read).not.toHaveBeenCalled();
  } finally {
    w.unmount();
  }
});
