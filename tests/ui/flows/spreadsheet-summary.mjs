import assert from 'node:assert/strict';
import {execFileSync} from 'node:child_process';
import { readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';

export default async function spreadsheetSummary({ page, home, out, post, press, answer, shot, view }) {
  await page.setViewportSize({ width: 1440, height: 900 });
  const source = join(home, 'Sales.csv');
  const rows = Array.from({ length: 8000 }, (_, i) =>
    [
      String(i + 1).padStart(6, '0'),
      i % 2 ? 'Dublin' : 'Cork',
      i & 2 ? 'open' : 'paid',
      i & 4 ? 'February' : 'January',
      1,
      'Example row for a local order list. Keep the original unchanged.',
    ].join(','),
  );
  const input = ['Order,Campus,Status,Month,Total,Notes', ...rows].join('\n') + '\n';
  writeFileSync(source, input);
  await post('/open', [source]);
  const pane = view().getByRole('region', { name: 'Spreadsheet Studio' });
  const grid = pane.getByRole('grid');
  await pane.getByText('Saved', { exact: true }).waitFor();
  await press('Filter Month');
  const filter = pane.getByRole('complementary', { name: 'Filter' });
  await filter.getByLabel('Value', { exact: true }).fill('January');
  await press('Apply filter');
  await pane.locator('[role="grid"][aria-rowcount="4002"]').waitFor();
  await press('Summary');
  const panel = pane.getByRole('complementary', { name: 'Summary' });
  const total = panel.locator('tfoot td').last();
  const digits = async (el) => Number((await el.innerText()).replace(/\D/g, ''));
  await total.waitFor();
  assert.equal(await digits(total), 4000);
  const value = panel.getByRole('button', { name: /Show rows for Cork, paid/ });
  assert.equal(await digits(value), 1000);
  await panel.getByRole('img').waitFor();
  await shot('spreadsheet-summary');
  await panel.getByRole('button', { name: 'Open as sheet' }).press('Enter');
  const summary = view().getByRole('grid').first();
  await summary.getByText('Cork', {exact:true}).waitFor();
  await summary.getByText('4000', {exact:true}).waitFor();
  await page.getByRole('button', {name:'Back to Sales.csv',exact:true}).press('Enter');
  await total.waitFor();
  assert.equal(await digits(total), 4000);
  await value.press('Enter');
  await pane.locator('[role="grid"][aria-rowcount="1002"]').waitFor();
  await grid.getByText('000009', { exact: true }).waitFor();
  assert.equal(await grid.getByText('February', { exact: true }).count(), 0);
  await press('Back to summary');
  await total.waitFor();
  assert.equal(await digits(total), 4000);
  assert.equal(await grid.getAttribute('aria-rowcount'), '4002');
  await press('Chart');
  assert.equal(await pane.locator('.chart-previews button').count(),7);
  await pane.getByLabel('Chart type').selectOption({ label: 'Line' });
  const svg = join(out, 'sales.svg');
  await answer(svg);
  await press('Save chart as SVG');
  await pane.getByText('Saved a chart picture.').waitFor();
  const native=join(out,'Chart.xlsx');
  await answer(native);
  await press('Save chart in Excel');
  await pane.getByText('Saved an editable Excel chart.').waitFor();
  execFileSync('python3',['-I','-c','import sys,openpyxl; b=openpyxl.load_workbook(sys.argv[1]); assert len(b.active._charts)==1; assert b.active._charts[0].__class__.__name__=="LineChart";assert b.active.max_row>1',native]);
  const picture = readFileSync(svg, 'utf8');
  assert.match(picture, /<svg\b/);
  assert.match(picture, /<polyline\b/);
  assert.doesNotMatch(picture, /<script\b/i);
  assert.equal(readFileSync(source, 'utf8'), input);
}
