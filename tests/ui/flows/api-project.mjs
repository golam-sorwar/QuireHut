import assert from 'node:assert/strict';
import { existsSync, readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';

export default async function projectFile({ page, view, tool, answer, press, crash, home, out }) {
  const project = join(out, 'Visits.api.json');
  const draft = join(home, 'state', 'config', 'api-draft.json');
  const source = JSON.stringify({
    name: 'Campus',
    environments: [{ name: 'Local', variables: [] }],
    requests: [{
      name: 'List students', address: 'http://127.0.0.1:8080/students', method: 'GET', body: '',
      format: 'text', headers: [{ kind: 'secret', name: 'Authorization' }], query: [],
    }],
    samples: { seed: 1, tables: [] }, routes: [],
  });
  const read = (file) => readFileSync(file, 'utf8');
  const until = async (test, what = 'API project change was not recorded') => {
    for (let n = 0; n < 150; n++) {
      if (await test()) return;
      await page.waitForTimeout(100);
    }
    assert.fail(what);
  };
  const openStudio = async () => {
    await tool('Developer Tools');
    await view().getByRole('tab', { name: /API Studio/ }).click();
  };
  const field = (name) => view().getByLabel(name, { exact: true });
  const title = field('Project name');
  writeFileSync(project, source);
  await openStudio();
  await answer(project);
  await press('Open project');
  await until(async () => (await title.inputValue()) === 'Campus');
  assert.equal(read(project), source);
  await press('Headers');
  await field('Header 1 value').fill('synthetic-api-credential');
  await title.fill('First change');
  await press('Save project');
  await until(() => JSON.parse(read(project)).name === 'First change');
  assert.equal(JSON.parse(read(project)).format, 3);
  assert.ok(!read(project).includes('synthetic-api-credential'));
  await title.fill('Second change');
  await press('Save project');
  // The file is there a moment before the page knows that it was saved.
  await view().getByText('Project ready', { exact: false }).waitFor();
  assert.equal(JSON.parse(read(project)).name, 'Second change');
  writeFileSync(project, 'Outside changes');
  await title.fill('Recover after crash');
  await press('Save project');
  await page.getByRole('button', { name: 'Save a copy', exact: true }).waitFor();
  assert.equal(read(project), 'Outside changes');
  await until(() => existsSync(draft) && JSON.parse(read(draft)).name === 'Recover after crash');
  assert.ok(!read(draft).includes('synthetic-api-credential'));
  await crash();
  await openStudio();
  const recover = page.getByRole('button', { name: 'Recover project', exact: true });
  await recover.waitFor();
  const recovered = join(out, 'Recovered.api.json');
  await answer(recovered);
  // Nothing is saved over the unsaved work while the question about it is open.
  await page.keyboard.press('ControlOrMeta+s');
  await page.waitForTimeout(600);
  assert.ok(!existsSync(recovered));
  assert.equal(JSON.parse(read(draft)).name, 'Recover after crash');
  await recover.press('Enter');
  assert.equal(await title.inputValue(), 'Recover after crash');
  await press('Headers');
  assert.equal(await field('Header 1 value').inputValue(), '');
  await press('Save project');
  await until(() => existsSync(recovered) && !existsSync(draft));
  assert.equal(read(project), 'Outside changes');
  assert.equal(JSON.parse(read(recovered)).name, 'Recover after crash');

  // The first folder of a project, still being typed, is in the file as well.
  await view().getByRole('group', { name: 'Request sections' }).getByRole('button', { name: 'Notes', exact: true }).click();
  await field('Folder path').fill('Campus / New');
  await page.keyboard.press('ControlOrMeta+s');
  await until(() => JSON.parse(read(recovered)).folders?.length, 'The folder was not saved');
  assert.deepEqual(JSON.parse(read(recovered)).folders, [['Campus', 'New']]);
}
