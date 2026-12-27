import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { readFileSync, writeFileSync } from 'node:fs';
import { basename, join } from 'node:path';
import { root } from '../app.mjs';

export default async function workspaceOpening({ page, home, fx, view, post, studio, press, shot }) {
  execFileSync('python3', ['-I', join(root, 'tests/fixtures/features/make.py'), home]);
  const files = [join(fx, 'survey.pdf'), join(home, 'letter.docx'), join(home, 'orders.xlsx'), join(home, 'agenda.md')];
  const agenda = '# Agenda\n\nMeet in the hall.\n';
  writeFileSync(files[3], agenda);
  const originals = files.map((file) => readFileSync(file));
  await studio();
  await press('New document');
  const editor = view().getByRole('textbox', { name: 'Markdown source' });
  await editor.fill('Unsaved words');
  await page.keyboard.press('ControlOrMeta+w');
  const dialog = page.getByRole('dialog', { name: 'Close without saving?' });
  await dialog.waitFor();
  const arrived = page.waitForResponse(
    async (response) =>
      response.url().endsWith('/events') &&
      (await response.json()).some((e) => e.type === 'opened' && e.data.length === files.length),
  );
  await post('/open', files);
  await arrived;
  assert.equal(await dialog.isVisible(), true);
  const work = page.getByRole('navigation', { name: 'Open work' });
  const tab = (name) => work.getByRole('button', { name: 'Switch to ' + name, exact: true });
  // A modal can hide tabs from accessibility queries. Check the actual tab strip as well.
  const titles = page.locator('nav[aria-label="Open work"] button[title]:not([aria-label])');
  assert.deepEqual(await titles.evaluateAll((buttons) => buttons.map((b) => b.title)), ['Untitled.md']);
  await shot('workspace-opening');
  await dialog.getByRole('button', { name: 'Keep open' }).click();
  for (const file of files) await tab(basename(file)).waitFor();
  await tab('survey.pdf').click();
  await view().locator('.pages canvas').first().waitFor();
  await tab('letter.docx').click();
  await view().locator('.reading').waitFor();
  await tab('orders.xlsx').click();
  await view().getByRole('grid', { name: 'Orders' }).waitFor();
  await tab('agenda.md').click();
  await editor.waitFor();
  assert.equal(await editor.inputValue(), agenda);
  await work.getByRole('button', { name: /Switch to Untitled.md/ }).click();
  assert.equal(await editor.inputValue(), 'Unsaved words');
  assert.equal(await titles.count(), 5);
  for (const [index, file] of files.entries()) {
    assert.equal(await tab(basename(file)).count(), 1);
    assert.deepEqual(readFileSync(file), originals[index]);
  }
}
