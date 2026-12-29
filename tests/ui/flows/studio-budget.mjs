import { execFileSync } from 'node:child_process';
import { join } from 'node:path';
import assert from 'node:assert/strict';
import { readFileSync, writeFileSync } from 'node:fs';

export default async function studioBudget({ page, tool, view, answer, out, shot, post, menu }) {
  await page.setViewportSize({ width: 1024, height: 640 });
  await tool('Spreadsheet Studio');
  const enter = async (label) => view().getByRole('button', { name: label, exact: true }).press('Enter');
  await enter('New spreadsheet');
  const grid = view().getByRole('grid');
  const ready = async () => view().locator('[role=grid]:not([inert])').waitFor();
  const cell = (r, c) =>
    grid.locator('[aria-rowindex="' + (r + 1) + '"] [role=gridcell][aria-colindex="' + (c + 1) + '"]');
  const line = view().getByLabel('Value or formula', { exact: true });
  await view().getByText('Saved', { exact: true }).waitFor();
  await ready();
  await grid.focus();
  async function type(r, c, text, result = text) {
    await ready();
    await grid.press('ControlOrMeta+Home');
    for (let i = 1; i < r; i++) await grid.press('ArrowDown');
    for (let j = 1; j < c; j++) await grid.press('ArrowRight');
    await grid.press('F2');
    await view().locator('textarea[aria-label="Value or formula"]:not([readonly])').waitFor();
    await line.press('ControlOrMeta+a');
    await page.keyboard.type(text);
    await line.press('Enter');
    await cell(r, c).getByText(result, { exact: true }).waitFor();
  }
  await type(1, 1, 'Budget');
  await type(1, 2, 'Amount');
  await type(2, 1, 'Income');
  await type(2, 2, '2000');
  await type(3, 1, 'Rent');
  await type(3, 2, '900');
  await type(4, 1, 'Bills');
  await type(4, 2, '250');
  await type(5, 1, 'Left');
  await type(5, 2, '=B2-SUM(B3:B4)', '850');
  await ready();
  assert.equal(
    await view()
      .getByText(/Recovery is unavailable/)
      .count(),
    0,
  );
  assert.equal(
    await cell(2, 2)
      .locator('.entry')
      .evaluate((el) => getComputedStyle(el).textAlign),
    'right',
  );
  assert.ok(
    await cell(1, 1)
      .locator('.entry')
      .evaluate((el) => el.scrollWidth <= el.clientWidth),
  );
  for (const [width, height] of [[900, 600], [1440, 900], [1920, 1080], [1024, 640]]) {
    await page.setViewportSize({ width, height });
    const tools = view().locator('.studio-head .commands');
    const measure = () => tools.evaluate((el) => [el.clientWidth, el.scrollWidth]);
    let [available, used] = await measure();
    // The tools are arranged again just after the window changed.
    for (let i = 0; i < 40 && used > available + 1; i++) {
      await page.waitForTimeout(50);
      [available, used] = await measure();
    }
    assert.ok(used <= available + 1, 'Sheet tools fit at ' + width + ' (' + used + ' in ' + available + ')');
  }
  await shot('budget');
  const book = join(out, 'Budget.xlsx');
  await answer(book);
  await grid.press('ControlOrMeta+s');
  await view().getByText('Saved a checked workbook copy.', { exact: false }).waitFor({ timeout: 60000 });
  execFileSync('python3', [
    '-I',
    '-c',
    'import sys,openpyxl; f=sys.argv[1]; assert openpyxl.load_workbook(f,data_only=True).active["B5"].value==850; assert openpyxl.load_workbook(f).active["B5"].value=="=B2-SUM(B3:B4)"',
    book,
  ]);
  await grid.press('ControlOrMeta+Home');
  await grid.press('Shift+ArrowRight');
  for (let i = 0; i < 4; i++) await grid.press('Shift+ArrowDown');
  await menu('File', 'Export…');
  const dialog = page.getByRole('dialog', { name: 'Export spreadsheet' });
  await dialog.getByLabel(/^Rows/).press('s');
  await dialog.getByLabel(/^Format/).press('j');
  const json = join(out, 'Budget.json');
  await answer(json);
  await dialog.getByRole('button', { name: 'Save export' }).press('Enter');
  await dialog.waitFor({ state: 'hidden' });
  const result = JSON.parse(readFileSync(json, 'utf8'));
  assert.equal(result.length, 5);
  assert.deepEqual(result[4], ['Left', '850']);

  const raw = join(out, 'Visits.csv');
  const rows = 'Campus,Jan,Feb\nCork,1,2\nCork.,2,3\n';
  writeFileSync(raw, rows);
  await post('/open', [raw]);
  await view().getByRole('heading', { name: 'Visits.csv' }).waitFor();
  await ready();
  await menu('Data', 'Clean');
  const shape = view().locator('.shape');
  await shape.locator('summary').press('Enter');
  assert.equal(await shape.getByLabel('Match or keep').inputValue(), 'Campus');
  await enter('Add step');
  await enter('Preview steps');
  await shape.getByText('2 result rows', { exact: false }).waitFor();
  assert.equal(await shape.getByRole('cell', { name: 'Cork', exact: true }).count(), 2);
  const clean = join(out, 'Visits-clean.csv');
  await answer(clean);
  await enter('Save clean copy');
  await shape.getByText('Saved a clean CSV copy.').waitFor();
  assert.equal(readFileSync(clean, 'utf8').replace(/\r\n/g, '\n').trim(), '"Campus","Jan","Feb"\n"Cork","1","2"\n"Cork","2","3"');
  assert.equal(readFileSync(raw, 'utf8'), rows);
}
