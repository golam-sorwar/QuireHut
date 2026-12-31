import { flushPromises, mount } from '@vue/test-utils';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import type { ApiProject } from '@/bindings/ApiProject';
import type { ApiStudioAsk } from '@/bindings/ApiStudioAsk';
import ApiStudio from '@/components/devtools/api/ApiWorkspace.vue';
import MockServer from '@/components/devtools/api/MockServer.vue';
import { blankProject } from '@/components/devtools/api/request';
import { createSession } from '@/components/devtools/api/session';
import SignIn from '@/components/devtools/api/SignIn.vue';
import * as bridge from '@/lib/bridge';

beforeEach(() => localStorage.clear());
afterEach(() => vi.restoreAllMocks());
/** Everything that reaches the disk goes through here. */
function studio(answers: { recover?: ApiProject; changed?: boolean } = {}) {
  const written: ApiProject[] = [];
  const acts: string[] = [];
  vi.spyOn(bridge, 'call').mockImplementation(async (name, args) => {
    if (name === 'pickSave') return { grant: 'out' } as never;
    const ask = (args as { ask?: ApiStudioAsk } | undefined)?.ask;
    if (!ask) return null as never;
    acts.push(ask.act + (ask.act === 'draft' && !ask.project ? ' cleared' : ''));
    if (ask.act === 'recover') return (answers.recover ?? null) as never;
    if (ask.act === 'update' && answers.changed) return { changed: true } as never;
    if (ask.act === 'save' || ask.act === 'update') {
      written.push(ask.project);
      return { name: 'Shop.api.json', handle: 'shop' } as never;
    }
    return null as never;
  });
  const w = mount(ApiStudio, { props: { recoverable: !!answers.recover }, attachTo: document.body });
  const get = (name: string) => w.get<HTMLInputElement>('[aria-label="' + name + '"]');
  const press = async (name: string) => {
    await get(name).trigger('click');
    await flushPromises();
  };
  const keys = async (at = '.api-studio') => {
    await w.get(at).trigger('keydown', { key: 's', ctrlKey: true });
    await flushPromises();
  };
  return { w, get, press, keys, written, acts };
}

it('saves the first folder of a project, however it is made', async () => {
  const one = studio();
  await one.press('Notes');
  await one.get('Folder path').setValue('Users / New');
  await one.get('Folder path').trigger('change');
  await one.press('Save project');
  expect(one.written.at(-1)?.folders).toEqual([['Users', 'New']]);
  one.w.unmount();

  const two = studio();
  await two.press('New folder');
  await two.get('Folder name').setValue('Orders');
  await two.get('Folder name').trigger('keydown', { key: 'Enter' });
  await two.press('Save project');
  expect(two.written.at(-1)?.groups).toEqual([{ path: ['Orders'] }]);
  two.w.unmount();

  const session = createSession();
  const file = () => JSON.parse(session.file.value) as ApiProject;
  expect(file().folders).toBeUndefined();
  session.folderDialog();
  session.renamed.value = 'Orders';
  session.renameFolder();
  expect(file().groups).toEqual([{ path: ['Orders'] }]);
  const rows = session.groups.value;
  session.drop(
    rows.find((row) => row.index === 0),
    rows.find((row) => row.index < 0)!,
  );
  expect(file().folders).toEqual([['Orders']]);
});
it('saves the first sign-in of a folder and the first condition of a mock route', async () => {
  const session = createSession();
  const { project, active, credentials } = session;
  project.value.folders = [['Orders']];
  project.value.routes.push({ method: 'GET', path: '/a', status: 200, headers: [], body: '', delay: 0, table: null });
  const file = () => JSON.parse(session.file.value) as ApiProject;
  expect(file().groups).toBeUndefined();
  const sign = mount(SignIn, {
    props: { project: project.value, index: 0, credentials, environment: active.value, environmentId: 'a', address: '' },
  });
  await sign.get('select').setValue('1');
  await sign.get('[aria-label="Sign-in method"]').setValue('bearer');
  await sign
    .findAll('button')
    .find((b) => b.text() === 'Apply sign-in')!
    .trigger('click');
  expect(file().groups?.[0]?.signIn?.kind).toBe('bearer');
  const server = mount(MockServer, { props: { project: project.value } });
  await server
    .findAll('button')
    .find((b) => b.text().trim() === 'Add condition')!
    .trigger('click');
  expect(file().routes[0]?.when).toEqual([{ source: 'query', field: '', equals: '' }]);
});
it('neither saves nor clears the recovery while it is offered', async () => {
  const recover = { ...blankProject(), name: 'Campus' };
  const { w, keys, written, acts } = studio({ recover });
  await flushPromises();
  const button = (name: string) => w.findAll('button').find((b) => b.text().trim() === name);
  expect(button('Recover project')).toBeDefined();
  await keys();
  expect(written).toEqual([]);
  expect(acts).not.toContain('draft cleared');
  await button('Recover project')!.trigger('click');
  await keys();
  expect(written.map((p) => p.name)).toEqual(['Campus']);
  w.unmount();
});
it('waits for the answer to a question before it saves again', async () => {
  const answers = { changed: false };
  const { w, get, press, keys, written, acts } = studio(answers);
  await get('Project name').setValue('First');
  await keys();
  answers.changed = true;
  await get('Project name').setValue('Second');
  await keys();
  const updates = () => acts.filter((a) => a === 'update').length;
  expect([updates(), w.text().includes('Save a copy')]).toEqual([1, true]);
  await keys();
  expect([updates(), w.text().includes('Save a copy')]).toEqual([1, true]);
  await w
    .findAll('button')
    .find((b) => b.text().trim() === 'Save a copy')!
    .trigger('click');
  await flushPromises();
  expect(written.map((p) => p.name)).toEqual(['First', 'Second']);

  answers.changed = false;
  await press('Body');
  await get('Request body').setValue('some text');
  await get('Body type').setValue('multipart');
  expect(w.text()).toContain('Change body type?');
  await keys();
  expect(written).toHaveLength(2);
  w.unmount();
});
it('takes the text of the field that is still being typed in into the file', async () => {
  const { w, get, press, keys, written } = studio();
  await press('Notes');
  const path = get('Folder path');
  path.element.focus();
  // Typing alone. The browser tells about the change when the field is left.
  path.element.value = 'Users / New';
  await path.trigger('input');
  await keys('[aria-label="Folder path"]');
  expect(written.at(-1)?.folders).toEqual([['Users', 'New']]);
  expect(document.activeElement).toBe(path.element);
  w.unmount();
});
it('brings a removed request back with its folder, checks and secret values', async () => {
  const session = createSession();
  const { project, credentials, status, opened, selected } = session;
  session.request.value.name = 'First';
  session.addRequest();
  Object.assign(session.request.value, { name: 'Orders', headers: [{ kind: 'secret', name: 'Authorization' }] });
  credentials.set(session.request.value.headers[0]!, 'synthetic-only');
  session.addRequest();
  session.request.value.name = 'Third';
  session.choose(1);
  project.value.folders = [[], ['Shop'], []];
  project.value.requests[1]!.checks = [{ kind: 'status', field: '', value: '200' }];
  const before = session.file.value,
    tabs = [...opened.value].sort();
  session.removeRequest();
  expect(status.value).toBe('Removed Orders.');
  expect([project.value.requests.map((r) => r.name), credentials.size]).toEqual([['First', 'Third'], 0]);
  session.restoreRequest();
  expect(session.file.value).toBe(before);
  expect([selected.value, [...opened.value].sort()]).toEqual([1, tabs]);
  expect(credentials.get(session.request.value.headers[0]!)).toBe('synthetic-only');
  expect(session.removed.value).toEqual([]);

  // Another project never gets a request of this one.
  session.removeRequest();
  project.value = blankProject();
  session.restoreRequest();
  expect(project.value.requests).toHaveLength(1);
});
it('offers a removed request back beside the message', async () => {
  const { w, get, press } = studio();
  await get('Address').setValue('http://127.0.0.1:8080/kept');
  await press('Duplicate request');
  await get('Address').setValue('http://127.0.0.1:8080/gone');
  const row = w.get('[data-request="1"]');
  await row.trigger('contextmenu');
  await flushPromises();
  [...document.querySelectorAll<HTMLButtonElement>('.context-menu button')]
    .find((b) => b.textContent!.includes('Remove'))!
    .click();
  await flushPromises();
  expect(w.findAll('[data-request]')).toHaveLength(1);
  await press('Undo remove request');
  expect(w.findAll('[data-request]')).toHaveLength(2);
  expect(get('Address').element.value).toBe('http://127.0.0.1:8080/gone');
  expect(w.find('[aria-label="Undo remove request"]').exists()).toBe(false);
  w.unmount();
});
