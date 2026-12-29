import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';

const make = `
import sys, datetime, openpyxl
b = openpyxl.Workbook(); s = b.active; s.title = 'Costs'
s.append(['Item', 'Price', 'Day'])
s.append(['Rent', 1200.5, datetime.date(2024, 3, 15)])
s.append(['Food', 310.25, datetime.date(2024, 4, 2)])
s['B2'].number_format = s['B3'].number_format = '#,##0.00'
s['A4'] = 'Total'
b.save(sys.argv[1])
`;
/** The numbers are numbers and the dates are dates, whatever sign was typed. */
const check = `
import sys, datetime, zipfile, openpyxl
import xml.etree.ElementTree as E
f, v = (openpyxl.load_workbook(sys.argv[1], data_only=d) for d in (False, True))
s = f['Costs']
assert s['B2'].value == 1234.56 and isinstance(s['B2'].value, float), repr(s['B2'].value)
assert s['C3'].is_date and str(s['C3'].value)[:10] == '2024-05-03', repr(s['C3'].value)
assert s['B4'].value == '=SUM(B2:B3)' and abs(v['Costs']['B4'].value - 1734.56) < 1e-9, v['Costs']['B4'].value
assert s['B2'].number_format == '#,##0.00', s['B2'].number_format
assert f.calculation.calcMode == 'manual', f.calculation.calcMode
calc = E.fromstring(zipfile.ZipFile(sys.argv[1]).read('xl/workbook.xml')).findall('{http://schemas.openxmlformats.org/spreadsheetml/2006/main}calcPr')
assert len(calc) == 1 and calc[0].get('calcMode') == 'manual'
`;
export default async function spreadsheetSettings({ page, home, out, post, press, answer, shot, view }) {
  await page.setViewportSize({ width: 1440, height: 900 });
  const pane = view().getByRole('region', { name: 'Spreadsheet Studio' }),
    dialog = page.getByRole('dialog', { name: 'Settings of this file' }),
    cell = (text) => pane.locator('[role=gridcell]').filter({ hasText: text }).first(),
    line = pane.getByLabel('Value or formula');
  async function type(at, text) {
    await cell(at).click();
    await page.keyboard.type(text);
    await page.keyboard.press('Enter');
  }
  const source = join(home, 'Costs.xlsx');
  execFileSync('python3', ['-I', '-c', make, source]);
  const before = readFileSync(source);
  await post('/open', [source]);
  await pane.getByText('Saved', { exact: true }).waitFor();
  await cell('1,200.50').waitFor();
  await press('File');
  await press('Settings of this file…');
  await dialog.getByLabel('Decimal sign').selectOption({ label: 'Comma' });
  assert.equal(await dialog.getByLabel('Thousands sign').inputValue(), '.');
  await dialog.getByLabel('Dates').selectOption('d.m.y');
  await dialog.getByText('1.234,56 · 15.03.2024').waitFor();
  for (const [width, height] of [
    [1024, 640],
    [1440, 900],
  ]) {
    await page.setViewportSize({ width, height });
    await shot(`settings-${width}`);
  }
  await dialog.getByRole('button', { name: 'Save settings' }).click();
  await cell('1.200,50').waitFor();
  await cell('15.03.2024').waitFor();
  // Only the look of the table changed.
  await pane.getByText('Saved', { exact: true }).waitFor();
  await type('1.200,50', '1.234,56');
  await cell('1234,56').waitFor();
  await cell('Total').click();
  await page.keyboard.press('ArrowRight');
  await page.keyboard.type('=SUM(B2:B3)');
  await page.keyboard.press('Enter');
  await cell('1544,81').waitFor();
  await type('02.04.2024', '3.5.2024');
  await cell('03.05.2024').waitFor();
  await cell('310,25').click();
  await page.keyboard.press('F2');
  // The cell opens for typing once it was read. Before that the line only shows its value, and Escape closes nothing.
  const apply = pane.getByRole('button', { name: 'Apply', exact: true });
  await apply.waitFor();
  // The line shows the value of the selected cell too. It has the focus once the cell is being changed.
  await page.waitForFunction((el) => el === document.activeElement && el.value === '310,25', await line.elementHandle());
  await page.keyboard.press('Escape');
  await apply.waitFor({ state: 'detached' });

  // Now the workbook waits for its calculation.
  await press('File');
  await press('Settings of this file…');
  await dialog.getByLabel('Only with Calculate now').check();
  // The way of calculating is written a moment after the dialog has gone. The grid takes keys again when that is done.
  await Promise.all([
    page.waitForRequest((r) => (r.postData() ?? '').includes('"op":"calcMode"')),
    dialog.getByRole('button', { name: 'Save settings' }).click(),
  ]);
  await dialog.waitFor({ state: 'detached' });
  await pane.locator('[role=grid]:not([inert])').waitFor();
  await cell('1544,81').waitFor();
  await type('310,25', '1000');
  await pane.getByRole('button', { name: '1 formula to calculate' }).waitFor();
  await cell('1544,81').click();
  await pane.getByText('This may be an earlier result.', { exact: false }).waitFor();
  for (const [width, height] of [
    [1024, 640],
    [1440, 900],
  ]) {
    await page.setViewportSize({ width, height });
    await shot(`settings-waiting-${width}`);
  }
  await page.keyboard.press('F9');
  await cell('2234,56').waitFor();
  assert.equal(await pane.getByText('to calculate').count(), 0);
  // A copy never holds a result that waits.
  await type('1000', '500');
  await pane.getByRole('button', { name: '1 formula to calculate' }).waitFor();
  const copy = join(out, 'Costs copy.xlsx');
  await answer(copy);
  await press('Save a copy');
  await pane.getByText('Saved', { exact: true }).waitFor();
  await cell('1734,56').waitFor();
  execFileSync('python3', ['-I', '-c', check, copy], { stdio: 'pipe' });
  assert.deepEqual(readFileSync(source), before);

  // The copy starts with the same form of numbers, and keeps its own way of calculating.
  await post('/open', [copy]);
  await pane.getByText('Costs copy.xlsx').waitFor();
  await cell('1734,56').waitFor();
  await press('File');
  await press('Settings of this file…');
  assert.equal(await dialog.getByLabel('Only with Calculate now').isChecked(), true);
  await dialog.getByRole('button', { name: 'Cancel' }).click();
}
