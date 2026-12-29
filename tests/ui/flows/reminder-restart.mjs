import { join } from 'node:path';
import { mkdirSync, readFileSync, readdirSync } from 'node:fs';
import assert from 'node:assert/strict';
export default async function reminderRestart(a) {
  const p = a.page,
    k = p.keyboard;
  await p.setViewportSize({ width: 900, height: 600 });
  const shot = async (n) => a.shot('reminder-' + n);
  const enter = async (name) => p.getByRole('button', { name, exact: true }).filter({ visible: true }).first().press('Enter');
  const notes = join(a.home, 'Notebook');
  mkdirSync(notes);

  await k.press('ControlOrMeta+k');
  const box = p.getByRole('combobox', { name: 'Search tools' });
  await box.fill('Notes & Reminders');
  await p.getByRole('option', { selected: true }).filter({ hasText: 'Notes & Reminders' }).waitFor();
  await box.press('Enter');
  await a.answer(notes);
  await enter('Choose a folder');
  // The buttons show before the folder is ready, and a key on a resting one does nothing.
  const create = p.getByRole('button', { name: 'New note', exact: true, disabled: false });
  await create.filter({ visible: true }).first().waitFor();
  await enter('New note');
  // The menu would close again when the cursor comes into the new note.
  await p.waitForFunction(() => document.activeElement?.getAttribute('aria-label') === 'Note text');
  await enter('View');
  await enter('Show source');
  await p.locator('textarea[aria-label="Markdown source"]').waitFor();
  await k.type('Pack the test folder');
  await p.getByLabel('Title', { exact: true }).fill('Classroom');
  await k.press('ControlOrMeta+s');
  await p.getByText('Saved', { exact: true }).first().waitFor();
  await enter('Remind me');
  const repeat = p.getByRole('combobox', { name: 'Repeat' });
  await repeat.press('m');
  assert.equal(await repeat.inputValue(), 'monthly');
  assert.equal(await p.getByRole('dialog').getByRole('listitem').count(), 3);
  await shot('edit');
  await p.keyboard.press('Escape');
  await enter('Remind me');
  await repeat.waitFor();
  assert.equal(await repeat.inputValue(), 'once');
  await p.getByLabel('Pick a date').fill('2025-03-01');
  await enter('Save reminder');
  await p.locator('.notes .due').waitFor();
  await shot('due');
  assert.ok(
    readdirSync(notes).some((n) => n.endsWith('.md') && readFileSync(join(notes, n), 'utf8').includes('Pack the test folder')),
  );
  await a.crash();
  await p.getByRole('region', { name: 'Due reminders' }).waitFor();
  await shot('home');
  assert.equal(await p.getByText('Changes that weren’t saved', { exact: true }).count(), 0);
  const due = p.getByRole('region', { name: 'Due reminders' });
  assert.equal(await due.getByText('Classroom').count(), 1);
  await due.getByRole('button', { name: /^Open / }).press('Enter');
  await p.locator('.notes .due').waitFor();
  await p.locator('.notes .due').getByRole('button', { name: /^Mark done: / }).press('Enter');
  await p.locator('.notes .due').waitFor({ state: 'hidden' });
  const saved = await a.post('/call', { do: 'reminders', ask: { act: 'list' } });
  assert.equal(saved[0].state, 'done');
  assert.equal(saved[0].shown.length, 1);
  assert.deepEqual(a.remote, []);
  assert.deepEqual(a.errors, []);
}
