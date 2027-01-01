import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';

const fixture = String.raw`
from openpyxl import Workbook
from openpyxl.chart import BarChart, Reference
import sys
def book(path, tea, note):
    b = Workbook(); s = b.active; s.title = 'Costs'
    for row in [['Item','Price'],['Tea',tea],['Milk',2],['Bread',3],['Total','=SUM(B2:B4)'],['Half a milk','=B3/2']]: s.append(row)
    chart = BarChart(); chart.title = 'Prices'
    chart.add_data(Reference(s,min_col=2,min_row=1,max_row=4),titles_from_data=True)
    chart.set_categories(Reference(s,min_col=1,min_row=2,max_row=4)); s.add_chart(chart,'D2')
    n = b.create_sheet('Notes'); n.append(['Note']); n.append([note]); n['C1'] = '=Costs!B2*2'
    b.save(path)
book(sys.argv[1], 9, 'Changed'); book(sys.argv[2], 4, 'As agreed')
`;
/** Saves a copy, reads it back, and takes chosen cells from an earlier file. Neither file changes. */
export default async function earlierWorkbook({ page, home, out, post, view, press, answer, shot, menu }) {
  const now = join(home, 'costs.xlsx'),
    then = join(home, 'costs-may.xlsx'),
    copy = join(out, 'costs-copy.xlsx');
  execFileSync('python3', ['-I', '-c', fixture, now, then]);
  const before = [now, then].map((path) => readFileSync(path));
  await page.setViewportSize({ width: 1024, height: 640 });
  await post('/open', [now]);
  const pane = view().getByRole('region', { name: 'Spreadsheet Studio' });
  await pane.getByRole('grid').getByTitle('Bread', { exact: true }).waitFor();

  await menu('Data', 'Check workbook');
  await pane.getByText(/Checked the whole workbook/).waitFor();
  await pane.getByText('Notes', { exact: true }).first().waitFor();
  await shot('b-check-workbook');

  await menu('Data', 'Put cells back from an earlier file…');
  await answer(then);
  await press('Choose the earlier file…');
  await pane.getByText('2 cells differ.', { exact: true }).waitFor();
  await pane.getByRole('checkbox', { name: /Costs · B2/ }).check();
  await shot('b-earlier-cells');
  await press('Put back 1 cell');
  await pane.getByText(/Put back 1 cell\. Undo takes it away again/).waitFor();
  await pane.getByText('1 cell differs.', { exact: true }).waitFor();
  const price = pane.getByRole('grid').locator('[aria-rowindex="3"] [aria-colindex="3"]');
  await price.getByText('4', { exact: true }).waitFor();
  await press('Undo');
  await price.getByText('9', { exact: true }).waitFor();
  await press('Redo');
  await price.getByText('4', { exact: true }).waitFor();

  await answer(copy);
  await press('Save a copy');
  await press('Check the copy');
  const dialog = page.getByRole('dialog', { name: 'Check the saved copy', exact: true });
  await dialog.getByText('Costs!B2: 9 → 4', { exact: true }).waitFor();
  await dialog.getByText('1 chart', { exact: true }).waitFor();
  await dialog.getByText('Nothing was found missing.', { exact: true }).waitFor();
  await shot('b-saved-copy');
  await dialog.getByRole('button', { name: 'Close', exact: true }).last().click();

  await page.keyboard.press('ControlOrMeta+p');
  const print = page.getByRole('dialog', { name: 'Print', exact: true });
  await print.getByLabel(/^Print /).selectOption('sheet');
  // The chart does not fit beside the cells, so it stands whole on the page after them.
  await print.getByRole('button', { name: 'Next page', exact: true }).click();
  await print.locator('.sheet-page .floats svg').waitFor();
  assert.equal(await print.getByText(/left out of this preview/).count(), 0);
  await shot('b-print-chart');
  await page.evaluate(() => {
    window.print = () => document.getElementById('sheets')?.setAttribute('data-print', '');
  });
  await print.getByRole('button', { name: 'Print', exact: true }).click();
  await page.locator('#sheets[data-print] svg').first().waitFor({ state: 'attached' });
  const printed = join(out, 'costs.pdf');
  await page.pdf({ path: printed, preferCSSPageSize: true });
  const text = execFileSync('pdftotext', ['-layout', printed, '-'], { encoding: 'utf8' });
  assert.match(text, /Prices/);
  assert.match(text, /Bread/);
  await page.evaluate(() => window.dispatchEvent(new Event('afterprint')));

  // A copy of the values can be checked as well, and it says what it does not have.
  const values = join(out, 'costs-values.xlsx');
  await menu('File', 'Export…');
  const giving = page.getByRole('dialog', { name: 'Export spreadsheet', exact: true });
  await giving.getByRole('combobox').nth(1).selectOption('xlsx');
  await answer(values);
  await giving.getByRole('button', { name: 'Save export', exact: true }).click();
  await giving.waitFor({ state: 'detached' });
  await menu('File', 'Check the saved copy…');
  const lost = dialog.locator('section').filter({ has: page.getByRole('heading', { name: 'Left out' }) });
  await lost.getByText('1 chart', { exact: true }).waitFor();
  await lost.getByText('The sheet “Notes”', { exact: true }).waitFor();
  await dialog.getByText('1 formula. Only the results are in the copy.', { exact: false }).waitFor();
  // The total has another result than before, because the price of the tea was put back.
  await dialog.getByText('B5: =SUM(B2:B4) → 9', { exact: true }).waitFor();
  await shot('b-values-copy');
  await dialog.getByRole('button', { name: 'Close', exact: true }).last().click();

  assert.deepEqual(
    [now, then].map((path) => readFileSync(path)),
    before,
  );
  const read = String.raw`import sys,openpyxl
b=openpyxl.load_workbook(sys.argv[1]);print(b['Costs']['B2'].value,b['Costs']['B5'].value,b['Notes']['A2'].value)`;
  assert.equal(execFileSync('python3', ['-I', '-c', read, copy], { encoding: 'utf8' }).trim(), '4 =SUM(B2:B4) Changed');
}
