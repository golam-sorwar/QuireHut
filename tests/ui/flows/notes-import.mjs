import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { copyFileSync, mkdirSync, readdirSync, readFileSync, writeFileSync } from 'node:fs';
import { basename, join } from 'node:path';

export default async function notesImport({ page, view, home, answer, post, shot, fx }) {
  const notebook = join(home, 'Notebook');
  mkdirSync(notebook);
  const zip = join(home, 'Notes.zip');
  const evernote = join(home, 'Meeting.enex');
  const image = join(fx, 'mark.png');
  execFileSync('python3', [
    '-I',
    '-c',
    `import json, sys, zipfile
with zipfile.ZipFile(sys.argv[1], 'x') as out:
    out.write(sys.argv[2], 'Visit.png')
    out.writestr('Campus.md', '# Campus visit\\nTags: work\\nmodified: 2024-02-29 10:00:00\\n![Room](Visit.png)\\n[Read](Reading.md)')
    out.writestr('Reading.md', '# Reading list\\nTwo books')
    out.writestr('Lunch.json', json.dumps({'title': 'Kitchen list', 'createdTimestampUsec': 1709200800000000, 'labels': [{'name': 'school'}], 'listContent': [{'text': 'Print names','isChecked': True}]}))
    out.writestr('Broken.json', '{')
`,
    zip,
    image,
  ]);
  writeFileSync(
    evernote,
    '<en-export><note><title>Annual meeting</title><created>20240229T100000Z</created><content><![CDATA[<en-note>Bring forms</en-note>]]></content></note></en-export>',
  );
  const originals = [zip, evernote].map((path) => readFileSync(path));
  const read = () => post('/call', { do: 'notebook', ask: { act: 'list' } });
  const button = (name, where = view()) => where.getByRole('button', { name, exact: true }).filter({ visible: true }).first();
  const enter = (name, where) => button(name, where).press('Enter');
  const keys = page.keyboard;
  const dialog = page.getByRole('dialog');
  const body = view().getByLabel('Markdown source', { exact: true });
  const saved = () => view().getByText('Saved', { exact: true }).first().waitFor();
  await keys.press('ControlOrMeta+k');
  const box = page.getByRole('combobox', { name: 'Search tools' });
  await box.fill('Notes & Reminders');
  await page.getByRole('option', { selected: true }).filter({ hasText: 'Notes & Reminders' }).waitFor();
  await box.press('Enter');
  await answer(notebook);
  await enter('Choose a folder');
  // The buttons show before the folder is ready, and a key on a resting one does nothing.
  await view().getByRole('button', { name: 'New note', exact: true, disabled: false }).first().waitFor();
  await enter('New note');
  // The menu offers this only once the note is open.
  await view().getByRole('textbox', { name: 'Note text' }).waitFor();
  await enter('View');
  await enter('Show source');
  await body.fill('First draft');
  await keys.press('ControlOrMeta+s');
  await saved();
  await body.fill('Second draft');
  await keys.press('ControlOrMeta+s');
  await saved();
  await enter('File');
  await enter('Version history');
  await dialog.getByLabel('Version preview').waitFor();
  assert.equal(await dialog.getByLabel('Version preview').textContent(), 'First draft');
  assert.equal(await body.inputValue(), 'Second draft');
  await shot('note-versions');
  await enter('Restore this version', dialog);
  await dialog.waitFor({ state: 'hidden' });
  await page.waitForFunction(() => document.querySelector('[aria-label="Markdown source"]')?.value === 'First draft');
  const before = (await read()).notes;
  assert.equal(before.length, 1);
  assert.equal(before[0].text, 'First draft');
  await enter('File');
  await enter('Import notes…');
  // A folder gives the same preview as its files. What can't become a note is not counted.
  const both = join(home, 'Exports');
  mkdirSync(both, { recursive: true });
  for (const path of [zip, evernote]) copyFileSync(path, join(both, basename(path)));
  writeFileSync(join(both, 'Film.mp4'), 'no film');
  await answer(both);
  await enter('Choose a folder', dialog);
  await button('Import 4 notes', dialog).waitFor();
  assert.ok(!(await dialog.innerText()).includes('Film'));
  await enter('Cancel', dialog);
  await enter('File');
  await enter('Import notes…');
  await answer(zip, evernote);
  await enter('Choose files', dialog);
  await button('Import 4 notes', dialog).waitFor();
  const preview = await dialog.innerText();
  for (const title of ['Campus visit', 'Reading list', 'Kitchen list', 'Annual meeting', 'Broken.json'])
    assert.ok(preview.includes(title), title);
  assert.match(preview, /1 picture/);
  assert.equal((await read()).notes.length, 1);
  await shot('note-import');
  await enter('Import 4 notes', dialog);
  await button('Undo import', dialog).waitFor();
  const imported = (await read()).notes;
  assert.equal(imported.length, 5);
  const lunch = imported.find((n) => n.title === 'Kitchen list');
  assert.equal(lunch.modified, 1709200800000);
  assert.deepEqual(lunch.tags, ['school']);
  // The list shows the words alone. The tick has to be in the file.
  assert.equal(lunch.text, 'Print names');
  const campus = imported.find((n) => n.title === 'Campus visit');
  const reading = imported.find((n) => n.title === 'Reading list');
  assert.equal(JSON.parse(campus.links[0]).note, reading.id);
  const files = readdirSync(notebook).filter((f) => f.endsWith('.md'));
  assert.equal(files.length, 5);
  assert.ok(files.some((f) => /^- \[x\] Print names$/m.test(readFileSync(join(notebook, f), 'utf8'))));
  assert.ok(files.some((f) => readFileSync(join(notebook, f), 'utf8').includes('[[Reading list]]')));
  const assets = join(notebook, 'assets');
  const pictures = readdirSync(assets);
  assert.equal(pictures.length, 1);
  assert.deepEqual(readFileSync(join(assets, pictures[0])), readFileSync(image));
  await enter('Undo import', dialog);
  assert.equal((await read()).notes.length, 5);
  await enter('Remove imported notes', dialog);
  await dialog.getByText('Moved 4 imported notes to Deleted.').waitFor();
  await enter('Close', dialog);
  const result = await read();
  assert.deepEqual(result.notes, before);
  assert.equal(result.deleted.length, 4);
  assert.equal(readdirSync(join(notebook, 'Deleted')).filter((f) => f.endsWith('.md')).length, 4);
  for (const [i, path] of [zip, evernote].entries()) assert.deepEqual(readFileSync(path), originals[i]);
}
