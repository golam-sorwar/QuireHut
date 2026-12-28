import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { root } from '../app.mjs';

export default async function documentSearch({ page, home, post, shot, view }) {
  execFileSync('python3', ['-I', join(root, 'tests/fixtures/features/make.py'), home]);
  await page.setViewportSize({ width: 900, height: 600 });
  const source = join(home, 'letter.docx');
  const before = readFileSync(source);
  const picks = [];
  page.on('request', (request) => {
    if (request.url().endsWith('/call') && request.postDataJSON().do === 'pickFiles') picks.push(request.url());
  });

  // Simulate opening the file from its folder. All interaction in the reader uses the keyboard.
  await post('/open', [source]);
  // A Word file opens ready to write in. Its original pages are one step away.
  await view().locator('[data-title="View"]').click();
  await view().locator('.functions').getByRole('button', { name: 'Original pages', exact: true }).click();
  const reader = view().locator('.reading');
  // Opening the first page includes the full Office conversion.
  await reader.getByRole('heading', { name: 'Document Studio · letter.docx', exact: true }).waitFor({ timeout: 60000 });
  await reader.getByText('Preview', { exact: true }).waitFor();
  await reader.locator('header[data-studio="document"]').getByRole('button',{name:'File',exact:true}).waitFor();
  assert.equal(await reader.getByRole('button',{name:'Add note',exact:true}).count(),1);
  assert.equal(await reader.getByRole('button',{name:'Add to note',exact:true}).count(),0);
  await reader.locator('.pages canvas').first().waitFor();
  const tab = page.getByRole('button', { name: 'Switch to letter.docx', exact: true });
  assert.equal(await tab.count(), 1);
  assert.equal(await view().getByRole('heading', { name: 'Word to PDF' }).count(), 0);
  assert.equal(await reader.getByLabel('Go to page', { exact: true }).inputValue(), '1');

  await page.keyboard.press('ControlOrMeta+f');
  const search = reader.getByRole('search');
  const box = search.getByLabel('Find in document');
  await box.waitFor();
  assert.equal(await box.evaluate((el) => el === document.activeElement), true);
  await page.keyboard.type('Lantern');
  await search.getByText('1 of 1', { exact: true }).waitFor();
  await page.waitForFunction(() => document.querySelector('.reading input[aria-label="Go to page"]')?.value === '2');
  await shot('document-search');
  await page.keyboard.press('Escape');
  await search.waitFor({ state: 'hidden' });
  assert.equal(await reader.getByLabel('Go to page', { exact: true }).inputValue(), '2');
  await page.keyboard.press('ControlOrMeta+w');
  await tab.waitFor({ state: 'detached' });
  assert.equal(await page.getByRole('dialog').count(), 0);
  assert.deepEqual(picks, []);
  assert.deepEqual(readFileSync(source), before);
}
