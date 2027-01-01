import assert from 'node:assert/strict';
import { existsSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';

// v1.1.0 (4b398c3) added Care settings but had no spreadsheetNameSeen. An unrecognised
// tool or shortcut in these open lists must not disappear when the page saves the rename hint.
async function settings110({ page, post, crash }, preferences) {
  const settings = {
    theme: 'dark',
    motion: 'reduced',
    homeSet: 'fresh',
    extension: { items: [1, 2, 3] },
    pins: ['data-studio', 'unrecognised-tool'],
    shortcuts: { 'unrecognised-command': 'Mod+Shift+J' },
    careReadings: [{ at: 1740000000000, logical: 24000, free: null, files: 6, recursive: true }],
  };
  writeFileSync(preferences, JSON.stringify(settings));
  await crash();
  const before = await post('/call', { do: 'settings' });
  assert.equal('extension' in before, false);
  assert.equal(before.spreadsheetNameSeen, false);
  assert.equal(before.keepRecents, true);
  assert.equal(before.keepUnsaved, true);
  await Promise.all([
    page.waitForResponse((r) => r.url().endsWith('/call') && r.request().postDataJSON().do === 'setSettings' && r.ok()),
    page.getByRole('list', { name: 'Pinned' }).getByRole('button', { name: 'Spreadsheet Studio', exact: true }).click(),
  ]);
  const after = JSON.parse(readFileSync(preferences, 'utf8'));
  for (const [key, value] of Object.entries(settings)) assert.deepEqual(after[key], value, key);
  assert.equal(after.spreadsheetNameSeen, true);
  await crash();
  assert.deepEqual(await post('/call', { do: 'settings' }), { ...before, spreadsheetNameSeen: true });
}

// v1.3.0 (78687f2) and v1.3.1 (f273376) share these on-disk shapes. Keep the fixture
// independent of current writers. The extension fields are probes, not a new format version.
function profile13(home) {
  const config = join(home, 'state', 'config');
  const source = join(home, 'Visits.csv');
  const csv = 'City,Guests\nRome,4\nBerlin,2\nRome,1\n';
  writeFileSync(source, csv);
  const folder = join(home, 'Notebook');
  mkdirSync(folder);
  const header = { id: '0123456789abcdef0123456789abcdef', title: 'Visits', tags: ['travel'], pinned: true, links: [] };
  const note = join(folder, 'Visits.md');
  const markdown = `---\nnote: ${JSON.stringify(header)}\n---\nCheck the guest list.\n`;
  writeFileSync(note, markdown);
  const reminder = {
    id: 'review',
    note: header.id,
    title: 'Review visits',
    date: '2099-04-04',
    time: null,
    zone: 'UTC',
    repeat: 'once',
    state: 'waiting',
    laterUntil: null,
    shown: [],
  };
  const project = {
    format: 2,
    name: 'Visits',
    environments: [{ name: 'Local', variables: [] }],
    requests: [
      {
        name: 'Visits',
        method: 'GET',
        address: 'http://127.0.0.1:8080/visits',
        query: [],
        headers: [],
        body: '',
        format: 'text',
      },
    ],
    samples: { seed: 1, tables: [] },
    routes: [],
  };
  const reply = { method: 'POST', local: true, at: 1740000000000, status: 204, elapsed: 7, bytes: 0 };
  const view = {
    id: '{CDEEFC80-0D85-4FC5-BBE8-D77456C81892}',
    name: 'Only Rome',
    filters: [{ col: 1, op: 'equals', value: 'Rome' }],
    sort: [],
    headings: { 1: 'City' },
    extension: { labels: ['Roma', null] },
  };
  const sheet = {
    path: source,
    data: {
      views: { 'Visits.csv': [view] },
      numbers: { decimal: ',', group: '.', dates: 'd.m.y' },
      extension: { visible: false },
    },
    extension: { layout: [3, 0] },
  };
  const files = {
    'settings.json': { theme: 'light', homeSet: 'fresh', keepRecents: true, keepUnsaved: true, spreadsheetNameSeen: true },
    'history.json': [{ id: 'visits', path: source, at: 1740000000, what: 'opened' }],
    'spreadsheets.json': [sheet],
    'api-history.json': [reply],
    'api-draft.json': project,
    'notebook.json': folder,
    'reminders.json': [reminder],
  };
  const snapshot = Object.entries(files).map(([name, value]) => [join(config, name), JSON.stringify(value)]);
  const restore = () => {
    for (const [file, bytes] of snapshot) writeFileSync(file, bytes);
  };
  const unchanged = () => {
    assert.equal(readFileSync(source, 'utf8'), csv);
    assert.equal(readFileSync(note, 'utf8'), markdown);
    for (const name of ['settings.json', 'api-draft.json', 'notebook.json', 'reminders.json'])
      assert.equal(readFileSync(join(config, name), 'utf8'), JSON.stringify(files[name]), name);
  };
  return { restore, unchanged, reminder, project, reply, sheet };
}

export async function checkProfiles(app) {
  const { page, view, home, post, crash } = app;
  const config = join(home, 'state', 'config');
  await settings110(app, join(config, 'settings.json'));
  const { restore, unchanged, reminder, project, reply, sheet } = profile13(home);
  const kept = join(config, 'spreadsheets.json');
  const legacy = join(config, 'api-history.json');
  const history = () => post('/call', { do: 'apiStudio', ask: { act: 'history' } });
  const pane = view().getByRole('region', { name: 'Spreadsheet Studio' });
  const dialog = page.getByRole('dialog');
  const menu = async (name) => {
    await pane.getByRole('button', { name: 'Saved views', exact: true }).click();
    await page.getByRole('group', { name: 'Saved views' }).getByRole('button', { name }).click();
  };
  const past = page.locator('.past');
  const visit = () => page.getByRole('button', { name: 'History', exact: true }).click();
  const reopen = async (name) => {
    await crash();
    await visit();
    await past.getByRole('button', { name: /^Visits\.csv/ }).click();
    // Without a filter 50 empty rows follow the data.
    await pane.locator('[role="grid"][aria-rowcount="55"]').waitFor();
    await menu(name);
    await pane.locator('[role="grid"][aria-rowcount="4"]').waitFor();
    const cells = pane.getByRole('gridcell');
    await cells
      .filter({ hasText: /^Rome$/ })
      .nth(1)
      .waitFor();
    // The empty columns after the data say nothing.
    assert.deepEqual((await cells.allTextContents()).filter(Boolean), ['City', 'Guests', 'Rome', '4', 'Rome', '1']);
    await pane.getByText('1.234,56 · 15.03.2024', { exact: true }).waitFor();
  };
  const rename = async (name) => {
    await menu(/Rename/);
    await dialog.getByLabel('Name of the view').fill(name);
    await dialog.getByRole('button', { name: 'Rename', exact: true }).click();
  };
  restore();
  await reopen('Only Rome');
  const expectedHistory = { enabled: true, saved: true, answers: false, entries: [{ ...reply, outcome: 'answered' }] };
  assert.deepEqual(await history(), expectedHistory);
  // Work of an earlier version gets the new format when it is read. Everything in it stays.
  assert.deepEqual(await post('/call', { do: 'apiStudio', ask: { act: 'recover' } }), { ...project, format: 3 });
  const { notes } = await post('/call', { do: 'notebook', ask: { act: 'list' } });
  assert.deepEqual(
    notes.map((n) => n.id),
    [reminder.note],
  );
  assert.deepEqual(await post('/call', { do: 'reminders', ask: { act: 'list' } }), [reminder]);
  await rename('Rome visits');
  await dialog.waitFor({ state: 'hidden' });
  const renamed = structuredClone(sheet);
  renamed.data.views['Visits.csv'][0].name = 'Rome visits';
  assert.deepEqual(JSON.parse(readFileSync(kept, 'utf8')), [renamed]);
  await reopen('Rome visits');
  unchanged();

  // A conflicting record arriving while the file is open must stop the save, not reset the profile.
  const ambiguous = JSON.stringify([sheet, renamed]);
  writeFileSync(kept, ambiguous);
  const [refused] = await Promise.all([
    page.waitForResponse((r) => r.url().endsWith('/call') && r.request().postDataJSON().kind === 'sheet.kept'),
    rename('Not saved'),
  ]);
  assert.equal(refused.status(), 400);
  assert.equal((await refused.json()).code, 'damaged');
  await dialog.getByRole('alert').waitFor();
  assert.equal(readFileSync(kept, 'utf8'), ambiguous);
  assert.equal(readFileSync(legacy, 'utf8'), JSON.stringify([reply]));
  unchanged();

  // API history has a closed set of safe fields. Keep an unknown row on disk but never return it to the page.
  const unknown = JSON.stringify([{ ...reply, extension: ['unrecognised'] }]);
  writeFileSync(legacy, unknown);
  await crash();
  assert.deepEqual(await history(), { enabled: true, saved: false, answers: false, entries: [] });
  assert.equal(readFileSync(legacy, 'utf8'), unknown);
  assert.equal(readFileSync(kept, 'utf8'), ambiguous);

  // Roll back just the disposable profile snapshot. This runs the current reader, not an old binary.
  restore();
  await reopen('Only Rome');
  assert.deepEqual(await history(), expectedHistory);
  assert.equal(readFileSync(kept, 'utf8'), JSON.stringify([sheet]));
  await rename('Rome visits');
  await dialog.waitFor({ state: 'hidden' });
  const saved = readFileSync(kept, 'utf8');
  assert.deepEqual(JSON.parse(saved), [renamed]);
  await visit();
  const clear = past.getByRole('button', { name: 'Clear history' });
  await clear.click();
  assert.match(await dialog.innerText(), /Spreadsheet views saved only on this computer will also be deleted/i);
  await dialog.getByRole('button', { name: 'Cancel' }).click();
  assert.equal(readFileSync(kept, 'utf8'), saved);
  assert.equal(readFileSync(legacy, 'utf8'), JSON.stringify([reply]));
  await clear.click();
  await dialog.getByRole('button', { name: 'Clear history' }).click();
  await past.getByText('Nothing here yet').waitFor();
  await crash();
  assert.deepEqual(await post('/call', { do: 'history' }), []);
  assert.deepEqual(await history(), { enabled: true, saved: true, answers: false, entries: [] });
  assert.ok(!existsSync(kept) && !existsSync(legacy));
  unchanged();
}
