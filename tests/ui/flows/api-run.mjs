import assert from 'node:assert/strict';
import { readFileSync, writeFileSync } from 'node:fs';
import { createServer } from 'node:http';
import { join } from 'node:path';

export default async function apiRun({ page, view, tool, press, shot, answer, out }) {
  const visited = new Set();
  const secret = 'synthetic-session-only';
  const imported = 'synthetic-discarded';
  let refused = 0;
  const server = createServer((request, response) => {
    const id = Number(request.url?.match(/^\/students\/(\d+)$/)?.[1]);
    if (request.headers.authorization !== 'Bearer ' + secret || !Number.isInteger(id) || id < 1 || id > 100 || visited.has(id)) {
      refused++;
      response.writeHead(401).end();
      return;
    }
    visited.add(id);
    const body = JSON.stringify({ id, name: 'Student ' + id });
    response.writeHead(200, {
      'Content-Type': 'application/json',
      'Content-Length': Buffer.byteLength(body),
      Connection: 'close',
    });
    response.end(body);
  });
  await new Promise((ok, no) => server.once('error', no).listen(0, '127.0.0.1', ok));
  try {
    const host = 'http://127.0.0.1:' + server.address().port;
    const project = join(out, 'Roster.postman_collection.json');
    const csv = join(out, 'Roster.csv');
    const source = JSON.stringify({
      info: { name: 'Roster', schema: 'https://schema.getpostman.com/json/collection/v2.1.0/collection.json' },
      variable: [{ key: 'token', value: imported }],
      item: [
        {
          name: 'Campus',
          item: [
            {
              name: 'Get student',
              request: { method: 'GET', url: host + '/students/{{id}}' },
              event: [{ listen: 'test', script: { exec: ['pm.response.to.have.status(200);', 'unsupportedStep();'] } }],
            },
          ],
        },
      ],
    });
    writeFileSync(project, source);
    writeFileSync(csv, 'id\n' + Array.from({ length: 100 }, (_, i) => i + 1).join('\n') + '\n');
    const field = (name) => view().getByLabel(name, { exact: true });
    const button = (name) => view().getByRole('button', { name, exact: true });
    await tool('Developer Tools');
    await view()
      .getByRole('tab', { name: /API Studio/ })
      .click();
    await press('Import');
    await answer(project);
    await press('Choose collection file');
    await view()
      .getByText(/1 script lines? skipped/)
      .waitFor();
    assert.ok(!(await view().innerText()).includes(imported));
    assert.equal(visited.size, 0);
    await press('Import requests');
    // The new project takes the place of the old one a moment later, and its editor starts at the first section.
    await view()
      .getByText(/Imported 1 requests/)
      .waitFor();
    await press('Sign-in');
    await field('Apply sign-in to').selectOption({ label: 'Campus' });
    await field('Sign-in method').selectOption('bearer');
    await field('Secret variable').fill('token');
    await field('Sign-in secret').fill(secret);
    await press('Apply sign-in');
    await press('Run folder');
    await field('Run once per row').selectOption('csv');
    await field('Rows at once').fill('4');
    await answer(csv);
    await press('Review run');
    const runner = view().getByRole('region', { name: 'Run folder' });
    await runner.getByText(host, { exact: false }).waitFor();
    assert.equal(visited.size, 0);
    await runner.getByRole('button', { name: 'Run', exact: true }).press('Enter');
    await view()
      .getByText(/^100 passed · 0 failed/)
      .waitFor({ timeout: 60000 });
    assert.equal(refused, 0);
    assert.equal(visited.size, 100);
    assert.equal(readFileSync(project, 'utf8'), source);
    assert.ok(!(await view().innerText()).includes(secret));
    await shot('api-run');
    const report = join(out, 'Roster.xml');
    await answer(report);
    await press('Save JUnit');
    await view().getByText('Report saved.').waitFor();
    const xml = readFileSync(report, 'utf8');
    assert.equal(xml.match(/<testcase /g).length, 100);
    assert.ok(!xml.includes(secret) && !xml.includes(host) && !xml.includes(imported));
    await press('Open answers as table');
    await button('Filter name').waitFor();
    await view().getByText('Student 1', { exact: true }).first().waitFor();
    await view().getByText('100 rows', { exact: true }).waitFor();
    await shot('api-answers');
    await view().getByRole('grid', { name: 'API response' }).press('Control+End');
    await view().getByText('Student 100', { exact: true }).first().waitFor();
    assert.ok(!(await page.locator('body').innerText()).includes(secret));
  } finally {
    server.closeAllConnections();
    await new Promise((ok) => server.close(ok));
  }
}
