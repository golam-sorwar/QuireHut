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

  await page.setViewportSize({ width: 1280, height: 800 });
  const classFile = join(home, 'Learners.csv');
  const records = Array.from({ length: 30 }, (_, i) => {
    const n = i + 1;
    return [String(n).padStart(4, '0'), `Learner ${n}`, n % 3 ? '2B' : '2A', n <= 24 ? 'Yes' : 'No'];
  });
  const original = ['ID,Name,Class,Flag', ...records.map((r) => r.join(','))].join('\n') + '\n';
  writeFileSync(classFile, original);
  await drop(classFile);
  await view().getByText('Learner 1', { exact: true }).first().waitFor();
  for (const [column, value, count] of [['Class', '2B', 20], ['Flag', 'Yes', 16]]) {
    await press('Filter ' + column);
    await view().getByLabel('Value', { exact: true }).selectOption(value);
    await press('Apply filter');
    await view().getByText(`${count} of 30 rows`, { exact: true }).waitFor();
  }
  await press('Send to');
  const send = page.getByRole('dialog', { name: 'Send to' });
  await send.getByRole('button', { name: /^Letters from a list/ }).click();
  await send.getByText(/All saved rows \(30\)/).waitFor();
  await shot('recipient-scope');
  await send.getByRole('button', { name: 'Visible rows (16)' }).click();
  const dialog = page.getByRole('dialog', { name: 'Letters from a list' });
  await dialog.getByLabel('Letter paragraph').fill('Recipient {{ID}}');
  await dialog.getByLabel('Letter format').selectOption('pdf');
  await press('Preview letters');
  await dialog.getByText('16 of 16 included').waitFor();
  for (const n of [4, 17, 22]) await dialog.getByLabel(`Include row ${n + 1}`, { exact: true }).uncheck();
  await dialog.getByText('13 of 16 included').waitFor();
  await shot('recipient-review');
  const letters = join(out, 'Class.pdf');
  await answer(letters);
  await press('Create 13 letters');
  await dialog.getByText(/Saved 13 letters/).waitFor({ timeout: 60000 });
  const text = execFileSync('pdftotext', [letters, '-'], { encoding: 'utf8' });
  assert.deepEqual(text.split('\f').map((p) => p.trim()).filter(Boolean),
    ['0001','0002','0005','0007','0008','0010','0011','0013','0014','0016','0019','0020','0023'].map((id) => `Recipient ${id}`));
  assert.equal(readFileSync(classFile, 'utf8'), original);
}
