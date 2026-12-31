import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';

const python = (code, ...files) => execFileSync('python3', ['-I', '-c', code, ...files], { encoding: 'utf8' }).trim();

/** A budget from another program has its months in groups. They fold, get a new row and a group around them, and stay. */
export default async function spreadsheetGroups({ page, home, out, post, view, answer, shot }) {
  const source = join(home, 'Budget.xlsx'),
    dest = join(out, 'Budget folded.xlsx');
  python(
    String.raw`
import sys,openpyxl
b=openpyxl.Workbook(); s=b.active; s.title='Year'
s.append(['Month','Rent','Food','Total'])
for i in range(1,8): s.append(['Quarter' if i%4==0 else 'Month %d'%i,100+i,50+i,150+2*i])
s.append(['Year',1,2,3]); s.append(['End',1,2,3])
s.row_dimensions.group(2,4,outline_level=1); s.row_dimensions.group(6,8,outline_level=1,hidden=True)
s.column_dimensions.group('B','C',outline_level=1)
b.save(sys.argv[1])`,
    source,
  );
  const before = readFileSync(source);
  await page.setViewportSize({ width: 1120, height: 700 });
  await post('/open', [source]);
  const pane = view().getByRole('region', { name: 'Spreadsheet Studio' });
  const grid = pane.getByRole('grid');
  const press = async (...keys) => {
    for (const key of keys) await grid.press(key);
  };
  // A button works once the change is finished and its rows are read again. Until then keys find no group.
  const button = (name) => grid.getByRole('button', { name, exact: true, disabled: false });
  const shown = async (rows) => {
    const names = grid.getByRole('rowheader');
    // Empty rows follow the last row of the sheet.
    const last = Number(rows.split(' ').at(-1));
    const now = async () =>
      (await names.allInnerTexts())
        .map((t) => t.trim())
        .filter((t) => !(Number(t) > last))
        .join(' ');
    // The rows of before stay until the change is finished.
    await pane.locator('[role=grid]:not([inert])').waitFor();
    // One look decides. The empty rows of a file that was just opened have no numbers for a moment.
    let seen = await now();
    for (let i = 0; i < 100 && seen !== rows; i++) {
      await page.waitForTimeout(50);
      seen = await now();
    }
    assert.equal(seen, rows);
    await pane.locator('[role=grid]:not([inert])').waitFor();
  };
  await shown('1 2 3 4 5 9 10');
  await button('Show rows 6 to 8').waitFor();
  await button('Fold rows 2 to 4').click();
  await shown('1 5 9 10');
  await button('Show rows 6 to 8').click();
  await shown('1 5 6 7 8 9 10');
  await button('Show rows 2 to 4').click();
  await shown('1 2 3 4 5 6 7 8 9 10');
  await button('Fold columns B to C').click();
  await grid.getByRole('columnheader', { name: 'B', exact: true }).waitFor({ state: 'detached' });
  await button('Show columns B to C').click();
  await grid.getByRole('columnheader', { name: 'B', exact: true }).waitFor();
  await shown('1 2 3 4 5 6 7 8 9 10');
  // A new row inside a group belongs to it, and a group can go around others.
  await press('ControlOrMeta+Home', 'ArrowDown', 'ArrowDown');
  await pane
    .getByRole('group', { name: /menus$/ })
    .getByRole('button', { name: 'Insert', exact: true })
    .click();
  await page.getByRole('button', { name: 'Insert row above', exact: true }).last().click();
  await button('Fold rows 2 to 5').waitFor();
  await press('ControlOrMeta+Home', 'ArrowDown', ...Array(7).fill('Shift+ArrowDown'));
  await press('Alt+Shift+ArrowRight');
  await button('Fold rows 2 to 9').waitFor();
  // The workbook is read again after a change. Its shortcuts work once the selected cells are known.
  await pane.getByText('A2:A9', { exact: true }).waitFor();
  await shot('spreadsheet-groups');
  await press('Alt+Shift+ArrowUp');
  await shown('1 10 11');
  await press('ControlOrMeta+z');
  await shown('1 2 3 4 5 6 7 8 9 10 11');
  await button('Fold rows 2 to 5').click();
  await shown('1 6 7 8 9 10 11');
  await answer(dest);
  await pane.getByRole('button', { name: 'Save a copy', exact: true }).click();
  await pane.getByText('Saved', { exact: true }).waitFor();
  const found = python(
    String.raw`
import sys,openpyxl
s=openpyxl.load_workbook(sys.argv[1]).active
r=s.row_dimensions
print([r[i].outlineLevel for i in range(1,12)],[i for i in range(1,12) if r[i].hidden],[i for i in range(1,12) if r[i].collapsed])
print([(k,d.min,d.max,d.outlineLevel,d.hidden) for k,d in s.column_dimensions.items() if d.outlineLevel],s['A4'].value)`,
    dest,
  );
  assert.equal(found, "[0, 2, 2, 2, 2, 1, 2, 2, 2, 0, 0] [2, 3, 4, 5] [6]\n[('B', 2, 3, 1, False)] Month 2");
  assert.deepEqual(readFileSync(source), before);
  await post('/open', [dest]);
  // The tab of the first file shows the same rows.
  await pane.getByText('Budget folded.xlsx', { exact: true }).waitFor();
  await shown('1 6 7 8 9 10 11');

  // Both ends of a long selection count, also when they are out of view.
  const long = join(home, 'Long.xlsx'),
    grouped = join(out, 'Long grouped.xlsx');
  python(
    String.raw`
import sys,openpyxl
b=openpyxl.Workbook(); s=b.active
for i in range(1,501): s.append(['Row %d'%i,i])
s.row_dimensions[5].hidden=True
b.save(sys.argv[1])`,
    long,
  );
  await post('/open', [long]);
  await pane.getByText('Long.xlsx', { exact: true }).waitFor();
  await grid.getByRole('rowheader', { name: '3', exact: true }).waitFor();
  // The first rows show while the file is still opened. The jump to the last filled row works once it is open.
  await pane.getByText('Opening…', { exact: true }).waitFor({ state: 'hidden' });
  await pane.locator('[role=grid]:not([inert])').waitFor();
  await press('ControlOrMeta+Home', 'ArrowDown', 'ControlOrMeta+Shift+ArrowDown');
  await pane.getByText('A2:A500', { exact: true }).waitFor();
  await grid.evaluate((e) => {
    e.scrollTop = 0;
    e.dispatchEvent(new Event('scroll'));
  });
  await grid.getByRole('rowheader', { name: '3', exact: true }).waitFor();
  await pane.getByText('A2:A500', { exact: true }).waitFor();
  await press('Alt+Shift+ArrowRight');
  await button('Fold rows 2 to 500').waitFor();
  await answer(grouped);
  await pane.getByRole('button', { name: 'Save a copy', exact: true }).click();
  await pane.getByText('Saved', { exact: true }).waitFor();
  const levels = python(
    String.raw`
import sys,openpyxl
r=openpyxl.load_workbook(sys.argv[1]).active.row_dimensions
print([i for i in range(1,502) if r[i].outlineLevel!=1])`,
    grouped,
  );
  assert.equal(levels, '[1, 501]');
}
