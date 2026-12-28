import { flushPromises, mount } from '@vue/test-utils';
import { nextTick } from 'vue';
import { afterEach, describe, expect, it, vi } from 'vitest';
import WorkGrid from '@/components/grid/WorkGrid.vue';
import {
  AUTO_FIT_ROWS,
  MAX_AUTO_COLUMN_WIDTH,
  MIN_AUTO_COLUMN_WIDTH,
  autoFitColumn,
  columnName,
  formatCellOverflow,
  gridText,
  isNumberOrDate,
  overflowHashes,
  type GridRange,
} from '@/components/grid/grid';

const write = vi.hoisted(() => vi.fn(async (_text: string) => true));
vi.mock('@/lib/clipboard', () => ({ copyText: write }));
const cells = [
  ['Order', 'Campus', 'Details', 'Cost'],
  ['000127', 'Cork', 'a "quote"', ''],
  ['000128', '', 'line\nbreak', ''],
  ['000129', '', 'tab\tstop', ''],
  ['000130', 'Dublin', '', '45'],
];
const cell = (r: number, c: number) => cells[r - 1]?.[c - 1] ?? '';
const range = (firstRow: number, firstColumn: number, lastRow = firstRow, lastColumn = firstColumn): GridRange => ({
  firstRow,
  firstColumn,
  lastRow,
  lastColumn,
});
const clean: (() => void)[] = [];
function setup(extra: Partial<InstanceType<typeof WorkGrid>['$props']> = {}) {
  const w = mount(WorkGrid, { attachTo: document.body, props: { rows: 5, columns: 4, cell, ...extra } });
  clean.push(() => w.unmount());
  const grid = w.get('[role=grid]');
  const key = (key: string, opts: KeyboardEventInit = {}) => grid.trigger('keydown', { key, ...opts });
  const selected = () => w.emitted('update:selection')?.at(-1)?.[0];
  return { w, grid, key, selected };
}
afterEach(() => {
  clean.splice(0).forEach((stop) => stop());
  vi.clearAllMocks();
});

describe('reading a grid', () => {
  it('gives each column a letter and copies text without dropping zeros or field boundaries', () => {
    expect([1, 26, 27, 703, 16384].map(columnName)).toEqual(['A', 'Z', 'AA', 'AAA', 'XFD']);
    expect(gridText(range(2, 1, 4, 3), cell)).toBe(
      '000127\tCork\t"a ""quote"""\r\n000128\t\t"line\nbreak"\r\n000129\t\t"tab\tstop"',
    );
  });
  it('selects a tapped cell and leaves the selection while a finger scrolls', async () => {
    const { w, selected } = setup();
    const target = w.get('[role=row][aria-rowindex="4"] [aria-colindex="3"]');
    const press = (pointerType: string) => {
      const e = new MouseEvent('pointerdown', { bubbles: true, button: 0 });
      return target.element.dispatchEvent(Object.assign(e, { pointerType, pointerId: 1 }));
    };
    press('touch');
    await nextTick();
    expect(selected()).toBeUndefined();
    await target.trigger('click');
    expect(selected()).toMatchObject({ firstRow: 3, firstColumn: 2, lastRow: 3, lastColumn: 2 });
  });
  it('announces source labels, coordinates, read only status and a changing range', async () => {
    const { w, grid, key } = setup({ label: 'Orders', rowLabel: (r) => String(r * 2), columnLabel: (c) => 'Field ' + c });
    expect(grid.attributes()).toMatchObject({
      'aria-readonly': 'true',
      'aria-label': 'Orders',
      'aria-rowcount': '6',
      'aria-colcount': '5',
      tabindex: '0',
    });
    expect(w.get('[role=columnheader][aria-colindex="2"]').text()).toBe('Field 1');
    expect(w.get('[role=row][aria-rowindex="3"] [role=rowheader]').text()).toBe('4');
    await key('ArrowDown', { shiftKey: true });
    const id = grid.attributes('aria-activedescendant');
    expect(w.get('#' + id).text()).toBe('000127');
    expect(w.findAll('[role=gridcell][aria-selected=true]')).toHaveLength(2);
    expect(w.get('[role=status]').text()).toContain('2 cells');
    expect(grid.findAll('[tabindex="0"]')).toHaveLength(0);
    expect(grid.element.dispatchEvent(new KeyboardEvent('keydown', { key: 'Tab', cancelable: true }))).toBe(true);
  });
  it('uses the moving end of a selection and keeps its anchor when reversing direction', async () => {
    const { key, selected } = setup();
    await key('ArrowDown');
    await key('ArrowRight');
    await key('ArrowLeft', { shiftKey: true });
    expect(selected()).toEqual(range(2, 1, 2, 2));
    await key('ArrowRight', { shiftKey: true });
    await key('ArrowRight', { shiftKey: true });
    expect(selected()).toEqual(range(2, 2, 2, 3));
    await key('End');
    expect(selected()).toEqual(range(2, 4));
    await key('Home');
    expect(selected()).toEqual(range(2, 1));
    await key('End', { ctrlKey: true });
    expect(selected()).toEqual(range(5, 4));
    await key('Home', { metaKey: true });
    expect(selected()).toEqual(range(1, 1));
  });
  it('jumps to the next nonempty cell and selects whole rows, columns and all by keyboard', async () => {
    const { key, selected } = setup();
    await key('ArrowRight');
    await key('ArrowDown');
    await key('ArrowDown', { ctrlKey: true });
    expect(selected()).toEqual(range(5, 2));
    await key('ArrowUp', { metaKey: true });
    expect(selected()).toEqual(range(2, 2));
    await key(' ', { shiftKey: true });
    expect(selected()).toEqual(range(2, 1, 2, 4));
    await key(' ', { ctrlKey: true });
    expect(selected()).toEqual(range(1, 2, 5, 2));
    await key('a', { metaKey: true });
    expect(selected()).toEqual(range(1, 1, 5, 4));
  });
  it('jumps to the end of a filled block, then to the next one', async () => {
    const { key, selected } = setup({ rows: 9, columns: 1, cell: (r: number) => ([1, 2, 3, 6, 7].includes(r) ? 'x' : '') });
    for (const row of [3, 6, 7, 9]) {
      await key('ArrowDown', { ctrlKey: true });
      expect(selected()).toEqual(range(row, 1));
    }
    for (const row of [7, 6, 3, 1]) {
      await key('ArrowUp', { ctrlKey: true });
      expect(selected()).toEqual(range(row, 1));
    }
  });
  it('fits a windowed column using only the loaded rows, even at the bottom of a large sheet', async () => {
    let reads = 0;
    const { w, key } = setup({
      rows: 5000000,
      cell: (r) => {
        ++reads;
        return String(r);
      },
      nextFilled: async () => undefined,
    });
    await key('End', { ctrlKey: true });
    await key('ContextMenu');
    const fit = w.findAll('[role=menuitem]').find((el) => el.text() === 'Fit column to loaded rows');
    expect(fit).toBeDefined();
    reads = 0;
    await fit!.trigger('click');
    expect(reads).toBeLessThan(400);
  });
  it('uses the worker to jump across unloaded cells and keeps the initial selection anchor', async () => {
    const nextFilled = vi.fn(async () => ({ row: 700, column: 1 }));
    const { key, selected } = setup({ rows: 1000, cell: () => '', nextFilled });
    await key('ArrowDown', { ctrlKey: true, shiftKey: true });
    await flushPromises();
    expect(nextFilled).toHaveBeenCalledWith(1, 1, 'down');
    expect(selected()).toEqual(range(1, 1, 700, 1));
  });
  it('ignores a delayed jump after the user makes another selection', async () => {
    let done!: (where: { row: number; column: number }) => void;
    const nextFilled = vi.fn(
      () =>
        new Promise<{ row: number; column: number }>((resolve) => {
          done = resolve;
        }),
    );
    const { key, selected } = setup({ rows: 1000, cell: () => '', nextFilled });
    await key('ArrowDown', { metaKey: true });
    expect(nextFilled).toHaveBeenCalledOnce();
    await key('ArrowRight');
    done({ row: 900, column: 1 });
    await flushPromises();
    expect(selected()).toEqual(range(1, 2));
  });
  it('selects by heading, cell and Shift click and preserves a range on right-click', async () => {
    const { w, selected } = setup();
    const at = (r: number, c: number) => w.get('[role=row][aria-rowindex="' + (r + 1) + '"] [aria-colindex="' + (c + 1) + '"]');
    await at(0, 2).trigger('pointerdown', { button: 0 });
    expect(selected()).toEqual(range(1, 2, 5, 2));
    await at(3, 0).trigger('pointerdown', { button: 0 });
    expect(selected()).toEqual(range(3, 1, 3, 4));
    await at(0, 0).trigger('pointerdown', { button: 0 });
    expect(selected()).toEqual(range(1, 1, 5, 4));
    await at(2, 2).trigger('pointerdown', { button: 0 });
    await at(4, 3).trigger('pointerdown', { button: 0, shiftKey: true });
    await at(3, 2).trigger('contextmenu');
    expect(selected()).toEqual(range(2, 2, 4, 3));
  });
  it('allows the workspace to review the scope before copying and preserves the exact selected text', async () => {
    const { w, key } = setup({ onCopy: (event: Event) => event.preventDefault() });
    await key('ArrowDown');
    await key('c', { ctrlKey: true });
    expect(write).not.toHaveBeenCalled();
    await w.vm.copy();
    expect(write).toHaveBeenCalledWith('000127');
  });
  it('opens the supplied menu at the keyboard, changes column sizes and returns focus', async () => {
    const run = vi.fn();
    const { w, grid, key } = setup({ menu: [{ label: 'Filter orders', run }], widths: [320] });
    await key('F10', { shiftKey: true });
    await nextTick();
    expect(document.activeElement?.textContent).toBe('Filter orders');
    await w.get('[role=menuitem]').trigger('click');
    expect(run).toHaveBeenCalledOnce();
    expect(document.activeElement).toBe(grid.element);
    await key('ContextMenu');
    const fit = w.findAll('[role=menuitem]').find((el) => el.text() === 'Fit column to content');
    await fit!.trigger('click');
    const heading = w.get('[role=columnheader][aria-colindex="2"]').element as HTMLElement;
    expect(parseFloat(heading.style.width)).toBeLessThan(320);
    const width = parseFloat(heading.style.width);
    await key('ArrowRight', { altKey: true });
    expect(parseFloat(heading.style.width)).toBeGreaterThan(width);
    await key('ContextMenu');
    await w.get('[role=menu]').trigger('keydown', { key: 'Escape' });
    expect(w.find('[role=menu]').exists()).toBe(false);
    expect(document.activeElement).toBe(grid.element);
  });
  it('draws a bounded window, including pinned headings, through all 300,000 rows and across a wide grid', async () => {
    const { w, grid, key, selected } = setup({
      rows: 300000,
      columns: 2000,
      frozenRows: 1,
      frozenColumns: 1,
      cell: (r, c) => r + ',' + c,
    });
    await key('PageDown');
    const end = selected() as GridRange;
    expect(end.firstRow).toBeGreaterThan(1);
    await key('PageUp');
    expect(selected()).toEqual(range(1, 1));
    for (const fraction of [0, 0.001, 0.01234, 0.5, 0.75, 0.99999, 1]) {
      const area = grid.element as HTMLElement;
      area.scrollTop = Number.parseFloat((area.firstElementChild as HTMLElement).style.height) * fraction;
      area.scrollLeft = Number.parseFloat((area.firstElementChild as HTMLElement).style.width) * fraction;
      await grid.trigger('scroll');
      const rows = w.findAll('[role=row]').map((row) => Number(row.attributes('aria-rowindex')) - 1);
      expect(rows.slice(0, 2)).toEqual([0, 1]);
      expect(rows.length).toBeLessThan(60);
      expect(rows.slice(3).every((n, i) => n === rows[i + 2]! + 1)).toBe(true);
      expect(w.findAll('[role=gridcell]').length).toBeLessThan(1500);
      if (fraction === 1) expect(w.text()).toContain('300000,2000');
    }
    await key('Home', { ctrlKey: true });
    await key('End', { ctrlKey: true });
    expect(selected()).toEqual(range(300000, 2000));
    expect(w.get('#' + grid.attributes('aria-activedescendant')).text()).toBe('300000,2000');
  });
  it('returns to the start from the last cell even with frozen headings', async () => {
    const { grid, key } = setup({ rows: 300000, columns: 800, frozenRows: 1, frozenColumns: 1 });
    await key('End', { ctrlKey: true });
    const area = grid.element as HTMLElement;
    expect(area.scrollTop).toBeGreaterThan(0);
    expect(area.scrollLeft).toBeGreaterThan(0);
    await key('Home', { ctrlKey: true });
    expect([area.scrollTop, area.scrollLeft]).toEqual([0, 0]);
  });
  it('does not read a sparse selection larger than the cell limit', () => {
    const read = vi.fn(() => '');
    expect(gridText(range(1, 1, 300000, 200), read)).toBeNull();
    expect(read).not.toHaveBeenCalled();
  });
  it('keeps focus and selection in bounds after filtering or removing all rows', async () => {
    const { w, grid, key } = setup();
    await key('End', { ctrlKey: true });
    await w.setProps({ rows: 2, columns: 2 });
    expect(w.get('#' + grid.attributes('aria-activedescendant')).text()).toBe('Cork');
    await w.setProps({ rows: 0 });
    expect(w.find('[role=gridcell]').exists()).toBe(false);
    expect(grid.attributes('aria-activedescendant')).toBeUndefined();
    await key('c', { ctrlKey: true });
    expect(write).not.toHaveBeenCalled();
  });

  it('uses file column widths when present and auto-fits missing widths from the first 200 rows with min/max clamps', () => {
    let maxRowRead = 0;
    const data = (r: number, c: number) => {
      maxRowRead = Math.max(maxRowRead, r);
      if (c === 1) return 'a';
      if (c === 2) return r === 250 ? 'x'.repeat(200) : 'short';
      if (c === 3) return 'x'.repeat(500);
      return 'Order ' + r;
    };
    const { w } = setup({
      rows: 300,
      columns: 4,
      widths: [0, 0, 0, 175],
      cell: data,
    });
    expect(maxRowRead).toBe(AUTO_FIT_ROWS);
    const widthOf = (colIndex: number) =>
      parseFloat((w.get(`[role=columnheader][aria-colindex="${colIndex + 1}"]`).element as HTMLElement).style.width);
    expect(widthOf(1)).toBeGreaterThanOrEqual(MIN_AUTO_COLUMN_WIDTH);
    expect(widthOf(2)).toBeLessThan(MAX_AUTO_COLUMN_WIDTH);
    expect(widthOf(3)).toBe(MAX_AUTO_COLUMN_WIDTH);
    expect(widthOf(4)).toBe(175);
    expect(autoFitColumn((r) => (r === 201 ? 'x'.repeat(300) : 'ok'), 300, 1, 'A')).toBe(MIN_AUTO_COLUMN_WIDTH);
  });

  it('shows hashes instead of partial digits when dates or numbers overflow and preserves full values on hover and copy', async () => {
    expect(isNumberOrDate('1,234,567.89')).toBe(true);
    expect(isNumberOrDate('$1,234.50')).toBe(true);
    expect(isNumberOrDate('2026-03-01')).toBe(true);
    expect(isNumberOrDate('12 Jan 2027')).toBe(true);
    expect(isNumberOrDate('01/03/2026')).toBe(true);
    expect(isNumberOrDate('000127')).toBe(false);
    expect(isNumberOrDate('Cork')).toBe(false);
    expect(overflowHashes(60, 13)).toMatch(/^#{4,}$/);
    expect(formatCellOverflow('1234567890', 50, 13)).toMatchObject({ overflowed: true });
    expect(formatCellOverflow('1234567890', 180, 13)).toEqual({ text: '1234567890', overflowed: false });

    const values = [
      ['Date', 'Amount', 'Code', 'Note'],
      ['2026-03-01', '$1,234,567.89', '000127', 'Long plain text note here'],
    ];
    const { w, key } = setup({
      rows: 2,
      columns: 4,
      widths: [56, 60, 52, 60],
      cell: (r, c) => values[r - 1]?.[c - 1] ?? '',
    });
    const cellAt = (r: number, c: number) => w.get(`[role=row][aria-rowindex="${r + 1}"] [aria-colindex="${c + 1}"]`);

    const dateCell = cellAt(2, 1);
    expect(dateCell.text()).toMatch(/^#+$/);
    expect(dateCell.attributes('title')).toBe('2026-03-01');
    expect(dateCell.attributes('aria-label')).toBe('2026-03-01');
    expect(dateCell.classes()).toContain('overflow');

    const amountCell = cellAt(2, 2);
    expect(amountCell.text()).toMatch(/^#+$/);
    expect(amountCell.attributes('title')).toBe('$1,234,567.89');
    expect(amountCell.attributes('aria-label')).toBe('$1,234,567.89');

    // Leading-zero text identifiers and plain text keep their text clipping behavior.
    expect(cellAt(2, 3).text()).toBe('000127');
    expect(cellAt(2, 3).classes()).not.toContain('overflow');
    expect(cellAt(2, 4).text()).toBe('Long plain text note here');
    expect(cellAt(2, 4).classes()).not.toContain('overflow');

    // Copying still copies the full underlying value, never hashes.
    await key('ArrowDown');
    await w.vm.copy();
    expect(write).toHaveBeenCalledWith('2026-03-01');

    // Widening the date column restores the full date.
    for (let i = 0; i < 6; i++) await key('ArrowRight', { altKey: true });
    expect(cellAt(2, 1).text()).toBe('2026-03-01');
    expect(cellAt(2, 1).attributes('title')).toBeUndefined();
  });

  it('keeps column and row heading labels wrapped with centered alignment classes', () => {
    const { w } = setup();
    const colHeader = w.get('[role=columnheader][aria-colindex="2"]');
    const rowHeader = w.get('[role=row][aria-rowindex="2"] [role=rowheader]');
    expect(colHeader.classes()).toContain('heading');
    expect(colHeader.find('.heading-text').text()).toBe('A');
    expect(rowHeader.classes()).toContain('row-heading');
    expect(rowHeader.find('.heading-text').text()).toBe('1');
  });
});
