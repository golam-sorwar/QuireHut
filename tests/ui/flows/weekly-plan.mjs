import { join } from 'node:path';
import { mkdirSync, readFileSync, readdirSync } from 'node:fs';
import assert from 'node:assert/strict';

export default async function weeklyPlan({ page, view, tool, answer, home, out, shot }) {
  const notebook = join(home, 'Study');
  mkdirSync(notebook);
  const button = (name, root = view()) => root.getByRole('button', { name, exact: true });
  const enter = (name, root) => button(name, root).press('Enter');
  await tool('Notes & Reminders');
  await view().locator('.scene.notes').getByRole('heading', { name: "What's on your mind?", exact: true }).waitFor();
  await answer(notebook);
  await enter('Choose a folder');
  // The buttons show before the folder is ready, and a key on a resting one does nothing.
  await view().getByRole('button', { name: 'Board', exact: true, disabled: false }).waitFor();
  await enter('Board');
  await enter('Add a task to To do');
  const dialog = page.getByRole('dialog', { name: 'New task' });
  const title = 'Prepare the reading list';
  await dialog.getByLabel('Task', { exact: true }).pressSequentially(title);
  await dialog.getByLabel('Priority', { exact: true }).press('h');
  const repeat = dialog.getByLabel('Repeat', { exact: true });
  await repeat.pressSequentially('weekly');
  assert.equal(await repeat.inputValue(), 'weekly');
  const sub = dialog.getByLabel('Subtasks', { exact: true });
  await sub.pressSequentially('Collect titles');
  await sub.press('Enter');
  await sub.pressSequentially('Ask the library');
  await enter('Save task', dialog);
  const lane = (name) => view().getByRole('region', { name, exact: true });
  const card = (name) => lane(name).locator('button[data-task]').filter({ hasText: title });
  await card('To do').press('ArrowRight');
  await card('Doing').waitFor();
  await enter('Undo task change');
  await card('To do').waitFor();
  await card('To do').press('ArrowRight');
  await card('Doing').waitFor();
  await shot('weekly-plan-board');
  await enter('Calendar');
  await enter('Week');
  await button('Next week').waitFor();
  await view().getByRole('region', { name: 'Task calendar' }).getByText(title, { exact: true }).first().waitFor();
  await shot('weekly-plan-calendar');
  const file = join(out, 'Study week.ics');
  await answer(file);
  await enter('Export calendar');
  await view().getByText('Saved a calendar with 1 task.', { exact: true }).waitFor();
  const ics = readFileSync(file, 'utf8');
  assert.match(ics, /RRULE:FREQ=WEEKLY/);
  assert.ok(ics.includes(title));
  const note = readdirSync(notebook).find((file) => file.endsWith('.md'));
  assert.ok(note);
  const body = readFileSync(join(notebook, note), 'utf8');
  for (const item of [title, '!high', '@weekly', '@doing', 'Collect titles', 'Ask the library'])
    assert.ok(body.includes(item), item);
}
