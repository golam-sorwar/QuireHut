import assert from 'node:assert/strict';
import { mkdirSync, readdirSync, readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { lineEnd } from '../keys.mjs';

const png = 'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==';
/** A folder of notes from other programs: finding, moving several, a new title, and a change from outside. */
export default async function notesOrder({ page, view, home, answer, shot }) {
  const folder = join(home, 'Vault'),
    picture = 'a'.repeat(32) + '.png';
  mkdirSync(join(folder, 'assets'), { recursive: true });
  writeFileSync(join(folder, 'assets', picture), Buffer.from(png, 'base64'));
  const write = (name, text) => writeFileSync(join(folder, name + '.md'), text);
  const read = (name) => readFileSync(join(folder, name + '.md'), 'utf8');
  write('Trip', '---\ncreated: 2020-01-01\n---\n# Trip\n\nTrain at nine.\n');
  write(
    'Packing',
    `![Bag](assets/${picture})\n\nFor the [[Trip]] and [[trip|the way]].\n\n[Map](./Trip.md#day) and \`[Example](Trip.md)\`\n\n- [ ] Lamp\n`,
  );
  write('Bread', 'Flour, water and a lamp to see by.\n');
  write('Soup', 'Onions.\n');
  const button = (name) => view().getByRole('button', { name, exact: true }).filter({ visible: true }).first();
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
  await view().getByRole('button', { name: 'Choose a folder' }).click();
  const list = view().getByRole('region', { name: 'Note list' });
  await list.getByRole('button', { name: 'Trip', exact: true }).waitFor();
  // The first real line, never the header or the title. It follows the names.
  await list.getByText('Train at nine.', { exact: true }).waitFor();
  await list.locator('.small-picture img').waitFor();

  // Every word is searched, and the list shows where it is.
  await view().getByRole('searchbox', { name: 'Search notes' }).fill('lamp');
  await list.locator('mark').first().waitFor();
  assert.deepEqual((await list.locator('mark').allInnerTexts()).sort(), ['Lamp', 'lamp']);
  await shot('notes search');
  await view().getByRole('searchbox', { name: 'Search notes' }).fill('');

  // A change to a note of another program stays in its file.
  await button('Trip').click();
  await field.getByText('Train at nine.').click();
  await page.keyboard.press(lineEnd);
  await page.keyboard.type(' Platform two.');
  await until(() => read('Trip').includes('Platform two.'), 'the change is in the same file');
  assert.match(read('Trip'), /^---\nnote: \{.*\}\ncreated: 2020-01-01\n---\n# Trip\n\nTrain at nine\. Platform two\.\n$/);
  assert.equal(readdirSync(folder).filter((f) => f.endsWith('.md')).length, 4);

  // A new title reaches the links in other notes.
  await view().getByRole('textbox', { name: 'Title' }).fill('Journey');
  await page.keyboard.press('Enter');
  await view().getByRole('dialog', { name: 'Update links after renaming?' }).waitFor();
  assert.ok(read('Packing').includes('[Map](./Trip.md#day)'), 'the preview has not changed the file');
  await button('Update links').click();
  await until(() => read('Packing').includes('[[Journey]] and [[Journey|the way]]'), 'links follow the title');
  assert.ok(read('Packing').includes('[Map](./Journey.md#day) and `[Example](Trip.md)`'));
  await view().getByText('Links in 1 note have the new title.').waitFor();
  assert.ok(readdirSync(folder).includes('Journey.md'));

  // Several notes go into a folder inside of a folder, by keyboard and back again.
  await button('Bread').click({ modifiers: ['ControlOrMeta'] });
  await button('Soup').click({ modifiers: ['ControlOrMeta'] });
  await list.getByText('2 chosen').waitFor();
  await shot('notes chosen');
  await button('Move to a folder, chosen notes').click();
  await page
    .getByRole('textbox', { name: 'Folder' })
    .or(page.getByRole('combobox', { name: 'Folder' }))
    .fill('Kitchen/Recipes');
  await page.keyboard.press('Enter');
  await list.getByText('Moved 2 notes.').waitFor();
  assert.ok(read('Bread').includes('folder/Kitchen/Recipes') && read('Soup').includes('folder/Kitchen/Recipes'));
  await button('Kitchen').click();
  await list.getByRole('button', { name: 'Soup', exact: true }).waitFor();
  await shot('notes in folders');
  await list.getByRole('button', { name: 'Undo', exact: true }).click();
  await until(() => !read('Bread').includes('folder/Kitchen'), 'both are back');
  await button('All').click();

  // Another program changes the open note while words here wait. Nobody's words are lost.
  await button('Bread').click();
  await field.getByText('Flour').click();
  await page.keyboard.press(lineEnd);
  await page.keyboard.type(' Mine.');
  const id = JSON.parse(
    await until(() => read('Bread').includes('Mine.'), 'saved').then(() => /note: (.*)/.exec(read('Bread'))[1]),
  ).id;
  await view().getByText('Saved', { exact: true }).waitFor();
  writeFileSync(join(folder, 'Bread.md'), read('Bread').replace('Mine.', 'Theirs, and longer.'));
  await page.keyboard.type(' More.');

  await page.getByRole('dialog', { name: 'This note was changed in another program' }).waitFor();
  await shot('notes both versions');
  assert.ok(read('Bread').includes('Theirs, and longer.'), 'nothing is replaced before a choice');
  await page.getByRole('button', { name: 'Keep my words' }).click();
  await until(() => read('Bread').includes('Mine. More.'), 'the chosen words are in the file');
  const history = join(folder, '.versions', id);
  assert.ok(
    readdirSync(history).some((f) => readFileSync(join(history, f), 'utf8').includes('Theirs, and longer.')),
    'the other words are in the history',
  );
  // With nothing waiting, words from outside simply appear.
  await page.waitForTimeout(600);
  writeFileSync(join(folder, 'Bread.md'), read('Bread').replace('Mine. More.', 'From outside.'));
  await page.evaluate(() => window.dispatchEvent(new Event('focus')));
  await field.getByText('From outside.').waitFor();
}
