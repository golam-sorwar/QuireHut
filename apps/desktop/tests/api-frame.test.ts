import { flushPromises, mount } from '@vue/test-utils';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import ApiStudio from '@/components/devtools/api/ApiWorkspace.vue';
import * as bridge from '@/lib/bridge';

beforeEach(() => localStorage.clear());
afterEach(() => vi.restoreAllMocks());
function studio() {
  vi.spyOn(bridge, 'call').mockImplementation((async (name: string, args: any) => {
    if (name === 'pickSave') return { grant: 'out' };
    if (args?.ask?.act === 'send') return { status: 200, headers: [], bytes: 2, elapsed: 1, mime: 'text/plain', body: 'ok' };
    return ['save', 'update'].includes(args?.ask?.act) ? { name: 'Shop.api.json', handle: 'shop' } : null;
  }) as typeof bridge.call);
  const w = mount(ApiStudio, { attachTo: document.body });
  const get = (name: string) => w.get('[aria-label="' + name + '"]');
  const press = async (name: string) => {
    await get(name).trigger('click');
    await flushPromises();
  };
  const tab = (name: string) => w.get('[role="tab"][aria-label="' + name + '"]');
  return { w, get, press, tab };
}

it('leads to every part of a project from one bar and keeps hidden entries hidden', async () => {
  const { w, tab } = studio();
  const names = () => w.findAll('[role="tab"]').map((b) => b.attributes('aria-label'));
  expect(names()).toEqual(['Requests', 'Environments', 'Mock server', 'Sample data', 'History']);
  await tab('Requests').trigger('keydown', { key: 'ArrowDown' });
  expect(document.activeElement?.getAttribute('aria-label')).toBe('Environments');
  await tab('Environments').trigger('click');
  expect(tab('Environments').attributes('aria-selected')).toBe('true');
  expect(w.find('[aria-label="Environment name"]').exists()).toBe(true);
  await tab('Requests').trigger('contextmenu');
  await flushPromises();
  const entry = [...document.querySelectorAll<HTMLButtonElement>('.context-menu button')].find((b) =>
    /History/.test(b.textContent!),
  );
  entry!.click();
  await flushPromises();
  expect(names()).not.toContain('History');
  w.unmount();
  const again = studio();
  expect(again.w.find('[role="tab"][aria-label="History"]').exists()).toBe(false);
  again.w.unmount();
});
it('gives the focus to the next request after one is removed', async () => {
  const { w, press } = studio();
  await press('Duplicate request');
  await press('Duplicate request');
  const row = (i: number) => w.get('[data-request="' + i + '"]');
  await row(1).trigger('click');
  await row(1).trigger('contextmenu');
  await flushPromises();
  const remove = [...document.querySelectorAll<HTMLButtonElement>('.context-menu button')].find((b) =>
    b.textContent!.includes('Remove'),
  );
  remove!.click();
  await flushPromises();
  await flushPromises();
  expect(w.findAll('[data-request]')).toHaveLength(2);
  expect(document.activeElement).toBe(row(1).element);
  w.unmount();
});
it('moves between open requests from the keyboard and returns focus after closing a tab', async () => {
  const { w, press } = studio();
  await press('Duplicate request');
  await press('Duplicate request');
  const tabs = () => w.findAll('[aria-label="Open requests"] [aria-pressed]');
  await tabs()[2]!.trigger('keydown', { key: 'Home' });
  expect(document.activeElement).toBe(tabs()[0]!.element);
  await tabs()[0]!.trigger('keydown', { key: 'ArrowRight' });
  expect(tabs()[1]!.attributes('aria-pressed')).toBe('true');
  await press('Close request 2');
  expect(tabs()).toHaveLength(2);
  expect(document.activeElement).toBe(w.get('[aria-label="Open requests"] [aria-pressed="true"]').element);
  expect(w.findAll('[data-request]')).toHaveLength(3);
  w.unmount();
});
it('shows what each section holds and which open request is not saved', async () => {
  const { w, get, press } = studio();
  const section = (name: string) => w.get('[aria-label="Request sections"] [aria-label="' + name + '"]');
  expect(section('Headers').attributes('data-count')).toBeUndefined();
  await section('Headers').trigger('click');
  await w
    .findAll('button')
    .find((b) => b.text() === 'Add header')!
    .trigger('click');
  expect(section('Headers').attributes('data-count')).toBe('1');
  await section('Notes').trigger('click');
  await get('Request description').setValue('Lists what is in stock.');
  expect(section('Notes').attributes('data-count')).toBe('');
  await press('Save project');
  await press('Duplicate request');
  const tabs = () => w.findAll('[aria-label="Open requests"] .tab');
  expect(tabs()).toHaveLength(2);
  await press('Save project');
  expect(w.findAll('[aria-label="Not saved"]')).toHaveLength(0);
  await get('Address').setValue('http://127.0.0.1:8080/stock');
  expect(tabs().map((t) => t.findAll('[aria-label="Not saved"]').length > 0)).toEqual([false, true]);
  w.unmount();
});
it('puts the response below the request and remembers it', async () => {
  const { w, press, get } = studio();
  expect(get('Request width').attributes('aria-orientation')).toBe('vertical');
  await press('Response below');
  // Before the first answer the request has the room, and there is nothing to share out.
  expect(w.find('[aria-label="Request height"]').exists()).toBe(false);
  await press('Send request');
  expect(get('Request height').attributes('aria-orientation')).toBe('horizontal');
  await get('Request height').trigger('keydown', { key: 'ArrowDown' });
  expect(get('Request height').attributes('aria-valuenow')).toBe('44');
  w.unmount();
  const again = studio();
  await again.press('Send request');
  expect(again.get('Request height').attributes('aria-valuenow')).toBe('44');
  again.w.unmount();
});
it('gives the old name back when a rename is given up', async () => {
  const { w, get } = studio();
  await w.get('[data-request="0"]').trigger('keydown', { key: 'F2' });
  await flushPromises();
  await get('Request name').setValue('Half a na');
  await get('Request name').trigger('keydown', { key: 'Escape' });
  await flushPromises();
  expect(w.get('[data-request="0"]').text()).toContain('New request');
  expect(document.activeElement).toBe(w.get('[data-request="0"]').element);
  w.unmount();
});
it('keeps a save that is pressed while the file is still being written', async () => {
  const { w, press, get } = studio();
  await get('Project name').setValue('First');
  await press('Save project');
  const written: string[] = [];
  let finish = () => {};
  vi.mocked(bridge.call).mockImplementation((async (_: string, args: any) => {
    if (args?.ask?.act !== 'update') return null;
    written.push(args.ask.project.name);
    await new Promise<void>((done) => (finish = done));
    return { name: 'Shop.api.json', handle: 'shop' };
  }) as typeof bridge.call);
  await get('Project name').setValue('Second');
  await press('Save project');
  await get('Project name').setValue('Third');
  await get('Project name').trigger('keydown', { key: 's', ctrlKey: true });
  finish();
  await flushPromises();
  finish();
  await flushPromises();
  expect(written).toEqual(['Second', 'Third']);
  expect(w.emitted('dirty')?.at(-1)).toEqual([false]);
  w.unmount();
});
it('notices every change in a request and that it was taken back', async () => {
  const { w, press, get } = studio();
  await press('Headers');
  await w
    .findAll('button')
    .find((b) => b.text().trim() === 'Add header')!
    .trigger('click');
  await get('Header 1 name').setValue('X-Trace');
  await get('Header 1 value').setValue('one');
  await press('Save project');
  const dirty = () => w.emitted('dirty')?.at(-1);
  expect(dirty()).toEqual([false]);
  await get('Header 1 value').setValue('two');
  expect(dirty()).toEqual([true]);
  await get('Header 1 value').setValue('one');
  expect(dirty()).toEqual([false]);
  await press('Duplicate request');
  expect(dirty()).toEqual([true]);
  w.unmount();
});
