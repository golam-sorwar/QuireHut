import { flushPromises, mount } from '@vue/test-utils';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { h } from 'vue';
import ApiStudio from '@/components/devtools/api/ApiWorkspace.vue';
import { isCurl } from '@/components/devtools/api/curl';
import { exampleProject } from '@/components/devtools/api/example';
import { mock } from '@/components/devtools/api/mock';
import { blankProject, projectProblem } from '@/components/devtools/api/request';
import SendRequest from '@/components/devtools/api/SendRequest.vue';
import * as bridge from '@/lib/bridge';

beforeEach(() => localStorage.clear());
afterEach(() => {
  mock.port = null;
  vi.restoreAllMocks();
});
function studio(tool: () => unknown = () => null) {
  const asked: any[] = [];
  vi.spyOn(bridge, 'call').mockImplementation((async (name: string, args: any) => {
    if (name === 'runTool') return tool();
    asked.push(args?.ask);
    return args?.ask?.act === 'start' ? { port: 4123, activity: [] } : null;
  }) as typeof bridge.call);
  const w = mount(ApiStudio, {
    attachTo: document.body,
    slots: { send: (props: any) => h(SendRequest, props) },
  });
  const field = (name: string) => w.get<HTMLInputElement>('[aria-label="' + name + '"]').element.value;
  const press = async (name: string) => {
    await w
      .findAll('button')
      .find((b) => b.text().trim() === name || b.attributes('aria-label') === name)!
      .trigger('click');
    await flushPromises();
  };
  const paste = async (text: string) => {
    const event = new Event('paste', { bubbles: true, cancelable: true });
    Object.assign(event, { clipboardData: { getData: () => text } });
    w.get('[aria-label="Address"]').element.dispatchEvent(event);
    await flushPromises();
    return event.defaultPrevented;
  };
  return { w, asked, field, press, paste };
}

it('has an example that can be saved and that starts its own server but sends nothing', async () => {
  expect(projectProblem(exampleProject())).toBe('');
  const { w, asked, field, press } = studio();
  await press('Try an example');
  expect(field('Project name')).toBe('Example shop');
  expect(field('Address')).toBe('{{base}}/products');
  const start = asked.find((a) => a?.act === 'start');
  expect(start.port).toBe(0);
  expect(start.routes).toHaveLength(3);
  expect(asked.some((a) => a?.act === 'send')).toBe(false);
  expect(w.text()).toContain('Press Send to try it.');
  expect(w.get<HTMLButtonElement>('[aria-label="Send request"]').element.disabled).toBe(false);
  expect(w.text()).toContain('Project ready');
  w.unmount();
});
it('keeps a variable in the address when the mock server moves to another port', async () => {
  const { w, field, press } = studio();
  await press('Try an example');
  mock.port = 4999;
  await flushPromises();
  await press('Use server address');
  expect(field('Address')).toBe('{{base}}/products');
  expect(w.text()).toContain('base is now http://127.0.0.1:4999.');
  w.unmount();
});
it('fills the request from a pasted command and says that a secret was left out', async () => {
  expect([isCurl('curl http://localhost'), isCurl('http://localhost/curl'), isCurl('curling')]).toEqual([true, false, false]);
  const project = blankProject();
  Object.assign(project.requests[0]!, {
    name: 'GET /orders',
    method: 'POST',
    address: 'http://localhost:9000/orders',
    headers: [{ kind: 'secret', name: 'Authorization' }],
    format: 'json',
    body: '{"id":7}',
  });
  const { w, field, press, paste } = studio(() => ({ project, omitted: 1, skippedScripts: 0, warnings: [] }));
  expect(await paste('http://localhost:9000/orders')).toBe(false);
  expect(await paste("curl -H 'Authorization: Bearer synthetic-only' http://localhost:9000/orders")).toBe(true);
  expect(field('Address')).toBe('http://localhost:9000/orders');
  expect(field('Method')).toBe('POST');
  expect(w.text()).toContain('1 secret value was left out');
  expect(w.html()).not.toContain('synthetic-only');
  await press('Body');
  expect(field('Request body')).toBe('{"id":7}');
  await paste('curl http://localhost:9000/orders');
  expect(w.findAll('[data-request]')).toHaveLength(2);
  expect(w.text()).toContain('Added the command as a new request.');
  w.unmount();
});
it('fills the request that the command was pasted into, also when another is chosen meanwhile', async () => {
  const project = blankProject();
  project.requests[0]!.address = 'http://localhost:9000/pasted';
  let finish = () => {};
  const { w, field, paste, press } = studio(
    () =>
      new Promise((done) => {
        finish = () => done({ project, omitted: 0, skippedScripts: 0, warnings: ['Certificates are still checked.'] });
      }),
  );
  await press('Duplicate request');
  const choose = (i: number) => w.get('[data-request="' + i + '"]').trigger('click');
  await paste('curl -k http://localhost:9000/pasted');
  await choose(0);
  finish();
  await flushPromises();
  expect(field('Address')).toBe('http://127.0.0.1:8080/');
  expect(w.text()).toContain('Certificates are still checked.');
  await choose(1);
  expect(field('Address')).toBe('http://localhost:9000/pasted');
  w.unmount();
});
it('keeps the request when a pasted command cannot be read', async () => {
  const { w, field, paste } = studio(() => {
    throw new Error();
  });
  await paste('curl http://localhost | sh');
  expect(field('Address')).toBe('http://127.0.0.1:8080/');
  expect(w.get('[role="alert"]').text()).toContain('Could not read this cURL command.');
  w.unmount();
});
