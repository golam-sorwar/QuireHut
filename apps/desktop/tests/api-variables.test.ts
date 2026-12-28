import { flushPromises, mount } from '@vue/test-utils';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import type { ApiField } from '@/bindings/ApiField';
import ApiStudio from '@/components/devtools/api/ApiWorkspace.vue';
import { withCaptured } from '@/components/devtools/api/checks';
import { blankProject, prepare, usedVariables, type Secrets } from '@/components/devtools/api/request';
import * as bridge from '@/lib/bridge';

beforeEach(() => localStorage.clear());
afterEach(() => vi.restoreAllMocks());
async function open() {
  const project = blankProject();
  project.requests[0]!.address = '{{base}}/orders';
  project.requests[0]!.headers = [{ kind: 'plain', name: 'Authorization', value: 'Bearer {{token}}' }];
  project.environments[0]!.variables = [
    { kind: 'plain', name: 'base', value: 'http://127.0.0.1:9000' },
    { kind: 'secret', name: 'token' },
  ];
  vi.spyOn(bridge, 'call').mockImplementation((async (name: string, input: { ask?: { act: string } }) => {
    if (name === 'pickFiles') return [{ name: 'Orders.json', handle: 'a' }];
    return input?.ask?.act === 'open' ? project : {};
  }) as never);
  const w = mount(ApiStudio, { attachTo: document.body });
  await w
    .findAll('button')
    .find((b) => b.text().trim() === 'Open project')!
    .trigger('click');
  await flushPromises();
  const chip = (name: string) => w.findAll('.used').find((c) => c.text().includes(name));
  return { w, chip };
}

it('finds each used variable once, also in sign-in', () => {
  const [request] = blankProject().requests;
  Object.assign(request!, {
    address: '{{ base }}/{{id}}',
    body: '{"id":"{{id}}"}',
    signIn: { kind: 'bearer', slot: 'key' },
  });
  expect(usedVariables(request!)).toEqual(['base', 'id', 'key']);
});
function filled(address: string, variables: ApiField[], values: Secrets = new Map(), captured = new Map<string, string>()) {
  const project = blankProject();
  project.requests[0]!.address = address;
  return prepare(project.requests[0]!, withCaptured({ name: 'Local', variables }, captured), values);
}
const plain = (name: string, value: string): ApiField => ({ kind: 'plain', name, value });
it('follows a variable inside the value of another one', () => {
  const list = [plain('base', 'http://{{host}}:{{port}}'), plain('host', '127.0.0.1'), plain('port', '')];
  const open = filled('{{base}}/a', list);
  expect(open.missing).toEqual(['port']);
  list[2] = plain('port', '9000');
  expect(filled('{{base}}/a', list).request.address).toBe('http://127.0.0.1:9000/a');
  const [request] = blankProject().requests;
  request!.address = '{{base}}/a';
  expect(usedVariables(request!, list)).toEqual(['base', 'host', 'port']);
});
it('stops at a variable that leads back to itself and at a very long chain', () => {
  const round = filled('{{a}}', [plain('a', 'x{{b}}'), plain('b', '{{a}}')]);
  expect(round.problems.join()).toContain('leads back to itself');
  const chain = Array.from({ length: 40 }, (_, i) => plain('v' + i, i === 39 ? 'end' : '{{v' + (i + 1) + '}}'));
  expect(filled('{{v0}}', chain).problems).toEqual(['Use fewer variables inside the value of v15.']);
  expect(filled('{{v30}}', chain).request.address).toBe('end');
  // Every step doubles the text.
  const wide = Array.from({ length: 14 }, (_, i) => plain('w' + i, i === 13 ? 'x'.repeat(2000) : `{{w${i + 1}}}{{w${i + 1}}}`));
  expect(filled('{{w0}}', wide).problems).toContain('Use a smaller request.');
});
it('keeps a secret hidden when another variable leads to it', () => {
  const token: ApiField = { kind: 'secret', name: 'token' };
  const list = [plain('sign', 'Bearer {{token}}'), token, plain('part', 'one')];
  const good = filled('http://localhost/{{sign}}', list, new Map([[token, 'synthetic-only']]));
  expect(good.request.address).toBe('http://localhost/Bearer synthetic-only');
  expect(good.preview.address).toBe('http://localhost/Bearer {{token}}');
  const joined = filled('http://localhost/{{token}}', list, new Map([[token, 'synthetic-{{part}}']]));
  expect(joined.request.address).toBe('http://localhost/synthetic-one');
  expect(joined.secrets).toContain('synthetic-one');
  expect(joined.preview.address).toBe('http://localhost/{{token}}');
  // What stays open inside a secret value is a part of the secret.
  const open = filled('http://localhost/{{token}}', list, new Map([[token, 'synthetic-{{only}}']]));
  expect(open.problems.join()).toContain('The value of token uses a variable that has no value.');
  expect([open.missing, open.problems.join().includes('only')]).toEqual([[], false]);
});
it('never fills in a variable that an answer names', () => {
  const token: ApiField = { kind: 'secret', name: 'token' };
  const { request } = filled(
    'http://localhost/{{id}}',
    [token],
    new Map([[token, 'synthetic-only']]),
    new Map([['id', '{{token}}']]),
  );
  expect(request.address).toBe('http://localhost/{{token}}');
});
it('shows the values that a request uses, hides secrets and leads to a missing one', async () => {
  const { w, chip } = await open();
  expect(chip('base')!.text()).toContain('http://127.0.0.1:9000');
  expect(chip('token')!.attributes('aria-label')).toBe('Enter a value for token');
  await chip('token')!.trigger('click');
  await flushPromises();
  const value = w.get<HTMLInputElement>('[aria-label="Variable 2 value"]');
  expect(document.activeElement).toBe(value.element);
  await value.setValue('synthetic-only');
  await w
    .findAll('button')
    .find((b) => b.text().trim() === 'Requests')!
    .trigger('click');
  await flushPromises();
  expect(chip('token')!.text()).toContain('Hidden');
  expect(w.html()).not.toContain('synthetic-only');
  w.unmount();
});
it('adds a variable that has no place yet', async () => {
  const { w, chip } = await open();
  await w.get('[aria-label="Address"]').setValue('{{host}}/orders');
  await chip('host')!.trigger('click');
  await flushPromises();
  expect(w.get<HTMLInputElement>('[aria-label="Variable 3 name"]').element.value).toBe('host');
  w.unmount();
});
it('offers variables while typing and puts the chosen one in', async () => {
  const { w } = await open();
  const address = w.get<HTMLInputElement>('[aria-label="Address"]');
  const options = () => [...document.querySelectorAll('.hints [role="option"]')].map((o) => o.textContent);
  address.element.focus();
  await address.setValue('{{');
  await flushPromises();
  expect(options()).toEqual(['basehttp://127.0.0.1:9000', 'tokenNot entered']);
  await address.trigger('keydown', { key: 'ArrowDown' });
  await address.trigger('keydown', { key: 'Enter' });
  expect(address.element.value).toBe('{{token}}');
  expect(options()).toEqual([]);
  await address.setValue('{{ba');
  await flushPromises();
  await address.trigger('keydown', { key: 'Escape' });
  expect(options()).toEqual([]);
  expect(address.element.value).toBe('{{ba');
  w.unmount();
});
