import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { appendFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';

export default async function workbookFill({ page, home, out, post, answer, view, shot }) {
  const source = join(home, 'Products.csv'),
    dest = join(out, 'Products.xlsx'),
    edited = join(out, 'Revised.xlsx');
  writeFileSync(source, 'Quantity,Price,Cost\n');
  for (let i = 0; i < 100; i++) appendFileSync(source, '4,3,\n'.repeat(10000));
  const timeout = 240000;
  await page.setViewportSize({ width: 1024, height: 640 });
  await post('/open', [source]);
  const pane = view().getByRole('region', { name: 'Spreadsheet Studio' });
  const grid = pane.getByRole('grid');
  const at = (r, c) => grid.locator('[aria-rowindex="' + (r + 1) + '"] [aria-colindex="' + (c + 1) + '"]');
  const press = async (keys) => {
    for (const key of keys) await grid.press(key);
  };
  await pane.getByText('1,000,000 rows', { exact: true }).waitFor({ timeout });
  // The rows show before the file can be changed.
  await pane.getByText('Saved', { exact: true }).waitFor();
  await press(['ArrowDown', 'ArrowRight', 'ArrowRight', '=']);
  const line = pane.getByLabel('Value or formula', { exact: true });
  await line.pressSequentially('A2*B2');
  await line.press('Enter');
  await at(2, 3).getByText('12', { exact: true }).waitFor();
  // The new value shows before the grid takes keys again.
  await pane.locator('[role=grid]:not([inert])').waitFor();
  await press(['ArrowUp', 'ControlOrMeta+Shift+End', 'ControlOrMeta+d']);
  const cancel = pane.getByRole('button', { name: 'Cancel fill' });
  await cancel.press('Enter');
  await pane.getByText('Fill cancelled.', { exact: false }).waitFor();
  assert.equal((await at(1000001, 3).textContent()).trim(), '');
  const start = Date.now();
  await grid.press('ControlOrMeta+d');
  await at(1000001, 3).getByText('12', { exact: true }).waitFor({ timeout });
  console.log('Filled 1,000,000 formulas in ms', Date.now() - start);
  await shot('workbook-filled');
  await answer(dest);
  await grid.press('ControlOrMeta+s');
  await pane.getByText('Saved a checked workbook copy.', { exact: false }).waitFor({ timeout });
  await post('/open', [dest]);
  await pane.getByRole('heading', { name: 'Products.xlsx' }).waitFor();
  await pane.getByText('1,000,000 rows', { exact: true }).waitFor({ timeout });
  await pane.getByText('Saved', { exact: true }).waitFor();
  await press(['ControlOrMeta+End', 'Home', '7']);
  await line.press('Enter');
  await at(1000001, 1).getByText('7', { exact: true }).waitFor();
  await answer(edited);
  await grid.press('ControlOrMeta+s');
  await pane.getByText('Saved a checked workbook copy.', { exact: false }).waitFor({ timeout });
  execFileSync('python3', [
    '-I',
    '-c',
    String.raw`
import sys
from openpyxl import load_workbook
from zipfile import ZipFile
from collections import deque
with ZipFile(sys.argv[1]) as a, ZipFile(sys.argv[2]) as b:
    assert a.testzip() is None and b.testzip() is None
    assert a.read('xl/styles.xml')==b.read('xl/styles.xml')
    with a.open('xl/worksheets/sheet1.xml') as f:
        last=deque(iter(lambda: f.read(65536),b''),maxlen=2)
        assert b'<f>A1000001*B1000001</f><v>12</v>' in b''.join(last)
    with b.open('xl/worksheets/sheet1.xml') as f:
        last=deque(iter(lambda: f.read(65536),b''),maxlen=2)
        assert b'<f>A1000001*B1000001</f><v>21</v>' in b''.join(last)
book=load_workbook(sys.argv[2],read_only=True)
sheet=book.active
assert sheet.max_row==1000001
row=next(sheet.iter_rows(min_row=1000001,values_only=True))
assert row==(7,3,'=A1000001*B1000001'),row
book.close()`,
    dest,
    edited,
  ]);
}
