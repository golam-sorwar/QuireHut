import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { appendFileSync, readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';

// Only count workers descended from this test harness. RSS includes shared
// pages. These are point-in-time samples, not an operating-system peak.
function memory() {
  try {
    const rows = execFileSync('ps', ['-axo', 'pid=,ppid=,rss=,comm='], { encoding: 'utf8' })
      .trim()
      .split('\n')
      .map((line) => line.trim().split(/\s+/));
    const harness = rows
      .filter(([, parent, , ...cmd]) => Number(parent) === process.pid && /ff-harness$/.test(cmd.join(' ')))
      .map(([id]) => id);
    const workers = rows.filter(
      ([, parent, , ...cmd]) => harness.includes(parent) && /quirehut-worker$/.test(cmd.join(' ')),
    );
    if (!workers.length) return null;
    return {
      workerCount: workers.length,
      workerRssMiB: Math.round(workers.reduce((sum, row) => sum + Number(row[2]), 0) / 1024),
    };
  } catch {
    return null;
  }
}

export default async function workbookMillion({ page, home, out, post, answer, view, shot }) {
  const source = join(home, 'million.csv'),
    destination = join(out, 'checked.xlsx');
  const batch =
    Array.from({ length: 10000 }, (_, i) => String(i + 1).padStart(6, '0') + ',' + (i % 97)).join('\n') + '\n';
  writeFileSync(source, 'Code,Qty\n');
  for (let i = 0; i < 100; i++) appendFileSync(source, batch);
  const original = readFileSync(source);
  const transfers = [],
    events = [];
  page.on('request', (req) => {
    if (!req.url().endsWith('/call')) return;
    const data = req.postDataJSON();
    if (data.do === 'runTool') transfers.push(data);
  });
  const record = (step, start) => events.push({ step, ms: Date.now() - start, ...memory() });
  await page.setViewportSize({ width: 1024, height: 640 });
  const opening = Date.now();
  await post('/open', [source]);
  const pane = view().getByRole('region', { name: 'Spreadsheet Studio' });
  const grid = pane.getByRole('grid', { name: 'million.csv' });
  await grid.getByText('000001', { exact: true }).first().waitFor({ timeout: 60000 });
  record('First cells', opening);
  await pane.getByText('1,000,000 rows', { exact: true }).waitFor({ timeout: 120000 });
  record('Open', opening);
  await grid.press('ControlOrMeta+End');
  await grid.press('Home');
  const last = grid.locator('[aria-rowindex="1000002"] [aria-colindex="2"]');
  await last.getByText('010000', { exact: true }).waitFor();
  const editStart = Date.now();
  await grid.press('0');
  const line = pane.getByLabel('Value or formula', { exact: true });
  await line.pressSequentially('00981');
  await line.press('Enter');
  await last.getByText('000981', { exact: true }).waitFor();
  await pane.getByText('Not saved', { exact: true }).waitFor();
  record('Edit row 1,000,001', editStart);
  // The new value shows before the grid takes keys again.
  await pane.locator('[role=grid]:not([inert])').waitFor();
  const undoStart = Date.now();
  await grid.press('ControlOrMeta+z');
  await last.getByText('010000', { exact: true }).waitFor();
  await pane.getByText('Saved', { exact: true }).waitFor();
  record('Undo', undoStart);
  const redoStart = Date.now();
  await grid.press('ControlOrMeta+Shift+z');
  await last.getByText('000981', { exact: true }).waitFor();
  record('Redo', redoStart);
  await shot('workbook-million-edited');
  await answer(destination);
  const saveStart = Date.now();
  await grid.press('ControlOrMeta+s');
  await pane.getByText('Saved a checked workbook copy.', { exact: false }).waitFor({ timeout: 240000 });
  record('Save and verify XLSX', saveStart);
  console.log('Workbook timings and combined RSS of this harness’s workers', JSON.stringify(events));
  assert.deepEqual(readFileSync(source), original);
  assert.equal(transfers.filter((t) => t.kind === 'table.change').length, 1);
  assert.deepEqual(transfers.find((t) => t.kind === 'table.change').params.edits, [
    { row: 1000001, column: 1, kind: 'text', value: '000981' },
  ]);
  assert.ok(transfers.every((t) => !['sheet.content', 'data.import', 'sheet.plain'].includes(t.kind)));
  assert.ok(
    transfers
      .filter((t) => t.kind === 'table.window')
      .every((t) => t.params.rows.length <= 512 && t.params.columns.length <= 256),
  );
  assert.equal(transfers.filter((t) => t.kind === 'table.save').length, 1);
  execFileSync('python3', [
    '-I',
    '-c',
    String.raw`
import sys
from openpyxl import load_workbook
from zipfile import ZipFile
with ZipFile(sys.argv[1]) as archive:
    assert archive.testzip() is None
book=load_workbook(sys.argv[1],read_only=True)
sheet=book.active
assert sheet.max_row==1000001
assert sheet.max_column==2
for i,row in enumerate(sheet.iter_rows(values_only=True)):
    if i==0:
        assert row==('Code','Qty')
    else:
        code='000981' if i==1000000 else str((i-1)%10000+1).zfill(6)
        assert row[0]==code and int(row[1])==(i-1)%10000%97, (i,row)
assert i==1000000
book.close()`,
    destination,
  ]);
}
