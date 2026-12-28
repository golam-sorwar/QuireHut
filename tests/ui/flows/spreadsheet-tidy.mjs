import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { join } from 'node:path';

/** Splitting text into columns and taking repeated rows out of an Excel file, with the saved copy read again. */
export default async function spreadsheetTidy({ page, home, out, post, view, answer, shot }) {
  const source = join(home, 'People.xlsx'),
    dest = join(out, 'People-tidy.xlsx');
  const python = (code, ...args) => execFileSync('python3', ['-I', '-c', code, ...args], { encoding: 'utf8' });
  python(
    `
import sys,openpyxl
b=openpyxl.Workbook(); s=b.active; s.title='People'
for r in [['Code','Name'],['007','Ann, Lee'],['008','Ben, Ray'],['007','ann, lee '],['009','Cara']]: s.append(r)
b.save(sys.argv[1])`,
    source,
  );
  await page.setViewportSize({ width: 1280, height: 800 });
  await post('/open', [source]);
  const pane = view().getByRole('region', { name: 'Spreadsheet Studio' });
  const grid = pane.getByRole('grid');
  await pane.getByRole('button', { name: 'Save a copy', exact: true, disabled: false }).waitFor();
  const menu = async (item) => {
    await pane.getByRole('group', { name: /menus$/ }).getByRole('button', { name: 'Data', exact: true }).click();
    await page.getByRole('button', { name: item, exact: true }).last().click();
  };
  const cell = (text) => grid.getByRole('gridcell').filter({ hasText: new RegExp(`^${text}$`) }).first();

  await cell('Code').click();
  await grid.press('ControlOrMeta+a');
  await menu('Remove duplicates…');
  const repeats = pane.getByRole('complementary', { name: 'Remove duplicates' });
  assert.equal(await repeats.getByLabel('The first row is a heading').isChecked(), true);
  await repeats.getByRole('button', { name: 'Preview' }).click();
  await repeats.getByText('1 repeated row found.').waitFor();
  await repeats.getByRole('button', { name: 'Remove', exact: true }).click();
  await page.getByText('Removed 1 row.', { exact: false }).waitFor();
  await repeats.waitFor({ state: 'detached' });
  assert.equal(await cell('ann, lee').count(), 0);

  await cell('Ann, Lee').click();
  await grid.press('Shift+ArrowDown');
  await grid.press('Shift+ArrowDown');
  await menu('Split text into columns…');
  const split = pane.getByRole('complementary', { name: 'Split text' });
  await split.getByRole('button', { name: 'Preview' }).click();
  await split.getByRole('cell', { name: 'Lee', exact: true }).waitFor();
  await shot('spreadsheet-split');
  await split.getByRole('button', { name: 'Split', exact: true }).click();
  await page.getByText('The text is split.', { exact: false }).waitFor();
  await cell('Ray').waitFor();

  await answer(dest);
  await pane.getByRole('button', { name: 'Save a copy', exact: true }).click();
  await pane.getByText('Saved', { exact: true }).waitFor();
  const read = `
import sys,json,openpyxl
s=openpyxl.load_workbook(sys.argv[1]).active
print(json.dumps([[c.value or '' for c in r] for r in s.iter_rows(max_row=5,max_col=3)]))`;
  assert.deepEqual(JSON.parse(python(read, dest)), [
    ['Code', 'Name', ''],
    ['007', 'Ann', 'Lee'],
    ['008', 'Ben', 'Ray'],
    ['009', 'Cara', ''],
    ['', '', ''],
  ]);
}
