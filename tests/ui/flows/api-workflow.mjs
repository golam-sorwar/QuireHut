import assert from 'node:assert/strict';

export default async function apiWorkflow({ page, view, tool, press, shot }) {
  // Allow the local harness and refuse all page access to outside services.
  const local = new URL(page.url()).origin;
  await page.route(/^https?:/, (route) => (new URL(route.request().url()).origin === local ? route.continue() : route.abort()));
  const tab = (name) => view().getByRole('tab', { name }).click();
  const field = (name) => view().getByLabel(name, { exact: true });
  const button = (name) => view().getByRole('button', { name, exact: true });
  const address = field('Address');
  const send = async () => {
    await press('Send request');
    await view().getByText('Status matches', { exact: true }).waitFor();
    return JSON.parse(await field('Response body').innerText());
  };

  await tool('Developer Tools');
  await tab(/API Studio/);
    await view().getByRole('button',{name:'New project',exact:true}).click();
  await view().getByText('Server stopped').waitFor();
  await address.fill('{{base}}/orders');
  await view().getByText('Enter base in Variables', { exact: false }).waitFor();
  assert.ok(await button('Send request').isDisabled());
  await address.fill('http://192.0.2.1/orders');
  await press('Send request');
  await view().getByText('QuireHut sends requests only to this computer.').waitFor();
  await button('Copy as cURL').waitFor();

  await tab('Sample data');
  await press('Create linked tables');
  await press('Generate rows');
  await view().getByRole('strong').filter({ hasText: 'customers · 50 rows' }).waitFor();
  await field('Search tables').fill('amount');
  await field('Sample tables').getByRole('button', { name: /^orders/ }).click();
  assert.equal(await field('Field 2 reference').inputValue(), 'customers.id');
  const first = await field('Generated rows').locator('tbody tr').first().getByRole('cell').allTextContents();
  assert.equal(first.length, 3);
  await shot('api-linked');

  await tab('Mock server');
  await press('Add table routes');
  await field('Route table').selectOption({ label: 'orders' });
  await press('Add table routes');
  await press('Start server');
  const server = await field('Server address').innerText();
  assert.match(server, /^http:\/\/127\.0\.0\.1:\d+$/);
  await tab('Requests');
  await press('Use server address');
  assert.equal(await address.inputValue(), server + '/customers');
  const customers = await send();
  const ids = new Set(customers.map((row) => row.id));
  assert.equal(customers.length, 50);
  assert.equal(ids.size, 50);
  await address.fill(server + '/orders');
  const orders = await send();
  assert.equal(orders.length, 80);
  assert.ok(orders.every((row) => ids.has(row.customer_id)));
  assert.equal(String(orders[0].customer_id), first[1]);
  await view().getByRole('group', { name: 'Response sections' }).getByRole('button', { name: 'Checks', exact: true }).click();
  await field('Field').fill('0.missing');
  await view().getByText('Check the field').waitFor();
  await field('Expected value').fill(first[1]);
  await field('Field').fill('0.customer_id');
  await view().getByText('Field matches').waitFor();
  const previousSize = page.viewportSize();
  for (const [width, height] of [[900, 600], [1024, 640], [1440, 900], [1920, 1080]]) {
    await page.setViewportSize({ width, height });
    const commands = view().locator('.api-studio .commands');
    assert.ok(await commands.evaluate((el) => el.scrollWidth <= el.clientWidth), 'Toolbar clipped at ' + width);
  }
  await page.setViewportSize(previousSize);
  await shot('api-response');

  await field('Method').selectOption('DELETE');
  await address.fill(server + '/orders/' + orders[0].id);
  assert.deepEqual(await send(), orders[0]);
  await field('Method').selectOption('GET');
  await address.fill(server + '/orders');
  assert.deepEqual(await send(), orders.slice(1));
  await tab('Mock server');
  await press('Reset scenario');
  await view().getByRole('button', { name: 'Reset scenario', disabled: false }).waitFor();
  await shot('api-server');
  await tab('Requests');
  assert.deepEqual(await send(), orders);
  await press('Stop server');
  await view().getByText('Server stopped').waitFor();
  assert.equal(await button('Use server address').count(), 0);

  await press('Open in JSON Studio');
  assert.deepEqual(JSON.parse(await field('Input JSON').inputValue()), orders);
  await tab(/API Studio/);
  await press('Open as table');
  const grid = view().getByRole('grid');
  await grid.getByText('customer_id', { exact: true }).waitFor();
  assert.equal(await grid.getAttribute('aria-rowcount'), String(orders.length + 2));
  const rows = grid.getByRole('row');
  const columns = await rows.nth(1).getByRole('gridcell').allTextContents();
  const values = await rows.nth(2).getByRole('gridcell').allTextContents();
  assert.equal(values[columns.indexOf('customer_id')], first[1]);
  await shot('api-table');
}
