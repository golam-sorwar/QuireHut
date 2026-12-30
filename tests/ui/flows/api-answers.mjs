import assert from 'node:assert/strict';
import { createServer } from 'node:http';
import { readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';

const scalar = (name, kind = 'SCALAR') => ({ kind, name, ofType: null });
const schema = {
  data: {
    __schema: {
      queryType: { name: 'Query' },
      mutationType: null,
      types: [
        {
          kind: 'OBJECT', name: 'Query',
          fields: [{ name: 'order', description: 'One order', args: [], type: scalar('Order', 'OBJECT') }],
        },
        { kind: 'OBJECT', name: 'Order', fields: [{ name: 'total', args: [], type: scalar('Float') }] },
      ],
    },
  },
};

/** Reads answers in every form, uses variables and names what is wrong in a file. Every server is on this computer. */
export default async function apiAnswers({ page, view, tool, press, menu, shot, answer, out }) {
  let stock = 4;
  const asked = [];
  const server = createServer((request, reply) => {
    let text = '';
    request.on('data', (part) => (text += part)).on('end', () => {
      asked.push(request.url);
      const page = request.url === '/page' || request.url === '/private-page';
      const body = page
        ? (request.url === '/private-page' ? '<p>pw-lily-9</p>' : '') +
          '<h1>Order received</h1><img src="/tracker.png"><script>document.body.textContent = "ran"</script>' +
          '<p><a href="/left">Continue</a></p><form action="/left"><button>Pay now</button></form>' +
          '<div><template shadowrootmode="open"><a href="/left">Hidden link</a></template></div>' +
          '<svg width="90" height="30"><a href="#"><set attributeName="href" to="/left"/><text y="20">Drawn link</text></a></svg>'
        : JSON.stringify(
            request.url === '/graphql' ? schema
              : request.url === '/who' ? { seen: 'pw-lily-9' }
              : request.url === '/many' ? Array.from({ length: 9000 }, (_, i) => ({ id: i, name: 'Item ' + i }))
                : [{ id: 1, name: 'Notebook', stock: { shop: stock-- } }, { id: 2, name: 'Pencil', stock: { shop: 9 } }],
          );
      reply.writeHead(200, {
        'Content-Type': page ? 'text/html; charset=utf-8' : 'application/json',
        'Content-Length': Buffer.byteLength(body), Connection: 'close',
      });
      reply.end(body);
    });
  });
  await new Promise((done) => server.listen(0, '127.0.0.1', done));
  const host = 'http://127.0.0.1:' + server.address().port;
  const field = (name) => view().getByLabel(name, { exact: true });
  const button = (name) => view().getByRole('button', { name, exact: true });
  const part = (name) =>
    view().getByRole('group', { name: 'Response sections' }).getByRole('button', { name, exact: true });
  const send = async (path) => {
    await field('Address').fill('{{host}}' + path);
    await press('Send request');
  };
  try {
    await tool('Developer Tools');
    await view().getByRole('tab', { name: /API Studio/ }).click();

    // A missing value leads to the place where it is entered.
    await press('New project');
    await field('Address').fill('{{host}}/stock');
    assert.ok(await button('Send request').isDisabled());
    await press('Enter a value for host');
    await page.waitForFunction(() => document.activeElement?.getAttribute('aria-label') === 'Variable 1 value');
    await page.keyboard.type(host);
    await view().getByRole('tab', { name: 'Requests', exact: true }).click();
    await field('Address').fill('');
    await field('Address').pressSequentially('{{ho');
    await page.getByRole('option', { name: /host/ }).waitFor();
    await field('Address').press('Enter');
    assert.equal(await field('Address').inputValue(), '{{host}}');

    await send('/stock');
    await field('Response body').getByText('Notebook').waitFor();
    await press('Search response');
    await field('Find in response').fill('shop');
    await view().getByText('1 of 2', { exact: true }).waitFor();
    await press('Next match');
    await view().getByText('2 of 2', { exact: true }).waitFor();
    await shot('api-answer-search');
    await press('Search response');
    await press('Fold');
    await view().locator('.leaf', { hasText: 'shop' }).first().click();
    await view().getByText('0.stock.shop', { exact: true }).waitFor();
    await shot('api-answer-fold');
    await part('Expected').click();
    await press('Preview expected answer');
    await press('Save expected answer');

    await press('Send request');
    await part('Compare').click();
    await view().getByText('1 change', { exact: true }).waitFor();
    await view().getByText('0.stock.shop', { exact: true }).waitFor();
    await shot('api-answer-compare');
    const sent = asked.length;
    await part('Expected').click();
    await button('Ignore 0.stock.shop').click();
    await view().getByText(/No differences in the checked values/).waitFor();
    await view().getByLabel('Ignored fields').getByText('0.stock.shop', { exact: true }).waitFor();
    await shot('api-ignored');
    await button('Restore 0.stock.shop').click();
    await button('Ignore 0.stock.shop').waitFor();
    await shot('api-expected');
    assert.equal(asked.length, sent);

    // With text twice as large, the answer comes into view by itself.
    await page.setViewportSize({ width: 720, height: 450 });
    await press('Send request');
    await page.waitForFunction(() => {
      const at = document.querySelector('[aria-label="Response body"]')?.getBoundingClientRect();
      const bar = document.querySelector('.api-studio .status-bar').getBoundingClientRect();
      return at && at.top < bar.top - 40;
    });
    await page.setViewportSize({ width: 1440, height: 900 });

    // A page is drawn without running or loading anything in it.
    await send('/page');
    await part('Preview').click();
    const frame = view().frameLocator('iframe[title="Preview of the page"]');
    await frame.getByRole('heading', { name: 'Order received' }).waitFor();
    for (const name of ['Continue', 'Pay now', 'Drawn link']) await frame.getByText(name, { exact: true }).click();
    assert.equal(await frame.getByText('Hidden link').count(), 0);
    await page.waitForTimeout(300);
    assert.ok(await frame.getByRole('heading', { name: 'Order received' }).isVisible(), 'A click leaves the page in place');
    assert.deepEqual(asked.filter((path) => /tracker|left/.test(path)), [], 'The preview loads nothing');

    // An answer that comes in parts is read as one.
    await send('/many');
    await view().getByText(/^1–200 of 27/).waitFor();

    // A secret holds another variable. Its complete form stays hidden, also from a request that does not use it.
    await view().getByRole('tab', { name: 'Environments', exact: true }).click();
    for (const [n, name, value] of [[2, 'user', 'lily'], [3, 'token', 'pw-{{user}}-9']]) {
      await press('Add variable');
      await field(`Variable ${n} name`).fill(name);
      await field(`Variable ${n} value`).fill(value);
    }
    assert.ok(await field('Variable 3 secret').isChecked());
    await view().getByRole('tab', { name: 'Requests', exact: true }).click();
    await send('/who');
    await field('Response body').getByText('seen').waitFor();
    assert.ok(!(await page.locator('body').innerText()).includes('pw-lily-9'));
    await shot('api-hidden-secret');
    await send('/private-page');
    await part('Preview').click();
    await frame.getByRole('heading', { name: 'Order received' }).click();
    await page.keyboard.press('ControlOrMeta+a');
    await page.keyboard.press('ControlOrMeta+c');
    await field('Address').fill('');
    await field('Address').press('ControlOrMeta+v');
    const pasted = await field('Address').inputValue();
    assert.match(pasted, /Order received/);
    assert.doesNotMatch(pasted, /pw-lily-9/);
    await view().getByRole('tab', { name: 'Environments', exact: true }).click();
    await press('Remove variable 3');
    await view().getByRole('tab', { name: 'Requests', exact: true }).click();

    await field('Address').fill('{{host}}/graphql');
    await view().getByRole('group', { name: 'Request sections' }).getByRole('button', { name: 'Body', exact: true }).click();
    await field('Body type').selectOption('graphql');
    await press('Schema');
    const before = asked.length;
    await press('Read fields from the server');
    await press('Insert order');
    const once = 'query {\n  order {\n    total\n  }\n';
    assert.equal(await field('Request body').inputValue(), once + '}\n');
    await press('Insert order');
    assert.equal(await field('Request body').inputValue(), once + '  order {\n    total\n  }\n}\n');
    assert.equal(asked.length, before + 1);
    await shot('api-schema');

    await press('Run folder');
    const runner = view().getByRole('region', { name: 'Run folder' });
    await runner.getByLabel('Repeat', { exact: true }).fill('5');
    await runner.getByRole('button', { name: 'Review run', exact: true }).click();
    await runner.getByRole('button', { name: 'Run', exact: true }).click();
    await runner.getByRole('img', { name: /^5 answers/ }).waitFor();
    await shot('api-run-chart');

    // A file that cannot be read says where to look, and its project stays closed.
    const file = join(out, 'Wrong.api.json');
    await view().getByRole('tab', { name: 'Requests', exact: true }).click();
    await answer(file);
    await field('Address').press('ControlOrMeta+s');
    await view().getByText('Project saved without secret values.').waitFor();
    const project = JSON.parse(readFileSync(file, 'utf8'));
    delete project.requests[0].address;
    writeFileSync(file, JSON.stringify(project, null, 2));
    await answer(file);
    await menu('File', 'Open project');
    await view().getByText('In request 1, “address” is missing. Look at line', { exact: false }).waitFor();
    project.requests[0].address = 'http://127.0.0.1/';
    project.requests[0].headers = [{ kind: 'plain', name: 'Cookie', value: 'synthetic-in-a-file' }];
    writeFileSync(file, JSON.stringify(project));
    await answer(file);
    await menu('File', 'Open project');
    await view().getByText('Remove credentials from request 1, header 1', { exact: false }).waitFor();
    assert.ok(!(await page.locator('body').innerText()).includes('synthetic-in-a-file'));
  } finally {
    server.closeAllConnections();
    await new Promise((done) => server.close(done));
  }
}
