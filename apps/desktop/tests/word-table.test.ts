import { flushPromises, mount } from '@vue/test-utils';
import { expect, it, vi } from 'vitest';
import WordReview from '@/words/WordReview.vue';
import WordTable from '@/words/WordTable.vue';
import { linkOf, spreadsheetCopy, tableBlock, type Grid } from '@/words/layout';
import { savers } from '@/lib/store';

const call = vi.hoisted(() => vi.fn());
vi.mock('@/lib/bridge', async (real) => ({ ...(await real<typeof import('@/lib/bridge')>()), call }));
const rows = [
  ['Item', 'Code'],
  ['A', '0004'],
  ['B', '=1'],
];

it('uses the current table design for editing, undo, PDF preview and a Word copy', async () => {
  const block = { ...tableBlock({ rows, header: true }), source: 1 };
  call.mockReset().mockImplementation(async (op, args) => {
    if (op === 'pickSave') return { grant: 'copy' };
    if (args?.kind === 'words.read')
      return {
        revision: '1',
        comments: true,
        blocks: [{ source: 0, text: 'Items', locked: false }, block],
        styles: { blocks: [null, { table: { cells: [[{ shading: 'E8EFFF' }]] } }] },
      };
    if (args?.kind === 'words.pages') return { page: 1, count: 1, image: 'AA==', warnings: [] };
    if (args?.kind === 'words.draft') return null;
    return { warnings: [] };
  });
  const ui = mount(WordReview, { props: { id: 'design' } });
  await flushPromises();
  const control = (name: string) => ui.get(`[aria-label="${name}"]`);
  await control('Row 2, column 2').trigger('focus');
  await control('Table width (%)').setValue('75');
  await control('Table position').setValue('center');
  await control('Table borders').setValue('rows');
  await control('Heading colour').setValue('115E59');
  await control('Shade alternate rows').setValue(true);
  await control('Cell padding (pt)').setValue('6');
  await control('Column alignment').setValue('right');
  await control('Vertical alignment').setValue('center');
  await control('Keep each row together').setValue(true);
  const table = ui.get('table').element as HTMLTableElement;
  expect(table.style.width).toBe('75%');
  expect(table.style.marginLeft).toBe('auto');
  expect(table.rows[0]!.cells[0]!.style.backgroundColor).toBe('#115E59');
  expect(table.rows[1]!.cells[0]!.style.backgroundColor).toBe('#f1f5f9');
  expect(table.rows[2]!.cells[0]!.style.backgroundColor).toBe('');
  expect(table.rows[1]!.cells[1]!.style.textAlign).toBe('right');
  expect(table.rows[1]!.cells[1]!.style.verticalAlign).toBe('middle');
  expect(table.rows[1]!.cells[1]!.style.padding).toBe('6pt');
  await control('Undo').trigger('click');
  expect((control('Keep each row together').element as HTMLInputElement).checked).toBe(false);
  await control('Redo').trigger('click');
  await control('PDF preview').trigger('click');
  await flushPromises();
  expect(await savers.get('design')?.()).toBe(true);
  for (const kind of ['words.pages', 'words.save']) {
    const saved = call.mock.calls.filter(([, q]) => q?.kind === kind).at(-1)?.[1].params.blocks[1];
    expect(saved).toMatchObject({
      ...block,
      table: {
        header: true,
        rows,
        design: {
          width: 75,
          position: 'center',
          borders: 'rows',
          heading: '115E59',
          striped: true,
          padding: 6,
          columns: ['', 'right'],
          vertical: 'center',
          keepRows: true,
        },
      },
    });
  }
  ui.unmount();
});

it('leaves imports alone and requires detaching a link before styling the copy', async () => {
  const grid: Grid = { rows, header: true };
  const linked = tableBlock(grid, { id: 'private', key: 'local', name: 'Source.xlsx', cells: 'A1:B3', table: rows }).table!;
  const ui = mount(WordTable, { props: { grid: linked, locked: false, disabled: false, active: true, name: 'Table' } });
  expect(ui.find('details').exists()).toBe(false);
  await ui
    .findAll('button')
    .find((b) => b.text() === 'Detach and edit')!
    .trigger('click');
  const changed = () => (ui.emitted('change')!.at(-1)![0] as { table: Grid }).table;
  await ui.setProps({ grid: changed() });
  await ui.get('[aria-label="Table borders"]').setValue('none');
  expect(linkOf(linked)?.id).toBe('private');
  expect(linkOf(changed())).toBeUndefined();
  expect(spreadsheetCopy(changed())).toBe(true);
  expect(JSON.stringify(changed())).not.toContain('private');
  expect(changed()).toMatchObject({ rows, design: { borders: 'none' } });
  await ui.setProps({ grid: { ...grid, original: true }, tableLook: { cells: [[{ shading: 'FEEDCC' }]] } });
  expect(ui.find('details').exists()).toBe(false);
  expect((ui.get('th').element as HTMLElement).style.backgroundColor).toBe('#FEEDCC');
  await ui.get('textarea').setValue('Product');
  expect(changed()).toEqual({ ...grid, original: true, rows: [['Product', 'Code'], ...rows.slice(1)] });
  await ui.setProps({ grid, locked: true });
  expect(ui.find('details,textarea').exists()).toBe(false);
  ui.unmount();
});

it('rejects invalid measurements and keeps column alignment with its values when the table grows', async () => {
  const grid: Grid = { rows, header: true, design: { columns: ['', 'right'], width: 80, padding: 0, heading: '63396B' } };
  const ui = mount(WordTable, { props: { grid, locked: false, disabled: false, active: true, name: 'Table' } });
  const width = ui.get('[aria-label="Table width (%)"]');
  await width.setValue('24');
  await ui.get('[aria-label="Cell padding (pt)"]').setValue('13');
  expect(ui.emitted('change')).toBeUndefined();
  expect((width.element as HTMLInputElement).value).toBe('80');
  await ui
    .findAll('button')
    .find((b) => b.text() === 'Add column')!
    .trigger('click');
  const changed = () => (ui.emitted('change')!.at(-1)![0] as { table: Grid }).table;
  expect(changed().design?.columns).toEqual(['', 'right', '']);
  expect(grid.design?.columns).toEqual(['', 'right']);
  await ui.setProps({ grid: changed() });
  await ui.get('fieldset input[type=checkbox]').setValue(false);
  expect(changed().design?.heading).toBeUndefined();
  expect(changed().rows[1]).toEqual(['A', '0004', '']);
  ui.unmount();
});
