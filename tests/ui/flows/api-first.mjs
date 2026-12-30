import assert from 'node:assert/strict';
import { existsSync, readFileSync } from 'node:fs';
import { join } from 'node:path';

/** From an empty studio to a first answer, a chained run and a pasted command, all on this computer. */
export default async function apiFirst({ page, view, tool, press, menu, shot, answer, out }) {
  const local = new URL(page.url()).origin;
  await page.route(/^https?:/, (route) => (new URL(route.request().url()).origin === local ? route.continue() : route.abort()));
  const field = (name) => view().getByLabel(name, { exact: true });
  const section = (name) =>
    view().getByRole('group', { name: 'Request sections' }).getByRole('button', { name, exact: true }).click();
  await tool('Developer Tools');
  await view().getByRole('tab', { name: /API Studio/ }).click();
  // JSON Studio has an example too, and stays until API Studio is there.
  await view().getByRole('button', { name: 'New project', exact: true }).waitFor();
  const began = Date.now();
  await press('Try an example');
  await view().getByText('Press Send to try it.', { exact: false }).waitFor();
  assert.equal(await field('Address').inputValue(), '{{base}}/products');
  await press('Send request');
  await field('Response body').getByText('Notebook').waitFor();
  assert.ok(Date.now() - began < 30000, 'A first answer within half a minute');
  await view().getByText('2 of 2 checks passed').waitFor();
  await shot('api-first');

  // Every area has its list in the same place, with a search and one way to add.
  const areas = [
    ['Requests', 'Request list', 'Search requests', 'New request'],
    ['Environments', 'Environment list', 'Search environments', 'Add environment'],
    ['Mock server', 'Routes', 'Search routes', 'Add route'],
    ['Sample data', 'Sample tables', 'Search tables', 'Add table'],
    ['History', 'Recent requests', 'Search history', ''],
  ];
  const places = new Set();
  for (const [area, list, search, add] of areas) {
    await view().getByRole('tab', { name: area, exact: true }).click();
    const { x, y, width } = await field(list).boundingBox();
    places.add([x, y, width].map(Math.round).join());
    if (add) assert.equal(await view().getByRole('button', { name: add, exact: true }).count(), 1, add);
    await field(search).fill('zebra');
    await field(list).getByText(area === 'Sample data' ? 'No tables yet' : 'Nothing found', { exact: true }).waitFor();
    await field(search).press('Escape');
    assert.equal(await field(search).inputValue(), '');
  }
  assert.equal(places.size, 1, 'The lists share one place: ' + [...places].join(' '));
  await view().getByRole('tab', { name: 'Requests', exact: true }).click();

  // Save sits beside Send and says when there is nothing left to save.
  const file = join(out, 'Shop.api.json');
  await answer(file);
  const save = view().locator('.address').getByRole('button', { name: 'Save project', exact: true });
  await save.click();
  await view().getByText('Project saved without secret values.').waitFor();
  assert.ok(existsSync(file));
  await save.and(view().locator('[title="Nothing to save"]')).waitFor();
  const written = readFileSync(file, 'utf8');
  await save.click({ force: true });
  await view().getByText('Nothing to save. The project has not changed.').waitFor();
  assert.equal(readFileSync(file, 'utf8'), written);

  await press('Run folder');
  const runner = view().getByRole('region', { name: 'Run folder' });
  await runner.getByLabel('Run folder', { exact: true }).selectOption({ label: 'Products' });
  await runner.getByRole('button', { name: 'Review run', exact: true }).click();
  await runner.getByRole('button', { name: 'Run', exact: true }).click();
  await runner.getByText(/3 passed · 0 failed/).waitFor();

  await view().getByRole('tab', { name: 'Requests', exact: true }).click();
  const server = await field('Server address').innerText();
  await field('Address').focus();
  await page.evaluate((text) => {
    const data = new DataTransfer();
    data.setData('text/plain', text);
    document.activeElement.dispatchEvent(new ClipboardEvent('paste', { clipboardData: data, bubbles: true, cancelable: true }));
  }, `curl -X POST -H 'Authorization: Bearer synthetic-pasted' -H 'Content-Type: application/json' --data-raw '{"name":"Ruler"}' '${server}/products'`);
  await view().getByText('1 secret value was left out', { exact: false }).waitFor();
  assert.equal(await field('Address').inputValue(), server + '/products');
  assert.equal(await field('Method').inputValue(), 'POST');
  await section('Body');
  assert.equal(await field('Request body').inputValue(), '{"name":"Ruler"}');
  assert.ok(!(await page.locator('body').innerText()).includes('synthetic-pasted'));
  assert.ok(await view().getByRole('button', { name: 'Send request', exact: true }).isDisabled(), 'A missing secret stops Send');
  await section('Headers');
  await field('Header 1 value').fill('synthetic-entered');
  await press('Send request');
  await field('Response body').getByText('Ruler').waitFor();

  // The console lists what was sent, newest last, and never a secret.
  await field('Address').fill(server + '/products/synthetic-entered');
  await view().getByText(/Move passwords and tokens into a secret variable before sending/).waitFor();
  assert.ok(await view().getByRole('button', { name: 'Send request', exact: true }).isDisabled());
  await field('Address').fill(server + '/products/42');
  await press('Send request');
  await view().getByRole('group', { name: 'Response sections' }).waitFor();
  await field('Address').fill('http://192.0.2.1/x');
  await view().getByText('This computer only · 192.0.2.1 is not allowed').waitFor();
  await press('Send request');
  await view().getByText('QuireHut sends requests only to this computer.').first().waitFor();
  await view().locator('.status-bar').getByRole('button', { name: 'Console', exact: true }).click();
  const sent = field('Sent requests').locator('tbody tr');
  // One request, a run of three, the pasted one and the last two.
  assert.equal(await sent.count(), 7);
  assert.match(await sent.first().innerText(), /GET[^]*\/products[^]*200 OK[^]* ms[^]* B/);
  assert.match(await sent.last().innerText(), /192\.0\.2\.1\/x[^]*only to this computer[^]*Not sent/);
  assert.ok(!(await field('Sent requests').innerText()).includes('synthetic'), 'No secret in the console');
  await shot('api-console');
  await page.keyboard.press('Escape');
  await sent.first().waitFor({ state: 'detached' });
  await view().getByText('This computer only', { exact: false }).first().waitFor();
  await menu('View', 'Console');
  await sent.first().waitFor();
  await press('Clear console');
  await field('Sent requests').getByText('No requests yet', { exact: false }).waitFor();
  await press('Close console');
  await field('Address').fill(server + '/products');

  // With a mark on every section they still share one line, and the narrowest window keeps "Stop server" in reach.
  await section('Query');
  await press('Add parameter');
  await section('Checks');
  await press('Add check');
  await section('Before and after');
  await press('Use this value later');
  await section('Notes');
  await field('Request description').fill('Adds one product.');
  await page.setViewportSize({ width: 1440, height: 900 });
  const lines = await view().getByRole('group', { name: 'Request sections' }).getByRole('button')
    .evaluateAll((all) => new Set(all.map((one) => Math.round(one.getBoundingClientRect().top))).size);
  assert.equal(lines, 1, 'The request sections stay on one line');
  await page.setViewportSize({ width: 512, height: 320 });
  await shot('api-first-narrow');
  await press('Stop server');
  await view().getByText('Server stopped').waitFor();
}
