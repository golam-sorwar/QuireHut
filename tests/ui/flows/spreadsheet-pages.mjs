import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';

const run = (program, ...args) => execFileSync(program, args, { encoding: 'utf8' }).trim();
const python = (code, ...files) => run('python3', '-I', '-c', code, ...files);

/** The pages of a workbook are set while they are seen: breaks are dragged, the first page has its own header. */
export default async function spreadsheetPages({ page, home, out, post, view, answer, shot }) {
  const source = join(home, 'Trip.xlsx'),
    dest = join(out, 'Trip pages.xlsx');
  python(
    String.raw`
import sys,openpyxl
from openpyxl.comments import Comment
b=openpyxl.Workbook(); s=b.active; s.title='Costs'
s.append(['Item','Price','Note'])
for i in range(1,31): s.append(['Item %d'%i,i,'x'])
s['B4'].comment=Comment('Ask Kim about it','Me')
s.page_setup.paperSize=9
t=b.create_sheet('Route')
t.append(['Stop','Day']); t.append(['Cork',1]); t.append(['Galway',2])
t.page_setup.orientation='landscape'; t.page_setup.paperSize=9
b.create_sheet('Private').sheet_state='hidden'
b['Private'].append(['not printed'])
b.save(sys.argv[1])`,
    source,
  );
  const before = readFileSync(source);
  await page.setViewportSize({ width: 1024, height: 640 });
  await post('/open', [source]);
  const pane = view().getByRole('region', { name: 'Spreadsheet Studio' });
  await pane.getByRole('button', { name: 'Save a copy', exact: true, disabled: false }).waitFor();
  await pane.getByRole('grid').press('ControlOrMeta+p');
  const dialog = page.getByRole('dialog', { name: 'Print', exact: true });
  const pages = async (text) => dialog.getByText(text, { exact: true }).waitFor();
  await pages('Page 1 of 1');
  // A break in the middle is dragged to the end of row 11.
  await dialog.getByRole('button', { name: 'Page breaks', exact: true }).click();
  await dialog.getByRole('button', { name: 'Break between rows', exact: true }).click();
  const line = dialog.getByRole('separator');
  assert.equal(await line.getAttribute('aria-label'), 'Page ends after row 15');
  const at = await line.boundingBox(),
    row = await dialog.locator('.small tr').nth(11).boundingBox();
  await page.mouse.move(at.x + at.width / 2, at.y + at.height / 2);
  await page.mouse.down();
  await page.mouse.move(at.x + at.width / 2, row.y + row.height + 1, { steps: 5 });
  await page.mouse.up();
  await dialog.getByRole('separator', { name: 'Page ends after row 11', exact: true }).waitFor();
  await line.press('ArrowUp');
  await dialog.getByRole('separator', { name: 'Page ends after row 10', exact: true }).waitFor();
  assert.equal(await line.evaluate((el) => el === document.activeElement), true);
  await shot('spreadsheet-page-breaks');
  await dialog.getByRole('button', { name: 'Page breaks', exact: true }).click();
  await pages('Page 1 of 2');
  // Lines and names take room of their own. The last row still ends where the page was planned.
  const paper = dialog.locator('.sheet-page');
  const over = () => paper.evaluate((el) => el.querySelector('table').offsetHeight - el.querySelector('.body > div').offsetHeight);
  assert.ok(Math.abs(await over()) <= 1, String(await over()));
  await dialog.getByLabel('Lines between cells', { exact: true }).check();
  await dialog.getByLabel('Row and column names', { exact: true }).check();
  assert.ok(Math.abs(await over()) <= 1, String(await over()));
  await dialog.getByLabel('Row and column names', { exact: true }).uncheck();
  await dialog.getByLabel(/Repeat the heading row/).check();
  await dialog.getByLabel('Comments at the end', { exact: true }).check();
  await pages('Page 1 of 3');
  await dialog.getByText('Header and footer', { exact: true }).click();
  await dialog.getByLabel('Different first page', { exact: true }).check();
  await dialog.getByLabel('Header of the first page, middle', { exact: true }).fill('Our trip');
  await dialog.getByLabel('Footer, right', { exact: true }).fill('{page} of {pages}');
  await dialog.locator('.sheet-page header').getByText('Our trip', { exact: true }).waitFor();
  await shot('spreadsheet-first-page');
  await dialog.getByRole('button', { name: 'Keep with the workbook', exact: true }).click();
  await dialog.getByText('Kept with the workbook', { exact: true }).waitFor();
  await dialog.getByLabel(/^Print /).selectOption('file');
  await pages('Page 1 of 4');
  await page.evaluate(() => {
    window.print = () => document.getElementById('sheets')?.setAttribute('data-print', '');
  });
  await dialog.getByRole('button', { name: 'Print', exact: true }).click();
  await page.locator('#sheets[data-print] td').first().waitFor({ state: 'attached' });
  const printed = join(out, 'trip.pdf');
  await page.pdf({ path: printed, preferCSSPageSize: true });
  const text = Array.from({ length: 4 }, (_, i) => run('pdftotext', '-f', String(i + 1), '-l', String(i + 1), '-layout', printed, '-'));
  assert.match(run('pdfinfo', printed), /Pages:\s+4\n/);
  assert.match(text[0], /Our trip[\s\S]*Item 9\b/);
  assert.doesNotMatch(text[0], /Item 10|of 4/);
  assert.match(text[1], /^\s*Item\s+Price\s+Note\s+Item 10\b[\s\S]*Item 30[\s\S]*2 of 4/);
  assert.match(text[2], /B4\s+Ask Kim about it[\s\S]*3 of 4/);
  assert.match(text[3], /Galway/);
  assert.doesNotMatch(text.join(), /not printed/);
  await page.evaluate(() => window.dispatchEvent(new Event('afterprint')));
  // The sheet on the screen is still the one that is edited and saved.
  await pane.getByRole('grid').getByText('Item 3', { exact: true }).waitFor();
  await answer(dest);
  await pane.getByRole('button', { name: 'Save a copy', exact: true }).click();
  await pane.getByText('Saved', { exact: true }).waitFor();
  const found = python(
    String.raw`
import sys,openpyxl
b=openpyxl.load_workbook(sys.argv[1]); s=b['Costs']; h=s.HeaderFooter
print([x.id for x in s.row_breaks.brk],s.print_title_rows,s.page_setup.cellComments,h.differentFirst,h.firstHeader.center.text,h.oddFooter.right.text)
print(b['Route'].page_setup.orientation,b['Route']['A2'].value,s['B4'].comment.text)`,
    dest,
  );
  assert.equal(found, '[10] $1:$1 atEnd True Our trip &P of &N\nlandscape Cork Ask Kim about it');
  assert.deepEqual(readFileSync(source), before);
}
