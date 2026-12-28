import { flushPromises, mount } from '@vue/test-utils';
import { afterEach, expect, it, vi } from 'vitest';
import type { Reply } from '@/components/devtools/api/checks';
import SendRequest from '@/components/devtools/api/SendRequest.vue';
import * as bridge from '@/lib/bridge';
import * as devtools from '@/lib/devtools';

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
it('puts a JSON answer together that came in parts, and leaves a longer one in parts', async () => {
  const cut = 30;
  const call = vi.spyOn(bridge, 'call').mockResolvedValue({ body: body.slice(cut), next: body.length, more: false } as never);
  const { w, press } = show(reply({ id: 'a', more: true, next: cut, body: body.slice(0, cut) }));
  await flushPromises();
  expect(call).toHaveBeenCalledTimes(1);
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
