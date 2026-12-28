import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { root } from '../app.mjs';

export default async function spreadsheetPrint({ page, home, out, post, shot, view }) {
  execFileSync('python3', ['-I', join(root, 'tests/fixtures/features/make.py'), home]);
  await page.setViewportSize({ width: 900, height: 600 });
  const source = join(home, 'orders.csv');
  const before = readFileSync(source);
  const picks = [];
  page.on('request', (request) => {
    if (request.url().endsWith('/call') && request.postDataJSON().do === 'pickFiles') picks.push(request.url());
  });
  // The same handoff as opening a file in the system file manager.
  await post('/open', [source]);
  const sheet = view().getByRole('region', { name: 'Spreadsheet Studio' });
  const grid = sheet.getByRole('grid');
  await grid.waitFor();
  await page.keyboard.press('ControlOrMeta+f');
  await sheet.getByRole('searchbox').waitFor();
  await page.keyboard.type('000127');
  await sheet.getByText('1 of 1', { exact: true }).waitFor();
  assert.equal(await sheet.getByLabel('Value or formula').inputValue(), '000127');
  await page.keyboard.press('Escape');
  for (let n = 0; n < 40 && !(await grid.evaluate((el) => el === document.activeElement)); n++) await page.keyboard.press('Tab');
  assert.equal(await grid.evaluate((el) => el === document.activeElement), true);
  await page.keyboard.press('Shift+Space');
  await page.keyboard.press('ControlOrMeta+p');
  const dialog = page.getByRole('dialog', { name: 'Print', exact: true });
  await dialog.getByText('Page 1 of 1', { exact: true }).waitFor();
  assert.equal(await dialog.getByLabel(/^Print /).inputValue(), 'selection');
  assert.equal(await dialog.locator('.sheet-page tr').last().locator('td').count(), 6);
  await shot('spreadsheet-print');
  // Chromium has no native print dialog here. Hand its print surface to
  // the PDF printer, and check the resulting file with a second reader.
  await page.evaluate(() => {
    window.print = () => document.getElementById('sheets')?.setAttribute('data-print', '');
  });
  await page.keyboard.press('Enter');
  await page.locator('#sheets[data-print] td').first().waitFor({ state: 'attached' });
  const printed = join(out, 'order.pdf');
  await page.pdf({ path: printed });
  const text = execFileSync('pdftotext', ['-layout', printed, '-'], { encoding: 'utf8' });
  assert.match(text, /000127/);
  assert.match(text, /Cork/);
  assert.doesNotMatch(text, /000128/);
  assert.deepEqual(picks, []);
  assert.deepEqual(readFileSync(source), before);
}
