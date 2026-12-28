import assert from 'node:assert/strict';

/** From an empty studio to a first answer, a chained run and a pasted command, all on this computer. */
export default async function apiFirst({ page, view, tool, press, shot }) {
  const local = new URL(page.url()).origin;
  await page.route(/^https?:/, (route) => (new URL(route.request().url()).origin === local ? route.continue() : route.abort()));
  const field = (name) => view().getByLabel(name, { exact: true });
  const section = (name) =>
    view().getByRole('group', { name: 'Request sections' }).getByRole('button', { name, exact: true }).click();
  await tool('Developer Tools');
  await view().getByRole('tab', { name: /API Studio/ }).click();
  const began = Date.now();
  await press('Try an example');
  await view().getByText('Press Send to try it.', { exact: false }).waitFor();
  assert.equal(await field('Address').inputValue(), '{{base}}/products');
  await press('Send request');
  await field('Response body').getByText('Notebook').waitFor();
  assert.ok(Date.now() - began < 30000, 'A first answer within half a minute');
  await view().getByText('2 of 2 checks passed').waitFor();
  await shot('api-first');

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
