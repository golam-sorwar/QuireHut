import { join } from 'node:path';
import { readFileSync } from 'node:fs';
import { execFileSync } from 'node:child_process';
import assert from 'node:assert/strict';
import { lineEnd, lineStart } from '../keys.mjs';

export default async function documentLetter({ page, tool, view, answer, post, openWord, out, crash, shot, menu }) {
  const button = (name, root = view()) => root.getByRole('button', { name, exact: true });
  const enter = (name, root) => button(name, root).press('Enter');
  const field = (name) => view().getByLabel(name, { exact: true });
  const line = (i) => field('Paragraph ' + i);
  const k = page.keyboard;
  const open = async () => {
    await tool('Document Studio');
    await view().locator('.scene.document').getByRole('heading', { name: 'Read or write anything' }).waitFor();
    await enter('New document');
  };
  await open();
  await line(1).pressSequentially('Dear colleagues,');
  await k.press('Enter');
  await line(2).pressSequentially('Thank you for visiting the library.');
  await line(2).press(lineStart);
  await line(2).press('Backspace');
  assert.equal(await line(1).innerText(), 'Dear colleagues,Thank you for visiting the library.');
  await enter('Undo');
  await line(2).press(lineEnd);
  await k.press('Enter');
  await line(3).pressSequentially('Please bring a library card.');
  await enter('Bulleted list');
  await line(3).press(lineEnd);
  await line(3).press('Enter');
  await line(4).press('Tab');
  await line(4).pressSequentially('Ask at the front desk.');
  await menu('File', 'Page setup');
  const dialog = page.getByRole('dialog', { name: 'Page setup' });
  await dialog.getByLabel('Paper size').selectOption('A5');
  // The default header and footer offsets consume the full Narrow margins. Both must still open.
  await dialog.getByRole('combobox', { name: /^Margins/ }).selectOption('Narrow');
  await enter('Apply', dialog);
  const band = (name) => view().getByRole('group', { name, exact: true });
  await band('Header').dblclick();
  await k.type('School library');
  await k.press('Escape');
  await band('Footer').dblclick();
  await k.type('Library visits');
  await k.press('Escape');
  await menu('Insert', 'Page numbers');
  await enter('Add numbers', page.getByRole('dialog', { name: 'Page numbers' }));
  const checkpoint = () => post('/call', { do: 'runTool', kind: 'words.draft', handles: [], params: { act: 'read' } });
  let checkpointed = false;
  for (let i = 0; i < 150; i++) {
    if ((await checkpoint())?.blocks?.[0]?.paper?.footers?.usual?.lines?.[0]?.middle?.length) {
      checkpointed = true;
      break;
    }
    await page.waitForTimeout(100);
  }
  assert.ok(checkpointed, 'page setup checkpoint was not saved before restart');
  assert.equal((await checkpoint()).blocks[0].paper.headers.usual.lines[0].left[0].text, 'School library');
  await crash();
  await open();
  await enter('Recover changes', page);
  await view()
    .getByText(/Recovered your changes/)
    .waitFor();
  assert.equal(await view().locator('.para[data-mark]').count(), 2);
  const first = join(out, 'Letter.docx');
  await answer(first);
  await enter('Save copy');
  await view()
    .getByText(/Word copy saved/)
    .waitFor();
  const original = readFileSync(first);
  await openWord(first);
  await line(1).waitFor();
  assert.equal((await band('Header').innerText()).trim(), 'School library');
  assert.match(await band('Footer').innerText(), /Library visits\s+1/);
  await band('Header').dblclick();
  await k.press('ControlOrMeta+a');
  await k.type('County library');
  await shot('word-letter');
  await k.press('Escape');
  const copy = join(out, 'Letter with header.docx');
  await answer(copy);
  await enter('Save copy');
  await view()
    .getByText(/Word copy saved/)
    .waitFor();
  assert.deepEqual(readFileSync(first), original);
  execFileSync('python3', [
    '-I',
    '-c',
    String.raw`
from docx import Document
from zipfile import ZipFile
from xml.etree import ElementTree as ET
import sys
doc=Document(sys.argv[2])
assert [p.text for p in doc.paragraphs]==['Dear colleagues,','Thank you for visiting the library.','Please bring a library card.','Ask at the front desk.']
assert doc.sections[0].header.paragraphs[0].text=='County library'
assert doc.sections[0].page_width.mm<149
assert doc.sections[0].top_margin.twips==doc.sections[0].bottom_margin.twips==720
assert 'PAGE' in doc.sections[0].footer.paragraphs[0]._p.xml
with ZipFile(sys.argv[1]) as a, ZipFile(sys.argv[2]) as b:
 for name in a.namelist():
  if name!='word/header1.xml': assert a.read(name)==b.read(name),name
 w='{http://schemas.openxmlformats.org/wordprocessingml/2006/main}'
 values=ET.fromstring(b.read('word/document.xml')).findall('.//'+w+'ilvl')
 assert [n.attrib[w+'val'] for n in values]==['0','1']
`,
    first,
    copy,
  ]);
}
