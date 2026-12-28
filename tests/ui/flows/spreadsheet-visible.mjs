import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';

export default async function spreadsheetVisible({ page, home, out, drop, view, press, answer, shot }) {
  await page.setViewportSize({ width: 900, height: 600 });
  const source = join(home, 'class.csv');
  const header = ['Student', 'Campus', 'Class'];
  const students = Array.from({ length: 86 }, (_, i) => [
    String(127 + i).padStart(6, '0'),
    i % 4 === 0 || i === 3 || i === 5 ? 'Cork' : 'Dublin',
    'Art',
  ]);
  const before = [header, ...students].map((row) => row.join(',')).join('\n') + '\n';
  writeFileSync(source, before);
  await drop(source);
  await press('Filter Campus');
  await view().getByLabel('Value', { exact: true }).selectOption('Cork');
  await press('Apply filter');
  await view().getByText('24 of 86 rows', { exact: true }).waitFor();
  await press('Save a copy');
  const panel = view().getByRole('complementary', { name: 'Save a copy' });
  await panel.getByLabel('Visible rows (24)').check();
  await shot('spreadsheet-visible');
  const copy = join(out, 'cork.xlsx');
  await answer(copy);
  await panel.getByRole('button', { name: 'Save a copy', exact: true }).click();
  await panel.getByText('Saved 24 rows.').waitFor();

  const read =
    'import json,sys; from openpyxl import load_workbook; print(json.dumps(list(load_workbook(sys.argv[1]).active.values)))';
  const rows = JSON.parse(execFileSync('python3', ['-I', '-c', read, copy], { encoding: 'utf8' }));
  assert.deepEqual(rows, [header, ...students.filter((row) => row[1] === 'Cork')]);
  assert.equal(readFileSync(source, 'utf8'), before);
}
