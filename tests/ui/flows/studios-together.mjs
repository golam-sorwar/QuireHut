import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { mkdirSync, readFileSync, readdirSync, writeFileSync } from 'node:fs';
import { createServer } from 'node:http';
import { join } from 'node:path';

/** Each way from one studio to another, up to the file that is saved at its end. Another program reads those files. */
export default async function studiosTogether({ page, view, home, out, post, answer, tool, press, shot }) {
  const folder = join(home, 'Notebook');
  mkdirSync(folder);
  const python = (code, ...args) => execFileSync('python3', ['-I', '-c', code, ...args], { encoding: 'utf8' });
  const cells = (path) =>
    JSON.parse(
      python(
        `import sys,json,openpyxl
s=openpyxl.load_workbook(sys.argv[1]).active
rows=[[c.value for c in r] for r in s.iter_rows()]
wide=max(i+1 for r in rows for i,v in enumerate(r) if v is not None)
print(json.dumps([r[:wide] for r in rows if any(v is not None for v in r)]))`,
        path,
      ),
    );
  const button = (name, where = view()) =>
    where
      .getByRole('button', { name, exact: typeof name === 'string' })
      .filter({ visible: true })
      .first();
  const until = async (test, words) => {
    for (let i = 0; i < 100 && !test(); i++) await page.waitForTimeout(100);
    assert.ok(test(), words);
  };
  const notes = () =>
    readdirSync(folder)
      .filter((name) => name.endsWith('.md'))
      .map((name) => readFileSync(join(folder, name), 'utf8'));
  const send = async (to) => {
    await button('Send to').click();
    await button(to, page.getByRole('dialog', { name: 'Send to' })).click();
  };
  const pane = () => view().getByRole('region', { name: 'Spreadsheet Studio' });
  const saveSheet = async (path, reviewed = false) => {
    await answer(path);
    await button('Save a copy').click();
    if (reviewed) await view().locator('.panel, aside').getByRole('button', { name: 'Save a copy', exact: true }).click();
    await until(() => readdirSync(out).includes(path.split(/[\\/]/).at(-1)), 'the workbook is saved');
  };
  mkdirSync(out, { recursive: true });

  // A table of a note becomes a sheet. A code block that shows a table is not one.
  const written =
    '```\n| Not | this |\n| --- | --- |\n```\n\n| Item | Code |\n| --- | --- |\n| **Milk** | 007 |\n| Bread | 012 |\n';
  writeFileSync(join(folder, 'Shopping.md'), written);
  await tool('Notes & Reminders');
  await answer(folder);
  await button('Choose a folder').click();
  await view().getByText('Milk').first().waitFor();
  await button('Send to').click();
  await page.getByText('The table Item, Code').waitFor();
  await shot('together-note-table');
  await button(/^Spreadsheet Studio/, page.getByRole('dialog', { name: 'Send to' })).click();
  await pane().getByRole('gridcell').filter({ hasText: /^007$/ }).first().waitFor();
  // It can be edited at once.
  await pane()
    .getByRole('gridcell')
    .filter({ hasText: /^Bread$/ })
    .first()
    .click();
  await page.keyboard.type('Rye bread');
  await page.keyboard.press('Enter');
  await pane()
    .getByRole('gridcell')
    .filter({ hasText: /^Rye bread$/ })
    .first()
    .waitFor();
  await saveSheet(join(out, 'Shopping.xlsx'));
  assert.deepEqual(cells(join(out, 'Shopping.xlsx')), [
    ['Item', 'Code'],
    ['Milk', '007'],
    ['Rye bread', '012'],
  ]);
  assert.equal(readFileSync(join(folder, 'Shopping.md'), 'utf8'), written);

  // An answer of a server goes to a note without its secrets, and to a sheet.
  const body = JSON.stringify([
    { ref: '0042', city: 'Cork', access_token: 'kept-out-4711' },
    { ref: '0043', city: 'Galway', access_token: 'kept-out-4712' },
  ]);
  const server = createServer((_, res) => res.writeHead(200, { 'Content-Type': 'application/json' }).end(body));
  await new Promise((done) => server.listen(0, '127.0.0.1', done));
  try {
    await page.locator('nav').getByRole('button', { name: 'Home', exact: true }).first().click();
    await tool('Developer Tools');
    await view()
      .getByRole('tab', { name: /API Studio/ })
      .click();
    await button('New project').click();
    await view()
      .getByLabel('Address', { exact: true })
      .fill('http://127.0.0.1:' + server.address().port + '/visits');
    await press('Send request');
    await send('Notes & Reminders');
    const add = page.getByRole('dialog', { name: 'Add to note' });
    await add.getByLabel('Note title').fill('Visits from the server');
    await button('Add to note', add).click();
    await until(() => notes().some((text) => text.includes('"city": "Galway"')), 'the answer is in a note');
    const saved = notes().find((text) => text.includes('Galway'));
    assert.match(saved, /```json\n\[\n {2}\{\n {4}"ref": "0042"/);
    assert.ok(!notes().some((text) => text.includes('kept-out')), 'no secret reaches a note');
    await shot('together-answer-note');
    await button(/^Back to /, page).click();
    await send(/^Spreadsheet Studio/);
    await pane()
      .getByRole('gridcell')
      .filter({ hasText: /^0042$/ })
      .first()
      .waitFor();
    await saveSheet(join(out, 'Visits.xlsx'), true);
    assert.deepEqual(
      cells(join(out, 'Visits.xlsx')).map((row) => row.slice(0, 2)),
      [
        ['ref', 'city'],
        ['0042', 'Cork'],
        ['0043', 'Galway'],
      ],
    );
  } finally {
    server.close();
  }

  // A cell and some words of a document become tasks with a date and a way back.
  const plan = join(home, 'Plan.csv');
  writeFileSync(plan, 'Task,Owner\nCall the bakery,Nora\n');
  await post('/open', [plan]);
  const grid = pane().getByRole('grid');
  await pane().getByText('1 row', { exact: true }).waitFor();
  await grid.getByRole('gridcell').filter({ hasText: 'Call the bakery' }).first().click();
  const remind = async (menu, item, title, inNote) => {
    await view()
      .locator('[data-title="' + menu + '"]')
      .click();
    await button(item, page).click();
    const add = page.getByRole('dialog', { name: 'Add to note' });
    await add.getByLabel('Note title').waitFor();
    assert.equal(await add.getByLabel('Note title').inputValue(), title);
    if (inNote) {
      const known = await add.locator('option').filter({ hasText: inNote }).getAttribute('value');
      await add.locator('select').selectOption(known);
    }
    await add.locator('button[type=submit]').click();
    const due = page.getByRole('dialog', { name: 'Remind me' });
    await due.getByLabel('Pick a date').fill('2031-03-04');
    await shot('together-remind-' + menu.toLowerCase());
    await due.getByRole('button', { name: 'Save reminder' }).click();
    await due.waitFor({ state: 'detached' });
  };
  await remind('File', 'Remind me…', 'Call the bakery');
  // The same note can have more than one thing to do.
  const week = join(home, 'Week.csv');
  writeFileSync(week, 'Task,Owner\nOrder flour,Tom\n');
  await post('/open', [week]);
  await grid.getByRole('gridcell').filter({ hasText: 'Order flour' }).first().click();
  await remind('File', 'Remind me…', 'Order flour', 'Call the bakery');

  const letter = join(home, 'Letter.docx');
  python(
    `import sys,docx
d=docx.Document(); d.add_paragraph('Dear all,'); d.add_paragraph('Order the badges before Friday'); d.save(sys.argv[1])`,
    letter,
  );
  const untouched = readFileSync(letter);
  await post('/open', [letter]);
  await view().locator('[data-at="1"]').click();
  await page.waitForFunction(() => document.activeElement?.closest('[data-at="1"]'));
  await remind('Tools', 'Remind me', 'Order the badges before Friday');
  assert.deepEqual(readFileSync(letter), untouched);
  const list = await post('/call', { do: 'reminders', ask: { act: 'list' } });
  assert.deepEqual(list.map((r) => [r.title, r.date]).sort(), [
    ['Call the bakery', '2031-03-04'],
    ['Order flour', '2031-03-04'],
    ['Order the badges before Friday', '2031-03-04'],
  ]);
  assert.ok(
    list.every((r) => r.place),
    'each task leads back to its file',
  );

  // A linked table is refreshed in a document, and the saved copy holds the new values.
  await post('/open', [plan]);
  await grid.press('ControlOrMeta+Home');
  await page.keyboard.press('ArrowDown');
  await page.keyboard.press('Shift+ArrowRight');
  await button('Show all tools').press('Enter');
  await send('Document with a refreshable table');
  await view().getByRole('cell', { name: 'Nora', exact: true }).first().waitFor();
  writeFileSync(plan, 'Task,Owner\nCall the bakery,Omar\n');
  await button('Refresh').click();
  await answer(plan);
  await button('Choose updated file').click();
  await button('Update table', page.getByRole('dialog', { name: 'Review table changes' })).click();
  await view().getByRole('cell', { name: 'Omar', exact: true }).first().waitFor();
  const copy = join(out, 'Plan.docx');
  await answer(copy);
  await button('Save copy').click();
  await until(() => readdirSync(out).includes('Plan.docx'), 'the document is saved');
  assert.deepEqual(
    JSON.parse(
      python(
        `import sys,json,docx
print(json.dumps([[c.text for c in r.cells] for r in docx.Document(sys.argv[1]).tables[0].rows]))`,
        copy,
      ),
    ),
    [['Call the bakery', 'Omar']],
  );
}
