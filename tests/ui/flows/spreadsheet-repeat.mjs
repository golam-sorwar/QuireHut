import assert from 'node:assert/strict';
import { readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';

export default async function spreadsheetRepeat({ page, home, out, post, press, menu, answer, view, shot }) {
  await page.setViewportSize({ width: 1024, height: 640 });
  const first = join(home, 'January.csv'),
    second = join(home, 'February.csv');
  const old = 'Order,Customer\n000127,Alex   Bell\n000128,Bo Li\n000129,Jin Ko\n';
  const next = 'Order,Customer\n000127,Alex  Bell\n000128,Bo   Li\n000129,Jin Yu\n';
  writeFileSync(first, old);
  writeFileSync(second, next);
  await post('/open', [first]);
  await view().getByText('Saved', { exact: true }).waitFor();
  await menu('Data', 'Clean');
  const panel = view().getByRole('complementary', { name: 'Clean' });
  await panel.getByLabel('Action', { exact: true }).selectOption('spaces');
  await panel.getByLabel('Column', { exact: true }).selectOption('Customer');
  await press('Preview changes');
  await press('Apply 1 change');
  const profile = join(out, 'month-steps.json');
  await answer(profile);
  await press('Save steps');
  await panel.getByText('Steps saved.').waitFor();
  await answer(second);
  await press('Use on another file');
  await press('Match columns');
  await view().getByLabel('Identifies a row, mapping 1', { exact: true }).check();
  await press('Compare tables');
  const review = view().getByRole('tabpanel', { name: 'Review differences' });
  await review.getByText('3/3 · 3/3', { exact: true }).waitFor();
  assert.equal(await review.locator('.stat').filter({ hasText: 'Changed' }).getByRole('strong').innerText(), '1');
  await shot('spreadsheet-repeat');
  await press('Back to sheet');
  await view().getByRole('gridcell', { name: 'Alex Bell', exact: true }).waitFor();
  assert.equal(readFileSync(first, 'utf8'), old);
  assert.equal(readFileSync(second, 'utf8'), next);
}
