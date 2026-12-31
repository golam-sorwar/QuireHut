import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { existsSync, mkdirSync, readdirSync, readFileSync, renameSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';

const note = (id, title, text) =>
  `---\nnote: {"id":"${id.repeat(32)}","title":"${title}","tags":[],"pinned":false,"links":[]}\n---\n${text}\n`;
/** A notebook that is backed up, changed and restored, and one that another program left two versions of a note in. */
export default async function notesBackup({ page, view, home, answer, drop, crash, shot }) {
  const folder = join(home, 'Notebook'),
    zip = join(home, 'Notebook-backup.zip');
  mkdirSync(folder);
  writeFileSync(join(folder, 'Garden.md'), note('1', 'Garden', 'Beans by the wall'));
  writeFileSync(join(home, 'Seeds.csv'), 'a,b\n1,2\n');
  const button = (name, within = view()) => within.getByRole('button', { name, exact: true }).filter({ visible: true }).first();
  // A key press does not wait for a button that is switched off while the notes are read. A trial click does.
  const enter = async (name, within) => {
    await button(name, within).click({ trial: true });
    await button(name, within).press('Enter');
  };
  const read = (name) => readFileSync(join(folder, name), 'utf8');
  const until = async (test, words) => {
    for (let i = 0; i < 80 && !test(); i++) await page.waitForTimeout(100);
    assert.ok(test(), words);
  };
  const open = async () => {
    await page.keyboard.press('ControlOrMeta+k');
    const box = page.getByRole('combobox', { name: 'Search tools' });
    await box.fill('Notes & Reminders');
    await page.getByRole('option', { selected: true }).filter({ hasText: 'Notes & Reminders' }).waitFor();
    await box.press('Enter');
  };
  const field = view().getByRole('textbox', { name: 'Note text' });
  await open();
  await answer(folder);
  await button('Choose a folder').click();
  await field.getByText('Beans by the wall').click();

  // A copy of a file comes into the notebook and opens without the original.
  await drop(join(home, 'Seeds.csv'));
  await page
    .getByRole('dialog', { name: 'Add Seeds.csv' })
    .getByRole('button', { name: /^Copy it into the notebook/ })
    .click();
  await until(() => read('Garden.md').includes('attachments/Seeds.csv'), 'the note names its copy');
  assert.deepEqual(readdirSync(join(folder, 'attachments')), ['Seeds.csv']);
  renameSync(join(home, 'Seeds.csv'), join(home, 'Elsewhere.csv'));

  await enter('File');
  await enter('Back up notebook…');
  const backup = page.getByRole('dialog', { name: 'Back up notebook' });
  await backup.getByText('1 attached file').waitFor();
  await answer(zip);
  await enter('Save ZIP…', backup);
  await backup.getByText('Saved Notebook-backup.zip.').waitFor();
  await enter('Close', backup);

  // The note changes after the backup. Restoring keeps both, and one undo takes the second one away again.
  writeFileSync(join(folder, 'Garden.md'), read('Garden.md').replace('Beans', 'Peas'));
  const changed = read('Garden.md');
  await enter('File');
  await enter('Restore a backup…');
  const restore = page.getByRole('dialog', { name: 'Restore a backup' });
  await answer(zip);
  await enter('Choose a ZIP…', restore);
  await restore.getByText('0 to add · 1 already here · 1 different').waitFor();
  await shot('notes restore');
  await enter('Restore', restore);
  await restore.getByText(/Kept both versions of 1/).waitFor();
  assert.equal(read('Garden.md'), changed);
  assert.match(read('Garden (backup).md'), /Beans by the wall/);
  const config = join(home, 'state/config');
  const journal = readdirSync(config).find((name) => name.startsWith('note-restore-'));
  assert.ok(journal, 'the words from before wait for the undo');
  await enter('Undo restore', restore);
  const undo = page.getByRole('dialog', { name: 'Undo restore' });
  await enter('Take back the restore', undo);
  await restore.getByText(/as it was before/).waitFor();
  await enter('Close', restore);
  assert.equal(read('Garden.md'), changed);
  assert.ok(!readdirSync(folder).includes('Garden (backup).md'));

  // Another program leaves a second version. It is still a question after a restart, until a person chooses.
  writeFileSync(join(folder, 'Garden (conflicted copy).md'), changed.replace('Peas', 'Roses'));
  await crash();
  await open();
  await enter('Compare versions');
  const versions = page.getByRole('dialog', { name: 'Two versions of this note' });
  await versions.getByText('Roses by the wall').waitFor();
  await shot('notes two versions');
  await enter('Use the second', versions);
  await versions.waitFor({ state: 'detached' });
  await until(() => read('Garden.md').includes('Roses by the wall'), 'the chosen words are in the note');
  assert.ok(!readdirSync(folder).includes('Garden (conflicted copy).md'));
  await button('Compare versions').waitFor({ state: 'detached' });

  // A restore that stopped is taken back at the next start. A file with the same words that it did not make stays.
  const mine = 'Written elsewhere\n';
  writeFileSync(join(folder, 'Elsewhere.md'), mine);
  mkdirSync(join(config, journal), { recursive: true });
  const digest = createHash('sha256').update(mine).digest('hex');
  const step = { step: 'new', at: 'Elsewhere.md', digest, own: null };
  const steps = { phase: 'files', stage: '.note-restore-' + 'a'.repeat(32), steps: [step] };
  writeFileSync(join(config, journal, 'steps.json'), JSON.stringify(steps));
  await crash();
  await open();
  const said = view().getByText('A restore was stopped before it was complete.', { exact: false });
  await said.first().waitFor();
  assert.match(await said.first().innerText(), /1 file changed in the meantime and stayed/);
  await shot('notes stopped restore');
  assert.equal(readFileSync(join(folder, 'Elsewhere.md'), 'utf8'), mine);
  assert.ok(!existsSync(join(config, journal, 'steps.json')));
  await enter('Dismiss');
  await said.first().waitFor({ state: 'detached' });

  // Steps that can't be read are never guessed. A person can go on with the notebook as it is.
  mkdirSync(join(config, journal), { recursive: true });
  writeFileSync(join(config, journal, 'steps.json'), 'damaged');
  const before = readdirSync(folder).sort();
  await crash();
  await open();
  await button('Try again').click({ trial: true });
  await shot('notes unreadable restore');
  await enter('Keep the notebook as it is…');
  const keep = page.getByRole('dialog', { name: 'Keep the notebook as it is?' });
  await keep.waitFor();
  await shot('notes keep notebook');
  await enter('Keep the notebook as it is', keep);
  await keep.waitFor({ state: 'detached' });
  await button('Try again').waitFor({ state: 'detached' });
  assert.deepEqual(readdirSync(folder).sort(), before);
  const kept = readdirSync(config).find((name) => name.startsWith('kept-note-restore-'));
  assert.equal(readFileSync(join(config, kept, 'steps.json'), 'utf8'), 'damaged');
}
