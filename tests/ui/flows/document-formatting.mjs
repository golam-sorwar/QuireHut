import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';

export default async function documentFormatting({ home, out, post, answer, view, shot, page, tool, menu }) {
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
  const editor = view().getByRole('region', { name: 'Word copy' });
  await editor.getByLabel('Paragraph 1', { exact: true }).waitFor();
  await editor.getByRole('button', { name: 'Paragraph style', exact: true }).click();
  await page.getByRole('group', { name: 'Paragraph style' }).getByRole('button', { name: 'Heading 2', exact: true }).click();
  await enter('Italic');
  await enter('Edit paragraph 2');
  await menu('Insert', 'Page break before');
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
  await enter('PDF preview');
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
      'import sys, subprocess',
      'from docx import Document',
      'doc=Document(sys.argv[1])',
      'assert "Heading2" in doc.paragraphs[0]._p.xml and doc.paragraphs[0].runs[0].italic',
      'assert doc.paragraphs[1].paragraph_format.page_break_before',
      'assert doc.tables[0].cell(1,1).text=="0004"',
      'assert doc.tables[0].cell(2,1).text.startswith("Merged")',
      'assert len(doc.inline_shapes)==1',
      'paper=lambda d: [(s.page_width,s.page_height,s.left_margin,s.top_margin) for s in d.sections]',
      'assert paper(doc)==paper(Document(sys.argv[3])),paper(doc)',
      'd=subprocess.check_output(["pdftotext",sys.argv[2],"-"]).decode().split("\\f")[:-1]',
      'assert len(d)==2 and "Campus visits" in d[0]',
      'assert "Collect badges" in d[1] and "0004" in d[1]',
    ].join('\n'),
    copy,
    pdf,
    source,
  ]);
  await post('/open', [copy]);
  await cell(2, 2).waitFor();
  assert.equal(await cell(2, 2).inputValue(), '0004');
  assert.equal(await cell(3, 2).count(), 0);
  assert.deepEqual(readFileSync(source), original);
  assert.deepEqual(readFileSync(picture), pixels);
  // A file whose paper is known offers page setup, and shows the paper it has.
  await menu('File', 'Page setup');
  const dialog = page.getByRole('dialog', { name: 'Page setup' });
  assert.equal(await dialog.getByLabel('Paper size').inputValue(), 'Letter');
  assert.equal(await dialog.getByRole('radio', { name: 'Wide' }).getAttribute('aria-checked'), 'false');
  await page.keyboard.press('Escape');
  await dialog.waitFor({ state: 'detached' });
  await tool('Document Studio');
  await enter('New document');
  await editor.getByLabel('Paragraph 1', { exact: true }).fill('Opening notes');
  await menu('Insert', 'Add paragraph');
  await editor.getByLabel('Paragraph 2', { exact: true }).fill('Closing notes');
  await menu('Insert', 'Page break before');
  // The strip under the icon stays visible when the text colour is close to the toolbar's own.
  const colour = editor.getByRole('button', { name: 'Text colour', exact: true });
  const band = colour.locator('.band');
  const before = await page.evaluate(() => document.documentElement.dataset.theme);
  for (const [theme, pick, shown] of [
    ['light', 'White', 'rgb(255, 255, 255)'],
    ['dark', 'Automatic', 'rgb(0, 0, 0)'],
  ]) {
    await page.evaluate((name) => (document.documentElement.dataset.theme = name), theme);
    await colour.click();
    await page.getByRole('button', { name: pick, exact: true }).click();
    const [fill, edge, behind, width] = await band.evaluate((el) => {
      let back = el.parentElement;
      while (getComputedStyle(back).backgroundColor === 'rgba(0, 0, 0, 0)') back = back.parentElement;
      const look = getComputedStyle(el);
      return [look.backgroundColor, look.borderTopColor, getComputedStyle(back).backgroundColor, parseFloat(look.borderTopWidth)];
    });
    const light = (rgb) =>
      rgb
        .match(/[\d.]+/g)
        .slice(0, 3)
        // While a colour changes, the browser gives its parts from 0 to 1.
        .map((n) => (rgb.startsWith('color(') ? n * 255 : +n))
        .map((n) => (n / 255 <= 0.04045 ? n / 255 / 12.92 : ((n / 255 + 0.055) / 1.055) ** 2.4))
        .reduce((sum, n, i) => sum + n * [0.2126, 0.7152, 0.0722][i], 0);
    const [low, high] = [light(edge), light(behind)].sort((a, b) => a - b);
    assert.equal(fill, shown);
    assert.ok(width >= 1 && (high + 0.05) / (low + 0.05) >= 4.5, `${theme}: ${edge} on ${behind}`);
    await shot('text-colour-' + theme);
  }
  await page.evaluate((name) => (document.documentElement.dataset.theme = name), before);
  await menu('File', 'Page setup');
  await dialog.getByLabel('Paper size').selectOption('Letter');
  await dialog.getByRole('radio', { name: 'Wide' }).click();
  for (const [side, size] of [
    ['Top', '20'],
    ['Bottom', '25'],
    ['Left', '30'],
    ['Right', '15'],
  ])
    await dialog.getByLabel(side + ' (mm)', { exact: true }).fill(size);
  // The page would have no room for words.
  await dialog.getByLabel('Left (mm)', { exact: true }).fill('250');
  await dialog
    .getByRole('alert')
    .filter({ hasText: /less than 20 mm/ })
    .waitFor();
  await dialog.getByLabel('Left (mm)', { exact: true }).fill('30');
  await shot('document-page-setup');
  await dialog.getByRole('tab', { name: 'Look and columns' }).click();
  await dialog.getByLabel('Watermark').fill('Draft');
  await dialog.getByLabel('Page border').selectOption('Line');
  await shot('document-page-look');
  await dialog.getByRole('button', { name: 'Apply', exact: true }).press('Enter');
  // The header is written where it is printed. Its tools are those of the text.
  const header = editor.getByRole('group', { name: 'Header', exact: true }).first(),
    footer = editor.getByRole('group', { name: 'Footer', exact: true }).first();
  await header.dblclick();
  await header.getByRole('textbox', { name: 'Header, left' }).pressSequentially('Library & Museum');
  await page.keyboard.press('ControlOrMeta+b');
  await header.getByRole('textbox', { name: 'Header, right' }).click();
  await header.getByRole('button', { name: 'Insert into the page edge' }).click();
  await page.getByRole('button', { name: 'Author', exact: true }).click();
  await shot('document-header');
  await page.keyboard.press('Escape');
  await footer.dblclick();
  await footer.getByRole('textbox', { name: 'Footer, left' }).pressSequentially('Draft');
  await page.keyboard.press('Escape');
  await menu('Insert', 'Page numbers');
  const numbers = page.getByRole('dialog', { name: 'Page numbers' });
  await numbers.getByLabel('Side').selectOption('Right');
  await numbers.getByLabel('Look').selectOption('Page 1 of 5');
  await numbers.getByRole('button', { name: 'Add numbers' }).click();
  await shot('document-numbers');
  await enter('PDF preview');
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
      'import sys, subprocess',
      'from docx import Document',
      'section=Document(sys.argv[1]).sections[0]',
      'assert section.page_width.inches==11 and section.page_height.inches==8.5',
      'head=section.header.paragraphs[0]',
      'assert head.text.startswith("Library & Museum"), head.text',
      'assert next(r for r in head.runs if r.text).bold and "AUTHOR" in head._p.xml',
      'assert "PAGE" in section.footer.paragraphs[0]._p.xml and "NUMPAGES" in section.footer.paragraphs[0]._p.xml',
      'assert \'string="Draft"\' in section.header._element.xml',
      'sides=[section.top_margin,section.bottom_margin,section.left_margin,section.right_margin]',
      'assert [round(s.mm) for s in sides]==[20,25,30,15], sides',
      'd=subprocess.check_output(["pdftotext",sys.argv[2],"-"]).decode().split("\\f")[:-1]',
      'assert len(d)==2',
      'about=subprocess.check_output(["pdfinfo","-f","1","-l","2",sys.argv[2]]).decode()',
      'sizes=[l.split()[3:6:2] for l in about.splitlines() if l.startswith("Page ") and " size:" in l]',
      'assert len(sizes)==2',
      'for number,(p,(width,height)) in enumerate(zip(d,sizes),1):',
      '    assert abs(float(width)-792)<1 and abs(float(height)-612)<1, sizes',
      '    text=" ".join(p.split())',
      '    assert "Library & Museum" in text and f"Page {number} of 2" in text, text',
    ].join('\n'),
    paper,
    print,
  ]);
}
