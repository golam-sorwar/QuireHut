import { flushPromises, mount } from '@vue/test-utils';
import { expect, it, vi } from 'vitest';
import StudioHeader from '@/components/work/StudioHeader.vue';

it('finds functions in any menu by keyboard, skips unavailable actions and returns focus', async () => {
  const run = vi.fn();
  const w = mount(StudioHeader, {
    attachTo: document.body,
    props: {
      kind: 'sheet',
      name: 'Orders',
      state: 'Read only',
      menus: {
        File: [{ label: 'Print', run }],
        View: [
          { label: 'Find', run },
          { label: 'Missing', run, disabled: true },
        ],
        Edit: [],
      },
    },
  });
  expect(w.findAll('[data-title]').map((x) => x.text())).toEqual(['File', 'View']);
  const button = w.get('[aria-label="Find a function"]');
  await button.trigger('click');
  const input = w.get('input');
  await input.setValue('find');
  await input.trigger('keydown', { key: 'Enter' });
  expect(run).toHaveBeenCalledOnce();
  expect(w.find('input').exists()).toBe(false);
  await button.trigger('click');
  await w.get('input').trigger('keydown', { key: 'Escape' });
  expect(document.activeElement).toBe(button.element);
  w.unmount();
});

it('opens menus inside menus from the keyboard and runs the chosen entry once', async () => {
  const run = vi.fn();
  const w = mount(StudioHeader, {
    attachTo: document.body,
    props: {
      kind: 'sheet',
      name: 'Orders',
      state: 'Saved',
      menus: {
        File: [{ label: 'Print', run: () => {} }],
        Format: [{ label: 'Text', items: [{ label: 'Bold', icon: 'bold', keys: '⌘B', checked: true, run }] }],
      },
    },
  });
  const format = w.get('[data-title=Format]');
  await format.trigger('click');
  await w.get('[aria-label=Text]').trigger('keydown', { key: 'ArrowRight' });
  await flushPromises();
  const bold = w.get('[aria-label=Bold]');
  expect(document.activeElement).toBe(bold.element);
  expect(bold.attributes('aria-pressed')).toBe('true');
  await bold.trigger('keydown', { key: 'ArrowLeft' });
  await flushPromises();
  expect(document.activeElement).toBe(w.get('[aria-label=Text]').element);
  await w.get('[aria-label=Text]').trigger('click');
  await flushPromises();
  await w.get('[aria-label=Bold]').trigger('click');
  expect(run).toHaveBeenCalledOnce();
  expect(w.find('.functions').exists()).toBe(false);
  expect(document.activeElement).toBe(format.element);
  w.unmount();
});

it('keeps the open menu when a new title comes under a pointer at rest', async () => {
  const run = () => {};
  const menus = { File: [{ label: 'Print', run }], Data: [{ label: 'Clean', run }] };
  const w = mount(StudioHeader, {
    attachTo: document.body,
    props: { kind: 'sheet', name: 'Visits', state: 'Opening…', menus },
  });
  const at = { clientX: 200, clientY: 30 };
  const data = w.get('[data-title=Data]');
  await data.trigger('pointermove', at);
  await data.trigger('click', at);
  // The file is open now and has one more menu, just where the pointer still is.
  await w.setProps({ state: 'Saved', menus: { File: menus.File, Format: [{ label: 'Wrap text', run }], Data: menus.Data } });
  const format = w.get('[data-title=Format]');
  await format.trigger('pointerenter', at);
  expect(data.attributes('aria-expanded')).toBe('true');
  expect(w.find('[aria-label=Clean]').exists()).toBe(true);
  // A pointer that moves to another title takes the menu along as before.
  await format.trigger('pointerenter', { clientX: 190, clientY: 30 });
  expect(format.attributes('aria-expanded')).toBe('true');
  expect(w.find('[aria-label="Wrap text"]').exists()).toBe(true);
  w.unmount();
});

it('keeps the open menu when a title comes under a pointer that rests beside the titles', async () => {
  const run = () => {};
  const menus = { File: [{ label: 'Print', run }], Data: [{ label: 'Clean', run }] };
  const w = mount(StudioHeader, {
    attachTo: document.body,
    props: { kind: 'sheet', name: 'Visits', state: 'Opening…', menus },
  });
  const data = w.get('[data-title=Data]');
  await data.trigger('pointermove', { clientX: 150, clientY: 30 });
  await data.trigger('click', { clientX: 150, clientY: 30 });
  // The pointer goes to the right of the titles and stays there.
  const rest = { clientX: 300, clientY: 30 };
  await w.get('.name').trigger('pointermove', rest);
  await w.setProps({ state: 'Saved', menus: { File: menus.File, Format: [{ label: 'Wrap text', run }], Data: menus.Data } });
  await w.get('[data-title=Format]').trigger('pointerenter', rest);
  expect(data.attributes('aria-expanded')).toBe('true');
  expect(w.find('[aria-label=Clean]').exists()).toBe(true);
  w.unmount();
});

it('keeps the search for a function below its button when a file gets more menus', async () => {
  const run = () => {};
  const menus = { File: [{ label: 'Print', run }], Data: [{ label: 'Clean', run }] };
  const w = mount(StudioHeader, {
    attachTo: document.body,
    props: { kind: 'sheet', name: 'Visits', state: 'Opening…', menus },
  });
  const button = w.get('[aria-label="Find a function"]');
  let at = 80;
  Object.defineProperty(button.element, 'offsetLeft', { configurable: true, get: () => at });
  await button.trigger('click');
  expect(w.get('.finder').attributes('style')).toContain('left: 80px');
  at = 130;
  await w.setProps({ state: 'Saved', menus: { File: menus.File, Format: [{ label: 'Wrap text', run }], Data: menus.Data } });
  await flushPromises();
  expect(w.get('.finder').attributes('style')).toContain('left: 130px');
  w.unmount();
});
