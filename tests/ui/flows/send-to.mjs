import assert from 'node:assert/strict';
import { mkdirSync, readFileSync, readdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';

// Exercise the explicit transfer and the path back, including a live table
// whose source changes after leaving Spreadsheet Studio.
export default async function sendTo({ page, home, post, answer, view, shot }) {
  const source = join(home, 'Registrations.csv'),
    folder = join(home, 'Notes');
  mkdirSync(folder);
  const original = 'ID,Count\n000127,42\n000128,52\n';
  writeFileSync(source, original);
  await post('/open', [source]);
  const enter = (name, where = view()) =>
    where
      .getByRole('button', { name, exact: typeof name === 'string' })
      .filter({ visible: true })
      .first()
      .press('Enter');
  const grid = view().getByRole('grid').first();
  const choose = async (name) => {
    await enter('Send to');
    const menu = page.getByRole('dialog', { name: 'Send to' });
    await menu.waitFor();
    await enter(name, menu);
  };
  await grid.press('ControlOrMeta+Home');
  await page.keyboard.press('ArrowDown');
  await page.keyboard.press('Shift+ArrowRight');
  await enter('Show all tools');
  await choose('Notes & Reminders');
  const add = page.getByRole('dialog', { name: 'Add to note' });
  await answer(folder);
  await enter('Choose a folder', add);
  await add.getByLabel('Note title').fill('Registration count');
  await enter('Add to note', add);
  await view().getByLabel('Title', { exact: true }).waitFor();
  const path = join(
    folder,
    readdirSync(folder).find((name) => name.endsWith('.md')),
  );
  assert.match(readFileSync(path, 'utf8'), /\| 000127 \| 42 \|/);

  // Only the project identity and request position belong in a note. Opening it
  // requires confirmation and leaves the server idle until an explicit Send.
  const project = join(home, 'Visits.api.json');
  const definition = JSON.stringify({
    name: 'Visits',
    environments: [{ name: 'Local', variables: [] }],
    requests: ['one', 'two'].map((name) => ({
      name,
      address: 'http://127.0.0.1:8080/' + name,
      method: 'GET',
      body: '',
      format: 'text',
      headers: [],
      query: [],
    })),
    samples: { seed: 1, tables: [] },
    routes: [],
  });
  writeFileSync(project, definition);
  await enter('Link a place');
  const places = page.getByRole('dialog', { name: 'Link a place' });
  await answer(project);
  await enter('Choose a file', places);
  await places.getByLabel('Link destination').selectOption('request');
  await places.getByLabel('Request').first().selectOption('2');
  await enter('Add link', places);
  await enter('Visits.api.json, request 2');
  await enter('Open linked request', page.getByRole('dialog', { name: 'Open linked request?' }));
  const address = view().getByLabel('Address', { exact: true });
  await address.waitFor();
  await page.waitForFunction(() => document.querySelector('input[aria-label="Address"]')?.value === 'http://127.0.0.1:8080/two');
  assert.equal(await address.inputValue(), 'http://127.0.0.1:8080/two');
  assert.equal(readFileSync(project, 'utf8'), definition);
  const saved = readFileSync(path, 'utf8');
  assert.match(saved, /Visits[.]api[.]json/);
  assert.doesNotMatch(saved, /127[.]0[.]0[.]1|http:/);
  await enter('Back to Notes & Reminders', page);
  await view().getByLabel('Search notes').waitFor();
  await enter('Back to Registrations.csv', page);
  await grid.waitFor();
  await view().getByText('A2:B2', { exact: true }).first().waitFor();
  await choose(/^API Studio/);
  await view().getByLabel('Run once per row').waitFor();
  assert.equal(await view().getByLabel('Run once per row').inputValue(), 'sheet');
  await enter('Review run');
  await view().getByText('2 requests · Local', { exact: true }).waitFor();
  await enter('Back to Registrations.csv', page);
  await grid.waitFor();
  await view().getByText('A2:B2', { exact: true }).first().waitFor();
  await choose('Document with a refreshable table');
  const cell = (value) => view().getByRole('cell', { name: value, exact: true }).first();
  await cell('000127').waitFor();
  await cell('42').waitFor();
  assert.equal(readFileSync(source, 'utf8'), original);
  const updated = original.replace('42', '43');
  writeFileSync(source, updated);
  await enter('Refresh');
  await answer(source);
  await enter('Choose updated file');
  const changes = page.getByRole('dialog', { name: 'Review table changes' });
  await changes.getByText('B2', { exact: true }).waitFor();
  await changes.getByText('43', { exact: true }).waitFor();
  await shot('send-to-document');
  await enter('Update table', changes);
  await cell('43').waitFor();
  assert.equal(readFileSync(source, 'utf8'), updated);
}
