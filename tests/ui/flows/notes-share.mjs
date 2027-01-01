import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { mkdirSync, readdirSync, readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { lineEnd } from '../keys.mjs';

const png = 'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==';
/** Files dropped into a note, a note from a template, and a note as PDF, Word document and web page. */
export default async function notesShare({ page, view, home, answer, drop, shot }) {
  const folder = join(home, 'Notebook'),
    out = join(home, 'Shared');
  mkdirSync(folder);
  mkdirSync(out);
  writeFileSync(join(folder, 'Garden.md'), 'Beans by the [[Wall|old wall]].\n\n![Outside](../Outside.png)\n');
  writeFileSync(join(home, 'Outside.png'), Buffer.from(png, 'base64'));
  writeFileSync(join(home, 'Bed [1].png'), Buffer.from(png, 'base64'));
  writeFileSync(join(home, 'Seeds.csv'), 'a,b\n1,2\n');
  writeFileSync(join(home, 'Wrong.png'), 'no picture');
  const read = (name) => readFileSync(join(folder, name + '.md'), 'utf8');
  const button = (name) => view().getByRole('button', { name, exact: true }).filter({ visible: true }).first();
  const enter = (name) => button(name).press('Enter');
  const until = async (test, words) => {
    for (let i = 0; i < 80 && !test(); i++) await page.waitForTimeout(100);
    assert.ok(test(), words);
  };
  const field = view().getByRole('textbox', { name: 'Note text' });
  await page.keyboard.press('ControlOrMeta+k');
  await page.getByRole('combobox', { name: 'Search tools' }).fill('Notes & Reminders');
  await page.waitForTimeout(300);
  await page.keyboard.press('Enter');
  await answer(folder);
  await button('Choose a folder').click();
  await field.getByText('Beans by the').click();
  await page.keyboard.press(lineEnd);
  await page.keyboard.press('Enter');

  // A picture comes into the text, another file is linked, and one that cannot be used is named.
  await drop(join(home, 'Bed [1].png'), join(home, 'Seeds.csv'), join(home, 'Wrong.png'));
  const question = page.getByRole('dialog', { name: 'Add Seeds.csv' });
  await question.getByRole('button', { name: /^Keep it as an attached file/ }).click();
  await field.locator('img[alt^="Bed"]').waitFor();
  await view().getByText('Not added: Wrong.png').waitFor();
  await until(() => read('Garden').includes('Seeds.csv'), 'the file is linked from the note');
  assert.match(read('Garden'), /!\[Bed 1\]\(assets\/[0-9a-f]{32}\.png\)/);
  assert.equal(readdirSync(join(folder, 'assets')).length, 1);
  await shot('notes dropped');

  // Printed and saved elsewhere with its title and its picture, and the note itself stays as it was.
  const before = read('Garden');
  await enter('File');
  await enter('Print or save as PDF…');
  const pages = view().getByRole('region', { name: 'Print or save as PDF' });
  await pages.locator('canvas, img').first().waitFor({ timeout: 30000 });
  await shot('notes pages');
  await enter('Back to the notes');
  for (const [format, name, sign] of [
    ['docx', 'Garden.docx', 'PK'],
    ['html', 'Garden.html', 'data:image/png'],
    ['pdf', 'Garden.pdf', '%PDF'],
  ]) {
    await enter('File');
    await enter('Save as Word, web page or other…');
    const dialog = page.getByRole('dialog', { name: 'Save in another format' });
    await dialog.getByLabel('Format').selectOption(format);
    const save = dialog.getByRole('button', { name: 'Save…' });
    await page.waitForFunction(() => !document.querySelector('[role=dialog] button[type=submit]')?.disabled, null, {
      timeout: 30000,
    });
    await answer(join(out, name));
    await save.click();
    await until(() => readdirSync(out).includes(name), name + ' is saved');
    await dialog.waitFor({ state: 'detached' });
    const made = readFileSync(join(out, name)).toString('latin1');
    assert.ok(made.includes(sign), name);
    if (format === 'html')
      assert.ok(made.includes('Garden</h1>') && made.includes('old wall') && !made.includes('[['), 'title and words');
    if (format === 'html') assert.equal(made.match(/data:image\/png/g).length, 1, 'only pictures of the notebook come along');
  }
  assert.equal(read('Garden'), before);

  // A list from a template, with the cursor ready in the text.
  await enter('Insert');
  await enter('Shopping list');
  await field.getByText('Cupboard').waitFor();
  await until(() => readdirSync(folder).includes('Shopping.md'), 'the new note is saved');
  assert.ok(read('Shopping').includes('## Fridge\n\n- [ ] '));

  // Start the backup while the latest edit may still be waiting for its save.
  await field.getByText('Cupboard').click();
  await page.keyboard.press(lineEnd);
  await page.keyboard.insertText(' shelves');
  await enter('File');
  await enter('Back up notebook…');
  const backup = page.getByRole('dialog', { name: 'Back up notebook' });
  await backup.getByText(/2 notes · 1 picture/).waitFor();
  assert.ok(read('Shopping').includes('Cupboard shelves'));
  await backup.getByText(/Deleted notes, previous versions, drafts/).waitFor();
  await shot('notebook backup');
  const saveZip = backup.getByRole('button', { name: 'Save ZIP…' });
  const review = backup.getByRole('button', { name: 'Review again' });
  const zip = join(out, 'Copy.zip');
  writeFileSync(join(folder, 'More.md'), 'New note');
  await answer(zip);
  await saveZip.click();
  await backup.getByText(/The notebook changed/).waitFor();
  assert.ok(!readdirSync(out).includes('Copy.zip'));
  await review.click();
  await backup.getByText(/3 notes · 1 picture/).waitFor();
  writeFileSync(join(out, 'Old.zip'), 'Keep');
  await answer(join(out, 'Old.zip'));
  await saveZip.click();
  await backup.getByText(/That name is taken/).waitFor();
  assert.equal(readFileSync(join(out, 'Old.zip'), 'utf8'), 'Keep');
  await review.click();
  await answer(zip);
  await saveZip.click();
  await backup.getByText('Saved Copy.zip.').waitFor();
  await backup.getByRole('button', { name: 'Close' }).click();
  execFileSync('python3', [
    '-I',
    '-c',
    `import sys, pathlib, zipfile
folder = pathlib.Path(sys.argv[2])
with zipfile.ZipFile(sys.argv[1]) as z:
    names = ['Garden.md', 'More.md', 'Shopping.md', 'assets/' + sys.argv[3]]
    assert sorted(z.namelist()) == sorted(names + ['contents.json'])
    for name in names:
        assert z.read(name) == (folder / name).read_bytes()`,
    zip,
    folder,
    readdirSync(join(folder, 'assets'))[0],
  ]);
  assert.equal(read('Garden'), before);
}
