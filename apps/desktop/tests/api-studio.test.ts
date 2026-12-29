import { flushPromises, mount } from '@vue/test-utils';
import { afterEach, describe, expect, it, vi } from 'vitest';
import * as bridge from '@/lib/bridge';
import { fromMenu } from './api-menu';
import type { ApiProject } from '@/bindings/ApiProject';
import ApiStudio from '@/components/devtools/api/ApiWorkspace.vue';
import { blankProject, prepare, snippets, serializable, type Secrets } from '@/components/devtools/api/request';

const value = 'synth-key-tangerine';
const plain = (name: string, value: string) => ({ kind: 'plain' as const, name, value });
const secret = (name: string) => ({ kind: 'secret' as const, name });

function project() {
  const data = blankProject();
  const request = data.requests[0]!;
  const local = data.environments[0]!;
  local.variables = [plain('port', '9001'), secret('token')];
  Object.assign(request, {
    method: 'POST',
    address: 'http://127.0.0.1:{{port}}/users?old=1',
    format: 'json',
    query: [plain('person', "Eve's tea & coffee"), secret('session')],
    headers: [plain('X-Cache', 'skip'), plain('Authorization', 'Bearer {{token}}')],
    body: '{"name":"{{guest}}"}',
  });
  return { data, request, local };
}

describe('request design', () => {
  it('names missing variables and separates temporary credentials from all six examples', () => {
    const { data, request, local } = project();
    const secrets: Secrets = new Map();
    const missing = prepare(request, local, secrets);
    expect(missing.missing.sort()).toEqual(['guest', 'session', 'token']);
    secrets.set(secret('unused'), 'other-request');
    secrets.set(local.variables[1]!, value);
    secrets.set(request.query[1]!, 'synthetic-session');
    local.variables.push(plain('guest', 'Eve'));
    const ready = prepare(request, local, secrets);
    expect(ready.missing).toEqual([]);
    expect(ready.problems).toEqual([]);
    expect(ready.request.address).toBe('http://127.0.0.1:9001/users?old=1');
    expect(ready.request.headers).toContainEqual(plain('Authorization', 'Bearer ' + value));
    expect(ready.request.headers).toContainEqual(plain('Content-Type', 'application/json'));
    expect(ready.secrets).toContain(value);
    expect(ready.secrets).toContain('other-request');
    const examples = snippets(ready.preview);
    expect(Object.keys(examples)).toEqual(['cURL', 'JavaScript', 'PHP', 'Laravel', 'Python', 'Dart']);
    for (const text of Object.values(examples)) {
      expect(text).toContain('http://127.0.0.1:9001/users?old=1&person=');
      expect(text).toContain('X-Cache');
      expect(text).toContain('Eve');
      expect(text).not.toContain(value);
      expect(text).not.toContain('synthetic-session');
    }
    const saved = JSON.stringify(serializable(data));
    expect(saved).toContain('{{token}}');
    expect(saved).not.toContain(value);
    expect(saved).not.toContain('synthetic-session');
    expect(JSON.parse(saved)).toEqual(data);
  });

  it('keeps form text intact, quotes shell metacharacters and refuses broken JSON and injected headers', () => {
    const { request, local } = project();
    Object.assign(request, { format: 'form', body: "name=O'Brian&city=Leeds", query: [], headers: [] });
    const ready = prepare(request, local, new Map());
    expect(ready.request.headers).toContainEqual(plain('Content-Type', 'application/x-www-form-urlencoded'));
    expect(snippets(ready.preview).cURL).not.toContain("'name=O'Brian");
    request.format = 'json';
    request.headers = [plain('X-Name', 'bad\r\nX-Injected: yes')];
    const broken = prepare(request, local, new Map());
    expect(broken.problems.join(' ')).toMatch(/JSON/);
    expect(broken.problems.join(' ')).toMatch(/header/i);
  });
});

afterEach(() => vi.restoreAllMocks());

it('round trips the project without sending or retaining a secret and protects unsaved edits', async () => {
  const saved: ApiProject[] = [];
  const calls: string[] = [];
  vi.spyOn(bridge, 'call').mockImplementation((async (name: string, args: any) => {
    calls.push(JSON.stringify({ name, args }));
    if (name === 'pickSave') return { grant: 'out' };
    if (name === 'pickFiles') return [{ name: 'Recipes.json', handle: 'in' }];
    if (name === 'apiStudio' && args.ask.act === 'save') {
      saved.push(JSON.parse(JSON.stringify(args.ask.project)));
      return true;
    }
    if (name === 'apiStudio' && args.ask.act === 'open') return saved[0];
    return null;
  }) as typeof bridge.call);
  const w = mount(ApiStudio, { attachTo: document.body });
  const press = async (text: string) => {
    const b = w.findAll('button').find((b) => b.text().trim() === text || b.attributes('aria-label') === text);
    expect(b, text).toBeDefined();
    await b!.trigger('click');
    await flushPromises();
  };
  await w.get('[aria-label="Project name"]').setValue('Recipes');
  await w.get('[aria-label="Address"]').setValue('http://localhost:9001/{{route}}');
  expect(w.text()).toMatch(/route/);
  await press('Headers');
  await press('Add header');
  await w.get('[aria-label="Header 1 name"]').setValue('Authorization');
  const field = w.get<HTMLInputElement>('[aria-label="Header 1 value"]');
  expect(field.attributes('type')).toBe('password');
  await field.setValue(value);
  expect(w.text()).not.toContain(value);
  expect(w.emitted('dirty')?.at(-1)).toEqual([true]);
  await press('Save project');
  await fromMenu(w, 'File', 'Export project');
  expect(saved).toHaveLength(2);
  expect(saved[0]?.requests[0]?.headers).toEqual([secret('Authorization')]);
  expect(saved[1]).toEqual(saved[0]);
  expect(w.emitted('dirty')?.at(-1)).toEqual([false]);
  await w.get('[aria-label="Project name"]').setValue('Edited');
  await fromMenu(w, 'File', 'New project');
  expect(document.body.textContent).toContain('Discard');
  await press('Keep editing');
  await fromMenu(w, 'File', 'Open project');
  await press('Discard changes');
  expect(w.get<HTMLInputElement>('[aria-label="Project name"]').element.value).toBe('Recipes');
  await press('Headers');
  expect(w.get<HTMLInputElement>('[aria-label="Header 1 value"]').element.value).toBe('');
  w.unmount();
  expect(calls.join('')).not.toContain(value);
  expect(calls.join('')).not.toContain('keepReview');
});

it('never includes a private variable in field errors or a code example', () => {
  const { request, local } = project();
  request.query = [secret('{{token}}')];
  const values: Secrets = new Map([[local.variables[1]!, value]]);
  const state = prepare(request, local, values);
  expect([...state.missing, ...state.problems].join(' ')).not.toContain(value);
  expect(JSON.stringify(snippets(state.preview))).not.toContain(value);
});

it('blocks copying a password pasted directly in a URL or JSON body and permits a template', () => {
  const { request, local } = project();
  for (const [address, body] of [
    ['http://localhost/?token=synthetic-only', '{}'],
    ['http://localhost/', '{"password":"synthetic-only"}'],
  ]) {
    Object.assign(request, { address, body });
    const result = prepare(request, local, new Map());
    expect(result.problems.join(' ')).toContain('secret variable');
    expect(JSON.stringify(snippets(result.preview))).not.toContain('synthetic-only');
  }
  request.body = '{"password":"{{password}}"}';
  expect(prepare(request, local, new Map()).problems).toEqual([]);
});

it('resolves a variable in a temporary authorization value without copying it', () => {
  const { request, local } = project();
  request.headers = [secret('Authorization')];
  const values: Secrets = new Map([
    [local.variables[1]!, value],
    [request.headers[0]!, 'Bearer {{token}}'],
  ]);
  const state = prepare(request, local, values);
  expect(state.request.headers[0]).toEqual(plain('Authorization', 'Bearer ' + value));
  expect(JSON.stringify(snippets(state.preview))).not.toContain(value);
});

describe('pasted credentials', () => {
  it('checks each JSON key, unfinished input and plain text before offering a code example', () => {
    const { request, local } = project();
    for (const body of [
      '{"password":"' + value + '"',
      '{"password":"' + value,
      '{"password":"' + value + '","password":""}',
      '{"nested":[{"p\\u0061ssword":"' + value + '","password":"{{token}}"}]}',
      '{"nested":[{"p\\u0061ssword":"' + value + '"',
      '{"credentials":{"nested":["' + value + '"]}}',
      'password=' + value,
      'Authorization: Bearer ' + value,
      'Bearer ' + value,
    ]) {
      for (const format of ['json', 'text']) {
        Object.assign(request, { format, body });
        const result = prepare(request, local, new Map());
        expect(result.problems.join(' '), body).toContain('secret variable');
        expect(JSON.stringify(snippets(result.preview))).not.toContain(value);
      }
    }
  });

  it('recognises pasted authorization in header names and values without repeating it in an error', () => {
    const { request, local } = project();
    for (const header of [
      plain('Authorization', 'Bearer ' + value + ' {{token}}'),
      plain('X-Custom', 'Bearer ' + value),
      plain('X-Extra', 'Authorization: Bearer ' + value),
      plain('Authorization: Bearer ' + value, ''),
      secret('Authorization: Bearer ' + value),
    ]) {
      request.headers = [header];
      const result = prepare(request, local, new Map());
      expect(result.problems.join(' ')).toContain('secret variable');
      expect(JSON.stringify([result.missing, result.problems, snippets(result.preview)])).not.toContain(value);
    }
  });

  it('allows ordinary headers, structured values and credentials supplied only through variables', () => {
    const { request, local } = project();
    request.headers.push(plain('Content-Type', 'application/json; charset=utf-8'), plain('X-Profile', '{{profile}}'));
    for (const [format, body] of [
      ['json', '{"password":"{{token}}","info":[{"price":9,"enabled":false}],"size":null}'],
      ['text', '{"credentials":{"part":["{{token}}"]},"author":"Ada"}'],
      ['text', 'Authorization: Bearer {{token}}'],
      ['text', 'name=Ada&password={{token}}'],
      ['form', 'name=Ada&password=%7B%7Btoken%7D%7D'],
      ['json', '{"password":"{{token}}","message":"change password in account settings"}'],
    ]) {
      Object.assign(request, { format, body });
      const result = prepare(request, local, new Map());
      expect(result.problems, body).toEqual([]);
      expect(result.preview.body).toBe(body);
    }
  });

  it('blocks both save actions and copy for unfinished bodies and misplaced authorization lines', async () => {
    const call = vi.spyOn(bridge, 'call').mockResolvedValue(null);
    const w = mount(ApiStudio);
    const press = async (name: string) => {
      await w
        .findAll('button')
        .find((b) => b.text().trim() === name || b.attributes('aria-label') === name)!
        .trigger('click');
      await flushPromises();
    };
    const blocked = async () => {
      await press('Code');
      expect(w.text()).not.toContain(value);
      expect(
        w
          .findAll('button')
          .find((b) => b.text().trim() === 'Copy code')!
          .attributes('disabled'),
      ).toBeDefined();
      for (const action of ['Save project', 'Export project']) {
        if (action === 'Export project') await fromMenu(w, 'File', action);
        else await press(action);
        expect(w.get('[role="alert"]').text()).toContain('secret variable');
      }
      expect(call).not.toHaveBeenCalled();
    };
    await w.get('[aria-label="Method"]').setValue('POST');
    await press('Body');
    await w.get('[aria-label="Request body"]').setValue('{"password":"' + value + '"');
    await blocked();
    await press('Body');
    await w.get('[aria-label="Request body"]').setValue('');
    await press('Headers');
    await press('Add header');
    await w.get('[aria-label="Header 1 name"]').setValue('Authorization: Bearer ' + value);
    await blocked();
    w.unmount();
  });
});

describe('credentials in templates and mock routes', () => {
  it('checks the public expansion of variables before sending or copying any example', () => {
    const { request, local } = project();
    for (const [body, input] of [
      ['{"password":"{{profile}}"}', value],
      ['{{profile}}', JSON.stringify({ user: { password: value } })],
    ] as const) {
      local.variables = [plain('profile', input)];
      Object.assign(request, { body, query: [], headers: [] });
      const result = prepare(request, local, new Map());
      expect(result.blocked).toBe(true);
      expect(JSON.stringify(snippets(result.preview))).not.toContain(value);
      expect(result.problems.join(' ')).toContain('secret variable');
    }
    const field = secret('profile');
    local.variables = [field];
    request.body = '{"password":"{{profile}}"}';
    const result = prepare(request, local, new Map([[field, value]]));
    expect(result.blocked).toBe(false);
    expect(result.request.body).toContain(value);
    expect(JSON.stringify(snippets(result.preview))).not.toContain(value);
  });

  it('does not export a password provided by a plain variable in a different environment', async () => {
    const call = vi.spyOn(bridge, 'call').mockResolvedValue(null);
    const w = mount(ApiStudio);
    const press = async (label: string) => {
      await w
        .findAll('button')
        .find((b) => b.text().trim() === label || b.attributes('aria-label') === label)!
        .trigger('click');
      await flushPromises();
    };
    await w.get('[aria-label="Method"]').setValue('POST');
    await press('Body');
    await w.get('[aria-label="Request body"]').setValue('{"password":"{{profile}}"}');
    await press('Environments');
    await press('Add variable');
    await w.get('[aria-label="Variable 1 name"]').setValue('profile');
    await w.get('[aria-label="Variable 1 value"]').setValue(value);
    await press('Add environment');
    for (const action of ['Export project', 'Save project']) {
      if (action === 'Export project') await fromMenu(w, 'File', action);
      else await press(action);
      expect(call).not.toHaveBeenCalled();
      expect(w.get('[role="alert"]').text()).toContain('secret variable');
    }
    w.unmount();
  });

  it('refuses to open a project with a literal credential in a fixed response', async () => {
    const source = blankProject();
    source.routes.push({
      path: '/items',
      method: 'GET',
      status: 200,
      delay: 0,
      body: JSON.stringify({ password: value }),
      headers: [],
      table: null,
    });
    vi.spyOn(bridge, 'call').mockImplementation((async (name: string, args: any) => {
      if (name === 'pickFiles') return [{ name: 'Project.json', handle: 'file' }];
      if (args.ask.act === 'open') return source;
    }) as typeof bridge.call);
    const w = mount(ApiStudio);
    await fromMenu(w, 'File', 'Open project');
    expect(w.get('[role="alert"]').text()).toMatch(/secret/i);
    expect(w.text()).not.toContain(value);
    w.unmount();
  });
});
