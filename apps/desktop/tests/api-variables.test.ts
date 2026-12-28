import { flushPromises, mount } from '@vue/test-utils';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import ApiStudio from '@/components/devtools/api/ApiWorkspace.vue';
import { blankProject, usedVariables } from '@/components/devtools/api/request';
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
