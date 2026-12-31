import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { readFileSync } from 'node:fs';
import { basename, join } from 'node:path';

const make = String.raw`
import sys, zipfile, datetime
from openpyxl import Workbook
home = sys.argv[1]
rows = [['Code','Item','Count']] + [[f'{n:04}', f'Thing {n}', n * 10] for n in range(1, 5)]
open(home + '/Stock.csv', 'w').write('\n'.join(','.join(map(str, r)) for r in rows) + '\n')
def book(path):
    w = Workbook(); s = w.active; s.title = 'Stock'
    for r in rows: s.append(r)
    s['E1'] = 'Total'; s['E2'] = '=SUM(C2:C5)'
    w.create_sheet('More')['A1'] = 1
    w.save(path)
book(home + '/Stock.xlsx')
book(home + '/small.xlsx')
# A second sheet of 33 MB, so the workbook is written while it is read.
with zipfile.ZipFile(home + '/small.xlsx') as a, zipfile.ZipFile(home + '/Large.xlsx', 'w', zipfile.ZIP_DEFLATED) as b:
    for name in a.namelist():
        data = a.read(name)
        if name.endswith('sheet2.xml'): data = data.replace(b'<sheetData>', b'<sheetData>' + b' ' * (33 << 20))
        b.writestr(name, data)
def cell(v):
    kind = f'office:value-type="float" office:value="{v}"' if isinstance(v, int) else 'office:value-type="string"'
    return f'<table:table-cell {kind}><text:p>{v}</text:p></table:table-cell>'
names = ''.join(f' xmlns:{n}="urn:oasis:names:tc:opendocument:xmlns:{n}:1.0"' for n in ('office', 'table', 'text'))
body = ''.join('<table:table-row>' + ''.join(map(cell, r)) + '</table:table-row>' for r in rows)
kind = 'application/vnd.oasis.opendocument.spreadsheet'
with zipfile.ZipFile(home + '/Stock.ods', 'w') as z:
    z.writestr('mimetype', kind)
    z.writestr('content.xml', f'<office:document-content{names} office:version="1.3"><office:body><office:spreadsheet><table:table table:name="Stock">{body}</table:table></office:spreadsheet></office:body></office:document-content>')
    z.writestr('META-INF/manifest.xml', f'<manifest:manifest xmlns:manifest="urn:oasis:names:tc:opendocument:xmlns:manifest:1.0"><manifest:file-entry manifest:full-path="/" manifest:media-type="{kind}"/><manifest:file-entry manifest:full-path="content.xml" manifest:media-type="text/xml"/></manifest:manifest>')
`;
const read = String.raw`
import json, sys
from openpyxl import load_workbook
s = load_workbook(sys.argv[1]).worksheets[0]
# Reading the rows makes the missing cells, so they are counted before.
stored = len(s._cells)
print(json.dumps({'rows': [[c.value for c in r] for r in s.iter_rows()], 'stored': stored}, default=str))
`;
const python = (code, ...args) => execFileSync('python3', ['-I', '-c', code, ...args], { encoding: 'utf8' });

/** Rows and a column are typed after the data of every kind of file. Nothing that was there or was typed is lost. */
export default async function spreadsheetBelow({ page, home, out, post, view, answer, shot }) {
  python(make, home);
  await page.setViewportSize({ width: 1024, height: 640 });
  for (const name of ['Stock.xlsx', 'Stock.ods', 'Stock.csv', 'Large.xlsx']) {
    const source = join(home, name),
      before = readFileSync(source);
    // The two workbooks have a total beside their data, so their first free column is a later one.
    const wide = name.endsWith('.xlsx') ? 5 : 3;
    await post('/open', [source]);
    const pane = view().getByRole('region', { name: 'Spreadsheet Studio' });
    await pane.getByText(name, { exact: true }).first().waitFor();
    await pane.getByRole('button', { name: 'Save a copy', exact: true, disabled: false }).waitFor({ timeout: 60000 });
    const grid = pane.locator('[role=grid]:not([inert])');
    const line = pane.getByLabel('Value or formula', { exact: true });
    const at = (row, column) => grid.locator(`[aria-rowindex="${row + 1}"] [aria-colindex="${column + 1}"]`);
    const type = async (row, column, text, key = 'Enter') => {
      await grid.press(text[0]);
      await line.fill(text);
      await line.press(key);
      await at(row, column).getByText(text, { exact: true }).waitFor();
      await grid.waitFor();
    };
    await pane.getByText('4 rows', { exact: true }).waitFor();
    assert.ok(Number(await grid.getAttribute('aria-rowcount')) >= 1 + 5 + 50, name);
    assert.ok(Number(await grid.getAttribute('aria-colcount')) >= 1 + wide + 10, name);
    await grid.press('ControlOrMeta+End');
    await grid.press('Home');
    // The last row of the data, and then three more without a look at the screen.
    await type(5, 1, 'last');
    for (const [i, text] of ['0005', '0006', '0007'].entries()) await type(6 + i, 1, text);
    await pane.getByText('7 rows', { exact: true }).waitFor();
    await grid.press('ControlOrMeta+Home');
    await grid.press('End');
    await grid.press('ArrowRight');
    await type(1, wide + 1, 'Shelf');
    await type(2, wide + 1, 'B4');
    await shot('spreadsheet-below-' + basename(name).replace('.', '-'));

    // The empty cell further down is reached by its address, and what is pasted there stays in its place.
    await grid.press('ControlOrMeta+g');
    const go = page.getByRole('dialog').first();
    await go.locator('input').first().fill('B70');
    await go.locator('input').first().press('Enter');
    await go.waitFor({ state: 'hidden' });
    await type(70, 2, 'far below');
    await pane.getByText('8 rows', { exact: true }).waitFor();
    await grid.press('ControlOrMeta+z');
    await pane.getByText('7 rows', { exact: true }).waitFor();

    const dest = join(out, name.replace('.', '-') + '.xlsx');
    await answer(dest);
    await pane.getByRole('button', { name: 'Save a copy', exact: true }).click();
    await pane.getByText('Saved a checked workbook copy.', { exact: false }).waitFor({ timeout: 60000 });
    const { rows, stored } = JSON.parse(python(read, dest));
    assert.deepEqual(readFileSync(source), before);
    assert.equal(rows.length, 8, name);
    assert.deepEqual(
      rows.map((r) => r[0]),
      ['Code', '0001', '0002', '0003', 'last', '0005', '0006', '0007'],
    );
    assert.deepEqual(
      rows.slice(1, 5).map((r) => [r[1], Number(r[2])]),
      [1, 2, 3, 4].map((n) => ['Thing ' + n, n * 10]),
    );
    assert.deepEqual([rows[0][wide], rows[1][wide]], ['Shelf', 'B4']);
    // 15 cells of the file, 2 of the total, 3 new codes and 2 new cells beside. Empty ones are not written.
    assert.equal(stored, (wide === 5 ? 17 : 15) + 5, name);

    // Undo ends with the sheet as it was in the file.
    const undo = pane.getByRole('button', { name: 'Undo', exact: true });
    for (let i = 0; i < 6; i++) {
      await grid.press('ControlOrMeta+z');
      await grid.waitFor();
    }
    await pane.getByText('4 rows', { exact: true }).waitFor();
    if (await undo.count()) assert.equal(await undo.first().isDisabled(), true, name);
    await grid.press('ControlOrMeta+Home');
    await at(5, 1).getByText('0004', { exact: true }).waitFor();
  }
}
