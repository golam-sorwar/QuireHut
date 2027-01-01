import { flushPromises, mount } from '@vue/test-utils';
import { afterEach, expect, it, vi } from 'vitest';
import { evaluate, type Reply } from '@/components/devtools/api/checks';
import { fieldPath, fieldSteps } from '@/components/devtools/api/path';
import { blankProject, projectProblem } from '@/components/devtools/api/request';
import { atPath, stillPage } from '@/components/devtools/api/response';
import SendRequest from '@/components/devtools/api/SendRequest.vue';
import * as bridge from '@/lib/bridge';
import * as devtools from '@/lib/devtools';
import * as store from '@/lib/store';
import { compactJson, readJson } from '@/lib/exact_json';
import { starting } from '@/spreadsheet/starting';

afterEach(() => vi.restoreAllMocks());
const body = '[{"id":1,"name":"River","marks":{"art":80}},{"id":2,"name":"Sky","marks":{"art":75}}]';
const reply = (more: Partial<Reply> = {}): Reply => ({
  status: 200,
  bytes: body.length,
  elapsed: 4,
  headers: [['Content-Type', 'application/json']],
  mime: 'application/json',
  body,
  ...more,
});
function show(response: Reply, props: Record<string, unknown> = {}) {
  const w = mount(SendRequest, {
    attachTo: document.body,
    props: { response, environment: 'local', previous: null, busy: false, problem: '', curl: '', checks: [], ...props },
  });
  const press = async (name: string) => {
    const b = w.findAll('button').find((b) => b.text().trim() === name || b.attributes('aria-label') === name);
    expect(b, name).toBeDefined();
    await b!.trigger('click');
    await flushPromises();
  };
  const tabs = () =>
    w
      .findAll('[aria-label="Response sections"] button')
      .map((b) => b.text().trim())
      .filter(Boolean);
  return { w, press, tabs };
}

it('covers known private text inside the independent preview document', async () => {
  const { w, press } = show(reply({ mime: 'text/html', body: '<p>Order 42: synthetic-private</p>' }), {
    secrets: ['synthetic-private'],
  });
  await press('Preview');
  const html = w.get('iframe').attributes('srcdoc');
  expect(html).toContain('Order 42');
  expect(html).toContain(devtools.MASKED_SECRET);
  expect(html).not.toContain('synthetic-private');
  w.unmount();
});

it('shows only the views that fit the answer and gives the raw text unchanged', async () => {
  const { w, press, tabs } = show(reply());
  expect(tabs()).toEqual(['Body', 'Raw', 'Table', 'Headers', 'Cookies', 'Time', 'Checks']);
  expect(w.get('pre[aria-label="Response body"]').text()).toContain('"name": "River"');
  await press('Raw');
  expect(w.get('pre[aria-label="Response body"]').text()).toBe(body);
  await w.setProps({ response: reply({ mime: 'text/plain', body: 'All good' }) });
  expect(tabs()).toEqual(['Body', 'Headers', 'Cookies', 'Time', 'Checks']);
  w.unmount();
});
it('sends only a fresh covered tree to JSON Studio and the clipboard, without changing Raw', async () => {
  const text = String.raw`{"id":9007199254740993,"amount":12.50,"token":{"child":"hidden-one"},"copy":"hidden%2Dtwo","password":"hidden-three","password":"hidden-four"}`;
  const copy = vi.spyOn(devtools, 'copyToClipboard').mockResolvedValue({ ok: true });
  const { w, press } = show(reply({ body: text }), { secrets: ['hidden-two'] });
  await press('Open in JSON Studio');
  await press('Copy response');
  await press('Fold');
  await w
    .findAll('.leaf')
    .find((row) => row.text().includes('child'))!
    .trigger('click');
  await press('Copy value');
  const shared = w.emitted('json')![0]![0] as string;
  expect([shared, ...copy.mock.calls.map(([value]) => value)].join()).not.toContain('hidden');
  expect(shared).toContain('9007199254740993');
  expect(shared).toContain('12.50');
  expect(shared.match(/"password"/g)).toHaveLength(2);
  expect(copy.mock.calls.map(([value]) => value)).toEqual([shared, devtools.MASKED_SECRET]);
  await press('Raw');
  expect(w.get('pre[aria-label="Response body"]').text()).toBe(text);
  const selected = new Event('copy', { bubbles: true, cancelable: true });
  w.get('pre[aria-label="Response body"]').element.dispatchEvent(selected);
  expect(selected.defaultPrevented).toBe(true);
  await press('Copy original');
  await press('Cancel');
  expect(copy).toHaveBeenCalledTimes(2);
  await press('Copy original');
  await press('Copy without covering');
  expect(copy).toHaveBeenLastCalledWith(text, true);
  w.unmount();
});
it('does not combine sparse columns when a protected list moves through JSON Studio', async () => {
  const { w, press } = show(reply({ body: '{"rows":[{"private-one":1},{"private-two":2}]}' }), {
    secrets: ['private-one', 'private-two'],
  });
  const notice = vi.spyOn(store, 'notify').mockImplementation(() => {});
  await press('Open in JSON Studio');
  expect(w.emitted('json')).toBeUndefined();
  expect(notice).toHaveBeenCalledWith('Could not share the answer', expect.stringContaining('merge'), 'error');
  w.unmount();
});
it('chooses an ordinary nested list, preserving typed amounts and exact identifiers while covering the rows', async () => {
  const sent = vi.spyOn(store, 'openReviewedTable').mockImplementation(() => {});
  const text =
    '{"topics":[{"name":"other"}],"data":{"items":[{"key1":"00123","id":9007199254740993,"amount":12.50,"paid":true,"token":"private"}]},"password":[{"value":"hidden"}]}';
  const { w, press } = show(reply({ body: text }));
  const paths = w.get('[aria-label="List for table"]');
  expect(paths.text()).not.toContain('password');
  await paths.setValue('data.items');
  await press('Table');
  expect(w.text()).toContain('00123');
  await press('Open as table');
  const table = sent.mock.calls[0]![0];
  expect(table.rows[0]!.cells).toEqual(['00123', '9007199254740993', '12.50', 'true', devtools.MASKED_SECRET]);
  expect(table.columns.map((column) => column.inferred)).toEqual(['text', 'text', 'decimal', 'boolean', 'text']);
  expect(JSON.stringify(table)).not.toMatch(/other|private|hidden/);
  w.unmount();
});
it('sends a nested answer to an editable sheet with distinct markers after covering private values', async () => {
  const body = String.raw`{"other":[{"note":"unselected"}],"data":{"items":[
    {"note":null,"amount":12.50,"token":"private-one"},{"note":""},{"amount":0},
    {"note":"null"},{"note":"\"\""},{"note":"\"private-two\""},{}]}}`;
  const { w, press } = show(reply({ body }), { secrets: ['private-two'] });
  vi.spyOn(bridge, 'call').mockResolvedValue({ name: 'Untitled.xlsx', handle: 'markers' });
  vi.spyOn(store, 'openTool').mockImplementation(() => {});
  await w.get('[aria-label="List for table"]').setValue('data.items');
  await press('Table');
  await press('Send to');
  const buttons = document.querySelectorAll<HTMLButtonElement>('[role="dialog"] button');
  [...buttons].find((button) => button.textContent.includes('Spreadsheet Studio'))!.click();
  await flushPromises();
  const { cells, read } = starting.get('markers')!;
  starting.delete('markers');
  expect(cells[0]).toEqual(['note', 'amount', 'token']);
  expect(JSON.stringify(cells)).not.toMatch(/private-|unselected/);
  expect(cells[1]).toEqual(['null', '12.50', devtools.MASKED_SECRET]);
  expect(read('12.50', 1, 1)).toMatchObject({ kind: 'number', style: { decimals: 2 } });
  expect(cells.slice(2).map(([value]) => value)).toEqual([
    '""',
    '',
    '"null"',
    JSON.stringify('""'),
    JSON.stringify(`"${devtools.MASKED_SECRET}"`),
    'Missing',
  ]);
  expect(
    w
      .findAll('tbody tr')
      .slice(0, 4)
      .map((row) => row.get('td').text()),
  ).toEqual(['null', '""', 'Missing', '"null"']);
  w.unmount();
});
it('adds an exact ordinary field check and opens the failed field without exposing private values', async () => {
  const addCheck = vi.fn();
  const { w, press } = show(reply({ body: '{"a.b":[9007199254740993],"token":{"id":8},"echo":"hidden-value"}' }), {
    addCheck,
    secrets: ['hidden-value'],
  });
  await press('Fold');
  const choose = (text: string) =>
    w
      .findAll('.leaf')
      .find((b) => b.text().includes(text))!
      .trigger('click');
  await choose('id');
  expect(w.text()).not.toContain('Check this value');
  await choose('echo');
  expect(w.text()).not.toContain('Check this value');
  await choose('9007199254740993');
  await press('Check this value');
  const rule = { kind: 'equals', field: '["a.b"].0', value: '9007199254740993' };
  expect(addCheck).toHaveBeenCalledWith(rule);
  await w.setProps({
    response: reply({ body: '{"a.b":[12.50],"echo":"hidden-value"}' }),
    checks: [rule, { ...rule, field: 'echo' }],
  });
  await press('Checks');
  expect(w.text()).toContain('Expected 9007199254740993 · Got 12.50');
  expect(w.text()).not.toContain('hidden-value');
  await press('Show field');
  expect(w.get('.leaf[aria-pressed="true"]').text()).toContain('12.50');
  w.unmount();
});
it('copies the path and the value of an entry', async () => {
  const copied: string[] = [];
  vi.spyOn(devtools, 'copyToClipboard').mockImplementation(async (text) => {
    copied.push(text);
    return { ok: true } as Awaited<ReturnType<typeof devtools.copyToClipboard>>;
  });
  const { w, press } = show(reply());
  await press('Fold');
  const entry = (text: string) => w.findAll('.leaf').find((b) => b.text().replace(/\s+/g, ' ').includes(text))!;
  await entry('"Sky"').trigger('click');
  await press('Copy path');
  await press('Copy value');
  await entry('marks').trigger('click');
  await press('Copy value');
  expect(copied).toEqual(['1.name', 'Sky', '{"art":80}']);
  expect(entry('marks').attributes('aria-expanded')).toBe('false');
  expect(w.findAll('.leaf')).toHaveLength(10);
  await press('Search response');
  await w.get('[aria-label="Find in response"]').setValue('sky');
  expect(w.findAll('.leaf').map((b) => b.text())).toEqual([expect.stringContaining('"Sky"')]);
  w.unmount();
});
it('copies the value and an exact path of names with dots, quotes and spaces', async () => {
  const copied: string[] = [];
  vi.spyOn(devtools, 'copyToClipboard').mockImplementation(async (text) => {
    copied.push(text);
    return { ok: true } as Awaited<ReturnType<typeof devtools.copyToClipboard>>;
  });
  const text = '{"a.b":"dot","a":{"b":"nested"},"x y":[{"\\"]":1.10}],"":"none","n":"1\\n2","twice":"one","twice":"two"}';
  const { w, press } = show(reply({ body: text, bytes: text.length }));
  await press('Fold');
  const doc = readJson(text);
  if (!doc.ok) throw Error();
  const rows = w.findAll('.leaf');
  const wanted = [
    ['["a.b"]', 'dot'],
    ['a', '{"b":"nested"}'],
    ['a.b', 'nested'],
    ['["x y"]', '[{"\\"]":1.10}]'],
    ['["x y"].0', '{"\\"]":1.10}'],
    ['["x y"].0["\\"]"]', '1.10'],
    ['[""]', 'none'],
    ['n', '1\n2'],
  ];
  for (const [i, [path, value]] of wanted.entries()) {
    await rows[i + 1]!.trigger('click');
    copied.length = 0;
    await press('Copy path');
    await press('Copy value');
    expect(copied).toEqual([path, value]);
    const node = atPath(doc.root, path!)!;
    expect(node.kind === 'string' ? node.value : compactJson(node)).toBe(value);
    if (rows[i + 1]!.attributes('aria-expanded') === 'false') await rows[i + 1]!.trigger('click');
  }
  for (const [i, value] of ['one', 'two'].entries()) {
    await rows[wanted.length + 1 + i]!.trigger('click');
    copied.length = 0;
    await press('Copy value');
    expect(copied).toEqual([value]);
    const path = w.findAll('button').find((b) => b.text().trim() === 'Copy path')!;
    expect(path.attributes('disabled')).toBeDefined();
    expect(w.text()).toContain('This name appears more than once');
  }
  w.unmount();
});
it('reads a copied path again in checks and in values for later requests', () => {
  for (const steps of [['a.b'], ['a', 'b'], ['', '["', "it's"], ['x[0]', '0'], ['\\', ' ', '\n'], ['é', '"."', ']']])
    expect(fieldSteps(fieldPath(steps))).toEqual(steps);
  // Paths of older projects keep their meaning.
  for (const [path, steps] of [
    ['orders.0.id', ['orders', '0', 'id']],
    ['a..b', ['a', '', 'b']],
    ['items[0].id', ['items[0]', 'id']],
    ['a["b.c', ['a["b', 'c']],
    ['["a"]b.c', ['["a"]b', 'c']],
  ] as const)
    expect(fieldSteps(path)).toEqual(steps);
  const answer = reply({ body: '{"a.b":{"token":"t","id":7},"a":{"b":{"id":8}}}' });
  const { results, captured } = evaluate(answer, [
    { kind: 'equals', field: '["a.b"].id', value: '7' },
    { kind: 'equals', field: 'a.b.id', value: '8' },
    { kind: 'capture', field: '["a.b"].id', value: 'id' },
    { kind: 'capture', field: '["a.b"]["token"]', value: 'kept' },
  ]);
  expect(results.map((r) => r.ok)).toEqual([true, true, true, false]);
  expect([...captured]).toEqual([['id', '7']]);
  const project = blankProject();
  project.requests[0]!.checks = [{ kind: 'equals', field: '["a.b"]["token"]', value: 'synthetic-only' }];
  expect(projectProblem(project)).toContain('Remove secret values');
});
it('counts what a search finds and goes from one to the next', async () => {
  const { w, press } = show(reply());
  await press('Search response');
  await w.get('[aria-label="Find in response"]').setValue('ART');
  expect(w.get('.find [role="status"]').text()).toBe('1 of 2');
  await press('Next match');
  expect(w.get('.find [role="status"]').text()).toBe('2 of 2');
  await press('Next match');
  expect(w.get('.find [role="status"]').text()).toBe('1 of 2');
  await w.get('[aria-label="Find in response"]').setValue('nowhere');
  expect(w.get('.find [role="status"]').text()).toBe('Not found');
  w.unmount();
});
it('marks the found place also after letters that get longer in lower case', async () => {
  const { w, press } = show(reply({ mime: 'text/plain', body: 'İİİİ (Target) İ' }));
  await w.setProps({ response: reply({ body: '{"s":"İİİİ (Target) İ"}' }) });
  await press('Search response');
  await w.get('[aria-label="Find in response"]').setValue('(target)');
  await flushPromises();
  expect(getSelection()?.toString()).toBe('(Target)');
  w.unmount();
});
it('puts a JSON answer together that came in parts, and leaves a longer one in parts', async () => {
  const cut = 30;
  const call = vi.spyOn(bridge, 'call').mockResolvedValue({ body: body.slice(cut), next: body.length, more: false } as never);
  const { w, press } = show(reply({ id: 'a', more: true, next: cut, body: body.slice(0, cut) }));
  await flushPromises();
  expect(call).toHaveBeenCalledTimes(1);
  await vi.waitFor(() => expect(w.text()).toContain('Raw'));
  await press('Raw');
  expect(w.get('pre[aria-label="Response body"]').text()).toBe(body);
  await w.setProps({ response: reply({ id: 'b', more: true, next: cut, body: body.slice(0, cut), bytes: 5 << 20 }) });
  await flushPromises();
  expect(call).toHaveBeenCalledTimes(1);
  expect(w.find('[aria-label="Next part"]').exists()).toBe(true);
  w.unmount();
});
it('compares by field with an earlier answer or an example', async () => {
  const others = [
    {
      label: 'Answer from 10:00',
      status: 404,
      body: '[{"name":"Lake","id":1,"marks":{"art":80}},{"id":2,"name":"Sky","marks":{"art":75}}]',
    },
    { label: 'Example', status: 200, body: body.replaceAll(',', ', ') },
  ];
  const { w, press } = show(reply(), { others });
  await press('Compare');
  expect(w.text()).toContain('Status 404 → 200');
  expect(w.text()).toContain('1 change');
  expect(w.get('.change').text()).toMatch(/0\.name.*Lake.*River/s);
  await w.get('[aria-label="Compare with"]').setValue('1');
  expect(w.text()).toContain('The two answers match.');
  w.unmount();
});
it('checks the whole answer against a schema from the shelf or pasted, in plain words', async () => {
  localStorage.setItem('quirehut.shared-schemas', JSON.stringify([{ name: 'People', text: '{"type":"array"}' }]));
  try {
    const { w, press } = show(reply());
    await press('Checks');
    expect(w.find('p.good, p.bad').exists()).toBe(false);
    const choose = async (picked: string) => {
      await w.get('select[aria-label="Saved schema"]').setValue(picked);
      await flushPromises();
    };
    await choose('People');
    expect(w.get('p.good').text()).toBe('The answer fits the schema.');
    await choose('paste');
    await w.get('textarea[aria-label="Pasted schema"]').setValue('{"type":"object"}');
    expect(w.get('p.bad').text()).toContain('First mismatch');
    await choose('');
    expect(w.find('p.good, p.bad').exists()).toBe(false);
    w.unmount();
  } finally {
    localStorage.removeItem('quirehut.shared-schemas');
  }
});
it('leaves nothing in a previewed page that a press could follow', () => {
  const away = 'https://example.test/';
  const inside = stillPage(
    `<form class="box" id="f" action="${away}"><button>Go</button></form><a target="_top" href="${away}">Next</a>` +
      `<div id="host"><template shadowrootmode="open"><a href="${away}">Shadow</a></template></div>` +
      `<svg viewBox="0 0 9 9"><a id="s"><set attributeName="href" to="${away}"/><animate attributeName="href" values="${away}"/>` +
      `<animateMotion/><path d="M0 0h9"/><text>Drawn</text></a><use href="${away}"/><foreignObject><b>x</b></foreignObject>` +
      `<style><!--</style><img title="--&gt;&lt;a href=${away}&gt;"></svg><math><mtext></mtext></math>`,
  );
  expect(inside).not.toContain('example.test');
  expect(inside).not.toMatch(/<(?:form|template|set|animate|use|foreignObject|math|style)\b/i);
  expect(inside).toContain('<div class="box" id="f"><button>Go</button></div>');
  expect(inside).toContain('Drawn');
  expect(inside).toMatch(/^<!doctype html><meta [^>]*><base target="_blank">/);
});
it('previews a page without running or loading anything in it', async () => {
  const html =
    '<base href="https://example.test/"><h1 onclick="steal()">Hello</h1><a href="https://example.test/next">Next</a><script>steal()</script>' +
    '<img src="https://example.test/x.png" alt="Logo"><img src="data:image/png;base64,AA==">';
  const { w, press, tabs } = show(reply({ mime: 'text/html; charset=utf-8', body: html }));
  expect(tabs()).toContain('Preview');
  await press('Preview');
  const frame = w.get('iframe');
  expect(frame.attributes('sandbox')).toBe('');
  expect(frame.attributes('srcdoc')).toMatch(
    /^<!doctype html><meta http-equiv="Content-Security-Policy" content="default-src 'none';/,
  );
  const inside = frame.attributes('srcdoc')!;
  expect(inside).toContain('<h1>Hello</h1>');
  expect(inside).toContain('data:image/png;base64,AA==');
  expect(inside).not.toMatch(/steal|example\.test/);
  expect(w.find('script').exists()).toBe(false);
  w.unmount();
});
