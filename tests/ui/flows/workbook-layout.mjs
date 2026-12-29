import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';

export default async function workbookLayout({ page, home, out, post, view, answer, shot }) {
  const source = join(home, 'Year.xlsx'),
    dest = join(out, 'Results.xlsx');
  execFileSync('python3', [
    '-I',
    '-c',
    String.raw`
import sys,openpyxl
b=openpyxl.Workbook()
s=b.active
s.title='January'
s.append(['Status','Count','Note'])
s.append(['Pending',4,'Check'])
s.append(['Accepted',6,'Review'])
s=b.create_sheet('February')
s.append(['Code','Client'])
s.append(['000007','Local'])
b.save(sys.argv[1])`,
    source,
  ]);
  const before = readFileSync(source);
  await page.setViewportSize({ width: 1120, height: 700 });
  await post('/open', [source]);
  const pane = view().getByRole('region', { name: 'Spreadsheet Studio' });
  const grid = pane.getByRole('grid');
  const btn = (name) => pane.getByRole('button', { name, exact: true });
  const press = async (keys) => {
    for (const key of keys) await grid.press(key);
  };
  const layout = pane.getByRole('complementary', { name: 'Workbook layout' });
  // A change shows before the sheet takes the next one.
  const ready = () => pane.locator('[role=grid]:not([inert])').waitFor();
  const apply = async (label) => {
    await ready();
    await btn('Apply to workbook').press('Enter');
    await layout.getByRole('listitem').filter({ hasText: label }).waitFor();
  };
  const choose = async (option) => layout.getByLabel('Layout action').selectOption(option);
  await pane.getByText('Saved', { exact: true }).waitFor();
  await press(['ArrowDown', 'Shift+ArrowDown']);
  // The menus work from the keyboard alone, submenus included.
  const title = (name) => pane.getByRole('group', { name: 'Year.xlsx menus' }).getByRole('button', { name, exact: true });
  const focused = (name) => page.waitForFunction((n) => document.activeElement?.getAttribute('aria-label') === n, name);
  await title('View').focus();
  await page.keyboard.press('ArrowDown');
  await focused('Zoom');
  await page.keyboard.press('ArrowRight');
  await focused('70%');
  await page.keyboard.press('End');
  await page.keyboard.press('Enter');
  assert.equal(await pane.getByLabel('Zoom', { exact: true }).inputValue(), '200');
  await pane.getByLabel('Zoom', { exact: true }).selectOption('100');
  await title('Insert').press('ArrowDown');
  await focused('Insert row above');
  await btn('Dropdown list…').press('Enter');
  const checks = pane.getByRole('complementary', { name: 'Check typed values' });
  await checks.getByLabel('Values, one on each line').fill('Pending\nAccepted');
  await checks.getByRole('button', { name: 'Give each value a colour' }).press('Enter');
  await checks.getByLabel('Colour of Accepted').selectOption('Green');
  await checks.getByRole('button', { name: 'Check these cells' }).press('Enter');
  // The list opens in the cell, and its words have their colours there and in the grid.
  await pane.getByText('Not saved', { exact: true }).waitFor();
  await pane.locator('[role=grid]:not([inert])').waitFor();
  await grid.getByRole('button', { name: 'Choose a value', disabled: false }).waitFor();
  await grid.press('Alt+ArrowDown');
  const values = page.getByRole('group', { name: 'Values', exact: true });
  await values.getByRole('button', { name: 'Accepted' }).waitFor();
  await shot('workbook-list');
  await focused('Pending');
  assert.equal(await values.getByRole('button', { pressed: true }).innerText(), 'Pending');
  await page.keyboard.press('ArrowDown');
  await page.keyboard.press('Enter');
  const cell = grid.locator('.entry').filter({ hasText: 'Accepted' });
  await cell.nth(1).waitFor();
  const fill = (n) => cell.nth(n).evaluate((el) => getComputedStyle(el).backgroundColor);
  assert.deepEqual([await fill(0), await fill(1)], ['rgb(196, 231, 205)', 'rgb(196, 231, 205)']);
  await ready();
  await title('Edit').press('ArrowDown');
  await btn('More workbook changes…').press('Enter');
  await ready();
  await press(['ControlOrMeta+Home', 'ArrowRight', 'ArrowDown', 'Shift+ArrowDown']);
  await choose('colourRule');
  await layout.getByLabel('Compare value').fill('5');
  await apply('Colour rule');
  await choose('freeze');
  await layout.getByLabel('Rows from the top').fill('1');
  await layout.getByLabel('Columns from the left').fill('1');
  await apply('Freeze');
  await shot('workbook-layout');
  // The tabs rest until the change before is done, and a key on a resting one does nothing.
  await pane.getByRole('tab', { name: 'February', disabled: false }).press('Enter');
  await grid.getByText('000007', { exact: true }).waitFor();
  // The first rows show before the sheet can be changed.
  await pane.getByRole('button', { name: 'Save a copy', exact: true, disabled: false }).waitFor();
  await press(['ArrowDown', '0']);
  const line = pane.getByLabel('Value or formula', { exact: true });
  await line.pressSequentially('00008');
  await line.press('Enter');
  await grid.getByText('000008', { exact: true }).waitFor();
  await answer(dest);
  await grid.press('ControlOrMeta+s');
  await pane.getByText('Saved a checked workbook copy.', { exact: false }).waitFor();
  assert.deepEqual(readFileSync(source), before);
  execFileSync('python3', [
    '-I',
    '-c',
    String.raw`
import sys,openpyxl
b=openpyxl.load_workbook(sys.argv[1])
s=b['January']
assert s['A2'].value=='Accepted'
assert s.freeze_panes=='B2',s.freeze_panes
rules=s.data_validations.dataValidation
assert len(rules)==1 and str(rules[0].sqref)=='A2:A3' and rules[0].formula1=='"Pending,Accepted"'
assert len(s.conditional_formatting['B2:B3'])==1
assert b['February']['A2'].value=='000008'
assert b['February']['B2'].value=='Local'`,
    dest,
  ]);
  // A workbook can exceed the normal writer's budget even with small worksheets.
  const large = join(home, 'Year with attachment.xlsx');
  const copy = join(out, 'Both months.xlsx');
  execFileSync('python3', [
    '-I',
    '-c',
    String.raw`
import shutil,sys,zipfile
shutil.copyfile(sys.argv[1],sys.argv[2])
with zipfile.ZipFile(sys.argv[2],'a') as z:
    with z.open('xl/media/opaque.bin','w') as f:
        for i in range(32):
            f.write(bytes([i])*(1<<20))
`,
    source,
    large,
  ]);
  const original = readFileSync(large);
  await post('/open', [large]);
  await pane.getByRole('heading', { name: 'Year with attachment.xlsx' }).waitFor();
  await pane.getByText('Saved', { exact: true }).waitFor();
  await press(['ControlOrMeta+Home', 'ArrowDown', 'A']);
  await line.pressSequentially('ccepted');
  await line.press('Enter');
  await grid.locator('[aria-rowindex="3"]').getByText('Accepted', { exact: true }).waitFor();
  await pane.getByRole('tab', { name: 'February', disabled: false }).press('Enter');
  await grid.getByText('000007', { exact: true }).waitFor();
  // The first rows show before the sheet can be changed.
  await pane.getByRole('button', { name: 'Save a copy', exact: true, disabled: false }).waitFor();
  await press(['ControlOrMeta+Home', 'ArrowDown', '0']);
  await line.pressSequentially('00009');
  await line.press('Enter');
  await grid.getByText('000009', { exact: true }).waitFor({ timeout: 8000 });
  await answer(copy);
  await grid.press('ControlOrMeta+s');
  await pane.getByText('Saved a checked workbook copy.', { exact: false }).waitFor({ timeout: 20000 });
  assert.deepEqual(readFileSync(large), original);
  execFileSync('python3', [
    '-I',
    '-c',
    String.raw`
from zipfile import ZipFile
from openpyxl import load_workbook
import sys
a,b=sys.argv[1:]
book=load_workbook(b)
assert book['January']['A2'].value=='Accepted' and book['January']['B2'].value==4
assert book['February']['A2'].value=='000009' and book['February']['B2'].value=='Local'
with ZipFile(a) as src, ZipFile(b) as dst:
    assert sorted(src.namelist())==sorted(dst.namelist())
    for name in src.namelist():
        if name not in ['xl/workbook.xml','xl/worksheets/sheet1.xml','xl/worksheets/sheet2.xml']:
            assert src.read(name)==dst.read(name),name
`,
    large,
    copy,
  ]);
}
