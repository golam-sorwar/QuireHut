import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';

/** A list from a text file gets boxes to tick. The saved workbook keeps them, and a ticked cell counts in a formula. */
export default async function spreadsheetTicks({ page, home, out, post, view, answer, shot }) {
  const source = join(home, 'Packing.csv'),
    dest = join(out, 'Packing.xlsx');
  writeFileSync(source, 'Item,Packed,Total\nPassport,,\nTickets,,\nCharger,,\nBook,,\n');
  const before = readFileSync(source);
  await page.setViewportSize({ width: 1120, height: 700 });
  await post('/open', [source]);
  const pane = view().getByRole('region', { name: 'Spreadsheet Studio' });
  const grid = pane.getByRole('grid');
  const boxes = grid.getByRole('checkbox');
  const ticks = () => boxes.evaluateAll((all) => all.map((b) => b.getAttribute('aria-checked') === 'true'));
  const until = async (wanted) => {
    for (let i = 0; i < 100 && String(await ticks()) !== String(wanted); i++) await page.waitForTimeout(50);
    assert.deepEqual(await ticks(), wanted);
    await pane.locator('[role=grid]:not([inert])').waitFor();
  };
  const menu = async (name, item) => {
    await pane
      .getByRole('group', { name: /menus$/ })
      .getByRole('button', { name, exact: true })
      .click();
    await page.getByRole('button', { name: item, exact: true }).last().click();
  };
  await pane.getByRole('button', { name: 'Save a copy', exact: true, disabled: false }).waitFor();
  await grid.press('ControlOrMeta+Home');
  for (const key of ['ArrowDown', 'ArrowRight', 'Shift+ArrowDown', 'Shift+ArrowDown', 'Shift+ArrowDown']) await grid.press(key);
  await menu('Insert', 'Tick boxes');
  await until([false, false, false, false]);
  // Space ticks all that are selected. A click changes one.
  await grid.press('Space');
  await until([true, true, true, true]);
  await boxes.nth(1).click();
  await until([true, false, true, true]);
  await shot('spreadsheet-ticks');
  await grid.press('ControlOrMeta+z');
  await until([true, true, true, true]);
  await grid.press('ControlOrMeta+y');
  await until([true, false, true, true]);
  // An empty cell below counts them.
  await grid.press('ControlOrMeta+Home');
  for (const key of ['ArrowRight', 'ArrowRight', 'ArrowDown', 'F2']) await grid.press(key);
  const line = pane.getByLabel('Value or formula', { exact: true });
  await line.fill('=COUNTIF(B2:B5,TRUE)');
  await line.press('Enter');
  await grid.getByRole('gridcell').filter({ hasText: /^3$/ }).waitFor();
  await answer(dest);
  await pane.getByRole('button', { name: 'Save a copy', exact: true }).click();
  await pane.getByText('Saved', { exact: true }).waitFor();
  const found = execFileSync(
    'python3',
    [
      '-I',
      '-c',
      String.raw`
import sys,openpyxl,zipfile
s=openpyxl.load_workbook(sys.argv[1]).active
print([s.cell(r,2).value for r in range(2,6)],s['C2'].value)
print('Checkbox' in zipfile.ZipFile(sys.argv[1]).read('xl/featurePropertyBag/featurePropertyBag.xml').decode())`,
      dest,
    ],
    { encoding: 'utf8' },
  );
  assert.equal(found.trim(), '[True, False, True, True] =COUNTIF(B2:B5,TRUE)\nTrue');
  assert.deepEqual(readFileSync(source), before);
  await post('/open', [dest]);
  // The tab of the first file has the same boxes.
  await pane.getByText('Packing.xlsx', { exact: true }).waitFor();
  await boxes.nth(3).waitFor();
  await until([true, false, true, true]);
}
