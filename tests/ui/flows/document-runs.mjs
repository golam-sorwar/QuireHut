import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';

export default async function documentRuns({ page, home, out, post, answer, view, shot }) {
  const source = join(home, 'Field trip.docx'),
    copy = join(out, 'Itinerary.docx'),
    pdf = join(out, 'Itinerary.pdf');
  execFileSync('python3', [
    '-I',
    '-c',
    String.raw`
from docx import Document
from docx.shared import RGBColor
from docx.enum.text import WD_COLOR_INDEX
import sys
doc=Document()
p=doc.add_heading('Planning our visit',1)
p=doc.add_paragraph()
p.add_run('Please ')
p.add_run('bring').bold=True
p.add_run(' your ')
r=p.add_run('library card')
r.font.color.rgb=RGBColor(23,84,184)
r.font.highlight_color=WD_COLOR_INDEX.YELLOW
p.add_run(' with you.')
doc.add_paragraph('Meet at the main gate at nine.',style='List Bullet')
doc.add_paragraph('Visit the new reading room.',style='List Bullet')
table=doc.add_table(rows=2,cols=2)
table.style='Table Grid'
table.cell(0,0).text='Group'
table.cell(0,1).text='Place'
table.cell(1,0).text='Visitors'
table.cell(1,1).text='East entrance'
for n in range(2,271):
 p=doc.add_paragraph('Reading room '+str(n))
 p.paragraph_format.page_break_before=True
doc.save(sys.argv[1])
`,
    source,
  ]);
  const original = readFileSync(source);
  await post('/open', [source]);
  const button = (name) => view().getByRole('button', { name, exact: true });
  const enter = async (name) => button(name).press('Enter');
  await view().locator('.reading .pages canvas').first().waitFor({ timeout: 90000 });
  await enter('Edit a copy');
  const editor = view().getByRole('region', { name: 'Word copy' });
  await enter('Edit paragraph 2');
  const line = editor.getByLabel('Paragraph 2', { exact: true });
  await line.press('Home');
  for (let i = 0; i < 6; i++) await page.keyboard.press('Shift+ArrowRight');
  await page.keyboard.press('Control+i');
  await line.press('End');
  await page.keyboard.insertText(' বাংলা');
  await page.keyboard.insertText(' العربية');
  assert.match(await line.innerText(), /বাংলা.*العربية/);
  assert.equal(await editor.locator('.marker').count(), 2);
  const cell = editor.getByLabel('Row 2, column 2', { exact: true });
  await cell.fill('West entrance');
  await enter('Edit paragraph 2');
  const originalSize = page.viewportSize();
  for (const [width, height] of [
    [1440, 900],
    [1024, 640],
    [900, 600],
    [1920, 1080],
  ]) {
    await page.setViewportSize({ width, height });
    await line.scrollIntoViewIfNeeded();
    assert.deepEqual(
      await page.evaluate(() => [document.documentElement.scrollWidth, document.documentElement.scrollHeight]),
      [width, height],
    );
    await shot('word-runs-' + width);
  }
  await page.setViewportSize(originalSize);
  await answer(copy);
  await enter('Save copy');
  await editor.getByText(/Word copy saved/).waitFor({ timeout: 30000 });
  await answer(pdf);
  await enter('Save as PDF');
  await editor.getByText(/Exported PDF/).waitFor({ timeout: 90000 });
  execFileSync('python3', [
    '-I',
    '-c',
    String.raw`
import sys,pymupdf
from docx import Document
from zipfile import ZipFile
from xml.etree import ElementTree as ET
source,copy,pdf=sys.argv[1:]
doc=Document(copy)
p=doc.paragraphs[1]
assert p.text=='Please bring your library card with you. বাংলা العربية',repr(p.text)
assert p.runs[0].text=='Please' and p.runs[0].italic
assert any(r.text=='bring' and r.bold and not r.italic for r in p.runs)
assert any(r.text=='library card' and r.font.highlight_color for r in p.runs)
assert doc.tables[0].cell(1,1).text=='West entrance'
assert doc.tables[0].style.name=='Table Grid'
assert doc.paragraphs[-1].text=='Reading room 270'
with ZipFile(source) as a, ZipFile(copy) as b:
  for name in a.namelist():
    if name!='word/document.xml': assert a.read(name)==b.read(name),name
    if name.endswith(('.xml','.rels')): ET.fromstring(b.read(name))
  marker=b'<w:t>Reading room 270</w:t>'
  def last(z):
    raw=z.read('word/document.xml')
    pos=raw.index(marker)
    return raw[raw.rindex(b'<w:p>',0,pos):raw.index(b'</w:p>',pos)+6]
  assert last(a)==last(b)
with pymupdf.open(pdf) as f:
  assert len(f)==270,len(f)
  assert 'Reading room 270' in f[-1].get_text()
`,
    source,
    copy,
    pdf,
  ]);
  assert.deepEqual(readFileSync(source), original);
}
