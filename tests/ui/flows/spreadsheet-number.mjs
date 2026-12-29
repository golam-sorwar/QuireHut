import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';

const make = `
import sys, openpyxl
b = openpyxl.Workbook(); s = b.active; s.title = 'Sales'
s.append(['City', 'This year', 'Last year'])
for row in [['Rome', 420, 380], ['Berlin', 610, 540], ['Cork', 254, 280]]:
    s.append(row)
b.save(sys.argv[1])
`;
/** The number is made of ordinary cells: no chart, live formulas and the results that they had here. */
const check = `
import sys, zipfile, openpyxl
f, v = (openpyxl.load_workbook(sys.argv[1], data_only=d)['Sales'] for d in (False, True))
assert [[c.value for c in r] for r in f['A1:C4']] == [['City', 'This year', 'Last year'], ['Rome', 420, 380], ['Berlin', 610, 540], ['Cork', 254, 280]]
assert f['E1'].value == 'Sales' and f['E4'].value == 'Compared with Last year', (f['E1'].value, f['E4'].value)
assert f['E2'].value == '=SUM($B$2:$B$4)', f['E2'].value
assert f['E3'].value == '=E2-SUM($C$2:$C$4)', f['E3'].value
assert v['E2'].value == 1284 and v['E3'].value == 84 and abs(v['F3'].value - 0.07) < 1e-9, (v['E2'].value, v['E3'].value, v['F3'].value)
assert f['E2'].font.b and f['E2'].font.sz == 14 and f['F3'].number_format == '0.0%', f['F3'].number_format
assert not [n for n in zipfile.ZipFile(sys.argv[1]).namelist() if 'chart' in n or 'drawing' in n]
`;
export default async function spreadsheetNumber({ page, home, out, post, press, answer, shot, view }) {
  await page.setViewportSize({ width: 1440, height: 900 });
  const pane = view().getByRole('region', { name: 'Spreadsheet Studio' }),
    panel = pane.getByRole('complementary', { name: 'Large number' }),
    cell = (text) =>
      pane
        .locator('[role=gridcell]')
        .filter({ hasText: new RegExp(`^${text}$`) })
        .first();
  const source = join(home, 'Sales.xlsx');
  execFileSync('python3', ['-I', '-c', make, source]);
  const before = readFileSync(source);
  await post('/open', [source]);
  await pane.getByText('Saved', { exact: true }).waitFor();
  async function open() {
    await press('Insert');
    await press('Large number…');
    await panel.getByText('1,284', { exact: true }).waitFor();
    await panel.getByLabel('Name of the number').fill('Sales');
    await panel.getByLabel('Compare with other cells').check();
    await panel.getByLabel('Cells to compare with').fill('C2:C4');
    await panel.getByLabel('Name of the other cells').fill('Last year');
    await panel.getByText('+84 (+7%)', { exact: true }).waitFor();
  }
  async function put() {
    await open();
    await panel.getByRole('button', { name: 'Put into the sheet' }).click();
    await pane.getByText('The number is at E1. It follows its cells.').waitFor();
    await cell('1,284').waitFor();
  }
  await cell('420').click();
  await cell('254').click({ modifiers: ['Shift'] });
  await open();
  for (const [width, height] of [
    [1024, 640],
    [1440, 900],
  ]) {
    await page.setViewportSize({ width, height });
    await shot(`number-panel-${width}`);
  }
  // A place that is not free is refused.
  await panel.getByLabel('At B2').check();
  await panel.getByRole('button', { name: 'Put into the sheet' }).click();
  await panel.getByRole('alert').getByText('Choose another place', { exact: false }).waitFor();
  await panel.getByLabel('Beside the table').check();
  await panel.getByRole('button', { name: 'Put into the sheet' }).click();
  await pane.getByText('The number is at E1. It follows its cells.').waitFor();
  await cell('1,284').waitFor();
  await shot('number-sheet');
  // It follows a changed cell, and Undo takes it away again: first its look, then the cells.
  await cell('254').click();
  await page.keyboard.type('354');
  await page.keyboard.press('Enter');
  await cell('1,384').waitFor();
  await press('Undo');
  await cell('1,284').waitFor();
  await press('Undo');
  await cell('1284').waitFor();
  await press('Undo');
  await cell('1284').waitFor({ state: 'detached' });
  await cell('420').click();
  await cell('254').click({ modifiers: ['Shift'] });
  await put();
  const copy = join(out, 'Sales copy.xlsx');
  await answer(copy);
  await press('Save a copy');
  await pane.getByText('Saved', { exact: true }).waitFor();
  execFileSync('python3', ['-I', '-c', check, copy], { stdio: 'pipe' });
  assert.deepEqual(readFileSync(source), before);

  // In a summary it is a picture.
  await press('Data');
  await press('Chart');
  const chart = pane.getByRole('complementary', { name: 'Chart' });
  await chart.getByLabel('Summary values').selectOption({ label: 'This year' });
  await chart.getByLabel('Calculation', { exact: true }).selectOption('sum');
  await chart.getByRole('button', { name: 'Number' }).click();
  await chart.getByLabel('Number of').selectOption({ label: 'Berlin' });
  await chart.getByLabel('Compare with').selectOption({ label: 'Rome' });
  await chart.getByText('+190 (+45.2%)', { exact: true }).waitFor();
  assert.equal(await chart.getByText('Save chart in Excel').count(), 0);
  await chart.getByRole('button', { name: 'Save chart as SVG' }).scrollIntoViewIfNeeded();
  await shot('number-summary');
  const picture = join(out, 'Sales-chart.svg');
  await answer(picture);
  await chart.getByRole('button', { name: 'Save chart as SVG' }).click();
  await chart.getByText('Saved a chart picture.').waitFor();
  const svg = readFileSync(picture, 'utf8');
  assert.match(svg, /^<svg/);
  assert.match(svg, /Berlin: 610\. \+190 \(\+45\.2%\) compared with Rome/);
}
