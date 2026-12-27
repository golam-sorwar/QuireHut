import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { closeSync, createReadStream, openSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';

// Make the same groups at both sizes without building a million strings at once.
// The first four records are excluded so formulas must use new row addresses.
function orders(path, count) {
  const expected = createHash('sha256');
  const file = openSync(path, 'wx');
  let block = 'Order,Campus,Status,Qty,Price,Month,Notes\n',
    cents = 0;
  const flush = () => {
    writeFileSync(file, block);
    expected.update(block);
    block = '';
  };
  try {
    for (let i = 0; i < count; i++) {
      const qty = (i % 5) + 1,
        visible = (i & 4) !== 0;
      const note = i === 4 ? '"=SUM(1,2)"' : 'Example order for checking the visible rows in the exported workbook';
      block +=
        [
          String(i + 1).padStart(8, '0'),
          i % 2 ? 'Dublin' : 'Cork',
          i & 2 ? 'open' : 'paid',
          qty,
          '1.25',
          visible ? 'January' : 'February',
          note,
        ].join(',') + '\n';
      if (visible) cents += qty * 125;
      if (block.length >= 256 * 1024) flush();
    }
    flush();
  } finally {
    closeSync(file);
  }
  return { digest: expected.digest('hex'), total: cents / 100 };
}

// Independently read the formulas and cached values. Stream every result cell as
// well so the million-row run checks the whole column with bounded memory.
const check = String.raw`
import re,sys,zipfile
from openpyxl import load_workbook
path=sys.argv[1]
count=int(sys.argv[2])
for cached in [False, True]:
    book=load_workbook(path,read_only=True,data_only=cached)
    sheet=book.active
    assert sheet.max_row==count+1 and sheet.max_column==8, sheet.dimensions
    rows=sheet.iter_rows(max_row=17)
    assert [cell.value for cell in next(rows)]==['Order','Campus','Status','Qty','Price','Month','Notes','Amount']
    for dest,cells in enumerate(rows,2):
        i=dest-2
        source=(i//4)*8+4+i%4
        assert cells[0].value==str(source+1).zfill(8)
        assert cells[0].data_type=='s'
        assert cells[3].data_type=='n' and cells[3].value==source%5+1
        assert cells[4].data_type=='n' and cells[4].value==1.25
        assert cells[5].value=='January'
        if dest==2:
            assert cells[6].data_type=='s' and cells[6].value=='=SUM(1,2)'
        if cached:
            assert cells[7].value==(source%5+1)*1.25
        else:
            assert cells[7].data_type=='f'
            assert cells[7].value==f'=ROUND(D{dest}*E{dest},2)',cells[7].value
    book.close()
seen=0
total=0
expr=re.compile(rb'<f>ROUND\(D(\d+)\*E(\d+),2\)</f><v>([^<]+)</v>')
with zipfile.ZipFile(path) as book, book.open('xl/worksheets/sheet1.xml') as stream:
    tail=b''
    while chunk:=stream.read(1<<20):
        data=tail+chunk
        split=data.rfind(b'</row>')
        if split==-1:
            tail=data
            assert len(tail)<2<<20
            continue
        tail=data[split+6:]
        for formula in expr.finditer(data,0,split):
            dest=seen+2
            assert int(formula[1])==dest and int(formula[2])==dest
            source=(seen//4)*8+4+seen%4
            n=float(formula[3])
            assert n==(source%5+1)*1.25
            total+=n
            seen+=1
assert seen==count,seen
assert total==float(sys.argv[3]),total
`;

export default async function spreadsheetCalculate({ page, home, out, post, press, answer, view, shot }) {
  const count = process.env.FF_MILLION_ROWS === '1' ? 1_000_000 : 8_000;
  const timeout = count > 8000 ? 300_000 : 30_000;
  const source = join(home, 'Amounts.csv');
  const target = join(out, 'Amounts-calculated.xlsx');
  const expected = orders(source, count);
  await page.setViewportSize({ width: 1440, height: 900 });
  const start = Date.now();
  await post('/open', [source]);
  const pane = view().getByRole('region', { name: 'Spreadsheet Studio' });
  await pane.getByText('Read only', { exact: true }).waitFor({ timeout });
  const loaded = Date.now();
  await press('Filter Month');
  const filter = pane.getByRole('complementary', { name: 'Filter' });
  await filter.getByLabel('Value', { exact: true }).fill('January');
  await press('Apply filter');
  await pane.locator('[role="grid"][aria-rowcount="' + (count / 2 + 2) + '"]').waitFor({ timeout });
  await press('Summary');
  const panel = pane.getByRole('complementary', { name: 'Summary' });
  await panel.getByLabel('Summary values', { exact: true }).selectOption('-1');
  await panel.getByLabel('New column name').fill('Amount');
  await panel.getByLabel(/Formula for row/).fill('=ROUND(D2*E2, 2)');
  const begin = Date.now();
  await panel.getByRole('button', { name: 'Calculate column', exact: true }).click();
  const total = panel.locator('tfoot td').last();
  await total.waitFor({ timeout });
  const calculated = Date.now();
  assert.equal(Number(await total.getAttribute('title')), expected.total);
  await panel.getByRole('img').waitFor();
  await shot('spreadsheet-calculate');
  await answer(target);
  const saving = Date.now();
  await panel.getByRole('button', { name: 'Save as Excel', exact: true }).click();
  await panel.getByText('Saved a checked Excel copy.', { exact: true }).waitFor({ timeout });
  const saved = Date.now();
  execFileSync('python3', ['-I', '-c', check, target, String(count / 2), String(expected.total)]);
  const digest = createHash('sha256');
  for await (const data of createReadStream(source)) digest.update(data);
  assert.equal(digest.digest('hex'), expected.digest);
  console.log('Spreadsheet calculation timings in ms', {
    inputRows: count,
    outputRows: count / 2,
    open: loaded - start,
    calculateAndSummarize: calculated - begin,
    saveAndVerify: saved - saving,
  });
}
