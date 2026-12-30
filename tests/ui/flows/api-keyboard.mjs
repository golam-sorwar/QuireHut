import { join } from 'node:path';
import { readFileSync, writeFileSync } from 'node:fs';
import { createServer } from 'node:http';
import assert from 'node:assert/strict';

export default async function apiKeyboard({ tool, view, page, shot, answer, out }) {
  const seen = [];
  const server = createServer((request, response) => {
    seen.push(request.url);
    const body = JSON.stringify({ name: 'Test listing' });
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
    const enter = (name, root = view()) => root.getByRole('button', { name, exact: true }).press('Enter');
    const field = (name) => view().getByLabel(name, { exact: true });
    const csv = join(out, 'Visit days.csv'),
      report = join(out, 'Visit tests.xml');
    writeFileSync(csv, 'day\nTuesday\nWednesday\n');
    await tool('Developer Tools');
    await view()
      .getByRole('tab', { name: /API Studio/ })
      .press('Enter');
    await view()
      .locator('.scene.api')
      .getByRole('heading', { name: "Test it before it's built", exact: true })
      .waitFor();
    await enter('New project');
    const address = field('Address');
    await address.press('ControlOrMeta+a');
    await page.keyboard.type(host + '/visit/{{day}}');
    await enter('Checks', view().getByRole('group', { name: 'Request sections' }));
    await enter('Add check');
    assert.equal(await field('Check value 1').inputValue(), '200');
    await enter('Run folder');
    await field('Run once per row').press('c');
    assert.equal(await field('Run once per row').inputValue(), 'csv');
    await answer(csv);
    await enter('Review run');
    const runner = view().getByRole('region', { name: 'Run folder' });
    await runner.getByText(host, { exact: false }).waitFor();
    assert.deepEqual(seen, []);
    await enter('Run', runner);
    await runner.getByText(/^2 passed · 0 failed/).waitFor();
    assert.deepEqual(seen.sort(), ['/visit/Tuesday', '/visit/Wednesday']);
    await shot('api-keyboard');
    await answer(report);
    await enter('Save JUnit', runner);
    await runner.getByText('Report saved.').waitFor();
    const xml = readFileSync(report, 'utf8');
    assert.equal(xml.match(/<testcase /g)?.length, 2);
    assert.ok(!xml.includes('Tuesday') && !xml.includes(host));
  } finally {
    server.closeAllConnections();
    await new Promise((resolve) => server.close(resolve));
  }
}
