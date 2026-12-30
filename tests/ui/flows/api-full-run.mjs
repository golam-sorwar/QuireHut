import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { readFileSync, writeFileSync } from 'node:fs';
import { createServer } from 'node:http';
import { join } from 'node:path';

/**
 * Full API Studio run against a local loopback server:
 * folder-level Bearer sign-in, chained POST -> GET via captured order_id,
 * CSV data rows run concurrently with one failing row, and independent JUnit XML verification.
 */
export default async function apiFullRun({ page, view, tool, press, shot, answer, out }) {
  const secret = 'synthetic-order-session-91';
  const orders = new Map();
  const fetched = [];
  let unauthorized = 0;
  let nextId = 101;
  let posts = 0;
  let badGets = 0;

  const sendJson = (response, status, payload) => {
    const body = JSON.stringify(payload);
    response.writeHead(status, {
      'Content-Type': 'application/json',
      'Content-Length': Buffer.byteLength(body),
      Connection: 'close',
    });
    response.end(body);
  };

  const server = createServer((request, response) => {
    if (request.headers.authorization !== 'Bearer ' + secret) {
      unauthorized++;
      sendJson(response, 401, { error: 'unauthorized' });
      return;
    }
    if (request.method === 'POST' && request.url === '/orders') {
      posts++;
      let raw = '';
      request.setEncoding('utf8');
      request.on('data', (chunk) => {
        raw += chunk;
      });
      request.on('end', () => {
        let data;
        try {
          data = JSON.parse(raw);
        } catch {
          sendJson(response, 400, { error: 'invalid-json' });
          return;
        }
        if (data.item === 'bad-item') {
          sendJson(response, 422, { error: 'rejected' });
          return;
        }
        if (data.item === 'no-reply') {
          response.destroy();
          return;
        }
        if (data.item === 'partial') {
          response.writeHead(201, { 'Content-Length': 100, Connection: 'close' });
          response.end('{');
          return;
        }
        const id = 'ord-' + nextId++;
        orders.set(id, { order_id: id, item: String(data.item ?? ''), qty: Number(data.qty ?? 0), status: 'confirmed' });
        sendJson(response, 201, { order_id: id, item: data.item, qty: data.qty });
      });
      return;
    }
    const match = request.method === 'GET' ? request.url?.match(/^\/orders\/([^/?#]+)$/) : null;
    if (match) {
      const id = decodeURIComponent(match[1]);
      const order = orders.get(id);
      if (!order) {
        badGets++;
        sendJson(response, 404, { error: 'not-found' });
        return;
      }
      fetched.push(id);
      sendJson(response, 200, order);
      return;
    }
    badGets++;
    sendJson(response, 404, { error: 'unknown-route' });
  });

  await new Promise((ok, no) => server.once('error', no).listen(0, '127.0.0.1', ok));
  try {
    const host = 'http://127.0.0.1:' + server.address().port;
    const csv = join(out, 'Orders.csv');
    const csvText = 'item,qty\nNotebook,2\nPencil,5\nbad-item,1\nFolder,3\n';
    writeFileSync(csv, csvText);
    const report = join(out, 'Orders.xml');
    const savedProject = join(out, 'Orders.api.json');

    const field = (name) => view().getByLabel(name, { exact: true });
    const sections = () => view().getByRole('group', { name: 'Request sections' });
    const section = (name) => sections().getByRole('button', { name, exact: true }).click();

    await tool('Developer Tools');
    await view().getByRole('tab', { name: /API Studio/ }).click();
    await press('New project');

    // Request 1: POST /orders inside folder "Orders", captures order_id.
    await section('Notes');
    await field('Request name').fill('Create order');
    await field('Folder path').fill('Orders');
    await field('Folder path').press('Enter');
    await field('Method').selectOption('POST');
    await field('Address').fill(host + '/orders');
    await section('Body');
    await field('Body type').selectOption('json');
    await field('Request body').fill('{"item":"{{item}}","qty":{{qty}}}');
    await section('Checks');
    await press('Add check');
    await field('Check value 1').fill('201');
    await section('Before and after');
    await press('Use this value later');
    await field('Response field 1').fill('order_id');
    await field('Keep as 1').fill('order_id');

    // Folder-level Bearer sign-in shared by both requests in "Orders".
    await section('Sign-in');
    await field('Apply sign-in to').selectOption({ label: 'Orders' });
    await field('Sign-in method').selectOption('bearer');
    await field('Secret variable').fill('token');
    await field('Sign-in secret').fill(secret);
    await press('Apply sign-in');
    await view().getByText('Sign-in settings updated.', { exact: false }).waitFor();

    // Request 2: GET /orders/{{order_id}}, checks status equals "confirmed".
    await view().getByRole('button', { name: 'New request', exact: true }).click();
    await field('Request name').fill('Get order');
    await field('Method').selectOption('GET');
    await field('Address').fill(host + '/orders/{{order_id}}');
    await section('Sign-in');
    await view().getByText('Folder setting · Bearer token', { exact: true }).waitFor();
    await section('Checks');
    await press('Add check');
    await field('Check 1').selectOption('equals');
    await field('Check field 1').fill('status');
    await field('Check value 1').fill('confirmed');

    // Confirm saving the project omits the session secret.
    await answer(savedProject);
    await press('Save project');
    await view().getByText('Project saved without secret values.', { exact: true }).waitFor();
    assert.ok(!readFileSync(savedProject, 'utf8').includes(secret), 'secret must not be saved in the project file');

    // Run folder "Orders" across 4 CSV rows (2 rows at once) and verify preview before sending.
    await press('Run folder');
    const runner = view().getByRole('region', { name: 'Run folder' });
    await runner.getByLabel('Run folder', { exact: true }).selectOption({ label: 'Orders' });
    await runner.getByLabel('Run once per row', { exact: true }).selectOption('csv');
    await runner.getByLabel('Rows at once', { exact: true }).fill('2');
    await answer(csv);
    await runner.getByRole('button', { name: 'Review run', exact: true }).click();
    await runner.getByText('8 requests · Local', { exact: true }).waitFor();
    await runner.getByText(host, { exact: false }).waitFor();
    assert.equal(posts, 0, 'reviewing a run must not send requests');
    assert.equal(unauthorized, 0);

    await runner.getByRole('button', { name: 'Run', exact: true }).press('Enter');
    await runner.getByText(/6 passed · 2 failed/).waitFor({ timeout: 30000 });
    assert.equal(unauthorized, 0, 'every request must carry the folder sign-in token');
    assert.equal(posts, 4, 'all 4 rows should send POST /orders');
    assert.equal(orders.size, 3, 'exactly 3 valid orders should be created');
    assert.equal(badGets, 0, 'failed row must not send a GET with a missing or stale order_id');
    assert.deepEqual([...fetched].sort(), [...orders.keys()].sort(), 'every created order_id must be fetched once');
    assert.equal(readFileSync(csv, 'utf8'), csvText, 'input CSV must stay unchanged');
    assert.ok(!(await page.locator('body').innerText()).includes(secret), 'secret must not appear on screen');
    await shot('api-full-run');

    // Export JUnit report and validate XML strictly with an independent parser.
    await answer(report);
    await runner.getByRole('button', { name: 'Save JUnit', exact: true }).click();
    await runner.getByText('Report saved.').waitFor();
    const xml = readFileSync(report, 'utf8');
    const createdIds = [...orders.keys()];
    execFileSync('python3', [
      '-I',
      '-c',
      String.raw`
import math, sys
from xml.etree import ElementTree as ET

text = open(sys.argv[1], 'r', encoding='utf-8').read()
root = ET.fromstring(text)
assert root.tag in ('testsuite', 'testsuites'), root.tag
suite = root if root.tag == 'testsuite' else root.find('testsuite')
assert suite is not None
assert int(suite.attrib['tests']) == 8, suite.attrib
assert int(suite.attrib['failures']) == 2, suite.attrib
cases = suite.findall('testcase')
assert len(cases) == 8, len(cases)
failed = 0
for case in cases:
    assert case.attrib.get('classname'), case.attrib
    assert case.attrib.get('name'), case.attrib
    elapsed = float(case.attrib['time'])
    assert math.isfinite(elapsed) and elapsed >= 0, elapsed
    failure = case.find('failure')
    if failure is not None:
        assert failure.attrib.get('message'), failure.attrib
        failed += 1
assert failed == 2, failed
for forbidden in sys.argv[2:]:
    assert forbidden not in text, f'leaked {forbidden!r} in JUnit XML'
`,
      report,
      secret,
      host,
      'Notebook',
      'Pencil',
      'bad-item',
      'Folder',
      ...createdIds,
    ]);
    await press('Review report');
    const preview = await runner.getByLabel('Report preview').innerText();
    assert.match(preview, /6 passed · 2 failed/);
    for (const value of [host, secret, 'Notebook', 'Pencil', 'bad-item']) assert.ok(!preview.includes(value));
    const markdown = join(out, 'Orders.md');
    await answer(markdown);
    await press('Save Markdown');
    await page.waitForFunction(() => !document.querySelector('.reports button:disabled'));
    assert.equal(readFileSync(markdown, 'utf8').trim(), preview.trim());
    await shot('protected-report');

    // Two acknowledged writes without replies, one with a status but an incomplete body.
    const interrupted = join(out, 'Interrupted.csv');
    writeFileSync(interrupted, 'item,qty\nno-reply,1\npartial,2\nno-reply,3\n');
    await answer(interrupted);
    await press('Review run');
    await runner.getByRole('button', { name: 'Run', exact: true }).click();
    await runner.getByText(/0 passed · 6 failed/).waitFor();
    await press('Review report');
    const failed = await runner.getByLabel('Report preview').innerText();
    assert.equal(failed.match(/May have been applied/g)?.length, 2);
    assert.match(failed, /Answered · incomplete body · HTTP 201/);
    assert.ok(!failed.includes(secret));
    await runner.getByLabel('Rows at once', { exact: true }).fill('1');
    await runner.getByLabel('Stop at the first failure').check();
    assert.equal(await runner.getByRole('button', { name: 'Review run', exact: true }).count(), 0);
    await press('Start over…');
    await press('Keep results');
    await press('Review remaining');
    assert.equal(await runner.getByRole('checkbox', { name: /^Replay row/ }).count(), 2);
    assert.ok(await runner.getByRole('button', { name: 'Run', exact: true }).isDisabled());
    await shot('review-interrupted-writes');
    assert.equal(posts, 7);
    assert.equal(badGets, 0);
  } finally {
    server.closeAllConnections();
    await new Promise((ok) => server.close(ok));
  }
}
