import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';

/** Colour rules, checks, names, protection, paste special, freezing by hand, a chart and the printed page. */
export default async function spreadsheetRules({ page, home, out, post, view, answer, shot }) {
  const source = join(home, 'Plan.xlsx'),
    dest = join(out, 'Plan-done.xlsx');
  const python = (code, ...args) => execFileSync('python3', ['-I', '-c', code, ...args], { encoding: 'utf8' });
  python(
    `
import sys,openpyxl
from openpyxl.styles import Font
b=openpyxl.Workbook()
s=b.active
s.title='Plan'
s.append(['Item','Amount','Double','Region'])
for i in range(1,61): s.append(['Item %d'%i,i*10,'=B%d*2'%(i+1),'North' if i%2 else 'South'])
for c in s[1]: c.font=Font(bold=True)
b.save(sys.argv[1])`,
    source,
  );
  const before = readFileSync(source);
  await page.setViewportSize({ width: 1280, height: 800 });
  await post('/open', [source]);
  const pane = view().getByRole('region', { name: 'Spreadsheet Studio' });
  const grid = pane.getByRole('grid');
  const ready = () => pane.getByRole('button', { name: 'Save a copy', exact: true, disabled: false }).waitFor();
  const settled = async () => {
    await pane.getByText('Not saved', { exact: true }).waitFor();
    await ready();
    await pane.locator('[role=grid]:not([inert])').waitFor();
  };
  const title = (name) => pane.getByRole('group', { name: /menus$/ }).getByRole('button', { name, exact: true });
  const menu = async (name, item) => {
    await title(name).click();
    await page.getByRole('button', { name: item, exact: true }).last().click();
  };
  const cell = (text) => grid.getByRole('gridcell').filter({ hasText: new RegExp(`^${text}$`) }).first();
  const type = async (text) => {
    await grid.press('F2');
    const line = pane.getByLabel('Value or formula', { exact: true });
    await line.fill(text);
    await line.press('Enter');
  };
  await ready();

  // Colours that follow the values.
  await cell('10').click();
  await grid.press('ControlOrMeta+Shift+ArrowDown');
  await menu('Format', 'Colour rules…');
  const rules = pane.getByRole('complementary', { name: 'Colour rules' });
  await rules.getByRole('button', { name: 'Red to green' }).click();
  await settled();
  const fill = (text) => cell(text).locator('.entry').evaluate((el) => getComputedStyle(el).backgroundColor);
  assert.equal(await fill('600'), 'rgb(129, 201, 149)');
  await rules.getByLabel('Condition').selectOption('top');
  await rules.getByLabel('How many').fill('3');
  await rules.getByRole('button', { name: 'Add rule' }).click();
  await settled();
  await shot('spreadsheet-rules');
  await rules.getByRole('button', { name: 'Close Colour rules' }).click();

  // A check that says why a value does not fit.
  await menu('Data', 'Check typed values…');
  const checks = pane.getByRole('complementary', { name: 'Check typed values' });
  await checks.getByLabel('These cells take').selectOption('whole');
  await checks.getByLabel('From', { exact: true }).fill('1');
  await checks.getByLabel('To', { exact: true }).fill('1000');
  await checks.getByLabel(/What to say/).fill('Amounts go from 1 to 1000.');
  await checks.getByRole('button', { name: 'Check these cells' }).click();
  await settled();
  await checks.getByRole('button', { name: 'Close Check typed values' }).click();
  await grid.press('ControlOrMeta+Home');
  await grid.locator('[aria-rowindex="4"] [aria-colindex="3"]').click();
  await type('5000');
  await pane.getByText('Amounts go from 1 to 1000.').waitFor();
  const line = pane.getByLabel('Value or formula', { exact: true });
  await line.fill('25');
  await line.press('Enter');
  await cell('50').waitFor();

  // A name, used in a formula with help beside it.
  await cell('10').click();
  await grid.press('ControlOrMeta+Shift+ArrowDown');
  await menu('Data', 'Names…');
  const names = pane.getByRole('complementary', { name: 'Names' });
  await names.getByLabel(/Name for/).fill('Amounts');
  await names.getByRole('button', { name: 'Add name' }).click();
  await names.getByRole('button', { name: /^Amounts/ }).waitFor();
  await names.getByRole('button', { name: 'Close Names' }).click();
  await grid.press('ControlOrMeta+Home');
  await cell('North').click();
  await grid.press('F2');
  await line.fill('=SUMIF(B2:B9,');
  await pane.getByText('Adds the cells that match.').waitFor();
  assert.notEqual(await cell('10').locator('.entry').evaluate((el) => getComputedStyle(el).boxShadow), 'none');
  await shot('spreadsheet-formula-help');
  await line.fill('=SUM(Amounts)');
  await line.press('Enter');
  await cell('18305').waitFor();

  // Freezing by dragging the line beside the headings.
  const box = await grid.boundingBox();
  const handle = await pane.locator('.freeze-line.rows').boundingBox();
  await page.mouse.move(handle.x + 20, handle.y + 3);
  await page.mouse.down();
  await page.mouse.move(box.x + 30, handle.y + 3 + 28 * 2, { steps: 4 });
  await page.mouse.up();
  await settled();

  // The page as it will be printed, kept with the workbook. The two frozen rows are its headings.
  await grid.press('ControlOrMeta+p');
  const print = page.getByRole('dialog', { name: 'Print' });
  await print.getByLabel(/^Print /).selectOption('sheet');
  await print.getByLabel('Paper').selectOption('a5');
  await print.getByLabel(/^Size /).selectOption('width');
  await print.getByLabel('Repeat the heading rows on every page').check();
  await print.getByText('Header and footer', { exact: true }).click();
  await print.getByLabel('Footer, middle').fill('{page} of {pages}');
  await print.getByRole('button', { name: 'Next page' }).click();
  await print.locator('.sheet-page footer', { hasText: /^2 of [2-9]$/ }).waitFor();
  await shot('spreadsheet-print-preview');
  await print.getByRole('button', { name: 'Keep with the workbook' }).click();
  await print.getByRole('button', { name: 'Kept with the workbook' }).waitFor();
  await print.getByRole('button', { name: 'Cancel', exact: true }).click();
  await settled();
  await grid.press('ControlOrMeta+p');
  assert.equal(await print.getByLabel('Paper').inputValue(), 'a5');
  await print.getByLabel(/^Print /).selectOption('sheet');
  await print.getByText(/^Page 1 of [2-9]$/).waitFor();
  await page.evaluate(() => {
    window.print = () => document.getElementById('sheets')?.setAttribute('data-print', '');
  });
  await print.getByRole('button', { name: 'Print', exact: true }).click();
  await page.locator('#sheets[data-print] td').first().waitFor({ state: 'attached' });
  const paper = join(out, 'plan.pdf');
  await page.pdf({ path: paper, preferCSSPageSize: true });
  await page.evaluate(() => window.dispatchEvent(new Event('afterprint')));
  const text = execFileSync('pdftotext', ['-layout', paper, '-'], { encoding: 'utf8' });
  const sheets = text.split('\f').filter((p) => p.trim());
  assert.ok(sheets.length > 1);
  for (const one of sheets) assert.match(one, /Item\s+Amount/);
  assert.match(sheets.at(-1), /Item 60/);
  assert.match(execFileSync('pdfinfo', [paper], { encoding: 'utf8' }), /Page size:\s+4[12]\d(\.\d+)? x 59\d/);

  // Only the value, without the check and the colours of its cell.
  await cell('30').click();
  await grid.press('ControlOrMeta+c');
  await cell('South').click();
  await menu('Edit', 'Paste special…');
  await page.getByRole('dialog', { name: 'Paste special' }).getByRole('button', { name: 'Paste', exact: true }).click();
  await pane.locator('[role=grid]:not([inert])').waitFor();
  await page.waitForFunction(() => [...document.querySelectorAll('[role=gridcell]')].filter((c) => c.textContent.trim() === '30').length === 2);

  // A protected sheet refuses what was not left open.
  await cell('Item 2').click();
  await menu('Data', 'Leave these cells open');
  await settled();
  await menu('Data', 'Protect this sheet');
  await settled();
  await cell('Item 3').click();
  await grid.press('F2');
  await pane.getByText('This cell is protected.', { exact: false }).waitFor();
  await cell('Item 2').click();
  await type('Second');
  await cell('Second').waitFor();

  await answer(dest);
  await pane.getByRole('button', { name: 'Save a copy', exact: true }).click();
  await pane.getByText('Saved', { exact: true }).waitFor();
  assert.deepEqual(readFileSync(source), before);
  const read = JSON.parse(
    python(
      `
import sys,json,openpyxl
b=openpyxl.load_workbook(sys.argv[1]); s=b['Plan']
print(json.dumps(dict(rules=sorted(r.type for g in s.conditional_formatting for r in g.rules),
 checks=[[str(v.sqref),v.type,v.formula1,v.formula2,v.error] for v in s.data_validations.dataValidation],
 name=b.defined_names['Amounts'].attr_text, protected=s.protection.sheet, open=[s['A3'].protection.locked,s['A4'].protection.locked],
 paper=s.page_setup.paperSize, fit=[s.sheet_properties.pageSetUpPr.fitToPage,s.page_setup.fitToWidth,s.page_setup.fitToHeight],
 titles=s.print_title_rows, footer=s.oddFooter.center.text, freeze=s.freeze_panes,
 values=[s['A3'].value,s['B3'].value,s['D2'].value,s['D3'].value,s['C5'].value])))`,
      dest,
    ),
  );
  assert.deepEqual(read, {
    rules: ['colorScale', 'top10'],
    checks: [['B2:B61', 'whole', '1', '1000', 'Amounts go from 1 to 1000.']],
    name: "'Plan'!$B$2:$B$61",
    protected: true,
    open: [false, true],
    paper: 11,
    fit: [true, 1, 0],
    titles: '$1:$2',
    footer: '&P of &N',
    freeze: 'A3',
    values: ['Second', 25, '=SUM(Amounts)', 30, '=B5*2'],
  });
}
