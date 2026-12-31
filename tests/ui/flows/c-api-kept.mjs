import assert from 'node:assert/strict';
import { existsSync, readFileSync, readdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';

/** An older project keeps its checks and a copy of its file, a reply is kept only by choice, and an API description gives linked tables. */
export default async function apiKept({ page, view, tool, answer, press, home, out }) {
  const file = join(out, 'Shop.api.json');
  const answers = join(home, 'state', 'config', 'api-answers.json');
  const status = (value) => [{ kind: 'status', field: '', value }];
  const request = { method: 'GET', body: '', format: 'text', headers: [], query: [] };
  const older = JSON.stringify(
    {
      format: 2,
      name: 'Shop',
      environments: [{ name: 'Local', variables: [] }],
      requests: ['First', 'Second'].map((name) => ({ ...request, name, address: 'http://127.0.0.1:8080/' + name })),
      checks: [status('200'), status('201'), status('404')],
      samples: { seed: 1, tables: [] },
      routes: [],
    },
    null,
    3,
  );
  writeFileSync(file, older);
  const field = (name) => view().getByLabel(name, { exact: true });
  const until = async (test, what) => {
    for (let n = 0; n < 150; n++) {
      if (await test()) return;
      await page.waitForTimeout(100);
    }
    assert.fail(what);
  };
  await tool('Developer Tools');
  await view().getByRole('tab', { name: /API Studio/ }).click();
  await answer(file);
  await press('Open project');
  await view().getByText('1 check belongs to no request', { exact: false }).waitFor();
  assert.equal(readFileSync(file, 'utf8'), older, 'Opening does not change the file');
  await field('Project name').fill('Shop two');
  await press('Save project');
  await until(() => JSON.parse(readFileSync(file, 'utf8')).format === 3, 'The project was not saved');
  const saved = JSON.parse(readFileSync(file, 'utf8'));
  assert.deepEqual(saved.requests.map((r) => r.checks[0].value), ['200', '201']);
  assert.deepEqual(saved.checks.flat(), status('404'));
  const copies = readdirSync(out).filter((name) => name.startsWith('Shop (earlier version)'));
  assert.equal(copies.length, 1);
  assert.equal(readFileSync(join(out, copies[0]), 'utf8'), older, 'The copy holds the former bytes');

  await press('File');
  await page.getByRole('button', { name: 'Try an example' }).click();
  await view().getByText('Press Send to try it.', { exact: false }).waitFor();
  await press('Send request');
  await view().getByText('2 of 2 checks passed').waitFor();
  await press('Expected');
  await press('Keep reply on this computer');
  await field('Reply to keep').waitFor();
  assert.ok(!existsSync(answers), 'Nothing is written before the choice');
  await press('Keep reply');
  await field('View reply 1').waitFor();
  assert.ok(existsSync(answers));
  await view().getByRole('tab', { name: 'History', exact: true }).click();
  await press('Clear history');
  await press('Clear API history');
  await until(() => !existsSync(answers), 'Clear history left the kept reply');

  const description = join(out, 'shop.json');
  const object = (properties) => ({ type: 'object', properties });
  const schemas = {
    Customer: object({ id: { type: 'integer' }, name: { type: 'string', example: 'synthetic-person' } }),
    Order: object({ id: { type: 'integer' }, customer: { $ref: '#/components/schemas/Customer' } }),
  };
  writeFileSync(description, JSON.stringify({ openapi: '3.0.0', info: { title: 'Shop', version: '1' }, paths: {}, components: { schemas } }));
  await view().getByRole('tab', { name: 'Sample data', exact: true }).click();
  const tables = await field('Sample tables').getByRole('button').count();
  await answer(description);
  await press('Use API description');
  await view().getByText('Added 2 tables with 1 link', { exact: false }).waitFor();
  assert.ok((await field('Sample tables').getByRole('button').count()) > tables);
  await press('Generate rows');
  await view().getByRole('table').first().waitFor();
  assert.equal(await view().getByText('synthetic-person').count(), 0, 'Examples are never copied');
}
