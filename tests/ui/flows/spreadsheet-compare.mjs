import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { root } from '../app.mjs';

export default async function spreadsheetCompare({ page, home, post, view, press, answer, shot, menu }) {
  execFileSync('python3', ['-I', join(root, 'tests/fixtures/features/make.py'), home]);
  const source = join(home, 'orders.xlsx');
  const before = readFileSync(source);
  const register = join(home, 'register.csv');
  writeFileSync(register, 'Order,Campus\n000207,Cork\n000211,Dublin\n');
  await post('/open', [source]);
  await press('Use row 3');
  await press('Filter Campus');
  await view().getByLabel('Value', { exact: true }).selectOption('Cork');
  await press('Apply filter');
  const count = view().getByText('24 of 86 rows', { exact: true });
  await count.waitFor();
  const grid = view().getByRole('grid');
  for (const key of ['ControlOrMeta+End', 'Home', 'ArrowUp', 'Shift+ArrowDown', 'Shift+ArrowRight'])
    await page.keyboard.press(key);
  const address = view().getByText('A84:B88', { exact: true });
  await address.waitFor();
  const position = await grid.evaluate((el) => el.scrollTop);
  assert.ok(position > 0);
  await menu('Data', 'Compare two files');
  await view().getByText('2 rows · 2 columns').waitFor();
  await press('Use these cells');
  await answer(register);
  await press('Choose second file');
  await press('Match columns');
  await view().getByLabel('Identifies a row, mapping 1', { exact: true }).check();
  await press('Compare tables');
  const result = view().getByRole('tabpanel', { name: 'Review differences' });
  await result.getByText('2/2 · 2/2', { exact: true }).waitFor();
  assert.equal(await result.locator('.stat').filter({ hasText: 'Changed' }).getByRole('strong').innerText(), '1');
  await shot('spreadsheet-compare');
  await press('Back to sheet');
  await count.waitFor();
  await address.waitFor();
  assert.equal(await view().getByRole('tab', { name: 'Orders', selected: true }).count(), 1);
  assert.equal(await grid.evaluate((el) => el === document.activeElement), true);
  assert.equal(await grid.evaluate((el) => el.scrollTop), position);
  assert.deepEqual(readFileSync(source), before);
}
