import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';

export default async function documentLetters({ page, home, out, post, answer, view, shot, menu }) {
  const source = join(home, 'Form.docx'),
    sheet = join(home, 'Class.xlsx'),
    copy = join(out, 'Letters.docx');
  execFileSync('python3', [
    '-I',
    '-c',
    `
import sys
from docx import Document
from openpyxl import Workbook
doc=Document()
doc.add_paragraph('Dear ')
doc.add_paragraph('Your number is {{Code}}')
doc.save(sys.argv[1])
book=Workbook()
book.active.title='Class'
book.active.append(['Name','Code'])
for n in range(1,201):
    book.active.append(['Learner '+str(n),str(n).zfill(5)])
book.save(sys.argv[2])
`,
    source,
    sheet,
  ]);
  const original = readFileSync(source),
    list = readFileSync(sheet);
  await post('/open', [source]);
  const enter = async (name) => view().getByRole('button', { name, exact: true }).press('Enter');
  await view().locator('.reading .pages canvas').first().waitFor({ timeout: 60000 });
  await enter('Edit a copy');
  await view().getByLabel('Paragraph 1', { exact: true }).waitFor();
  await menu('Tools', 'Letters from a list');
  await answer(sheet);
  await enter('Choose spreadsheet');
  const dialog = page.getByRole('dialog', { name: 'Letters from a list' });
  await dialog.getByLabel('Letter paragraph').press('End');
  await enter('Name');
  await enter('Preview letters');
  await dialog.getByText('Dear Learner 1', { exact: true }).waitFor();
  await dialog.getByLabel('Preview row').selectOption({ label: 'Row 201' });
  await dialog.getByText('Dear Learner 200', { exact: true }).waitFor();
  await dialog.getByText('Your number is 00200', { exact: true }).waitFor();
  await shot('letter-preview');
  await answer(copy);
  await enter('Create 200 letters');
  await dialog.getByText(/Saved 200 letters/).waitFor({ timeout: 60000 });
  execFileSync('python3', [
    '-I',
    '-c',
    `
from docx import Document
import sys
paragraphs=Document(sys.argv[1]).paragraphs
assert len(paragraphs)==400,len(paragraphs)
for i in range(200):
    assert paragraphs[i*2].text=='Dear Learner '+str(i+1)
    assert paragraphs[i*2+1].text=='Your number is '+str(i+1).zfill(5)
    assert i==0 or paragraphs[i*2].paragraph_format.page_break_before
`,
    copy,
  ]);
  assert.deepEqual(readFileSync(source), original);
  assert.deepEqual(readFileSync(sheet), list);
}
