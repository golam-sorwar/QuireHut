import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { readFileSync, writeFileSync } from 'node:fs';
import { basename, join } from 'node:path';
import { root } from '../app.mjs';

const openDocument = String.raw`
import sys,zipfile
kind='application/vnd.oasis.opendocument.spreadsheet'
ns=' '.join('xmlns:%s="urn:oasis:names:tc:opendocument:xmlns:%s:1.0"'%(k,k) for k in ('office','table','text'))
row=lambda *v: '<table:table-row>'+''.join('<table:table-cell office:value-type="string"><text:p>%s</text:p></table:table-cell>'%c for c in v)+'</table:table-row>'
with zipfile.ZipFile(sys.argv[1],'w') as z:
    z.writestr('mimetype',kind)
    z.writestr('content.xml','<?xml version="1.0"?><office:document-content %s office:version="1.3"><office:body><office:spreadsheet><table:table table:name="Visits">%s%s</table:table></office:spreadsheet></office:body></office:document-content>'%(ns,row('Order','Campus'),row('000127','Cork')))
    z.writestr('META-INF/manifest.xml','<?xml version="1.0"?><manifest:manifest xmlns:manifest="urn:oasis:names:tc:opendocument:xmlns:manifest:1.0" manifest:version="1.3"><manifest:file-entry manifest:full-path="/" manifest:media-type="%s"/><manifest:file-entry manifest:full-path="content.xml" manifest:media-type="text/xml"/></manifest:manifest>'%kind)
`;

export default async function workspaceOpening({ page, home, fx, view, post, studio, press, shot }) {
  execFileSync('python3', ['-I', join(root, 'tests/fixtures/features/make.py'), home]);
  const files = [join(fx, 'survey.pdf'), join(home, 'letter.docx'), join(home, 'orders.xlsx'), join(home, 'agenda.md'), join(home, 'visits.ods')];
  const agenda = '# Agenda\n\nMeet in the hall.\n';
  writeFileSync(files[3], agenda);
  execFileSync('python3', ['-I', '-c', openDocument, files[4]]);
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
  await view().getByRole('region', { name: 'Word copy' }).getByLabel('Paragraph 1', { exact: true }).waitFor();
  await tab('orders.xlsx').click();
  await view().getByRole('grid', { name: 'Orders' }).waitFor();
  await tab('visits.ods').click();
  await view().getByRole('region', { name: 'Spreadsheet Studio' }).getByText('000127', { exact: true }).first().waitFor();
  await tab('agenda.md').click();
  await editor.waitFor();
  assert.equal(await editor.inputValue(), agenda);
  await work.getByRole('button', { name: /Switch to Untitled.md/ }).click();
  assert.equal(await editor.inputValue(), 'Unsaved words');
  // One tab for each file: a spreadsheet does not also open as a document.
  assert.equal(await titles.count(), 6);
  for (const [index, file] of files.entries()) {
    assert.equal(await tab(basename(file)).count(), 1);
    assert.deepEqual(readFileSync(file), originals[index]);
  }
}
