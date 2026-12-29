import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { readFileSync, writeFileSync } from 'node:fs';
import { basename, join } from 'node:path';

const fixture = String.raw`
from openpyxl import Workbook
from openpyxl.chart import BarChart, Reference
from zipfile import ZipFile, ZIP_DEFLATED
import sys
book=Workbook()
sheet=book.active
sheet.title='Sales'
sheet.append(['Code','Qty','Unit price','Amount','Memo','Existing'])
sheet.append(['000009',2,1.25,None,'','=B2*C2'])
sheet.append(['000010',4,1.25,None,'untouched',''])
sheet.append(['000011',6,1.25,None,'unchanged',''])
sheet.column_dimensions['E'].width=24
archive=book.create_sheet('Archive')
archive['A1']='Original wording'
chart=BarChart()
chart.add_data(Reference(sheet,min_col=2,min_row=1,max_row=4),titles_from_data=True)
archive.add_chart(chart,'B3')
archive.sheet_state='hidden'
from io import BytesIO
buf=BytesIO()
book.save(buf)
with ZipFile(buf) as src, ZipFile(sys.argv[1],'w',ZIP_DEFLATED) as dst:
    for name in src.namelist():
        data=src.read(name)
        if name=='xl/worksheets/sheet1.xml':
            data=data.replace(b'<f>B2*C2</f><v></v>',b'<f>B2*C2</f><v>2.5</v>')
            assert b'<v>2.5</v>' in data
        dst.writestr(name,data)
# An inert binary marker exercises exact preservation of an unrelated package part.
with ZipFile(sys.argv[1]) as src, ZipFile(sys.argv[2],'w',ZIP_DEFLATED) as dst:
    for name in src.namelist():
        data=src.read(name)
        if name=='[Content_Types].xml':
            data=data.replace(b'application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml',b'application/vnd.ms-excel.sheet.macroEnabled.main+xml').replace(b'</Types>',b'<Override PartName="/xl/vbaProject.bin" ContentType="application/vnd.ms-office.vbaProject"/></Types>')
        if name=='xl/_rels/workbook.xml.rels':
            data=data.replace(b'</Relationships>',b'<Relationship Type="http://schemas.microsoft.com/office/2006/relationships/vbaProject" Target="vbaProject.bin" Id="rId900"/></Relationships>')
        dst.writestr(name,data)
    dst.writestr('xl/vbaProject.bin',b'Inert synthetic marker, no executable code.')
`;
const verify = String.raw`
import sys
from openpyxl import load_workbook
from zipfile import ZipFile
source,dest=sys.argv[1:]
macro=dest.endswith('.xlsm')
with ZipFile(source) as a, ZipFile(dest) as b:
    for part in ['xl/charts/chart1.xml','xl/worksheets/sheet2.xml']+(['xl/vbaProject.bin'] if macro else []):
        assert a.read(part)==b.read(part), part
book=load_workbook(dest,keep_vba=macro)
sheet=book['Sales']
assert sheet['A2'].value=='000118' and sheet['A2'].data_type=='s'
assert sheet['F2'].value=='=B2*C2'
assert book['Archive'].sheet_state=='hidden'
assert book['Archive']['A1'].value=='Original wording'
if not macro:
    assert sheet['B2'].value==3
    assert sheet['B2'].font.bold
    assert sheet['B3'].font.bold and sheet['B3'].value==4
    assert sheet['B2'].fill.patternType is None
    for pos in ('B3','B4'):
        assert sheet[pos].fill.patternType=='solid'
        assert sheet[pos].fill.fgColor.rgb.upper()=='FFF3BC61'
    assert sheet['E2'].data_type=='s' and sheet['E2'].value=='=1+2'
    assert '€' in sheet['C2'].number_format and sheet['C2'].number_format.endswith('0.00'),sheet['C2'].number_format
    assert sheet['C3'].number_format=='#,##0.0',sheet['C3'].number_format
    assert sheet['C4'].font.underline=='single' and sheet['C4'].alignment.vertical=='center'
    assert sheet['C3'].font.underline is None and [sheet[f'C{i}'].value for i in [2,3,4]]==[1.25]*3
    for i in [2,3,4]:
        assert sheet['D'+str(i)].value==f'=B{i}*C{i}'
    cached=load_workbook(dest,data_only=True)
    assert cached['Sales']['F2'].value==3.75
    assert [cached['Sales'][f'D{i}'].value for i in [2,3,4]]==[3.75,5,7.5]
`;

const months = String.raw`
import sys,openpyxl
b=openpyxl.Workbook()
s=b.active
s.title='January'
s.append(['Visits',5])
s=b.create_sheet('February')
s.append(['Visits',7])
s.append(['Twice','=B1*2'])
s.append(['Before','=January!B1*3'])
b.defined_names['First']=openpyxl.workbook.defined_name.DefinedName('First',attr_text='January!$B$1')
b.save(sys.argv[1])`;
const verifyTabs = String.raw`
import sys,openpyxl
b=openpyxl.load_workbook(sys.argv[1])
assert b.sheetnames==['Spring visits','February','Spring visits copy','Sheet1'],b.sheetnames
assert b['February']['B1'].value==7 and b['February']['B2'].value=='=B1*2'
assert b['February']['B3'].value=="='Spring visits'!B1*3",b['February']['B3'].value
assert b.defined_names['First'].attr_text=="'Spring visits'!$B$1",b.defined_names['First'].attr_text
assert b['Spring visits']['B1'].value==5 and b['Spring visits copy']['B1'].value==5
assert b['Sheet1']['A1'].value is None`;

/** Sheets are named, copied and added from their tabs, and the opened file is in the history. */
async function sheetTabs({ page, home, out, post, answer, view, shot }) {
  const source = join(home, 'Months.xlsx'),
    target = join(out, 'Seasons.xlsx');
  execFileSync('python3', ['-I', '-c', months, source]);
  const bytes = readFileSync(source);
  await post('/open', [source]);
  const pane = view().getByRole('region', { name: 'Spreadsheet Studio' });
  const button = (name) => pane.getByRole('button', { name, exact: true });
  await pane.getByText('Saved', { exact: true }).waitFor();
  const options = async (tab, entry) => {
    await button('Options for ' + tab).click();
    await page
      .getByRole('group', { name: 'Options for ' + tab })
      .getByRole('button', { name: entry, exact: true })
      .click();
  };
  await options('January', 'Rename…');
  const rename = page.getByRole('dialog', { name: 'Rename this sheet' });
  assert.equal(await rename.getByLabel('Sheet name').inputValue(), 'January');
  await rename.getByLabel('Sheet name').fill('Spring visits');
  await rename.getByRole('button', { name: 'Rename', exact: true }).click();
  await pane.getByRole('tab', { name: 'Spring visits', exact: true, selected: true }).waitFor();
  await options('Spring visits', 'Duplicate…');
  await page
    .getByRole('dialog', { name: 'Duplicate this sheet' })
    .getByRole('button', { name: 'Duplicate', exact: true })
    .click();
  await pane.getByRole('tab', { name: 'Spring visits copy', exact: true, selected: true }).waitFor();
  await button('New sheet').click();
  await page.getByRole('dialog', { name: 'New sheet' }).getByRole('button', { name: 'Add sheet', exact: true }).click();
  await pane.getByRole('tab', { name: 'Sheet1', exact: true, selected: true }).waitFor();
  await shot('workbook-tabs');
  await answer(target);
  await button('Save a copy').click();
  await pane.getByText('Saved a checked workbook copy.', { exact: false }).waitFor();
  assert.deepEqual(readFileSync(source), bytes);
  execFileSync('python3', ['-I', '-c', verifyTabs, target]);

  await page.getByRole('button', { name: 'History', exact: true }).click();
  const past = page.locator('.past');
  await past.getByRole('radio', { name: 'Opened' }).click();
  await shot('workbook-history');
  await past.getByRole('button', { name: /^Months\.xlsx/ }).click();
  await pane.getByRole('heading', { name: 'Months.xlsx' }).waitFor();
}

export default async function workbookEdit({ page, home, out, post, answer, view, shot, crash, menu }) {
  const xlsx = join(home, 'Check.xlsx'),
    xlsm = join(home, 'Preserve.xlsm');
  execFileSync('python3', ['-I', '-c', fixture, xlsx, xlsm]);
  await page.setViewportSize({ width: 1024, height: 640 });
  for (const source of [xlsx, xlsm]) {
    const bytes = readFileSync(source);
    const target = join(out, source === xlsx ? 'Copy.xlsx' : 'Copy.xlsm');
    await post('/open', [source]);
    const pane = view().getByRole('region', { name: 'Spreadsheet Studio' });
    const button = (name) => pane.getByRole('button', { name, exact: true });
    const grid = pane.getByRole('grid', { name: 'Sales' });
    const line = pane.getByLabel('Value or formula', { exact: true });
    const at = (r, c) => grid.locator('[aria-rowindex="' + (r + 1) + '"] [role=gridcell][aria-colindex="' + (c + 1) + '"]');
    // The file before says “Saved” too, until this one takes its place.
    await pane.getByRole('heading', { name: basename(source) }).waitFor();
    const ready = () => pane.locator('[role=grid]:not([inert])').waitFor();
    await pane.getByText('Saved', { exact: true }).waitFor();
    await ready();
    await grid.focus();
    await page.keyboard.press('ArrowDown');
    await page.keyboard.press('F2');
    await line.fill('000118');
    await line.press('Tab');
    await at(2, 1).getByText('000118', { exact: true }).waitFor();
    if (source === xlsx) {
      // A new value shows before the grid takes keys again.
      await ready();
      await page.keyboard.press('3');
      await line.press('Enter');
      await at(2, 6).getByText('3.75', { exact: true }).waitFor();
      await ready();
      await page.keyboard.press('Control+z');
      await at(2, 2).getByText('2', { exact: true }).waitFor();
      assert.equal((await at(2, 2).textContent()).trim(), '2');
      await ready();
      await page.keyboard.press('Control+y');
      await at(2, 2).getByText('3', { exact: true }).waitFor();
      await at(2, 2).click();
      await button('Bold').click();
      await grid.locator('.cell.current').waitFor();
      await pane.locator('[role=grid]:not([inert])').waitFor();
      assert.equal(await button('Bold').getAttribute('aria-pressed'), 'true');
      await menu('Format', 'Copy formatting');
      await at(3, 2).click();
      await menu('Format', 'Paste formatting');
      await pane.locator('[role=grid]:not([inert])').waitFor();
      await at(2, 2).click();
      await page.keyboard.press('Shift+ArrowDown');
      await page.keyboard.press('Shift+ArrowDown');
      await menu('Format', 'Highlight cells…');
      await pane.getByLabel('Compare with').fill('3');
      await button('Apply highlights').click();
      await pane.getByText('Highlighted 2 cells.', { exact: false }).waitFor();
      await shot('workbook-highlight');
      await button('Close Highlight cells').click();
      await at(2, 4).click();
      await page.keyboard.press('=');
      await line.fill('=B2*C2');
      await line.press('Enter');
      await at(2, 4).getByText('3.75', { exact: true }).waitFor();
      await at(2, 4).click();
      await page.keyboard.press('Shift+ArrowDown');
      await page.keyboard.press('Shift+ArrowDown');
      await menu('Edit', 'Fill down');
      await at(4, 4).getByText('7.5', { exact: true }).waitFor();
      await at(2, 5).click();
      await grid.evaluate((el) => {
        const clipboardData = new DataTransfer();
        clipboardData.setData('text/plain', '=1+2');
        el.dispatchEvent(new ClipboardEvent('paste', { clipboardData, bubbles: true, cancelable: true }));
      });
      await at(2, 5).getByText('=1+2', { exact: true }).waitFor();
      // Formats change how a number looks, never the number.
      await at(2, 3).click();
      await menu('Format', 'Number', 'Euro · €1,234.00');
      await at(2, 3).getByText('€1.25', { exact: true }).waitFor();
      await at(3, 3).click();
      await button('Show all tools').click();
      await button('Fewer decimals').click();
      await at(3, 3).getByText('1.3', { exact: true }).waitFor();
      await at(4, 3).click();
      await pane.locator('[role=grid]:not([inert])').waitFor();
      await grid.press('ControlOrMeta+u');
      await pane.getByRole('button', { name: 'Underline', pressed: true, exact: true }).waitFor();
      await button('Align up and down').click();
      await page.getByRole('group', { name: 'Align up and down' }).getByRole('button', { name: 'Middle', exact: true }).click();
      await pane.locator('[role=grid]:not([inert])').waitFor();
      await button('Show fewer tools').click();
      await shot('workbook-edit');
    }
    await answer(target);
    await button('Save a copy').click();
    await pane.getByText('Saved a checked workbook copy.', { exact: false }).waitFor();
    assert.deepEqual(readFileSync(source), bytes);
    execFileSync('python3', ['-I', '-c', verify, source, target]);
    // Require cancellation and an exact backup even when the file contains a macro part.
    {
      await button('File').click();
      await button('Replace this file…').click();
      const warning = page.getByRole('dialog', { name: 'Replace this file?' });
      await warning.getByRole('button', { name: 'Cancel' }).click();
      assert.deepEqual(readFileSync(source), bytes);
      await button('File').click();
      await button('Replace this file…').click();
      await answer(source);
      await warning.getByRole('button', { name: 'Replace this file' }).click();
      await pane.getByText('Saved', { exact: true }).waitFor();
      const backup = join(home, source === xlsx ? 'Check (backup).xlsx' : 'Preserve (backup).xlsm');
      assert.deepEqual(readFileSync(backup), bytes);
      execFileSync('python3', ['-I', '-c', verify, backup, source]);
    }
  }

  await sheetTabs({ page, home, out, post, answer, view, shot });

  // Recovery must survive the loss of both the page and the broker.
  const source = join(home, 'recover.csv');
  writeFileSync(source, 'Code,Amount\n00001,2\n00002,3\n');
  await post('/open', [source]);
  const pane = view().getByRole('region', { name: 'Spreadsheet Studio' });
  const grid = pane.getByRole('grid', { name: 'recover.csv' });
  await grid.waitFor();
  await pane.getByText('Saved', { exact: true }).waitFor();
  await grid.focus();
  await page.keyboard.press('ArrowDown');
  await page.keyboard.press('F2');
  const line = pane.getByLabel('Value or formula', { exact: true });
  await line.fill('000118');
  const checkpoint = page.waitForResponse(
    (r) =>
      r.url().endsWith('/call') && r.request().postData()?.includes('sheet.draft') && r.request().postData()?.includes('"save"'),
  );
  await line.press('Tab');
  assert.equal((await checkpoint).status(), 200);
  await crash();
  await post('/open', [source]);
  await page.getByRole('button', { name: 'Restore edits' }).click();
  await grid.getByText('000118', { exact: true }).waitFor();
  const dest = join(out, 'recover.xlsx');
  await answer(dest);
  await pane.getByRole('button', { name: 'Save a copy' }).click();
  await pane.getByText('Saved a checked workbook copy.', { exact: false }).waitFor();
  execFileSync('python3', [
    '-I',
    '-c',
    'import sys,openpyxl;assert openpyxl.load_workbook(sys.argv[1]).active["A2"].value=="000118"',
    dest,
  ]);

  // Two sheets that lead to each other come back together.
  const two = join(home, 'Two sheets.xlsx');
  execFileSync('python3', [
    '-I',
    '-c',
    `import sys,openpyxl
book=openpyxl.Workbook(); one=book.active; one.title='Plan'; more=book.create_sheet('Sum')
for r in range(1,5): one.append([r*10])
more['A1']='=Plan!A2'; more['A3']='End'; book.save(sys.argv[1])`,
    two,
  ]);
  await post('/open', [two]);
  const both = view().getByRole('region', { name: 'Spreadsheet Studio' });
  const cells = (name) => both.getByRole('grid', { name, exact: true });
  // The rows of a sheet show before it takes keys.
  const ready = async () => {
    await both.getByText('Opening…', { exact: true }).waitFor({ state: 'hidden' });
    await both.locator('[role=grid]:not([inert])').waitFor();
  };
  const type = async (name, text) => {
    await cells(name).waitFor();
    await ready();
    await cells(name).focus();
    await page.keyboard.press('ArrowDown');
    await page.keyboard.type(text);
    await page.keyboard.press('Enter');
    await cells(name).getByText(text, { exact: true }).waitFor();
  };
  const kept = (what) =>
    page.waitForResponse(
      (r) => r.url().endsWith('/call') && [what, 'sheet.draft', '"save"'].every((w) => r.request().postData()?.includes(w)),
    );
  await type('Plan', '4711');
  await menu('Insert', 'Insert row above');
  await cells('Plan').getByText('4711', { exact: true }).waitFor();
  await both.getByRole('tab', { name: 'Sum', exact: true }).click();
  await type('Sum', '99');
  // The copy is taken a moment after the last change.
  assert.equal((await kept('"book"')).status(), 200);
  await crash();
  await post('/open', [two]);
  await page.getByRole('button', { name: 'Restore edits' }).click();
  await cells('Plan').getByText('4711', { exact: true }).waitFor();
  await both.getByRole('tab', { name: 'Sum', exact: true }).click();
  await cells('Sum').getByText('99', { exact: true }).waitFor();
  const last = join(out, 'Two sheets.xlsx');
  await answer(last);
  await both.getByRole('button', { name: 'Save a copy' }).click();
  await both.getByText('Saved a checked workbook copy.', { exact: false }).waitFor();
  execFileSync('python3', [
    '-I',
    '-c',
    `import sys,openpyxl
book=openpyxl.load_workbook(sys.argv[1]); at=[r for r in range(1,6) if book['Plan'].cell(r,1).value==4711]
assert at and book['Sum']['A1'].value==f"=Plan!A{at[0]}", (at,book['Sum']['A1'].value)
assert book['Sum']['A2'].value==99`,
    last,
  ]);
}
