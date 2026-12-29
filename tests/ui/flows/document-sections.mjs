import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { join } from 'node:path';

/** A small book: a title page without a header, an upright and a wide part, own headers and own page numbers. */
export default async function documentSections({ out, fx, answer, view, shot, page, tool, menu }) {
  const button = (name, root = view()) => root.getByRole('button', { name, exact: true });
  const line = (n) => view().getByLabel('Paragraph ' + n, { exact: true });
  // The paragraph with the cursor is a field, the others are plain words.
  const go = async (n) => {
    if (!(await line(n).count()))
      await view()
        .locator(`.paper-sheet [data-at="${n - 1}"]`)
        .click();
    await line(n).waitFor();
  };
  const k = page.keyboard;
  await tool('Document Studio');
  await button('New document').press('Enter');
  await line(1).fill('Title of the book');
  for (const [n, words] of [
    [2, 'First chapter'],
    [3, 'A wide table'],
  ]) {
    await menu('Insert', 'Add paragraph');
    await line(n).fill(words);
  }
  await go(2);
  await menu('Insert', 'Page break before');
  await go(3);
  await menu('Insert', 'Section break');
  await view().locator('.paper-sheet [data-at="2"]').scrollIntoViewIfNeeded();
  await view().getByText('Section 2', { exact: false }).first().waitFor();

  // The second section lies wide and has two columns. The first one stays upright.
  const setup = page.getByRole('dialog', { name: 'Page setup' });
  await go(3);
  await menu('File', 'Page setup');
  await setup.getByLabel('Use for').selectOption('section');
  await setup.getByRole('radio', { name: 'Wide' }).click();
  await setup.getByRole('tab', { name: 'Look and columns' }).click();
  await setup.getByRole('combobox', { name: /^Columns/ }).selectOption('2');
  await shot('document-section-setup');
  await button('Apply', setup).click();

  // The whole book has its larger margin at the binding.
  await menu('File', 'Page setup');
  await setup.getByRole('combobox', { name: /^Margins/ }).selectOption('Mirrored');
  assert.equal(await setup.getByLabel('Use for').inputValue(), 'all');
  await button('Apply', setup).click();

  const sectionHeader = (index) => view().locator('.flow').nth(index).getByRole('group', { name: 'Header', exact: true }).first();
  let header = sectionHeader(0);
  await go(1);
  await header.dblclick();
  await header.getByRole('textbox', { name: 'Header, left' }).pressSequentially('Usual pages');
  await button('Header and footer options', header).click();
  await page.getByRole('button', { name: 'Different first page', exact: true }).click();
  // The title page began with the same words. It has none of its own here.
  await header.getByRole('textbox', { name: 'Header, left' }).click();
  await k.press('ControlOrMeta+a');
  await k.press('Delete');
  await shot('document-sections-header');
  await k.press('Escape');
  await go(3);
  header = sectionHeader(1);
  await header.dblclick();
  await button('Header and footer options', header).click();
  await page.getByRole('button', { name: 'Same as the section before', exact: true }).click();
  await header.getByRole('textbox', { name: 'Header, left' }).click();
  await k.press('ControlOrMeta+a');
  await k.type('Wide pages');
  // A logo at the other side, larger than it comes.
  await header.getByRole('textbox', { name: 'Header, right' }).click();
  await answer(join(fx, 'mark.png'));
  await button('Insert into the page edge', header).click();
  await page.getByRole('button', { name: 'Picture or logo…', exact: true }).click();
  await header.locator('img').waitFor();
  await button('Header and footer options', header).click();
  await page.getByRole('button', { name: 'Large picture', exact: true }).click();
  assert.equal(await header.locator('img').getAttribute('width'), '256');
  await shot('document-header-logo');
  const side = await header.getByRole('textbox', { name: 'Header, right' }).boundingBox(),
    logo = await header.locator('img').boundingBox();
  assert.ok(Math.abs(side.x + side.width - logo.x - logo.width) < 2, 'the logo stands at the right side');
  await header.getByRole('textbox', { name: 'Header, right' }).click();
  await k.press('Escape');

  await menu('Insert', 'Page numbers');
  const numbers = page.getByRole('dialog', { name: 'Page numbers' });
  await numbers.getByLabel('Counted as').selectOption({ label: 'i, ii, iii' });
  await numbers.getByLabel('Start with').fill('4');
  await button('Add numbers', numbers).click();
  await shot('document-sections');

  const word = join(out, 'Book.docx'),
    print = join(out, 'Book.pdf');
  await answer(word);
  await button('Save copy').press('Enter');
  await view()
    .getByText(/Word copy saved/)
    .waitFor();
  await answer(print);
  await button('Save as PDF').press('Enter');
  await view()
    .getByText(/Exported PDF/)
    .waitFor({ timeout: 60000 });
  const read = JSON.parse(
    execFileSync('python3', [
      '-I',
      '-c',
      `import sys, json, subprocess
from docx import Document
d = Document(sys.argv[1])
a, b = d.sections
out = {
  'wide': [s.page_width > s.page_height for s in (a, b)],
  'columns': [next(iter(s._sectPr.xpath('./w:cols/@w:num')), None) for s in (a, b)],
  'mirrored': d.settings.element.xpath('count(./w:mirrorMargins)'),
  'first': [s.different_first_page_header_footer for s in (a, b)],
  'header': [s.header.paragraphs[0].text for s in (a, b)],
  'logo': [round(int(e) / 9525) for e in b.header._element.xpath('.//wp:extent/@cx')],
  'title': a.first_page_header.paragraphs[0].text,
  'numbers': [{k.split('}')[1]: v for n in s._sectPr.xpath('./w:pgNumType') for k, v in n.attrib.items()} for s in (a, b)],
}
def ask(*words): return subprocess.check_output([*words, sys.argv[2]]).decode()
out['pages'] = [' '.join(q.split()) for q in subprocess.check_output(['pdftotext', sys.argv[2], '-']).decode().split('\\f')[:-1]]
pictures = [int(l.split()[0]) for l in ask('pdfimages', '-list').splitlines()[2:] if l.split()[2] == 'image']
out['pictures'] = [pictures.count(n + 1) for n in range(len(out['pages']))]
sizes = [l.split() for l in ask('pdfinfo', '-f', '1', '-l', '9').splitlines() if l.startswith('Page ') and ' size:' in l]
out['lying'] = [float(l[3]) > float(l[5]) for l in sizes]
print(json.dumps(out))`,
      word,
      print,
    ]).toString(),
  );
  assert.deepEqual(read, {
    wide: [false, true],
    columns: [null, '2'],
    mirrored: 1,
    first: [true, false],
    header: ['Usual pages', 'Wide pages\t\t'],
    logo: [256],
    title: '',
    numbers: [{ fmt: 'lowerRoman', start: '4' }, { fmt: 'lowerRoman' }],
    pages: ['Title of the book iv', 'Usual pages First chapter v', 'Wide pages A wide table vi'],
    pictures: [0, 0, 1],
    lying: [false, false, true],
  });
}
