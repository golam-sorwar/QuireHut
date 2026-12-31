import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';

/** A workbook that has a slicer of Excel already, in the parts that Excel uses for a table. */
const make = `
import sys, io, zipfile, openpyxl
from openpyxl.worksheet.table import Table
b = openpyxl.Workbook(); s = b.active; s.title = 'Orders'
s.append(['City', 'State', 'Amount', 'Order'])
for i in range(40):
    s.append([['Rome', 'Berlin', 'Cork'][i % 3], ['Open', 'Paid'][i % 5 == 0 or i % 3 == 2], (i * 7) % 50, 'Order %d' % (i + 1)])
s.add_table(Table(displayName='Orders1', ref='A1:D41'))
raw = io.BytesIO(); b.save(raw)
z = zipfile.ZipFile(raw); out = zipfile.ZipFile(sys.argv[1], 'w', zipfile.ZIP_DEFLATED)
main = 'http://schemas.openxmlformats.org/spreadsheetml/2006/main'
x14 = 'http://schemas.microsoft.com/office/spreadsheetml/2009/9/main'
x15 = 'http://schemas.microsoft.com/office/spreadsheetml/2010/11/main'
r = 'http://schemas.openxmlformats.org/officeDocument/2006/relationships'
rel = 'http://schemas.microsoft.com/office/2007/relationships/'
more = {
    'xl/slicers/slicer1.xml': f'<slicers xmlns="{x14}"><slicer name="City" cache="Slicer_City" caption="City" rowHeight="241300"/></slicers>',
    'xl/slicerCaches/slicerCache1.xml': f'<slicerCacheDefinition xmlns="{x14}" name="Slicer_City" sourceName="City"><extLst><ext uri="{{2F2917AC-EB37-4324-AD4E-5DD8C200BD13}}" xmlns:x15="{x15}"><x15:tableSlicerCache tableId="1" column="1"/></ext></extLst></slicerCacheDefinition>',
}
for name in z.namelist():
    t = z.read(name)
    def put(a, b):
        global t
        assert a in t, (name, a)
        t = t.replace(a, b, 1)
    if name == '[Content_Types].xml':
        put(b'</Types>', b'<Override PartName="/xl/slicers/slicer1.xml" ContentType="application/vnd.ms-excel.slicer+xml"/><Override PartName="/xl/slicerCaches/slicerCache1.xml" ContentType="application/vnd.ms-excel.slicerCache+xml"/></Types>')
    elif name == 'xl/_rels/workbook.xml.rels':
        put(b'</Relationships>', f'<Relationship Id="rId90" Type="{rel}slicerCache" Target="slicerCaches/slicerCache1.xml"/></Relationships>'.encode())
    elif name == 'xl/worksheets/_rels/sheet1.xml.rels':
        put(b'</Relationships>', f'<Relationship Id="rId90" Type="{rel}slicer" Target="../slicers/slicer1.xml"/></Relationships>'.encode())
    elif name == 'xl/workbook.xml':
        put(b'</workbook>', f'<extLst><ext uri="{{46BE6895-7355-4a93-B00E-2C351335B9C9}}" xmlns:x15="{x15}"><x15:slicerCaches xmlns:x14="{x14}"><x14:slicerCache r:id="rId90" xmlns:r="{r}"/></x15:slicerCaches></ext></extLst></workbook>'.encode())
    elif name == 'xl/worksheets/sheet1.xml':
        put(b'</worksheet>', f'<extLst><ext uri="{{3A4CF648-6AED-40f4-86FF-DC5316D8AED3}}" xmlns:x15="{x15}"><x14:slicerList xmlns:x14="{x14}"><x14:slicer r:id="rId90" xmlns:r="{r}"/></x14:slicerList></ext></extLst></worksheet>'.encode())
    out.writestr(name, t)
for name, t in more.items():
    out.writestr(name, t)
out.close()
openpyxl.load_workbook(sys.argv[1])
`;
/** The slicer of Excel is still there, ours is not, and one cell is another. */
const check = `
import sys, zipfile, openpyxl
import warnings; warnings.simplefilter('ignore')
a, b = (openpyxl.load_workbook(p)['Orders'] for p in sys.argv[1:3])
other = [(c.coordinate, d.value) for r, q in zip(a.rows, b.rows) for c, d in zip(r, q) if c.value != d.value]
assert other == [('D2', 'Changed')], other
assert not any(d.hidden for d in b.row_dimensions.values())
x, y = (zipfile.ZipFile(p) for p in sys.argv[1:3])
parts = lambda z: sorted(n for n in z.namelist() if 'slicer' in n.lower())
assert len(parts(x)) == 2 and parts(x) == parts(y), parts(y)
assert all(x.read(n) == y.read(n) for n in parts(x))
for name, ext in (('xl/workbook.xml', b'x14:slicerCache '), ('xl/worksheets/sheet1.xml', b'x14:slicer '), ('xl/worksheets/_rels/sheet1.xml.rels', b'slicer1.xml'), ('xl/_rels/workbook.xml.rels', b'slicerCache1.xml'), ('[Content_Types].xml', b'ms-excel.slicerCache')):
    assert x.read(name).count(ext) == y.read(name).count(ext) == 1, name
`;
export default async function spreadsheetSlicers({ page, home, out, post, press, answer, shot, view }) {
  await page.setViewportSize({ width: 1440, height: 900 });
  const pane = view().getByRole('region', { name: 'Spreadsheet Studio' }),
    rows = (n) => pane.locator(`[role="grid"][aria-rowcount="${n}"]`).waitFor(),
    strip = pane.getByRole('complementary', { name: 'Slicers' }),
    card = (name) => strip.getByRole('group', { name: 'Slicer ' + name, exact: true }),
    value = (column, name) => card(column).getByRole('button', { name: new RegExp(`^${name}, `) }),
    total = (n) => pane.locator('tfoot td').last().getByText(n, { exact: true }).waitFor();
  const source = join(home, 'Orders.xlsx');
  execFileSync('python3', ['-I', '-c', make, source]);
  const before = readFileSync(source);
  await post('/open', [source]);
  await pane.getByText('Saved', { exact: true }).waitFor();
  await pane
    .locator('[role=gridcell]')
    .filter({ hasText: /^Rome$/ })
    .first()
    .click();
  await press('Data');
  await press('Slicer for this column');
  await value('City', 'Rome').waitFor();
  await strip.getByLabel('Add a slicer').selectOption({ label: 'State' });
  await value('State', 'Open').waitFor();

  // One click filters. The other slicer counts what is left and shows a value without rows pale.
  await value('City', 'Cork').click();
  await rows(15);
  await card('State').getByRole('button', { name: 'Open, 0 rows' }).waitFor();
  assert.equal(await value('City', 'Cork').getAttribute('aria-pressed'), 'true');
  assert.match(await value('State', 'Open').getAttribute('class'), /pale/);
  await page.waitForFunction(() => document.activeElement?.getAttribute('aria-label')?.startsWith('Cork'));
  await shot('slicers-one');

  // The summary and its chart follow.
  await pane.locator('button[title=Summary]').click();
  await pane.getByLabel('Summary values').selectOption({ label: 'Amount' });
  await pane.getByLabel('Calculation', { exact: true }).selectOption('count');
  await total('13');
  await value('City', 'Rome').click({ modifiers: ['ControlOrMeta'] });
  await rows(29);
  await total('27');
  for (const [width, height] of [
    [1024, 640],
    [1440, 900],
  ]) {
    await page.setViewportSize({ width, height });
    await shot(`slicers-${width}`);
  }
  // Without a key: the switch keeps what was chosen.
  await card('City').getByRole('button', { name: 'Choose several in City' }).click();
  await value('City', 'Rome').press('Enter');
  await rows(15);
  await value('City', 'Berlin').press('Space');
  await rows(28);
  await card('City').getByRole('button', { name: 'Show all of City' }).click();
  // Without a filter 50 empty rows follow the data.
  await rows(42 + 50);
  await total('40');

  // Many values come with a search field.
  await strip.getByLabel('Add a slicer').selectOption({ label: 'Order' });
  await strip.getByLabel('Search in Order').fill('order 17');
  await value('Order', 'Order 17').click();
  await rows(3);
  await shot('slicers-search');
  await card('Order').getByRole('button', { name: 'Close slicer Order' }).click();
  await rows(42 + 50);

  // The file gets the changed cell and no slicer of ours. The one of Excel stays.
  await pane
    .locator('[role=gridcell]')
    .filter({ hasText: /^Order 1$/ })
    .first()
    .click();
  await page.keyboard.type('Changed');
  await page.keyboard.press('Enter');
  await pane.getByText('Changed', { exact: true }).first().waitFor();
  const copy = join(out, 'Orders copy.xlsx');
  await answer(copy);
  await press('Save a copy');
  await pane.getByText('Saved', { exact: true }).waitFor();
  execFileSync('python3', ['-I', '-c', check, source, copy], { stdio: 'pipe' });
  assert.deepEqual(readFileSync(source), before);
}
