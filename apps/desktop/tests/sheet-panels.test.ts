import { flushPromises, mount } from '@vue/test-utils';
import { afterEach, describe, expect, it, vi } from 'vitest';
import ChecksPanel from '@/spreadsheet/ChecksPanel.vue';
import FormulaHints from '@/spreadsheet/FormulaHints.vue';
import LargeWorkbook from '@/spreadsheet/LargeWorkbook.vue';
import NamesPanel from '@/spreadsheet/NamesPanel.vue';
import PrintSheet from '@/spreadsheet/PrintSheet.vue';
import RulesPanel from '@/spreadsheet/RulesPanel.vue';
import WorkGrid from '@/components/grid/WorkGrid.vue';
import { plainPage } from '@/spreadsheet/aside';
import type { PrintData } from '@/spreadsheet/pages';
import { savers, unsaved } from '@/lib/store';

const call = vi.hoisted(() => vi.fn());
const windowDo = vi.hoisted(() => vi.fn().mockResolvedValue(undefined));
vi.mock('@/lib/bridge', async (real) => ({ ...(await real<typeof import('@/lib/bridge')>()), call, windowDo }));
vi.mock('@/lib/clipboard', async (real) => ({
  ...(await real<typeof import('@/lib/clipboard')>()),
  copyText: vi.fn().mockResolvedValue(true),
}));
afterEach(() => {
  vi.useRealTimers();
  document.body.innerHTML = '';
  unsaved.clear();
  savers.clear();
});

it('offers colour rules with a preview and asks only for the values each one needs', async () => {
  const w = mount(RulesPanel, { props: { address: 'B2:B9', busy: false, has: false } });
  const pick = (name: string) => w.findAll('button').find((b) => b.text().includes(name) || b.attributes('aria-label') === name)!;
  await pick('Red to green').trigger('click');
  await pick('Blue bars').trigger('click');
  await pick('Green stripes on every second row').trigger('click');
  expect(w.emitted('rule')!.flat()).toEqual([
    { kind: 'scale', colours: ['#f28b82', '#fff2b3', '#81c995'] },
    { kind: 'bars', fill: '#6fa8ec' },
    { kind: 'stripes', fill: '#e5f4ea' },
  ]);
  await w.get('select').setValue('between');
  await w.get('[aria-label="From"]').setValue('1');
  await w.get('[aria-label="To"]').setValue('5');
  await w.get('[aria-label="Green"]').setValue(true);
  await w.get('form').trigger('submit');
  expect(w.emitted('rule')!.at(-1)).toEqual([{ kind: 'between', fill: '#c4e7cd', value: '1', other: '5' }]);
  await w.get('select').setValue('duplicate');
  await w.get('form').trigger('submit');
  expect(w.emitted('rule')!.at(-1)).toEqual([{ kind: 'duplicate', fill: '#c4e7cd' }]);
  expect(pick('Remove the rules').attributes('disabled')).toBeDefined();
  await w.setProps({ has: true });
  await pick('Remove the rules').trigger('click');
  expect(w.emitted('clear')).toHaveLength(1);
  w.unmount();
});
it('shows the check a cell has and sends a new one with its message', async () => {
  const check = {
    kind: 'list',
    how: 'between',
    from: '"Open,Closed"',
    to: '',
    title: '',
    message: 'Pick one',
    hint: '',
    choices: null,
  };
  const w = mount(ChecksPanel, { props: { address: 'C2', busy: false, check } });
  expect((w.get('textarea').element as HTMLTextAreaElement).value).toBe('Open\nClosed');
  await w.get('form').trigger('submit');
  expect(w.emitted('check')![0]).toEqual([{ kind: 'words', from: 'Open\nClosed', message: 'Pick one' }]);
  await w.get('select').setValue('date');
  await w.get('[aria-label="Comparison"]').setValue('greaterThan');
  await w.get('[aria-label="Value"]').setValue('2025-01-31');
  await w.get('form').trigger('submit');
  expect(w.emitted('check')![1]).toEqual([{ kind: 'date', how: 'greaterThan', from: '2025-01-31', message: 'Pick one' }]);
  w.unmount();
});
it('keeps what was typed for a cell when its check arrives late, and shows the check of the next cell', async () => {
  const check = { kind: 'list', how: 'between', from: '"Open,Closed"', to: '', title: '', message: '', hint: '', choices: null };
  const w = mount(ChecksPanel, { props: { address: 'C2', busy: false } });
  const words = () => (w.get('textarea').element as HTMLTextAreaElement).value;
  await w.get('textarea').setValue('Yes\nNo');
  await w.setProps({ check });
  expect(words()).toBe('Yes\nNo');
  await w.setProps({ address: 'C3', check: { ...check, from: '"North,South"' } });
  expect(words()).toBe('North\nSouth');
  w.unmount();
});
it('gives the values of a list their own colours and keeps those that it does not know', async () => {
  const check = {
    ...{ kind: 'list', how: 'between', from: '"Open,Closed"', to: '', title: '', message: '', hint: '' },
    choices: [{ text: 'Open', fill: '#123456' }, { text: 'Closed' }],
  };
  const w = mount(ChecksPanel, { props: { address: 'C2', busy: false, check, list: true } });
  const colour = (word: string) => w.get<HTMLSelectElement>(`[aria-label="Colour of ${word}"]`);
  expect(colour('Open').element.selectedOptions[0]!.text).toBe('Own colour');
  await w.get('textarea').setValue('Late\nOpen\n\nClosed\nOpen');
  await colour('Closed').setValue('#c4e7cd');
  await w.get('form').trigger('submit');
  const from = 'Late\nOpen\nClosed';
  expect(w.emitted('check')![0]).toEqual([{ kind: 'words', from, colours: ['', '#123456', '#c4e7cd'], message: '' }]);
  const all = w.findAll('button').find((b) => b.text() === 'Give each value a colour')!;
  await all.trigger('click');
  expect(colour('Late').element.value).toBe('#f8c9c4');
  expect(colour('Open').element.value).toBe('#123456');
  expect(all.attributes('disabled')).toBeDefined();
  await w.setProps({ check: { ...check, kind: 'whole', from: '1', choices: null } });
  expect((w.get('select').element as HTMLSelectElement).value).toBe('words');
  w.unmount();
});
it('keeps what was typed when the check of the cells arrives late', async () => {
  const check = {
    ...{ kind: 'list', how: 'between', from: '"Open,Closed"', to: '', title: '', message: '', hint: '' },
    choices: null,
  };
  const w = mount(ChecksPanel, { props: { address: 'C2', busy: false, list: true } });
  const words = () => w.get('textarea').element.value;
  await w.get('textarea').setValue('Late');
  await w.setProps({ check: null });
  expect(words()).toBe('Late');
  await w.setProps({ check });
  expect(words()).toBe('Late');
  // Other cells without a check can take it. Cells with one show their own.
  await w.setProps({ address: 'D2', check: undefined });
  expect(words()).toBe('Late');
  await w.setProps({ check: { ...check } });
  expect(words()).toBe('Open\nClosed');
  w.unmount();
});
it('offers to remove a check that it can not show', async () => {
  const w = mount(ChecksPanel, { props: { address: 'C2', busy: false } });
  expect(w.text()).not.toContain('Remove the check');
  await w.setProps({ newer: true });
  expect(w.text()).toContain('checks of a newer Excel');
  await w
    .findAll('button')
    .find((b) => b.text() === 'Remove the check')!
    .trigger('click');
  expect(w.emitted('clear')).toHaveLength(1);
  w.unmount();
});
it('lists names in plain words and warns before one gets other cells', async () => {
  const w = mount(NamesPanel, { props: { address: 'B2:B4', busy: false, names: [['Sales', "'My plan'!$B$2:$B$9"]] } });
  expect(w.text()).toContain('My plan · B2:B9');
  await w.get('input').setValue('sales');
  expect(w.text()).toContain('Sales stands for My plan · B2:B9 now.');
  await w.get('form').trigger('submit');
  expect(w.emitted('add')).toEqual([['sales']]);
  await w.get('[aria-label="Remove Sales"]').trigger('click');
  expect(w.emitted('remove')).toEqual([['Sales']]);
  w.unmount();
});
it('explains the function that is being written, as text', () => {
  const w = mount(FormulaHints, { props: { value: '=IF(A1>2,' } });
  expect(w.get('.help').text()).toMatch(/IF\(condition, when true, \[when false\]\)\s+One value or another\./);
  expect(w.get('mark').text()).toBe('when true');
});

describe('print preview', () => {
  const data = (n: number): PrintData => ({
    file: 'Plan.xlsx',
    sheet: 'Plan',
    most: 0,
    columns: [{ source: 1, width: 100 }],
    rows: Array.from({ length: n }, (_, i) => ({ source: i + 1, cells: [{ text: 'Row ' + (i + 1) }] })),
    titleRows: [0],
    titleColumns: [],
  });
  const open = (more: Record<string, unknown> = {}) =>
    mount(PrintSheet, {
      attachTo: document.body,
      props: {
        address: 'A1:A9',
        keeps: true,
        busy: false,
        read: async () => [{ data: data(200), page: null }],
        keep: async () => true,
        ...more,
      },
    });
  it('turns the pages, repeats the heading and prints what it shows', async () => {
    const w = open();
    await flushPromises();
    expect(w.text()).toMatch(/Page 1 of [3-6]/);
    await w.get('[aria-label="Next page"]').trigger('click');
    expect(w.get('.sheet-page').text()).not.toContain('Row 1Row');
    await w
      .findAll('label')
      .find((l) => l.text().includes('Repeat the heading'))!
      .get('input')
      .setValue(true);
    expect(w.get('.sheet-page tr').text()).toBe('Row 1');
    windowDo.mockImplementationOnce(async () => {
      const pages = document.querySelectorAll('#sheets .sheet-page');
      expect(pages.length).toBeGreaterThan(2);
      expect([...pages].every((p) => p.querySelector('tr')!.textContent === 'Row 1')).toBe(true);
      expect(document.querySelector('#sheets style')!.textContent).toMatch(/@page \{ size: \d+(\.\d+)?mm/);
      window.dispatchEvent(new Event('afterprint'));
    });
    await w.get('form').trigger('submit');
    await flushPromises();
    expect(w.emitted('close')).toHaveLength(1);
    expect(document.getElementById('sheets')).toBeNull();
    w.unmount();
  });
  it('says that an OpenDocument file prints without its pictures and charts', async () => {
    const w = open({ read: async () => [{ data: { ...data(2), file: 'Plan.ods' }, page: null }] });
    await flushPromises();
    expect(w.text()).toContain('Pictures and charts are left out of this preview and the printed pages.');
    w.unmount();
  });
  it('shows a header while it is typed', async () => {
    const w = open();
    await flushPromises();
    await w.get('[aria-label="Header, middle"]').setValue('Our trip');
    expect(w.get('.sheet-page header').text()).toBe('Our trip');
    w.unmount();
  });
  it('starts with the page of the workbook and keeps what it can’t show', async () => {
    const keep = vi.fn().mockResolvedValue(true);
    const page = { ...plainPage(), paper: 'a5' as const, landscape: true, header: null, titleRows: [1, 2] as [number, number] };
    const w = open({ page, keep });
    await flushPromises();
    expect(w.text()).toContain('The header of this workbook has fonts or pictures');
    await w
      .findAll('button')
      .find((b) => b.text().includes('Keep with'))!
      .trigger('click');
    await flushPromises();
    expect(keep).toHaveBeenCalledWith(page);
    expect(w.text()).toContain('Kept with the workbook');
    w.unmount();
  });
  it('tells of a print area and repeated rows that it can’t show', async () => {
    const keep = vi.fn().mockResolvedValue(true);
    const page = { ...plainPage(), areaOther: true as const, titlesOther: true as const };
    const w = open({ page, keep });
    await flushPromises();
    expect(w.text()).toContain("has a print area that can't be shown here. It stays in the file.");
    expect(w.text()).toContain("repeats rows in a way that can't be shown here");
    const repeat = w.findAll('label').find((l) => l.text().includes('Repeat the heading'))!;
    expect(repeat.get('input').attributes('disabled')).toBeDefined();
    expect(w.findAll('option').map((o) => o.attributes('value'))).not.toContain('area');
    await w
      .findAll('button')
      .find((b) => b.text().includes('Keep with'))!
      .trigger('click');
    expect(keep).toHaveBeenCalledWith(page);
    w.unmount();
  });
  it('puts all columns on one page when the file asks for nothing else and they stay readable', async () => {
    const wide = (n: number) => async () => [
      {
        page: null,
        data: {
          ...data(3),
          columns: Array.from({ length: n }, (_, i) => ({ source: i + 1, width: 100 })),
          rows: data(3).rows.map((row) => ({ ...row, cells: Array.from({ length: n }, () => row.cells[0]!) })),
        },
      },
    ];
    for (const [columns, page, size] of [
      [10, undefined, 'width'],
      [30, undefined, 'full'],
      [10, plainPage(), 'full'],
    ] as const) {
      const w = open({ read: wide(columns), page });
      await flushPromises();
      expect(w.findAll('select').at(3)!.element.value).toBe(size);
      w.unmount();
    }
  });
  it('moves, adds and removes the ends of pages with the keyboard and the pointer', async () => {
    const keep = vi.fn().mockResolvedValue(true);
    const page = { ...plainPage(), paper: 'a4' as const, breaks: [10] };
    const w = open({ page, keep, read: async () => [{ data: data(30), page }] });
    await flushPromises();
    const press = (name: string) =>
      w
        .findAll('button')
        .find((b) => b.text() === name)!
        .trigger('click');
    const lines = () => w.findAll('[role=separator]').map((l) => l.attributes('aria-label'));
    await press('Page breaks');
    expect(lines()).toEqual(['Page ends after row 10']);
    await w.get('[role=separator]').trigger('keydown', { key: 'ArrowUp' });
    expect(lines()).toEqual(['Page ends after row 9']);
    await press('Break between rows');
    expect(lines()).toEqual(['Page ends after row 9', 'Page ends after row 19']);
    await w.findAll('[role=separator]')[1]!.trigger('keydown', { key: 'Delete' });
    // The rows are 20 high here, below 20 for the names of the columns.
    const line = w.get('[role=separator]');
    await line.trigger('pointerdown', { button: 0, clientY: 200 });
    await line.trigger('pointermove', { clientY: 20 + 5 * 20 + 3 });
    await line.trigger('pointerup');
    expect(lines()).toEqual(['Page ends after row 5']);
    await press('Keep with the workbook');
    expect(keep.mock.calls[0]![0].breaks).toEqual([5]);
    await line.trigger('pointerdown', { button: 0, clientY: 100 });
    await line.trigger('pointermove', { clientY: -50 });
    await line.trigger('pointerup');
    expect(lines()).toEqual([]);
    // A size that decides itself leaves nothing to move.
    await w.findAll('select').at(3)!.setValue('page');
    expect(w.text()).toContain('The chosen size decides where pages end');
    w.unmount();
  });
  it('prints all sheets, each with its own page', async () => {
    const read = vi.fn(async (scope: string) => {
      const one = { data: data(3), page: null };
      const other = { ...plainPage(), paper: 'a4', landscape: true, firstHeader: ['Cover', '', ''], own: [true, false] };
      return scope === 'file' ? [one, { data: { ...data(80), sheet: 'Costs' }, page: other }] : [one];
    });
    const w = open({ read, sheet: 'Plan', several: true, page: { ...plainPage(), paper: 'a4' } });
    await flushPromises();
    await w.get('select').setValue('file');
    await flushPromises();
    expect(read).toHaveBeenLastCalledWith('file');
    expect(w.text()).toContain('Here you change the page of “Plan”');
    expect(w.text()).toMatch(/Page 1 of [4-6]/);
    await w.get('[aria-label="Next page"]').trigger('click');
    expect(w.get('.sheet-page header').text()).toBe('Cover');
    expect(w.get<HTMLElement>('.sheet-page').element.style.width).toBe('297mm');
    w.unmount();
  });
  it('says what is wrong instead of printing nothing', async () => {
    const w = open({ read: async () => Promise.reject(new Error('Choose a smaller selection.')) });
    await flushPromises();
    expect(w.get('[role=alert]').text()).toBe('Choose a smaller selection.');
    expect(
      w
        .findAll('button')
        .find((b) => b.text() === 'Print')!
        .attributes('disabled'),
    ).toBeDefined();
    w.unmount();
  });
});
it('freezes rows and columns by dragging the line beside the headings', async () => {
  const w = mount(WorkGrid, { props: { rows: 50, columns: 6, cell: () => 'x', freezable: true, frozenColumns: 1 } });
  const line = w.get('.freeze-line.rows');
  await line.trigger('pointerdown', { button: 0, clientY: 28 });
  await line.trigger('pointermove', { buttons: 1, clientY: 28 * 3 + 2 });
  await line.trigger('pointerup');
  expect(w.emitted('freeze')).toEqual([[2, 1]]);
  await w.setProps({ freezable: false });
  expect(w.find('.freeze-line').exists()).toBe(false);
  w.unmount();
});

describe('a workbook with rules', () => {
  const base = (more: Record<string, unknown> = {}) => ({
    rows: 3,
    columns: 2,
    name: 'Plan',
    heading: 1,
    sourceColumns: [1, 2],
    book: { sheets: [{ name: 'Plan' }], notices: [] },
    widths: [],
    notices: [],
    looks: [],
    state: { revision: 0, changes: 0, canUndo: false, canRedo: false, dirty: false, changedSheets: [], rows: 3, heading: 1 },
    aside: { protected: false, password: false, page: null, names: [], rules: [], checks: [] },
    ...more,
  });
  async function open(more: Record<string, unknown> = {}, cell: Record<string, unknown> = {}) {
    call.mockReset().mockImplementation(async (_, { kind, params }) => {
      const { version } = params;
      if (['table.open', 'table.preview'].includes(kind)) return { version, ...base(more) };
      if (kind === 'table.cell')
        return {
          version,
          source: 2,
          cell: { text: '#DIV/0!', raw: '#DIV/0!', kind: 'error', formula: 'A1/0', look: 0 },
          ...cell,
        };
      if (kind === 'table.window')
        return {
          version,
          data: params.rows.map((r: number) => ({
            row: r,
            source: r,
            values: params.columns.map((c: number) => `${r}.${c}`),
            styles: [],
            tones: r === 2 ? { 2: { fill: '#ff0000', bar: [0.25, '#0000ff', false] } } : {},
            cells: params.full ? params.columns.map((c: number) => ['number', `${r}.${c}`, null]) : [],
          })),
        };
      if (kind === 'table.change') return { version, ...base().state, revision: 1, changes: 1, dirty: true };
      return { version };
    });
    const w = mount(LargeWorkbook, {
      attachTo: document.body,
      props: { file: { name: 'Plan.xlsx', bytes: 9000, handle: 'one', revision: 'x', info: null, error: null } },
    });
    await flushPromises();
    return w;
  }
  type Wrapper = Awaited<ReturnType<typeof open>>;
  const run = (w: Wrapper, id: string) =>
    (w.getComponent({ name: 'SheetToolbar' }).props('commands') as Record<string, { run: () => void; disabled?: boolean }>)[id];
  const changes = () => call.mock.calls.filter(([, p]) => p.kind === 'table.change').map(([, p]) => p.params);

  it('draws the colours that the rules of the file give, and says what an error means', async () => {
    const w = await open();
    const entry = w.get('[role=row][aria-rowindex="3"] [aria-colindex="3"] .entry');
    expect(entry.attributes('style')).toMatch(/background-color: (#ff0000|rgb\(255, 0, 0\))/);
    expect(entry.attributes('style')).toContain('linear-gradient');
    expect(w.text()).toContain('This formula divides by zero');
    w.unmount();
  });
  it('opens no editor in a locked cell of a protected sheet and offers to turn protection off', async () => {
    const aside = { protected: true, password: false, page: null, names: [], rules: [], checks: [] };
    const w = await open({ aside }, { open: false });
    await run(w, 'edit')!.run();
    await flushPromises();
    expect(w.text()).toContain('This cell is protected.');
    expect(w.get('[aria-label="Value or formula"]').attributes('readonly')).toBeDefined();
    expect(run(w, 'protect')).toBeUndefined();
    run(w, 'unprotect')!.run();
    await flushPromises();
    expect(changes().at(-1)).toMatchObject({ operation: 'layout', step: { op: 'protect', on: false } });
    w.unmount();
    // Typing begins at once, also before the next cell was read, and ends when it turns out to be protected.
    const quick = await open({ aside, state: { ...base().state, aside } }, { open: false });
    await quick.get('[role=grid]').trigger('keydown', { key: 'ArrowDown' });
    await quick.get('[role=grid]').trigger('keydown', { key: '7' });
    expect((quick.get('[aria-label="Value or formula"]').element as HTMLTextAreaElement).value).toBe('7');
    await flushPromises();
    expect(quick.text()).toContain('This cell is protected.');
    expect(quick.get('[aria-label="Value or formula"]').attributes('readonly')).toBeDefined();
    quick.unmount();
    const closed = await open({ aside: { ...aside, password: true } });
    expect(run(closed, 'unprotect')!.disabled).toBe(true);
    closed.unmount();
  });
  it('writes what the cell of a list holds, and the words of a list as if they were typed', async () => {
    const choices = [
      { text: '1,000', kind: 'number', value: '1000' },
      { text: '6-Jan-24', kind: 'date', value: '2024-01-06' },
      { text: '007', kind: 'text', value: '007' },
      { text: '2' },
      { text: 'All' },
    ];
    const cell = { text: '1,000', raw: '1000', kind: 'number', formula: null, look: 0 };
    const show = () => open({}, { check: { kind: 'list', choices }, cell });
    const w = await show();
    const pick = w.get('[aria-label="Choose cell value"]');
    expect((pick.element as HTMLSelectElement).value).toBe('0');
    expect(pick.findAll('option').map((o) => o.text())).toEqual(['Choose a value', '1,000', '6-Jan-24', '007', '2', 'All']);
    const wanted = [
      { kind: 'number', value: '1000' },
      { kind: 'date', value: '2024-01-06' },
      { kind: 'text', value: '007' },
      { kind: 'number', value: '2' },
      { kind: 'text', value: 'All' },
    ];
    w.unmount();
    for (const [i, value] of wanted.entries()) {
      const one = await show();
      await one.get('[aria-label="Choose cell value"]').setValue(String(i));
      await flushPromises();
      expect(changes().at(-1)!.edits).toEqual([{ row: 1, column: 1, ...value }]);
      one.unmount();
    }
  });
  it('keeps the list ready for the keyboard and accepts a choice during a later read', async () => {
    vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] });
    const cell = { text: 'Open', raw: 'Open', kind: 'text', formula: null, look: 0 };
    const w = await open({}, { check: { kind: 'list', choices: [{ text: 'Open' }, { text: 'Closed' }] }, cell });
    expect(w.find('[aria-label="Choose cell value"]').exists()).toBe(true);
    const answer = call.getMockImplementation()!;
    call.mockImplementation((name, p) => (p.kind === 'table.cell' ? new Promise(() => {}) : answer(name, p)));
    await vi.advanceTimersByTimeAsync(100);
    await w.get('[role=grid]').trigger('keydown', { key: 'ArrowDown', altKey: true });
    await flushPromises();
    const values = [...document.querySelectorAll<HTMLElement>('[aria-label="Values"] button')];
    expect(values.map((b) => b.textContent!.trim())).toEqual(['Open', 'Closed']);
    expect(document.activeElement).toBe(values[0]);
    w.getComponent(WorkGrid).vm.$emit('update:selection', { firstRow: 1, lastRow: 1, firstColumn: 1, lastColumn: 1 });
    await flushPromises();
    expect(w.find('[aria-label="Choose cell value"]').exists()).toBe(false);
    values[1]!.click();
    await flushPromises();
    expect(changes().at(-1)!.edits).toEqual([{ row: 1, column: 1, kind: 'text', value: 'Closed' }]);
    w.unmount();
  });
  it('folds groups from their buttons, the menu and the keyboard', async () => {
    const rows = [
      { first: 2, last: 4, level: 1, folded: false },
      { first: 3, last: 3, level: 2, folded: true },
    ];
    const aside = { protected: false, password: false, page: null, names: [], rules: [], checks: [] };
    const w = await open({
      aside: { ...aside, groups: { rows, columns: [{ ...rows[0]!, first: 1, last: 1 }], before: [false, false] } },
    });
    await w.get('[aria-label="Fold rows 2 to 4"]').trigger('click');
    await flushPromises();
    expect(changes().at(-1)!.step).toEqual({ op: 'fold', rows: true, first: 2, last: 4, closed: true });
    await w.get('[aria-label="Show rows 3 to 3"]').trigger('click');
    await flushPromises();
    expect(changes().at(-1)!.step).toMatchObject({ first: 3, last: 3, closed: false });
    await w.get('[aria-label="Fold columns A to A"]').trigger('click');
    await flushPromises();
    expect(changes().at(-1)!.step).toMatchObject({ rows: false, first: 1, last: 1, closed: true });
    const grid = w.get('[role=grid]');
    await grid.trigger('keydown', { key: 'ArrowRight', altKey: true, shiftKey: true });
    await flushPromises();
    expect(changes().at(-1)!.step).toMatchObject({ op: 'group', rows: true, first: 1, last: 1 });
    expect(run(w, 'ungroupRows')!.disabled).toBe(true);
    await grid.trigger('keydown', { key: 'ArrowDown' });
    await flushPromises();
    await grid.trigger('keydown', { key: 'ArrowLeft', altKey: true, shiftKey: true });
    await flushPromises();
    expect(changes().at(-1)!.step).toMatchObject({ op: 'group', first: 2, last: 2, off: true });
    await grid.trigger('keydown', { key: 'ArrowUp', altKey: true, shiftKey: true });
    await flushPromises();
    expect(changes().at(-1)!.step).toMatchObject({ op: 'fold', first: 2, last: 4, closed: true });
    w.unmount();
  });
  it('offers no links, comments or charts when the worker says that the file is too large', async () => {
    const w = await open({ state: { ...base().state, large: true } });
    for (const id of ['link', 'comment', 'insertChart', 'checks', 'columnLeft'])
      expect(run(w, id)).toMatchObject({ disabled: true, note: 'smaller files only' });
    expect(run(w, 'rowAbove')!.disabled).toBe(false);
    w.unmount();
  });
  it('pastes the values of copied cells at another place', async () => {
    const w = await open();
    expect(run(w, 'pasteSpecial')!.disabled).toBe(true);
    await run(w, 'copy')!.run();
    await flushPromises();
    await w.get('[role=grid]').trigger('keydown', { key: 'ArrowRight' });
    await flushPromises();
    run(w, 'pasteSpecial')!.run();
    await flushPromises();
    await w.get('[role=dialog] form').trigger('submit');
    await flushPromises();
    expect(changes().at(-1)).toMatchObject({ edits: [{ row: 1, column: 2, kind: 'number', value: '1.1' }] });
    w.unmount();
  });
});
