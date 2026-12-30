import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { createServer } from 'node:http';
import { join } from 'node:path';

// Only the worker should see the complete reply. Use rows with leading zeroes
// so a silent conversion to a numeric column is visible at either end.
export default async function answerSheet({ page, view, tool, menu, press, shot, answer, out, drop }) {
  const size = process.env.FF_MILLION_ROWS === '1' ? 1000000 : 30000;
  const chunk = Array.from({length: 10000}, (_,i) =>
    JSON.stringify({code: String(i+1).padStart(8, '0'), qty: i+1})).join(',');
  const body = '[' + Array(size / 10000).fill(chunk).join(',') + ']';
  const server = createServer((req,res) => {
    if (req.url === '/nested') {
      res.writeHead(200, { 'Content-Type': 'application/json', Connection: 'close' });
      return res.end('{"data":{"items":[{"sku":"00123","id":9007199254740993,"amount":12.50,"token":"synthetic-private","code":"private-auth-code"},{"sku":"00456","id":3,"amount":6}]}}');
    }
    if (req.url === '/people') {
      res.writeHead(200, { 'Content-Type': 'text/csv', Connection: 'close' });
      return res.end('name,password,code\r\nLily,hunter2,007\r\nAnna,,012\r\n');
    }
    if (req.url !== '/records') return res.writeHead(404).end();
    res.writeHead(200, { 'Content-Type': 'application/json', 'Content-Length': Buffer.byteLength(body), Connection: 'close' });
    res.end(body);
  });
  const calls = [], lengths = [];
  const measure = r => {
    if (!r.url().endsWith('/call')) return;
    const cmd = r.request().postDataJSON();
    if (cmd.do === 'apiStudio' || cmd.kind?.startsWith('table.')) {
      calls.push(cmd.ask?.act ?? cmd.kind);
      lengths.push(r.body().then(b => b.length));
    }
  };
  page.on('response', measure);
  await new Promise(resolve => server.listen(0, '127.0.0.1', resolve));
  try {
    await tool('Developer Tools');
    await view().getByRole('tab', {name:/API Studio/}).click();
    await view().getByRole('button',{name:'New project',exact:true}).click();
    await view().getByLabel('Address', {exact:true}).fill('http://127.0.0.1:' + server.address().port + '/records');
    await press('Send request');
    await view().getByRole('button',{name:'Send to',exact:true}).click({timeout:60000});
    const start = Date.now();
    await page.getByRole('dialog',{name:'Send to'}).getByRole('button',{name:'Spreadsheet Studio'}).click();
    const grid = view().getByRole('grid').first();
    await grid.getByText('00000001',{exact:true}).first().waitFor({timeout:120000});
    await view().getByText(size.toLocaleString('en-US') + ' rows',{exact:true}).waitFor({timeout:60000});
    await grid.press('ControlOrMeta+End');
    await grid.getByText('00010000',{exact:true}).first().waitFor();
    assert.ok(calls.includes('sheet') && calls.includes('table.window'));
    // Nobody waits for later answers, and the page may close while one is read.
    page.off('response', measure);
    const largest = Math.max(...await Promise.all(lengths));
    console.log('API to spreadsheet', size, 'rows in ms', Date.now()-start, 'largest message in bytes', largest);
    assert.ok(largest < 1000000 && largest < body.length);
    await shot('answer-sheet');

    // The sheet is a plain file, so a password in the answer does not get there.
    await page.locator('nav[aria-label="Open work"] .tab').first().locator('button').first().click();
    await view().getByLabel('Address', {exact:true}).fill('http://127.0.0.1:' + server.address().port + '/people');
    await press('Send request');
    await view().getByText('Lily,hunter2', {exact:false}).first().waitFor();
    await view().getByRole('button',{name:'Send to',exact:true}).click();
    await page.getByRole('dialog',{name:'Send to'}).getByRole('button',{name:'Spreadsheet Studio'}).click();
    await page.getByText('Secret values are covered').first().waitFor();
    const people = view().getByRole('grid').first();
    await people.getByText('Lily',{exact:true}).first().waitFor({timeout:60000});
    await people.getByText('007',{exact:true}).first().waitFor();
    assert.equal(await people.getByText('(masked)').count(), 1);
    assert.equal(await people.getByText('hunter2').count(), 0);
    await shot('answer-sheet-covered');

    await page.locator('nav[aria-label="Open work"] .tab').first().locator('button').first().click();
    const switchTo = (name) => view().getByRole('tab', { name }).click();
    const input = view().getByLabel('Input JSON', { exact: true });
    await menu('File', 'Back to Developer Tools');
    await input.fill('{"draft":true}');
    await switchTo(/API Studio/);
    await view().getByLabel('Address', { exact: true }).fill('http://127.0.0.1:' + server.address().port + '/nested');
    await press('Send request');
    await view().getByText('synthetic-private', { exact: false }).first().waitFor();
    await press('Open in JSON Studio');
    await press('Keep current input');
    await menu('File', 'Back to Developer Tools');
    assert.equal(await input.inputValue(), '{"draft":true}');
    await switchTo(/API Studio/);
    await press('Open in JSON Studio');
    await press('Replace input');
    const safe = await input.inputValue();
    assert.doesNotMatch(safe, /synthetic-private|private-auth-code/);
    assert.match(safe, /00123/);
    assert.match(safe, /9007199254740993/);
    assert.ok((await page.getByText('Secret values are covered').count()) <= 1);
    await switchTo(/^Table$/);
    const lists = view().getByLabel('List of records');
    const items = lists.locator('option').filter({ hasText: /items/ });
    await lists.selectOption(await items.getAttribute('value'));
    await view().getByLabel('Filter rows').fill('00123');
    await view().getByRole('cell', { name: '00123' }).waitFor();
    await shot('nested-json');
    await press('Open in Spreadsheet Studio');
    await grid.getByText('00123', { exact: true }).first().waitFor();
    await grid.press('ControlOrMeta+Home');
    await grid.press('ArrowDown');
    await grid.press('ArrowRight');
    await grid.press('ArrowRight');
    await grid.press('ArrowDown');
    await page.keyboard.type('=SUM(C2:C2)');
    await page.keyboard.press('Enter');
    await grid.getByText('12.5', { exact: true }).first().waitFor();
    const copy = join(out, 'Typed.xlsx');
    await answer(copy);
    await press('Save a copy');
    await view().getByText('Saved', { exact: true }).first().waitFor();
    execFileSync('python3', ['-I', '-c', `
import sys, openpyxl, zipfile
sheet = openpyxl.load_workbook(sys.argv[1], data_only=True).active
assert sheet['A2'].value == '00123' and sheet['B2'].value == '9007199254740993'
assert sheet['C2'].value == 12.5 and sheet['C3'].value == 12.5
assert sheet['A3'].value is None and 'masked' in sheet['D2'].value
with zipfile.ZipFile(sys.argv[1]) as book:
    assert all(b'synthetic-private' not in book.read(name) for name in book.namelist())
`, copy]);
    await shot('nested-sheet');
    await drop(copy);
    await view().getByRole('heading', { name: 'Typed.xlsx', exact: true }).waitFor();
    await grid.getByText('9007199254740993', { exact: true }).first().waitFor();
    assert.equal(await grid.getByText('synthetic-private').count(), 0);
  } finally {
    server.close();
  }
}
