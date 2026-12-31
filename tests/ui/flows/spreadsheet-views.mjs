import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';

const make = `
import sys, datetime, openpyxl
b = openpyxl.Workbook(); s = b.active; s.title = 'Orders'
s.append(['City', 'Amount', 'Day'])
for i in range(40):
    s.append([['Rome', 'Berlin', 'Cork'][i % 3], (i * 7) % 50, datetime.date(2024, 1 + i % 4, 1 + i % 28)])
b.save(sys.argv[1])
`;
/** The saved copy, read by another program and against what the format asks for. */
const check = `
import sys, zipfile, openpyxl
import xml.etree.ElementTree as E
a, b = (openpyxl.load_workbook(p)['Orders'] for p in sys.argv[1:3])
assert [[c.value for c in r] for r in a.rows] == [[c.value for c in r] for r in b.rows]
assert b.auto_filter.ref == 'A1:C41', b.auto_filter.ref
assert not any(d.hidden for d in b.row_dimensions.values())
z = zipfile.ZipFile(sys.argv[2])
n = '{http://schemas.microsoft.com/office/spreadsheetml/2019/namedsheetviews}'
x = '{http://schemas.openxmlformats.org/spreadsheetml/2006/main}'
part = 'xl/namedSheetViews/namedSheetView1.xml'
assert ('/' + part, 'application/vnd.ms-excel.namedsheetviews+xml') in [(o.get('PartName'), o.get('ContentType')) for o in E.fromstring(z.read('[Content_Types].xml'))]
rels = [r for name in z.namelist() if name.startswith('xl/worksheets/_rels/') for r in E.fromstring(z.read(name))]
assert [r.get('Target') for r in rels if r.get('Type') == 'http://schemas.microsoft.com/office/2019/04/relationships/namedSheetView'] == ['../namedSheetViews/namedSheetView1.xml']
root = E.fromstring(z.read(part))
assert [v.get('name') for v in root] == ['Berlin first'], [v.get('name') for v in root]
f = root[0].find(n + 'nsvFilter')
sheet = E.fromstring(z.read('xl/worksheets/sheet1.xml')).find(x + 'autoFilter')
assert f.get('filterId') == sheet.get('{http://schemas.microsoft.com/office/spreadsheetml/2014/revision}uid')
assert [c.get('val') for c in f.iter(x + 'filter')] == ['Berlin']
assert [(c.get('ref'), c.get('descending')) for c in f.iter(n + 'sortCondition')] == [('A2:A41', '1'), ('B2:B41', '1')]
`;
export default async function spreadsheetViews({ page, home, out, post, press, answer, shot, view }) {
  await page.setViewportSize({ width: 1440, height: 900 });
  const pane = view().getByRole('region', { name: 'Spreadsheet Studio' }),
    rows = (n) => pane.locator(`[role="grid"][aria-rowcount="${n}"]`).waitFor(),
    menu = () => pane.getByRole('button', { name: 'Saved views', exact: true }).click(),
    pick = (name) => page.getByRole('group', { name: 'Saved views' }).getByRole('button', { name }).click(),
    dialog = page.getByRole('dialog'),
    accept = (name) => dialog.getByRole('button', { name, exact: true }).click();
  async function filter(column, value) {
    await press('Filter ' + column);
    const panel = pane.getByRole('complementary', { name: 'Filter' });
    await panel
      .getByLabel('Value', { exact: true })
      .selectOption(value)
      .catch(() => panel.getByLabel('Value', { exact: true }).fill(value));
    await press('Apply filter');
  }
  const source = join(home, 'Orders.xlsx');
  execFileSync('python3', ['-I', '-c', make, source]);
  const before = readFileSync(source);
  await post('/open', [source]);
  await pane.getByText('Saved', { exact: true }).waitFor();
  await filter('City', 'Berlin');
  await rows(15);
  await press('Sort descending');
  await menu();
  await shot('views-menu');
  await pick('Save this view…');
  await dialog.getByText('Kept in the workbook when you save a copy.', { exact: false }).waitFor();
  await dialog.getByLabel('Name of the view').fill('Berlin');
  await shot('views-save');
  await accept('Save view');
  await pane.getByText('“Berlin” is in the workbook.', { exact: false }).waitFor();
  await rows(15);
  await menu();
  await pick('All rows');
  // Without a filter 50 empty rows follow the data.
  await rows(42 + 50);
  await menu();
  await pick('Berlin');
  await rows(15);
  // The order becomes that of the amounts, and the view takes it over.
  await press('Original order');
  await rows(42 + 50);
  await menu();
  await pick('Berlin');
  await rows(15);
  await menu();
  await pick(/Rename/);
  await dialog.getByLabel('Name of the view').fill('Berlin first');
  await accept('Rename');
  await pane.getByRole('button', { name: 'Saved views', exact: true }).getByText('Berlin first').waitFor();
  await pane.locator('[role=gridcell]').filter({ hasText: /^\d+$/ }).nth(2).click();
  await press('Filter');
  // Excel can't sort numbers as texts, and a refusal says so.
  await press('Sort descending');
  await menu();
  await pick(/Change/);
  await pane.getByText('Excel sorts numbers and texts of one column in another way', { exact: false }).waitFor();
  await pane.getByLabel('Sort as numbers').check();
  await press('Sort descending');
  await menu();
  await pick(/Change/);
  await pane.getByText('“Berlin first” is in the workbook.', { exact: false }).waitFor();
  for (const [width, height] of [
    [1024, 640],
    [1440, 900],
  ]) {
    await page.setViewportSize({ width, height });
    await menu();
    await shot(`views-${width}`);
    await page.keyboard.press('Escape');
  }
  const copy = join(out, 'Orders copy.xlsx');
  await answer(copy);
  await press('Save a copy');
  await pane.getByText('Saved', { exact: true }).waitFor();
  execFileSync('python3', ['-I', '-c', check, source, copy], { stdio: 'pipe' });
  assert.deepEqual(readFileSync(source), before);

  // A text file has no place for views, so they stay on this computer and are there the next time.
  const list = join(home, 'Visits.csv'),
    text = 'City,Guests\nRome,4\nBerlin,2\nRome,1\n';
  writeFileSync(list, text);
  await post('/open', [list]);
  await pane.getByText('Saved', { exact: true }).waitFor();
  await filter('City', 'Rome');
  await rows(4);
  await press('Data');
  await press('Save this view…');
  await dialog.getByText('Kept on this computer and not in the file', { exact: false }).waitFor();
  await shot('views-computer');
  await dialog.getByLabel('Name of the view').fill('Only Rome');
  await accept('Save view');
  await pane.getByText('“Only Rome” is saved on this computer.').waitFor();
  await page.reload();
  await post('/open', [list]);
  await pane.getByText('Saved', { exact: true }).waitFor();
  await rows(5 + 50);
  await menu();
  await pick('Only Rome');
  await rows(4);
  await menu();
  await pick(/Delete/);
  await accept('Delete');
  await pane.getByText('“Only Rome” was deleted.', { exact: false }).waitFor();
  assert.equal(readFileSync(list, 'utf8'), text);
}
