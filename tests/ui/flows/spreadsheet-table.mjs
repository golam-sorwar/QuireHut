import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';

const python = (code, ...files) => execFileSync('python3', ['-I', '-c', code, ...files], { encoding: 'utf8' }).trim();

/** Cells become a table with a name and colours. It grows with a new column, and its headings stay true in the file. */
export default async function spreadsheetTable({ page, home, out, post, view, answer, shot }) {
  const source = join(home, 'Orders.xlsx'),
    dest = join(out, 'Orders table.xlsx');
  python(
    String.raw`
import sys,openpyxl
b=openpyxl.Workbook(); s=b.active; s.title='Orders'
s['A1']='Orders of this spring'
for r in [['Customer','Region',None,'Amount'],['Ann','North',1,10],['Ben','South',2,20],['Cara','North',3,30],['Dan','West',4,40]]: s.append(r)
s['A9']='A note under the table'
b.save(sys.argv[1])`,
    source,
  );
  const before = readFileSync(source);
  await page.setViewportSize({ width: 1440, height: 900 });
  await post('/open', [source]);
  const pane = view().getByRole('region', { name: 'Spreadsheet Studio' });
  const grid = pane.getByRole('grid');
  const side = pane.getByRole('complementary', { name: 'Table', exact: true });
  const cell = (name) => grid.getByRole('gridcell', { name, exact: true });
  // A heading can have the arrow of its filter beside the word.
  const head = (word) => grid.getByRole('gridcell').filter({ has: page.getByText(word, { exact: true }) });
  const calm = () => pane.locator('[role=grid]:not([inert])').waitFor();
  // The sheet is read again after a change of its layout. Its table is known for good once the rows have their numbers again.
  const known = async () => {
    await calm();
    await grid.getByRole('rowheader', { name: '2', exact: true }).waitFor();
  };
  const menu = async (name, item) => {
    await pane
      .getByRole('group', { name: /menus$/ })
      .getByRole('button', { name, exact: true })
      .click();
    await page.getByRole('button', { name: item, exact: true }).last().click();
  };
  const colour = (name) =>
    head(name)
      .locator('.entry')
      .evaluate((e) => getComputedStyle(e).backgroundColor);
  await cell('Orders of this spring').waitFor();
  await cell('Ben').click();
  await menu('Insert', 'Table…');
  await side.getByLabel('Name', { exact: true }).fill('Spring');
  await side.getByRole('button', { name: 'Make table' }).click();
  // The title above touches the cells, but it is no heading. The empty heading got a name.
  await side.getByRole('button', { name: 'Make ordinary cells' }).waitFor();
  await known();
  assert.equal(await side.locator('legend').innerText(), 'A2:D6');
  await calm();
  await grid.press('ControlOrMeta+z');
  await side.getByRole('button', { name: 'Make table' }).waitFor();
  // The right cells can be chosen by hand.
  await calm();
  await head('Customer').click();
  await cell('40').click({ modifiers: ['Shift'] });
  await side.getByLabel('Name', { exact: true }).fill('Spring');
  await side.getByRole('button', { name: 'Make table' }).click();
  await side.getByRole('button', { name: 'Make ordinary cells' }).waitFor();
  await known();
  assert.equal(await side.locator('legend').innerText(), 'A2:D6');
  await head('Column3').waitFor();
  assert.equal(await pane.getByText('looks like the heading').count(), 0);
  const old = await colour('Customer');
  assert.notEqual(old, await colour('A note under the table'));
  await side.getByRole('button', { name: 'Medium 4', exact: true }).click();
  await side.locator('[aria-pressed=true][aria-label="Medium 4"]').waitFor();
  await calm();
  assert.notEqual(await colour('Customer'), old);
  await shot('spreadsheet-table');
  // A whole column shows money.
  await side.getByRole('button', { name: 'What Amount holds' }).click();
  await page.getByRole('button', { name: /^Euro/ }).click();
  await cell('€20.00').waitFor();
  // A heading keeps to the rules of a table.
  await head('Region').click();
  await grid.press('Delete');
  await pane.getByText('Each column of a table needs a heading of its own').waitFor();
  await grid.press('F2');
  const line = pane.getByRole('textbox', { name: /Formula|value/i }).first();
  await line.fill('2026');
  await line.press('Enter');
  await head('2026').waitFor();
  // A new column has a heading at once.
  await head('Customer').click();
  await menu('Insert', 'Insert column right');
  await head('Column1').waitFor();
  await known();
  assert.equal(await side.locator('legend').innerText(), 'A2:E6');
  await answer(dest);
  await pane.getByRole('button', { name: 'Save a copy', exact: true }).click();
  await pane.getByText('Saved', { exact: true }).waitFor();
  const found = python(
    String.raw`
import sys,openpyxl
s=openpyxl.load_workbook(sys.argv[1]).active
for t in s.tables.values():
  print(t.displayName,t.ref,t.autoFilter.ref,t.tableStyleInfo.name,[c.name for c in t.tableColumns],[c.value for c in s[2]])
print(s['A1'].value,s['E4'].value,s['A9'].value)`,
    dest,
  );
  const names = "['Customer', 'Column1', '2026', 'Column3', 'Amount']";
  assert.equal(found, `Spring A2:E6 A2:E6 TableStyleMedium4 ${names} ${names}\nOrders of this spring 20 A note under the table`);
  assert.deepEqual(readFileSync(source), before);
  // The saved copy opens with its table, which can become ordinary cells again.
  await post('/open', [dest]);
  await pane.getByText('Orders table.xlsx', { exact: true }).waitFor();
  await cell('Ben').click();
  if (!(await side.isVisible())) await menu('Insert', 'Table…');
  await side.getByRole('button', { name: 'Make ordinary cells' }).click();
  await side.getByRole('button', { name: 'Make table' }).waitFor();
  await cell('Ben').waitFor();
}
