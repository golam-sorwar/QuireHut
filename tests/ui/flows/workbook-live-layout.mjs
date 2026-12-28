import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';

export default async function workbookLiveLayout({ page, home, out, post, view, answer }) {
  const source = join(home, 'Customers.xlsx');
  const dest = join(out, 'Customers-edited.xlsx');
  const refDest = join(out, 'Customers-ref.xlsx');
  execFileSync('python3', [
    '-I',
    '-c',
    String.raw`
import sys, openpyxl
b = openpyxl.Workbook()
s = b.active
s.title = 'Data'
s.append(['Id', 'Customer', 'City'])
s.append([1, 'Alice', 'Cork'])
s.append([2, 'Bob', 'Dublin'])
s.append([3, 'Carol', 'Galway'])
s.append([4, 'Dave', 'Athens'])
s.append([5, 'Eve', 'Limerick'])
s.append([6, 'Frank', 'Waterford'])
s.append([7, 'Grace', 'Sligo'])
b.save(sys.argv[1])`,
    source,
  ]);
  const original = readFileSync(source);
  await page.setViewportSize({ width: 1280, height: 800 });
  await post('/open', [source]);
  const pane = view().getByRole('region', { name: 'Spreadsheet Studio' });
  const grid = pane.getByRole('grid');
  const line = pane.getByLabel('Value or formula', { exact: true });
  const cell = (r, c) => grid.locator(`[aria-rowindex="${r + 1}"] [aria-colindex="${c + 1}"]`);
  const waitGrid = async () => pane.locator('[role=grid]:not([inert])').waitFor();

  await grid.getByText('Alice', { exact: true }).waitFor();

  // 1. Edit B5 (Dave) BEFORE inserting a row above row 3.
  await cell(5, 2).click();
  await grid.press('F2');
  await line.fill('EDITED');
  await line.press('Enter');
  await cell(5, 2).getByText('EDITED', { exact: true }).waitFor();

  // 2. Insert a row above row 3 via the right-click context menu.
  await cell(3, 2).click({ button: 'right' });
  await grid.getByRole('menuitem', { name: 'Insert row above' }).click();
  await waitGrid();
  await cell(6, 2).getByText('EDITED', { exact: true }).waitFor();
  assert.equal((await cell(5, 2).textContent()).trim(), 'Carol');

  // 3. Type NEWROW into the newly inserted row 3.
  await cell(3, 2).click();
  await grid.press('F2');
  await line.fill('NEWROW');
  await line.press('Enter');
  await cell(3, 2).getByText('NEWROW', { exact: true }).waitFor();
  assert.equal((await cell(4, 2).textContent()).trim(), 'Bob');

  // 4. Save a copy and verify with openpyxl that every cell matches the screen.
  await answer(dest);
  await grid.press('ControlOrMeta+s');
  await pane.getByText('Saved a checked workbook copy.', { exact: false }).waitFor({ timeout: 20000 });
  assert.deepEqual(readFileSync(source), original);
  execFileSync('python3', [
    '-I',
    '-c',
    String.raw`
import sys, openpyxl
b = openpyxl.load_workbook(sys.argv[1])
s = b['Data']
rows = [(s.cell(r, 2).value or '') for r in range(1, 8)]
assert rows == ['Customer', 'Alice', 'NEWROW', 'Bob', 'Carol', 'EDITED', 'Eve'], rows
b.close()`,
    dest,
  ]);

  // 5. Undo NEWROW and undo Insert row -> EDITED returns to B5.
  await grid.press('ControlOrMeta+z');
  await waitGrid();
  await grid.press('ControlOrMeta+z');
  await waitGrid();
  await cell(5, 2).getByText('EDITED', { exact: true }).waitFor();
  assert.equal((await cell(3, 2).textContent()).trim(), 'Bob');

  // 6. Add =A2/0 in B8 (A2 is numeric 1), delete row 2 -> B7 shows #REF!, undo restores #DIV/0!.
  await cell(8, 2).click();
  await grid.press('F2');
  await line.fill('=A2/0');
  await line.press('Enter');
  await cell(8, 2).getByText('#DIV/0!', { exact: true }).waitFor();
  await cell(2, 2).click({ button: 'right' });
  await grid.getByRole('menuitem', { name: 'Delete row' }).click();
  await waitGrid();
  await cell(7, 2).getByText('#REF!', { exact: true }).waitFor();

  await answer(refDest);
  await grid.press('ControlOrMeta+s');
  await pane.getByText('Saved a checked workbook copy.', { exact: false }).waitFor({ timeout: 20000 });
  execFileSync('python3', [
    '-I',
    '-c',
    String.raw`
import sys, openpyxl
b = openpyxl.load_workbook(sys.argv[1], data_only=False)
s = b['Data']
assert s['B7'].value == '=#REF!/0', s['B7'].value
b.close()
b2 = openpyxl.load_workbook(sys.argv[1], data_only=True)
assert b2['Data']['B7'].value == '#REF!', b2['Data']['B7'].value
b2.close()`,
    refDest,
  ]);

  await grid.press('ControlOrMeta+z');
  await waitGrid();
  await cell(8, 2).getByText('#DIV/0!', { exact: true }).waitFor();

  // 7. Pre-existing saved XML formula =A2/0 survives deleteRow with #REF! on screen and in saved file.
  const preSrc = join(home, 'PreFormula.xlsx');
  const preDest = join(out, 'PreFormula-after.xlsx');
  execFileSync('python3', [
    '-I',
    '-c',
    String.raw`
import sys, openpyxl
from io import BytesIO
from zipfile import ZipFile, ZIP_DEFLATED
b = openpyxl.Workbook()
s = b.active
s.title = 'Data'
s.append(['N', 'Label'])
s.append([10, 'First'])
s.append([20, 'Second'])
s.append([30, 'Third'])
s['B5'] = '=A2/0'
buf = BytesIO()
b.save(buf)
with ZipFile(buf) as src, ZipFile(sys.argv[1], 'w', ZIP_DEFLATED) as dst:
    for name in src.namelist():
        data = src.read(name)
        if name == 'xl/worksheets/sheet1.xml':
            data = data.replace(b'<c r="B5"><f>A2/0</f><v></v></c>', b'<c r="B5" t="e"><f>A2/0</f><v>#DIV/0!</v></c>')
            data = data.replace(b'<c r="B5"><f>A2/0</f></c>', b'<c r="B5" t="e"><f>A2/0</f><v>#DIV/0!</v></c>')
        dst.writestr(name, data)`,
    preSrc,
  ]);
  await post('/open', [preSrc]);
  const pane2 = view().getByRole('region', { name: 'Spreadsheet Studio' });
  const grid2 = pane2.getByRole('grid');
  const cell2 = (r, c) => grid2.locator(`[aria-rowindex="${r + 1}"] [aria-colindex="${c + 1}"]`);
  await cell2(5, 2).getByText('#DIV/0!', { exact: true }).waitFor();
  await cell2(2, 1).click({ button: 'right' });
  await grid2.getByRole('menuitem', { name: 'Delete row' }).click();
  await pane2.locator('[role=grid]:not([inert])').waitFor();
  await cell2(4, 2).getByText('#REF!', { exact: true }).waitFor();
  await answer(preDest);
  await grid2.press('ControlOrMeta+s');
  await pane2.getByText('Saved a checked workbook copy.', { exact: false }).waitFor({ timeout: 20000 });
  execFileSync('python3', [
    '-I',
    '-c',
    String.raw`
import sys, openpyxl
b = openpyxl.load_workbook(sys.argv[1], data_only=False)
assert b['Data']['B4'].value == '=#REF!/0', b['Data']['B4'].value
b.close()
b2 = openpyxl.load_workbook(sys.argv[1], data_only=True)
assert b2['Data']['B4'].value == '#REF!', b2['Data']['B4'].value
b2.close()`,
    preDest,
  ]);
}
