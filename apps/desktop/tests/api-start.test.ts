import { flushPromises, mount } from '@vue/test-utils';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { h } from 'vue';
import type { ApiStudioAsk } from '@/bindings/ApiStudioAsk';
import type { OpenedFile } from '@/bindings/OpenedFile';
import ApiStudio from '@/components/devtools/api/ApiStudio.vue';
import { blankProject } from '@/components/devtools/api/request';
import * as bridge from '@/lib/bridge';
import { apiLink } from '@/lib/sendTo/route';
import { history } from '@/lib/store';

beforeEach(() => localStorage.clear());
afterEach(() => {
  apiLink.value = undefined;
  history.value = [];
  vi.restoreAllMocks();
});
const file = { handle: 'shop', name: 'Shop.api.json' } as OpenedFile;
function studio(unsaved = false) {
  const acts: string[] = [];
  vi.spyOn(bridge, 'call').mockImplementation(async (name, args) => {
    const ask = (args as { ask?: ApiStudioAsk } | undefined)?.ask;
    acts.push(ask?.act ?? name);
    if (!ask) return (name === 'pickFiles' ? [file] : []) as never;
    if (ask.act === 'recover') return (unsaved ? { ...blankProject(), name: 'Campus' } : null) as never;
    if (ask.act === 'open') return { ...blankProject(), name: 'Shop' } as never;
    return (ask.act === 'start' ? { port: 4123, activity: [] } : null) as never;
  });
  const w = mount(ApiStudio, {
    props: { recoverable: true },
    slots: { send: (props: { busy: boolean }) => h('output', String(props.busy)) },
    attachTo: document.body,
  });
  const press = (name: string) =>
    w
      .findAll('.scene.api button')
      .find((b) => b.text().includes(name))!
      .trigger('click');
  const title = () => w.find<HTMLInputElement>('[aria-label="Project name"]');
  const opens = (name: string) => vi.waitFor(() => expect(title().element.value).toBe(name), 5000);
  return { w, acts, press, title, opens };
}

it('shows the start screen without the workspace, and leads from it to each start', async () => {
  const one = studio();
  await flushPromises();
  expect(one.w.find('.scene.api').exists()).toBe(true);
  expect(one.w.find('.api-studio').exists()).toBe(false);
  await one.press('New project');
  await one.opens('Untitled');
  // What the page puts into the workspace arrives there.
  expect(one.w.get('output').text()).toBe('false');
  one.w.unmount();

  const two = studio();
  await two.press('Open project');
  await two.opens('Shop');
  expect(two.w.emitted('projectName')?.at(-1)).toEqual(['Shop']);
  expect(two.acts).toContain('pickFiles');
  two.w.unmount();

  const three = studio();
  await three.press('Try an example');
  await three.opens('Example shop');
  three.w.unmount();

  const four = studio();
  await four.press('Import');
  await vi.waitFor(() => expect(four.w.text()).toContain('Import requests'), 5000);
  four.w.unmount();
});
it('opens a recent project without asking for a file', async () => {
  history.value = [{ id: 'a', name: file.name, file } as (typeof history.value)[number]];
  const { w, acts, press, opens } = studio();
  await press('Shop.api.json');
  await opens('Shop');
  expect(acts).not.toContain('pickFiles');
  w.unmount();
});
it('offers unsaved work before anything else, whatever was pressed', async () => {
  const { w, acts, press } = studio(true);
  await press('Try an example');
  await vi.waitFor(() => expect(w.text()).toContain('Recover unsaved work?'), 5000);
  await flushPromises();
  expect(acts).not.toContain('start');
  expect(acts).not.toContain('draft');
  w.unmount();
});
it('goes past the start screen for a linked request', async () => {
  const { w } = studio();
  apiLink.value = { file, request: 1 };
  await vi.waitFor(() => expect(w.text()).toContain('Open linked request?'), 5000);
  w.unmount();
});
