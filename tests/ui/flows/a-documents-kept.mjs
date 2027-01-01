import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { mkdirSync, readdirSync, readFileSync } from 'node:fs';
import { join } from 'node:path';

const python = (code, ...args) => execFileSync('python3', ['-I', '-c', code, ...args], { encoding: 'utf8' });

/**
 * Letters in a folder and in a ZIP go on after the program was killed, and a document gives its styles and words to
 * others without anything of its own file.
 */
export default async function documentsKept({ page, home, out, answer, view, shot, menu, crash, openWord, tool }) {
  const source = join(home, 'Form.docx'),
    sheet = join(home, 'Class.csv'),
    folder = join(out, 'letters');
  mkdirSync(folder);
  python(
    `
import sys, struct, zlib
from io import BytesIO
from docx import Document
from docx.shared import Inches
def png(w, h):
    row = b'\\0' + b'\\x30\\x80\\x60' * w
    part = lambda kind, data: struct.pack('>I', len(data)) + kind + data + struct.pack('>I', zlib.crc32(kind + data))
    return b'\\x89PNG\\r\\n\\x1a\\n' + part(b'IHDR', struct.pack('>IIBBBBB', w, h, 8, 2, 0, 0, 0)) + part(b'IDAT', zlib.compress(row * h)) + part(b'IEND', b'')
doc = Document()
doc.core_properties.author = 'Made Up'
doc.core_properties.title = 'Form'
doc.sections[0].header.paragraphs[0].text = 'For [[Client]]'
doc.add_heading('Welcome', 1)
doc.add_paragraph('Dear {{Name}}')
doc.add_picture(BytesIO(png(80, 60)), width=Inches(1.5))
doc.add_paragraph('Words that stand beside the picture. ' * 12)
doc.save(sys.argv[1])
with open(sys.argv[2], 'w') as f:
    f.write('Name,Code\\n' + ''.join(f'Learner {n},{n:04}\\n' for n in range(1, 41)))
`,
    source,
    sheet,
  );
  const original = readFileSync(source);
  const press = (name) => view().getByRole('button', { name, exact: true }).click();
  const dialog = page.getByRole('dialog');

  // ---- letters ----
  const letters = page.getByRole('dialog', { name: 'Letters from a list' });
  const start = async (kind) => {
    await openWord(source);
    await menu('Tools', 'Letters from a list');
    await answer(sheet);
    await press('Choose spreadsheet');
    await letters.getByLabel('Output').selectOption(kind);
    await press('Preview letters');
    await letters.getByText('Dear Learner 1', { exact: true }).waitFor();
  };
  await start('folder');
  await answer(folder);
  await press('Create 40 letters');
  await letters.getByText(/^Creating letter ([4-9]|\d\d) of 40/).waitFor({ timeout: 60000 });
  await crash();
  // The workspace and destination share a filesystem. Even after a crash only finished letters belong here.
  const names = () => {
    const files = readdirSync(folder).sort();
    for (const name of files) assert.match(name, /^\d{4}-.+\.docx$/);
    return files;
  };
  const before = new Map(names().map((name) => [name, readFileSync(join(folder, name))]));
  const completed = before.size;
  assert.ok(completed > 0 && completed < 40, `the program ended in the middle, after ${completed}`);
  await start('folder');
  await answer(folder);
  await press('Create 40 letters');
  const saved = 40 - completed;
  await letters
    .getByText(`Saved ${saved} ${saved === 1 ? 'letter' : 'letters'}. ${completed} ${completed === 1 ? 'was' : 'were'} there already`)
    .waitFor({ timeout: 120000 });
  await shot('letters-results');
  const after = names();
  assert.equal(after.length, 40, JSON.stringify(after));
  assert.deepEqual(
    after.map((name) => Number(name.split('-')[0])),
    Array.from({ length: 40 }, (_, i) => i + 1),
  );
  for (const [name, bytes] of before) assert.deepEqual(readFileSync(join(folder, name)), bytes, name);
  python(
    `
import pathlib, sys, zipfile, xml.etree.ElementTree as ET
for i, path in enumerate(sorted(pathlib.Path(sys.argv[1]).iterdir()), 1):
    with zipfile.ZipFile(path) as doc:
        body = ET.fromstring(doc.read('word/document.xml'))
        assert f'Dear Learner {i}' in [''.join(p.itertext()) for p in body.findall('.//{*}p')], path.name
`,
    folder,
  );

  await letters.getByLabel('Output').selectOption('separate');
  await press('Preview letters');
  await letters.getByLabel('Include row 3', { exact: true }).uncheck();
  const [first, second] = [join(out, 'First.zip'), join(out, 'Second.zip')];
  await answer(first);
  await press('Create 39 letters');
  await letters.getByText(/^Saved 39 letters/).waitFor({ timeout: 60000 });
  await letters.getByRole('button', { name: 'Review reminder' }).waitFor();
  await crash();
  const zip = readFileSync(first);
  await start('separate');
  await answer(first);
  await answer(second);
  await press('Continue a ZIP');
  await letters.getByText('Saved 1 letter. 39 were there already and stay as before.').waitFor({ timeout: 60000 });
  assert.deepEqual(readFileSync(first), zip);
  python(
    `
import sys, zipfile
a, b = (zipfile.ZipFile(p) for p in sys.argv[1:])
assert len(a.namelist()) == 39 and len(b.namelist()) == 40
assert len({n.split('-')[0] for n in b.namelist()}) == 40
for n in a.namelist():
    assert a.read(n) == b.read(n), n
`,
    first,
    second,
  );
  await press('Back to document');

  // ---- the document itself ----
  const picture = view().locator('figure').first();
  await picture.focus();
  await picture.getByText('Picture options').click();
  await picture.getByLabel('Words around the picture').selectOption('square');
  await picture.getByLabel('Side of the picture').selectOption('right');
  await picture.getByLabel('Description').fill('A green field');
  await shot('picture-options');
  await picture.getByRole('button', { name: 'Add caption' }).click();
  await dialog.getByLabel('Caption text').fill('The field');
  await dialog.getByRole('button', { name: 'Insert caption' }).click();
  await menu('Insert', 'Repeated field');
  await dialog.getByLabel('Field name').fill('Client');
  await dialog.getByLabel('Field value').fill('Example Club');
  await dialog.getByText('1 in headers and footers').waitFor();
  await dialog.getByRole('button', { name: 'Fill all (1)' }).click();
  await view()
    .getByLabel(/^(Edit p|P)aragraph 1$/)
    .click();
  await menu('Format', 'Change styles');
  await dialog.getByLabel('Style to change').selectOption('1');
  await dialog.getByLabel('Size of the style').fill('30');
  await dialog.getByLabel('Size of the style').press('Tab');
  await shot('styles');
  await dialog.getByRole('button', { name: 'Apply to all' }).click();
  await menu('File', 'Check before sharing');
  await dialog.getByText('Author: Made Up').waitFor();
  await shot('share-check');
  await dialog.getByRole('button', { name: 'Clear them' }).click();
  await dialog.getByText('Personal details in the file: 0').waitFor();
  await dialog.getByRole('button', { name: 'Close', exact: true }).click();
  await menu('File', 'Document details');
  await shot('details');
  await dialog.getByRole('button', { name: 'Close', exact: true }).click();
  const copy = join(out, 'Copy.docx');
  await answer(copy);
  await press('Save copy');
  await press('Check the saved copy');
  await dialog.getByText('Nothing was found missing.').waitFor();
  await dialog.getByText('Author removed').waitFor();
  await shot('saved-copy');
  await dialog.getByRole('button', { name: 'Close', exact: true }).click();
  python(
    `
import sys
from docx import Document
doc = Document(sys.argv[1])
assert doc.core_properties.author == '' and doc.core_properties.title == 'Form'
assert doc.sections[0].header.paragraphs[0].text == 'For Example Club'
assert doc.styles['Heading 1'].font.size.pt == 30
xml = doc.element.xml
assert 'wp:wrapSquare' in xml and '<wp:align>right</wp:align>' in xml and 'descr="A green field"' in xml
assert any(p.text == 'Figure 1: The field' for p in doc.paragraphs)
`,
    copy,
  );
  assert.deepEqual(readFileSync(source), original, 'the document was never changed');

  // ---- a template for other documents ----
  await menu('File', 'Save as template');
  await dialog.getByLabel('Template name').fill('Club letter');
  await shot('template');
  await dialog.getByRole('button', { name: 'Save', exact: true }).click();
  await dialog.getByText('Saved “Club letter” on this computer.').waitFor();
  await crash();
  await tool('Document Studio');
  await view()
    .getByRole('button', { name: /Club letter Your template/ })
    .scrollIntoViewIfNeeded();
  await shot('own-templates');
  await view()
    .getByRole('button', { name: /Club letter Your template/ })
    .click();
  await view().getByText('Welcome', { exact: true }).first().waitFor();
  const made = join(out, 'New.docx');
  await answer(made);
  await press('Save copy');
  await view()
    .getByText(/^Word copy saved/)
    .waitFor({ timeout: 60000 });
  python(
    `
import sys
from docx import Document
doc = Document(sys.argv[1])
assert doc.paragraphs[0].style.name.lower() == 'heading 1', doc.paragraphs[0].style.name
assert doc.paragraphs[0].style.font.size.pt == 30
assert doc.sections[0].header.paragraphs[0].text == 'For Example Club'
assert 'Made Up' not in doc.core_properties.author
`,
    made,
  );
}
