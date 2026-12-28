import { flushPromises, mount } from '@vue/test-utils';
import { afterEach, expect, it, vi } from 'vitest';
import { evaluate, type Reply } from '@/components/devtools/api/checks';
import { fieldPath, fieldSteps } from '@/components/devtools/api/path';
import { blankProject, projectProblem } from '@/components/devtools/api/request';
import { atPath, stillPage } from '@/components/devtools/api/response';
import SendRequest from '@/components/devtools/api/SendRequest.vue';
import * as bridge from '@/lib/bridge';
import * as devtools from '@/lib/devtools';
import { compactJson, readJson } from '@/lib/exact_json';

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
  project.checks = [[{ kind: 'equals', field: '["a.b"]["token"]', value: 'synthetic-only' }]];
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
