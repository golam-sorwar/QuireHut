import assert from 'node:assert/strict';
import { createServer } from 'node:http';

// Only the worker should see the complete reply. Use rows with leading zeroes
// so a silent conversion to a numeric column is visible at either end.
export default async function answerSheet({ page, view, tool, press, shot }) {
  const size = process.env.FF_MILLION_ROWS === '1' ? 1000000 : 30000;
  const chunk = Array.from({length: 10000}, (_,i) =>
    JSON.stringify({code: String(i+1).padStart(8, '0'), qty: i+1})).join(',');
  const body = '[' + Array(size / 10000).fill(chunk).join(',') + ']';
  const server = createServer((req,res) => {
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
  } finally {
    server.close();
  }
}
