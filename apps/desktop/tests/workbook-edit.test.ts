import { describe, expect, it, vi, afterEach, onTestFinished } from 'vitest';
import { mount, flushPromises } from '@vue/test-utils';
import { sheetView } from '@/spreadsheet/view';
import { createEditor } from '@/spreadsheet/edit';
import WorkbookScreen from '@/spreadsheet/WorkbookScreen.vue';
import { unsaved } from '@/lib/store';
import { book, sheet } from './workspace-examples';
const call = vi.hoisted(() => vi.fn());
vi.mock('@/lib/bridge', async (real) => ({ ...(await real<typeof import('@/lib/bridge')>()), call }));
const file = { handle: 'file', revision: 'one', name: book.name, bytes: 1024, info: null, error: null };
const view = () => sheetView('test-sheet', file, book, book.sheets[0]!, sheet);
// The recovery checkpoint shares the bridge with the save picker. Keep its tick
// out of the picker interaction, then exercise it explicitly after each outcome.
function controlDraftClock() {
  vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] });
  onTestFinished(() => void vi.useRealTimers());
}
describe('Workbook changes', () => {
  it('keeps codes as text and pasted formulas inert, and undoes one block at a time', () => {
    const v = view(),
      e = createEditor(v);
    e.paste('000118\t=1+2\r\n"two\nlines"\t2\r\n', 2, 1);
    expect(v.text(2, 1)).toBe('000118');
    expect(v.text(3, 1)).toBe('two\nlines');
    expect(v.cell(2, 2)?.formula).toBeNull();
    expect(e.changes().map((x) => x.kind)).toEqual(['text', 'text', 'text', 'number']);
    e.undo();
    expect(v.text(3, 1)).toBe('Order');
    expect(v.text(2, 1)).toBe('');
    e.redo();
    expect(v.text(3, 2)).toBe('2');
    expect(sheet.rows[1]!.cells[0]!.text).toBe('Order');
  });
  it('refuses writes into original formulas, merged cells or past the edge without partial changes', () => {
    const v = view(),
      e = createEditor(v);
    expect(() => e.paste('x\ty', 4, 1)).toThrow(/formula/i);
    v.order = [1, 2, 3, 4];
    expect(() => e.paste('x\ty\tz', 2, 1)).toThrow(/fit/i);
    expect(() => e.paste('x\ny', 4, 1)).toThrow(/fit/i);
    v.order = null;
    expect(() => e.set(1, 2, 'X')).toThrow(/merged/i);
    expect(e.changes()).toEqual([]);
  });
  it('makes room for what is typed after the data, and takes it back with the change', () => {
    const v = view(),
      e = createEditor(v);
    const size = () => [v.rows.length, v.columns.length];
    const [rows, columns] = size() as [number, number];
    expect(v.room.rows.length).toBeGreaterThanOrEqual(50);
    expect(v.room.columns.length).toBeGreaterThanOrEqual(10);
    e.set(rows + 1, 1, 'next');
    expect(size()).toEqual([rows + 1, columns]);
    e.paste('x\ty\n1\t2', rows + 3, columns + 1);
    expect(size()).toEqual([rows + 4, columns + 2]);
    expect(v.text(rows + 4, columns + 2)).toBe('2');
    expect(e.changes()).toHaveLength(5);
    e.undo();
    expect(size()).toEqual([rows + 1, columns]);
    e.undo();
    expect(size()).toEqual([rows, columns]);
    e.redo();
    expect(size()).toEqual([rows + 1, columns]);
    expect(v.text(rows + 1, 1)).toBe('next');
    // A change that is refused adds nothing, and there is nothing to clear in empty cells.
    expect(() => e.set(rows + 5, 1, 'a\u0001')).toThrow();
    v.selection = { firstRow: rows + 3, lastRow: rows + 4, firstColumn: 1, lastColumn: 2 };
    e.clear();
    expect(size()).toEqual([rows + 1, columns]);
  });
  it('maps sorted row positions to their original addresses and keeps 200 undo steps', () => {
    const v = view(),
      e = createEditor(v);
    v.order = [1, 4, 3, 2];
    e.set(2, 1, '4');
    expect(e.changes()[0]).toMatchObject({ row: 4, column: 1, value: '4' });
    for (let i = 0; i < 200; i++) e.set(2, 1, String(i));
    for (let i = 0; i < 200; i++) e.undo();
    expect(v.text(4, 1)).toBe('4');
  });
  it('recalculates explicit formulas, refuses circular references, and keeps styles on value edits', async () => {
    const v = view(),
      e = createEditor(v);
    e.paste('1\t2', 2, 1);
    call.mockResolvedValueOnce({ results: [{ row: 3, column: 1, value: 6 }] });
    await e.set(3, 1, '=SUM(A2:B2)*2');
    expect(v.text(3, 1)).toBe('6');
    call.mockResolvedValueOnce({ results: [{ row: 3, column: 1, value: 6 }] });
    await e.style({ bold: true, fill: '#aaaaaa' }, { firstRow: 2, lastRow: 2, firstColumn: 1, lastColumn: 1 });
    call.mockResolvedValueOnce({ results: [{ row: 3, column: 1, value: 14 }] });
    await e.set(2, 1, '5');
    expect(v.text(3, 1)).toBe('14');
    expect(e.changes()[0]?.style).toMatchObject({ bold: true, fill: '#aaaaaa' });
    call.mockRejectedValueOnce(new Error('Circular reference'));
    await expect(e.set(2, 1, '=A3')).rejects.toThrow(/circular/i);
    expect(v.text(2, 1)).toBe('5');
  });
});
describe('Workbook keyboard and saving', () => {
  afterEach(() => {
    call.mockReset();
  });
  it('starts on F2, cancels and commits changes with Enter and Tab, retaining them after picker cancellation', async () => {
    controlDraftClock();
    const v = view();
    const w = mount(WorkbookScreen, { props: { view: v }, attachTo: document.body });
    try {
      const grid = w.get('[role=grid]');
      const line = w.get('textarea[aria-label="Value or formula"]');
      await grid.trigger('keydown', { key: 'ArrowDown' });
      await grid.trigger('keydown', { key: 'F2' });
      await line.setValue('ignore');
      await line.trigger('keydown', { key: 'Escape' });
      expect(v.text(2, 1)).toBe('');
      await grid.trigger('keydown', { key: '0' });
      await line.setValue('000118');
      await line.trigger('keydown', { key: 'Tab' });
      await flushPromises();
      expect(v.text(2, 1)).toBe('000118');
      expect(v.selection.firstColumn).toBe(2);
      expect(unsaved.get(v.id)?.()).toBe(true);
      await grid.trigger('keydown', { ctrlKey: true, key: 'z' });
      expect(v.text(2, 1)).toBe('');
      await grid.trigger('keydown', { ctrlKey: true, key: 'y' });
      expect(v.text(2, 1)).toBe('000118');
      const save = async () => {
        await w
          .findAll('button')
          .find((b) => b.text().trim() === 'Save a copy')!
          .trigger('click');
        await flushPromises();
      };
      call.mockResolvedValueOnce(null);
      await save();
      expect(unsaved.get(v.id)?.()).toBe(true);
      call.mockResolvedValueOnce({ grant: 'chosen' }).mockResolvedValueOnce({ bytes: 50 });
      await save();
      expect(call).toHaveBeenLastCalledWith(
        'runTool',
        expect.objectContaining({
          kind: 'sheet.edit',
          handles: ['file'],
          saveGrant: 'chosen',
          params: expect.objectContaining({ sheet: 'Orders', edits: [{ row: 2, column: 1, value: '000118', kind: 'text' }] }),
        }),
      );
      expect(unsaved.get(v.id)?.()).toBe(false);
      call.mockClear();
      await vi.advanceTimersByTimeAsync(1000);
      expect(call).not.toHaveBeenCalledWith('runTool', expect.objectContaining({ kind: 'sheet.draft' }));
    } finally {
      w.unmount();
    }
  });
});
describe('Workbook fill and replacement', () => {
  it('fills only visible cells and advances codes and calendar dates as a single operation', () => {
    const v = view(),
      e = createEditor(v);
    v.order = [2, 4, 3];
    e.set(1, 1, '000118');
    const area = { firstRow: 1, firstColumn: 1, lastRow: 3, lastColumn: 1 };
    e.fill(true, area);
    expect(v.text(4, 1)).toBe('000119');
    expect(v.text(3, 1)).toBe('000120');
    e.undo();
    expect(v.text(4, 1)).toBe('000127');
    e.set(1, 1, '2024-02-28');
    e.fill(true, area);
    expect(v.text(4, 1)).toBe('2024-02-29');
    expect(v.text(3, 1)).toBe('2024-03-01');
  });
  it('never promotes a literal to a formula when copying down', () => {
    const v = view(),
      e = createEditor(v);
    e.paste('=A2', 2, 1);
    e.fill(false, { firstRow: 2, firstColumn: 1, lastRow: 4, lastColumn: 1 });
    expect(v.cell(4, 1)).toMatchObject({ formula: null, raw: '=A2', kind: 'text' });
  });
  it('requires an extra confirmation for replacement and keeps changes when the grant is denied', async () => {
    controlDraftClock();
    call.mockReset();
    const v = view();
    const w = mount(WorkbookScreen, { props: { view: v }, attachTo: document.body });
    try {
      const click = async (label: string) => {
        await w
          .findAll('button')
          .find((b) => b.text().trim() === label || b.attributes('aria-label') === label)!
          .trigger('click');
        await flushPromises();
      };
      const grid = w.get('[role=grid]');
      await grid.trigger('keydown', { key: 'ArrowDown' });
      await grid.trigger('keydown', { key: '5' });
      await w.get('textarea[aria-label="Value or formula"]').trigger('keydown', { key: 'Enter' });
      await flushPromises();
      call.mockClear();
      await click('File');
      await click('Replace this file…');
      expect(w.get('[role=dialog]').text()).toContain('backup');
      expect(call).not.toHaveBeenCalled();
      await click('Cancel');
      expect(call).not.toHaveBeenCalled();
      await click('File');
      await click('Replace this file…');
      call.mockResolvedValueOnce({ grant: 'source' }).mockRejectedValueOnce(new Error('Choose the original file.'));
      await click('Replace this file');
      expect(call).toHaveBeenLastCalledWith(
        'runTool',
        expect.objectContaining({ kind: 'sheet.edit', saveGrant: 'source', params: expect.objectContaining({ replace: true }) }),
      );
      expect(unsaved.get(v.id)?.()).toBe(true);
      expect(v.text(2, 1)).toBe('5');
      expect(w.text()).toContain('Choose the original file.');
      await vi.advanceTimersByTimeAsync(1000);
      expect(call).toHaveBeenLastCalledWith('runTool', {
        kind: 'sheet.draft',
        handles: ['file'],
        params: { act: 'save', sheet: 'Orders', edits: [{ row: 2, column: 1, kind: 'number', value: '5' }] },
      });
    } finally {
      w.unmount();
    }
  });
});
describe('Workbook recovery and saved formulas', () => {
  it('offers the local draft only for this sheet and restores it after confirmation', async () => {
    call.mockReset().mockResolvedValueOnce({ edits: [{ row: 2, column: 1, kind: 'text', value: '000118' }] });
    const v = view();
    const w = mount(WorkbookScreen, { props: { view: v }, attachTo: document.body });
    try {
      await flushPromises();
      expect(v.text(2, 1)).toBe('');
      expect(call).toHaveBeenCalledWith('runTool', {
        kind: 'sheet.draft',
        handles: ['file'],
        params: { sheet: 'Orders', act: 'read' },
      });
      call.mockResolvedValueOnce({ results: [] });
      await w
        .findAll('button')
        .find((b) => b.text().trim() === 'Restore edits')!
        .trigger('click');
      await flushPromises();
      expect(v.text(2, 1)).toBe('000118');
      expect(unsaved.get(v.id)?.()).toBe(true);
    } finally {
      w.unmount();
    }
  });
  it('updates verified imported formula results without making them user edits', async () => {
    const v = sheetView('test-sheet', file, book, book.sheets[0]!, {
      ...sheet,
      rows: sheet.rows.map((r) => ({
        ...r,
        cells: r.cells.map((c) => (c.formula ? { ...c, raw: '2', text: '2', doubtful: false } : c)),
      })),
    });
    const e = createEditor(v);
    call.mockReset().mockResolvedValueOnce({ results: [], updated: [{ row: 4, column: 2, value: 6 }] });
    await e.set(2, 1, '4');
    expect(v.text(4, 2)).toBe('6');
    expect(e.changes().length).toBe(1);
    e.undo();
    expect(v.text(4, 2)).toBe('2');
  });
});

describe('One-time appearance changes', () => {
  function sample() {
    const v = view(),
      e = createEditor(v);
    v.extend(7, 3);
    v.selection = { firstRow: 2, lastRow: 7, firstColumn: 1, lastColumn: 1 };
    e.paste('2\n10\n00012\n-6\n10\n ', 2, 1);
    return { e, v };
  }
  it.each([
    ['greater', '3', [3, 6]],
    ['less', '0', [5]],
    ['highest', '', [3, 6]],
    ['lowest', '', [5]],
    ['duplicate', '', [3, 6]],
    ['contains', '001', [4]],
  ] as const)('colours %s matches as one undoable step and keeps codes as text', (kind, value, rows) => {
    const { e, v } = sample();
    e.highlight({ kind, value, fill: '#ffeebb' });
    expect(
      e
        .changes()
        .filter((x) => x.style?.fill)
        .map((x) => x.row),
    ).toEqual(rows);
    e.undo();
    expect(e.changes().some((x) => x.style)).toBe(false);
    e.redo();
    expect(v.text(4, 1)).toBe('00012');
    e.set(2, 1, '98');
    expect(e.lookup(2, 1)?.style).toBeUndefined();
  });
  it('scales only visible numbers, keeps ties together and gives constant values one colour', () => {
    const { e, v } = sample();
    v.order = [1, 3, 4, 5, 6];
    v.selection = { firstRow: 2, lastRow: 5, firstColumn: 1, lastColumn: 1 };
    e.highlight({ kind: 'scale', fill: '#009966', value: '' });
    expect(e.lookup(2, 1)?.style).toBeUndefined();
    expect(e.lookup(4, 1)?.style).toBeUndefined();
    expect(e.lookup(3, 1)?.style?.fill).toBe('#009966');
    expect(e.lookup(3, 1)?.style).toEqual(e.lookup(6, 1)?.style);
    expect(e.lookup(5, 1)?.style?.fill).not.toBe('#009966');
    v.order = [1, 3, 6];
    v.selection = { ...v.selection, lastRow: 3 };
    e.highlight({ kind: 'scale', fill: '#005599', value: '' });
    expect(e.lookup(3, 1)?.style?.fill).toBe('#005599');
    expect(e.lookup(6, 1)?.style?.fill).toBe('#005599');
  });
  it('rejects invalid numbers and excessive ranges without adding a partial undo entry', () => {
    const { e, v } = sample();
    expect(() => e.highlight({ kind: 'greater', value: '', fill: '#885522' })).toThrow(/number/i);
    v.selection = { firstRow: 1, lastRow: 10001, firstColumn: 1, lastColumn: 1 };
    expect(() => e.highlight({ kind: 'duplicate', value: '', fill: '#885522' })).toThrow(/10,000/);
    e.undo();
    expect(e.changes()).toEqual([]);
  });
  it('copies a snapshot of supported appearance without the original contents', () => {
    const { e, v } = sample();
    e.style({ bold: true, align: 'right', format: 'number', fill: '#ffeebb' }, { ...v.selection, lastRow: 2 });
    const look = e.appearance();
    e.style({ bold: false }, { ...v.selection, lastRow: 2 });
    e.style(look, { ...v.selection, firstRow: 4, lastRow: 4 });
    expect(e.lookup(4, 1)).toMatchObject({
      kind: 'text',
      value: '00012',
      style: { bold: true, align: 'right', format: 'number', fill: '#ffeebb' },
    });
    expect(v.text(4, 1)).toBe('00012');
  });
});

describe('Live workbook layout changes and undo/redo', () => {
  afterEach(() => {
    call.mockReset();
  });

  it('inserts a row above a SUM formula immediately, shifts formula and value, undoes, redoes, and saves steps', async () => {
    const sumSheet = {
      ...sheet,
      merged: [] as [number, number, number, number][],
      rows: [
        {
          row: 1,
          cells: [{ column: 1, look: 0, kind: 'number' as const, formula: null, raw: '10', text: '10', doubtful: false }],
        },
        {
          row: 2,
          cells: [{ column: 1, look: 0, kind: 'number' as const, formula: null, raw: '20', text: '20', doubtful: false }],
        },
        {
          row: 3,
          cells: [{ column: 1, look: 0, kind: 'number' as const, formula: null, raw: '30', text: '30', doubtful: false }],
        },
        {
          row: 4,
          cells: [{ column: 1, look: 0, kind: 'number' as const, formula: 'SUM(A1:A3)', raw: '60', text: '60', doubtful: false }],
        },
      ],
    };
    const v = sheetView('layout-sum', file, book, book.sheets[0]!, sumSheet);
    const w = mount(WorkbookScreen, { props: { view: v }, attachTo: document.body });
    try {
      expect(v.rows).toHaveLength(4);
      expect(v.cell(4, 1)?.formula).toBe('SUM(A1:A3)');
      expect(v.text(4, 1)).toBe('60');

      const click = async (label: string) => {
        await w
          .findAll('button')
          .find((b) => b.text().trim() === label || b.attributes('aria-label') === label)!
          .trigger('click');
        await flushPromises();
      };

      await click('Insert');
      await click('Insert row above');
      expect(v.rows).toHaveLength(5);
      expect(v.text(1, 1)).toBe('');
      expect(v.text(2, 1)).toBe('10');
      expect(v.cell(5, 1)?.formula).toBe('SUM(A2:A4)');
      expect(v.text(5, 1)).toBe('60');
      expect(unsaved.get(v.id)?.()).toBe(true);

      await click('Undo');
      expect(v.rows).toHaveLength(4);
      expect(v.text(1, 1)).toBe('10');
      expect(v.cell(4, 1)?.formula).toBe('SUM(A1:A3)');

      await click('Redo');
      expect(v.rows).toHaveLength(5);
      expect(v.cell(5, 1)?.formula).toBe('SUM(A2:A4)');

      call.mockResolvedValueOnce({ grant: 'chosen' }).mockResolvedValueOnce({ bytes: 96 });
      await click('Save a copy');
      expect(call).toHaveBeenLastCalledWith(
        'runTool',
        expect.objectContaining({
          kind: 'sheet.edit',
          handles: ['file'],
          saveGrant: 'chosen',
          params: expect.objectContaining({
            sheet: 'Orders',
            edits: [],
            steps: [{ op: 'insertRow', at: 1 }],
          }),
        }),
      );
    } finally {
      w.unmount();
    }
  });

  it('applies delete, hide/unhide, merge/unmerge, freeze/unfreeze, rules, dropdowns, and sheet changes with undo/redo', () => {
    const plainSheet = {
      ...sheet,
      merged: [] as [number, number, number, number][],
      rows: [
        {
          row: 1,
          cells: [{ column: 1, look: 0, kind: 'text' as const, formula: null, raw: 'Item', text: 'Item', doubtful: false }],
        },
        {
          row: 2,
          cells: [{ column: 1, look: 0, kind: 'number' as const, formula: null, raw: '10', text: '10', doubtful: false }],
        },
        {
          row: 3,
          cells: [{ column: 1, look: 0, kind: 'number' as const, formula: null, raw: '20', text: '20', doubtful: false }],
        },
        {
          row: 4,
          cells: [{ column: 1, look: 0, kind: 'number' as const, formula: 'SUM(A2:A3)', raw: '30', text: '30', doubtful: false }],
        },
      ],
    };
    const v = sheetView('layout-all', file, book, book.sheets[0]!, plainSheet);
    const e = createEditor(v);

    e.layout({ op: 'deleteRow', at: 2 });
    expect(v.rows).toHaveLength(3);
    expect(v.cell(3, 1)?.formula).toBe('SUM(A2:A2)');
    e.undo();
    expect(v.rows).toHaveLength(4);
    expect(v.cell(4, 1)?.formula).toBe('SUM(A2:A3)');

    e.layout({ op: 'hideRow', at: 2 });
    expect(v.sheet.hiddenRows).toContain(2);
    e.layout({ op: 'unhideRow' });
    expect(v.sheet.hiddenRows).toEqual([]);

    e.layout({ op: 'merge', firstRow: 1, lastRow: 1, firstColumn: 1, lastColumn: 2 });
    expect(v.sheet.merged).toEqual([[1, 1, 1, 2]]);
    e.layout({ op: 'unmerge', firstRow: 1, lastRow: 1, firstColumn: 1, lastColumn: 2 });
    expect(v.sheet.merged).toEqual([]);

    e.layout({ op: 'freeze', rows: 1, columns: 1 });
    expect([v.sheet.frozenRows, v.sheet.frozenColumns]).toEqual([1, 1]);
    e.layout({ op: 'unfreeze' });
    expect([v.sheet.frozenRows, v.sheet.frozenColumns]).toEqual([0, 0]);

    e.layout({
      op: 'colourRule',
      firstRow: 2,
      lastRow: 3,
      firstColumn: 1,
      lastColumn: 1,
      kind: 'greater',
      value: '15',
      fill: '#ffeebb',
    });
    expect(e.colourStyle(3, 1)?.fill).toBe('#ffeebb');
    expect(e.colourStyle(2, 1)).toBeUndefined();

    e.layout({ op: 'choiceList', firstRow: 1, lastRow: 1, firstColumn: 2, lastColumn: 2, values: ['Open', 'Closed'] });
    expect(e.dropdownAt(1, 2)).toEqual(['Open', 'Closed']);
    expect(() => e.set(1, 2, 'Invalid', false)).toThrow(/list/i);

    e.layout({ op: 'addSheet', name: 'Summary' });
    expect(v.book.sheets.some((s) => s.name === 'Summary')).toBe(true);
    e.layout({ op: 'renameSheet', name: 'Sales' });
    expect(v.sheet.name).toBe('Sales');
    e.layout({ op: 'moveSheet', at: 1 });
    expect(v.book.sheets[0]?.name).toBe('Sales');
    e.layout({ op: 'hideSheet', name: 'Summary' });
    expect(v.book.sheets.find((s) => s.name === 'Summary')?.hidden).toBe(true);
    e.layout({ op: 'showSheet', name: 'Summary' });
    expect(v.book.sheets.find((s) => s.name === 'Summary')?.hidden).toBe(false);
    e.layout({ op: 'deleteSheet' });
    expect(v.book.sheets.some((s) => s.name === 'Sales')).toBe(false);
  });

  it('turns bold and underline on and off from the keyboard', async () => {
    const w = mount(WorkbookScreen, { props: { view: view() }, attachTo: document.body });
    try {
      const edit = w.findAll('button').find((b) => b.text() === 'Edit cells');
      await edit?.trigger('click');
      const pressed = (name: string) => w.get(`.commands button[aria-label^="${name}"]`).attributes('aria-pressed') === 'true';
      const press = async (keys: object) => {
        await w.get('[role=grid]').trigger('keydown', keys);
        await flushPromises();
      };
      await press({ key: 'ArrowDown' });
      const before = pressed('Bold');
      await press({ key: 'b', ctrlKey: true });
      await press({ key: 'u', metaKey: true });
      expect([pressed('Bold'), pressed('Underline')]).toEqual([!before, true]);
      await press({ key: 'b', ctrlKey: true });
      expect([pressed('Bold'), pressed('Underline')]).toEqual([before, true]);
    } finally {
      w.unmount();
    }
  });
  it('exposes layout actions in the grid right-click menu', async () => {
    const v = view();
    const w = mount(WorkbookScreen, { props: { view: v }, attachTo: document.body });
    try {
      await w.get('[role=gridcell]').trigger('contextmenu', { clientX: 20, clientY: 20 });
      await flushPromises();
      const labels = w.findAll('[role=menuitem]').map((el) => el.text().trim());
      expect(labels).toContain('Insert row above');
      expect(labels).toContain('Delete row');
      expect(labels).toContain('Hide row');
      expect(labels).toContain('Freeze panes here');
    } finally {
      w.unmount();
    }
  });
});
