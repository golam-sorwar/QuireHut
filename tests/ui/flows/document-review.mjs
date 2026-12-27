import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';

export default async function documentReview({ page, home, out, post, answer, view, shot, menu }) {
  const source = join(home, 'Contract.docx'),
    earlier = join(home, 'Earlier.docx'),
    copy = join(out, 'Contract-review.docx'),
    pdf = join(out, 'Contract.pdf');
  execFileSync('python3', [
    '-I',
    '-c',
    `
import sys
from docx import Document
for path,time in zip(sys.argv[1:],('noon','midnight')):
    doc=Document()
    doc.add_paragraph('Payment on Monday')
    doc.add_paragraph('Delivery by '+time)
    doc.save(path)
`,
    source,
    earlier,
  ]);
  const original = readFileSync(source),
    other = readFileSync(earlier);
  await post('/open', [source]);
  const enter = async (name) => view().getByRole('button', { name, exact: true }).press('Enter');
  await view().locator('.reading .pages canvas').first().waitFor({ timeout: 60000 });
  await enter('Edit a copy');
  const editor = view().getByRole('region', { name: 'Word copy' });
  await editor.getByLabel('Paragraph 1', { exact: true }).waitFor();
  await editor.getByLabel('Writing mode').selectOption('suggest');
  await editor.getByLabel('Paragraph 1', { exact: true }).fill('Payment on Friday');
  await editor.getByLabel('Comment', { exact: true }).fill('Check with payroll');
  await enter('Add comment');
  await answer(earlier);
  await menu('Tools', 'Compare with earlier DOCX');
  await editor.getByText('Delivery by midnight', { exact: true }).waitFor();
  await shot('word-review');
  // Accessible card labels must scroll with the review panel, never the outer window.
  const originalSize = page.viewportSize();
  for (const [width, height] of [[900, 600], [1024, 640]]) {
    await page.setViewportSize({ width, height });
    const dimensions = await page.evaluate(() => [document.documentElement.scrollWidth, document.documentElement.scrollHeight]);
    assert.deepEqual(dimensions, [width, height]);
  }
  await page.setViewportSize(originalSize);
  await answer(copy);
  await enter('Save copy');
  await editor.getByText(/Word copy saved/).waitFor();
  await answer(pdf);
  await enter('Save as PDF');
  await editor.getByText(/Exported PDF/).waitFor({ timeout: 60000 });
  execFileSync('python3', [
    '-I',
    '-c',
    `
from zipfile import ZipFile
from xml.etree import ElementTree as ET
import sys,pymupdf
from docx import Document
ns={'w':'http://schemas.openxmlformats.org/wordprocessingml/2006/main'}
Document(sys.argv[1])
with ZipFile(sys.argv[1]) as z:
    body=ET.fromstring(z.read('word/document.xml'))
    assert [n.text for n in body.findall('.//w:delText',ns)]==['Payment on Monday','Delivery by midnight']
    assert [n.text for n in body.findall('.//w:ins/w:r/w:t',ns)]==['Payment on Friday','Delivery by noon']
    assert 'Check with payroll' in z.read('word/comments.xml').decode()
with pymupdf.open(sys.argv[2]) as d:
    text=' '.join(' '.join(p.get_text() for p in d).split())
    assert 'Payment on Friday' in text and 'Delivery by noon' in text, text
    assert all(term not in text for term in ('Monday','midnight','payroll')), text
`,
    copy,
    pdf,
  ]);
  await menu('File', 'Return to preview');
  await view().locator('.reading .pages canvas').first().waitFor();
  const accepted = join(out, 'Resolved.docx'),
    reviewed = readFileSync(copy);
  await post('/open', [copy]);
  await view().getByRole('heading', { name: 'Document Studio · Contract-review.docx', exact: true }).waitFor({ timeout: 60000 });
  await enter('Edit a copy');
  await editor.getByText('Check with payroll', { exact: true }).waitFor();
  await enter('Accept all');
  await answer(accepted);
  await enter('Save copy');
  await editor.getByText(/Word copy saved/).waitFor();
  execFileSync('python3', [
    '-I',
    '-c',
    `
import sys
from docx import Document
from zipfile import ZipFile
from xml.etree import ElementTree as ET
ns={'w':'http://schemas.openxmlformats.org/wordprocessingml/2006/main'}
assert [p.text for p in Document(sys.argv[1]).paragraphs]==['Payment on Friday','Delivery by noon']
with ZipFile(sys.argv[1]) as z:
    body=ET.fromstring(z.read('word/document.xml'))
    assert not body.findall('.//w:ins',ns) and not body.findall('.//w:del',ns)
    assert body.findall('.//w:commentReference',ns)
    assert 'Check with payroll' in z.read('word/comments.xml').decode()
`,
    accepted,
  ]);
  assert.deepEqual(readFileSync(copy), reviewed);
  assert.deepEqual(readFileSync(source), original);
  assert.deepEqual(readFileSync(earlier), other);
}
