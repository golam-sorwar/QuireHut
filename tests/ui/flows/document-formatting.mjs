import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';

export default async function documentFormatting({ home, out, post, answer, view, shot, page, tool }) {
  const source = join(home, 'Visit.docx'),
    picture = join(home, 'Map.png'),
    copy = join(out, 'Formatted.docx'),
    pdf = join(out, 'Formatted.pdf');
  execFileSync('python3', [
    '-I',
    '-c',
    [
      'import sys',
      'from docx import Document',
      'from PIL import Image',
      'doc=Document()',
      'doc.add_paragraph("Campus visits")',
      'doc.add_paragraph("Collect badges")',
      'doc.save(sys.argv[1])',
      'Image.new("RGB",(120,45),"navy").save(sys.argv[2])',
    ].join('\n'),
    source,
    picture,
  ]);
  const original = readFileSync(source),
    pixels = readFileSync(picture);
  await post('/open', [source]);
  const enter = async (name) => view().getByRole('button', { name, exact: true }).press('Enter');
  await view().locator('.reading .pages canvas').first().waitFor({ timeout: 60000 });
  await enter('Edit a copy');
  const editor = view().getByRole('region', { name: 'Word copy' });
  await editor.getByLabel('Paragraph 1', { exact: true }).waitFor();
  await editor.getByLabel('Paragraph style').selectOption('2');
  await enter('Italic');
  await enter('Edit paragraph 2');
  await enter('Page break before');
  await enter('Insert table');
  const cell = (i, j) => editor.getByLabel('Row ' + i + ', column ' + j, { exact: true });
  await cell(1, 1).fill('Name');
  await cell(1, 2).fill('Code');
  await cell(2, 1).fill('Jo');
  await cell(2, 2).fill('0004');
  await cell(3, 1).fill('Merged');
  await editor.locator('summary').filter({ hasText: 'Table options' }).press('Enter');
  await enter('Merge right');
  assert.equal(await cell(3, 2).count(), 0);
  await answer(picture);
  await enter('Insert picture');
  await editor.getByText(/Added a reduced PNG/).waitFor();
  await enter('Show pages');
  await editor.getByText('1 of 2', { exact: true }).waitFor({ timeout: 30000 });
  await enter('Next');
  await editor.getByText('2 of 2', { exact: true }).waitFor();
  await shot('document-formatting');
  await answer(copy);
  await enter('Save copy');
  await editor.getByText(/Word copy saved/).waitFor();
  await answer(pdf);
  await enter('Save as PDF');
  await editor.getByText(/Exported PDF/).waitFor({ timeout: 60000 });
  execFileSync('python3', [
    '-I',
    '-c',
    [
      'import sys, pymupdf',
      'from docx import Document',
      'doc=Document(sys.argv[1])',
      'assert "Heading2" in doc.paragraphs[0]._p.xml and doc.paragraphs[0].runs[0].italic',
      'assert doc.paragraphs[1].paragraph_format.page_break_before',
      'assert doc.tables[0].cell(1,1).text=="0004"',
      'assert doc.tables[0].cell(2,1).text.startswith("Merged")',
      'assert len(doc.inline_shapes)==1',
      'with pymupdf.open(sys.argv[2]) as d:',
      '    assert len(d)==2 and "Campus visits" in d[0].get_text()',
      '    assert "Collect badges" in d[1].get_text() and "0004" in d[1].get_text()',
    ].join('\n'),
    copy,
    pdf,
  ]);
  await post('/open', [copy]);
  await view().getByRole('heading', { name: 'Document Studio · Formatted.docx', exact: true }).waitFor({ timeout: 60000 });
  await enter('Edit a copy');
  await cell(2, 2).waitFor();
  assert.equal(await cell(2, 2).inputValue(), '0004');
  assert.equal(await cell(3, 2).count(), 0);
  assert.deepEqual(readFileSync(source), original);
  assert.deepEqual(readFileSync(picture), pixels);
  // Existing files must preserve their sections. Only new documents expose page setup.
  assert.equal(await editor.getByRole('button', { name: 'Page setup' }).count(), 0);
  await tool('Document Studio');
  await enter('New document');
  await editor.getByLabel('Paragraph 1', { exact: true }).fill('Opening notes');
  await enter('Add paragraph');
  await editor.getByLabel('Paragraph 2', { exact: true }).fill('Closing notes');
  await enter('Page break before');
  await enter('Page setup');
  const dialog = page.getByRole('dialog', { name: 'Page setup' });
  await dialog.getByLabel('Paper size').selectOption('Letter');
  await dialog.getByLabel('Landscape').check();
  await dialog.getByLabel('Margins in mm').fill('20');
  await dialog.getByLabel('Header', { exact: true }).fill('Library & Museum');
  await dialog.getByLabel('Footer', { exact: true }).fill('Draft');
  await dialog.getByLabel('Add page numbers to the footer').check();
  await dialog.getByRole('button', { name: 'Apply page setup' }).press('Enter');
  await enter('Show pages');
  await editor.getByText('1 of 2', { exact: true }).waitFor({ timeout: 30000 });
  await shot('document-paper');
  const paper = join(out, 'Letter.docx'),
    print = join(out, 'Letter.pdf');
  await answer(paper);
  await enter('Save copy');
  await editor.getByText(/Word copy saved/).waitFor();
  await answer(print);
  await enter('Save as PDF');
  await editor.getByText(/Exported PDF/).waitFor({ timeout: 60000 });
  execFileSync('python3', [
    '-I',
    '-c',
    [
      'import sys, pymupdf',
      'from docx import Document',
      'section=Document(sys.argv[1]).sections[0]',
      'assert section.page_width.inches==11 and section.page_height.inches==8.5',
      'assert section.header.paragraphs[0].text=="Library & Museum"',
      'assert " PAGE " in section.footer.paragraphs[0]._p.xml',
      'assert abs(section.top_margin.mm-20)<0.02',
      'with pymupdf.open(sys.argv[2]) as d:',
      '    assert len(d)==2',
      '    for number,p in enumerate(d,1):',
      '        assert abs(p.rect.width-792)<1 and abs(p.rect.height-612)<1, p.rect',
      '        text=" ".join(p.get_text().split())',
      '        assert "Library & Museum" in text and "Draft "+str(number) in text, text',
    ].join('\n'),
    paper,
    print,
  ]);
}
