import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';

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
    for i in [2,3,4]:
        assert sheet['D'+str(i)].value==f'=B{i}*C{i}'
    cached=load_workbook(dest,data_only=True)
    assert cached['Sales']['F2'].value==3.75
    assert [cached['Sales'][f'D{i}'].value for i in [2,3,4]]==[3.75,5,7.5]
`;

export default async function workbookEdit({ page, home, out, post, answer, view, shot, crash }) {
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
    await pane.getByText('Saved', { exact: true }).waitFor();
    await pane.locator('[role=grid]:not([inert])').waitFor();
    await grid.focus();
    await page.keyboard.press('ArrowDown');
    await page.keyboard.press('F2');
    await line.fill('000118');
    await line.press('Tab');
    await at(2, 1).getByText('000118', { exact: true }).waitFor();
    if (source === xlsx) {
      await page.keyboard.press('3');
      await line.press('Enter');
      await at(2, 6).getByText('3.75', { exact: true }).waitFor();
      await page.keyboard.press('Control+z');
      await at(2, 2).getByText('2', { exact: true }).waitFor();
      assert.equal((await at(2, 2).textContent()).trim(), '2');
      await page.keyboard.press('Control+y');
      await at(2, 2).getByText('3', { exact: true }).waitFor();
      await at(2, 2).click();
      await pane.getByRole('group', { name: 'Check.xlsx tools' }).getByRole('button', { name: 'Format', exact: true }).click();
      await button('Bold').click();
      await grid.locator('.cell.current').waitFor();
      await pane.locator('[role=grid]:not([inert])').waitFor();
      await button('Copy appearance').click();
      await at(3, 2).click();
      await button('Paste appearance').click();
      await pane.locator('[role=grid]:not([inert])').waitFor();
      await at(2, 2).click();
      await page.keyboard.press('Shift+ArrowDown');
      await page.keyboard.press('Shift+ArrowDown');
      await button('Highlight once').click();
      await pane.getByLabel('Compare with').fill('3');
      await button('Apply highlights').click();
      await pane.getByText('Highlighted 2 cells.', { exact: false }).waitFor();
      await shot('workbook-highlight');
      await button('Close Format cells').click();
      await at(2, 4).click();
      await page.keyboard.press('=');
      await line.fill('=B2*C2');
      await line.press('Enter');
      await at(2, 4).getByText('3.75', { exact: true }).waitFor();
      await at(2, 4).click();
      await page.keyboard.press('Shift+ArrowDown');
      await page.keyboard.press('Shift+ArrowDown');
      await button('Fill down').click();
      await at(4, 4).getByText('7.5', { exact: true }).waitFor();
      await at(2, 5).click();
      await grid.evaluate((el) => {
        const clipboardData = new DataTransfer();
        clipboardData.setData('text/plain', '=1+2');
        el.dispatchEvent(new ClipboardEvent('paste', { clipboardData, bubbles: true, cancelable: true }));
      });
      await at(2, 5).getByText('=1+2', { exact: true }).waitFor();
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

  // Recovery must survive the loss of both the page and the broker.
  const source = join(home, 'recover.csv');
  writeFileSync(source, 'Code,Amount\n00001,2\n00002,3\n');
  await post('/open', [source]);
  const pane = view().getByRole('region', { name: 'Spreadsheet Studio' });
  const grid = pane.getByRole('grid', { name: 'recover.csv' });
  await pane.locator('[role=grid]:not([inert])').waitFor();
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
}
