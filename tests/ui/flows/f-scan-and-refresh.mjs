import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { writeFileSync } from 'node:fs';
import { createServer } from 'node:http';
import { join } from 'node:path';

const table = [
  ['Item name', 'Delivery place', 'Unit price'],
  ['Red tea cup', 'North Garden Shop', '12.50'],
  ['Large blue lamp', 'Old Town Hall', '148.00'],
  ['Wooden chair', '', '39.95'],
  ['Paper lantern set', 'River Street Market', '7.25'],
];
/** A picture-only page with a title, a table with several words in a cell and a page number. */
const scan = `
import json,sys
from PIL import Image,ImageDraw,ImageFont
page=Image.new('RGB',(1654,2339),'white'); d=ImageDraw.Draw(page)
face=lambda size: ImageFont.load_default(size)
d.text((160,200),'Order list for the spring fair',20,font=face(48))
for r,row in enumerate(json.loads(sys.argv[2])):
    for x,text in zip((160,700,1250),row): d.text((x,360+r*84),text,20,font=face(36))
d.text((760,2100),'Page 7',20,font=face(36))
page.save(sys.argv[1],resolution=200)
`;

/** A checked table goes from a scan to a document and a sheet and back again. A sheet gets new rows after a review. */
export default async function scanAndRefresh({ page, view, home, post, tool, choose, press, menu, answer, shot }) {
  const dialog = () => page.getByRole('dialog', { name: 'Send to' });
  const send = async (to) => {
    await view().getByRole('button', { name: 'Send to', exact: true }).click();
    await dialog().getByRole('button', { name: to }).first().click();
  };
  const paper = join(home, 'Order list.pdf');
  execFileSync('python3', ['-I', '-c', scan, paper, JSON.stringify(table)]);
  await tool('Review recognised text');
  await choose(paper);
  await press('Read the first page');
  const word = view().getByRole('textbox', { name: 'Text of this word' });
  await view().getByText(/unchecked word/).first().waitFor({ timeout: 60000 });
  for (let i = 0; i < 40 && !(await view().getByText(/none uncertain/).count()); i++) {
    await word.press('Enter');
    await page.waitForTimeout(60);
  }
  await view().getByLabel('Copy this page as').selectOption('table');
  const preview = view().getByRole('region', { name: 'Table preview' });
  const read = async () => ({
    head: await preview.locator('th bdi').allInnerTexts(),
    body: await preview.locator('tbody tr').evaluateAll((all) => all.map((r) => [...r.querySelectorAll('bdi')].map((c) => c.textContent))),
  });
  const seen = await read();
  assert.deepEqual([seen.head, ...seen.body], table, 'The words are grouped into the cells of the scan');
  await view().getByText(/Not in the table: Order list.*Page 7/).waitFor();
  await preview.getByLabel('Use numbers in column 3').check();
  const checkedBox = view().getByLabel('I checked this copy against the scan');
  await checkedBox.check();
  await shot('scan-table');

  await send(/^Document Studio/);
  const place = view().getByLabel('Row 2, column 2', { exact: true });
  await place.waitFor();
  assert.equal(await place.inputValue(), 'North Garden Shop');
  const undo = page.getByRole('button', { name: /^Undo sending Order list\.pdf, page 1 to / });
  await undo.click();
  // A document that was only sent is an unsaved copy, so closing it asks first.
  await page.getByRole('button', { name: 'Discard', exact: true }).click();
  await preview.waitFor();
  assert.equal(await undo.count(), 0);

  await send(/^Spreadsheet Studio/);
  await view().getByRole('gridcell').filter({ hasText: /^North Garden Shop$/ }).first().waitFor();
  await shot('scan-sheet');
  await page.getByRole('button', { name: /^Back to / }).click();
  await preview.waitFor();
  await view().getByText('Page 1 of 1').waitFor();

  // ---- new rows for a sheet ----
  const file = join(home, 'Stock.csv');
  writeFileSync(file, 'Code,Name,Count\n0001,Notebook,4\n0002,Ruler,9\n');
  await post('/open', [file]);
  const cell = (text) => view().getByRole('gridcell').filter({ hasText: new RegExp(`^${text}$`) }).first();
  await cell('Ruler').waitFor();
  const panel = view().getByRole('complementary', { name: 'Refresh data' });
  await menu('Data', 'Refresh data…');
  const news = join(home, 'New rows.csv');
  writeFileSync(news, 'Name,Code,Count\nNotebook,0001,5\nRuler,0002,9\n');
  await answer(news);
  await panel.getByRole('button', { name: 'Choose a file with new rows' }).click();
  await panel.getByText('1 cell differs').waitFor();
  assert.equal(await cell('5').count(), 0, 'Nothing changes before Apply');
  await shot('sheet-refresh');
  await panel.getByRole('button', { name: 'Apply', exact: true }).click();
  await cell('5').waitFor();
  await cell('0001').waitFor();
  await panel.getByText('Earlier values (1)').click();
  await panel.getByRole('button', { name: 'Compare and go back' }).click();
  await panel.getByRole('button', { name: 'Go back', exact: true }).click();
  await cell('4').waitFor();

  // Only the person's own Send reaches the server. The sheet, and its review, never do.
  let asked = 0;
  const server = createServer((_, res) => {
    asked++;
    res.writeHead(200, { 'Content-Type': 'application/json', Connection: 'close' });
    res.end('[{"Code":"0001","Name":"Notebook","Count":6,"token":"synthetic-private"},{"Code":"0002","Name":"Ruler","Count":9}]');
  });
  await new Promise((ready) => server.listen(0, '127.0.0.1', ready));
  try {
    await panel.getByRole('button', { name: 'Open API Studio' }).click();
    await view().getByRole('button', { name: 'New project', exact: true }).click();
    await view().getByLabel('Address', { exact: true }).fill(`http://127.0.0.1:${server.address().port}/stock`);
    assert.equal(asked, 0, 'Opening the request sends nothing');
    await press('Send request');
    await view().getByRole('button', { name: 'Send to', exact: true }).waitFor();
    await send(/^Update “Stock\.csv”/);
    await panel.getByText('1 cell differs').waitFor();
    await panel.getByText(/left out: token/).waitFor();
    assert.equal(await page.getByText('synthetic-private').filter({ visible: true }).count(), 0);
    await panel.getByRole('button', { name: 'Apply', exact: true }).click();
    await cell('6').waitFor();
    assert.equal(asked, 1);
    await shot('sheet-refresh-answer');
  } finally {
    server.close();
  }
}
