import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { enableAutoUnmount, flushPromises, mount } from '@vue/test-utils';
import { h, nextTick, ref } from 'vue';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { compileStyle, parse } from 'vue/compiler-sfc';
import settings from '@/views/SettingsView.vue?raw';
import SegmentedControl from '@/components/SegmentedControl.vue';
import StudioHeader from '@/components/work/StudioHeader.vue';
import ToolRow from '@/components/work/ToolRow.vue';
import ToolGroup from '@/components/work/ToolGroup.vue';
import DropMenu from '@/components/work/DropMenu.vue';
import ContextMenu from '@/components/work/ContextMenu.vue';

enableAutoUnmount(afterEach);
beforeEach(() => localStorage.clear());
afterEach(() => {
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
  document.body.replaceChildren();
  delete document.documentElement.dataset.theme;
});

it('keeps the selected radio readable under the scoped Settings styles in high contrast', async () => {
  const style = document.createElement('style');
  const base = readFileSync(resolve(__dirname, '../src/styles/base.css'), 'utf8');
  const source = parse(settings).descriptor.styles[0]!.content;
  style.textContent = base + compileStyle({ source, filename: 'SettingsView.vue', id: 'data-v-settings', scoped: true }).code;
  const body = document.createElement('div');
  body.className = 'body';
  body.setAttribute('data-v-settings', '');
  document.body.append(style, body);
  document.documentElement.dataset.theme = 'contrast';
  const w = mount(SegmentedControl, {
    attachTo: body,
    props: {
      label: 'Theme',
      modelValue: 'light',
      options: [
        { value: 'light', label: 'Light' },
        { value: 'contrast', label: 'High contrast' },
      ],
      'onUpdate:modelValue': (value: string) => w.setProps({ modelValue: value }),
    },
  });
  await w.get('[aria-checked=true]').trigger('keydown', { key: 'ArrowRight' });
  const selected = w.get('[aria-checked=true]').element;
  expect(document.activeElement).toBe(selected);
  const colours = getComputedStyle(selected);
  expect(colours.color).toMatch(/^#fff(fff)?$/);
  expect(colours.backgroundColor).toMatch(/^#000(000)?$/);
});

function press(key: string, options: KeyboardEventInit = {}) {
  const e = new KeyboardEvent('keydown', { key, bubbles: true, cancelable: true, ...options });
  document.activeElement!.dispatchEvent(e);
  return e.defaultPrevented;
}

it('gives the row one tab stop and skips disabled and hidden tools, even after an update', async () => {
  const busy = ref(false);
  const w = mount(ToolRow, {
    attachTo: document.body,
    slots: {
      default: () => [
        h('button', { disabled: true }, 'Undo'),
        h('button', 'Print'),
        h('span', { style: 'display: none' }, h('button', 'Insert')),
        h(ToolGroup, () => h('button', { disabled: busy.value }, 'Bold')),
        h('button', 'Save'),
      ],
    },
  });
  const stops = () =>
    w
      .findAll('button')
      .filter((b) => b.element.tabIndex === 0)
      .map((b) => b.text());
  expect(w.attributes('role')).toBe('toolbar');
  expect(stops()).toEqual(['Print']);
  w.get<HTMLButtonElement>('button:not([disabled])').element.focus();
  expect(press('ArrowRight')).toBe(true);
  expect(document.activeElement?.textContent).toBe('Bold');
  expect(stops()).toEqual(['Bold']);
  busy.value = true;
  await nextTick();
  await flushPromises();
  expect(stops()).toHaveLength(1);
  expect(press('Home')).toBe(true);
  expect(document.activeElement?.textContent).toBe('Print');
  press('ArrowLeft');
  expect(document.activeElement?.textContent).toBe('Save');
  press('ArrowRight');
  expect(document.activeElement?.textContent).toBe('Print');
  press('End');
  expect(document.activeElement?.textContent).toBe('Save');
  press('ArrowUp');
  expect(document.activeElement?.textContent).toBe('Print');
  press('ArrowDown');
  expect(document.activeElement?.textContent).toBe('Save');
  expect(press('ArrowLeft', { ctrlKey: true })).toBe(false);
  expect(press('ArrowLeft', { isComposing: true })).toBe(false);
  expect(press('Tab')).toBe(false);
});

it('leaves editing keys to fields and lets Tab carry on from a field to the next tool', () => {
  const w = mount(ToolRow, {
    attachTo: document.body,
    slots: { default: '<button>Start</button><select><option>Font</option></select><input type="number"><button>End</button>' },
  });
  w.get('button').element.focus();
  press('ArrowRight');
  for (const field of ['select', 'input']) {
    expect(document.activeElement).toBe(w.get(field).element);
    for (const key of ['Home', 'End', 'ArrowRight', 'ArrowLeft', 'ArrowDown', 'ArrowUp']) expect(press(key)).toBe(false);
    press('Tab');
  }
  expect(document.activeElement?.textContent).toBe('End');
  expect(w.findAll('[tabindex="0"]')).toHaveLength(1);
  press('ArrowLeft');
  press('Tab', { shiftKey: true });
  expect(document.activeElement).toBe(w.get('select').element);
  press('Tab', { shiftKey: true });
  expect(document.activeElement?.textContent).toBe('Start');
});

it('moves focus to overflow when the current tool folds and back into the row when it fits', async () => {
  const room = vi.spyOn(HTMLElement.prototype, 'clientWidth', 'get').mockReturnValue(250);
  vi.spyOn(HTMLElement.prototype, 'offsetWidth', 'get').mockReturnValue(90);
  let resize!: () => void;
  vi.stubGlobal(
    'ResizeObserver',
    class {
      constructor(callback: () => void) {
        resize = callback;
      }
      observe() {}
      disconnect() {}
    },
  );
  const w = mount(ToolRow, {
    attachTo: document.body,
    slots: { default: () => [h('button', 'Undo'), h(ToolGroup, { rank: 1 }, () => h('button', 'Align'))] },
  });
  const tool = w.get<HTMLButtonElement>('.tool-group button').element;
  tool.focus();
  room.mockReturnValue(130);
  resize();
  await vi.waitFor(() => expect(document.activeElement).toBe(w.get('.more').element));
  room.mockReturnValue(250);
  resize();
  await vi.waitFor(() => expect(document.activeElement).toBe(tool));
  expect(w.find('.more').exists()).toBe(false);
});

it('keeps handoff buttons visible and remembers Show all tools by studio, not by document', async () => {
  vi.spyOn(HTMLElement.prototype, 'clientWidth', 'get').mockReturnValue(130);
  vi.spyOn(HTMLElement.prototype, 'offsetWidth', 'get').mockReturnValue(90);
  function show(kind: 'sheet' | 'notes', name: string) {
    return mount(StudioHeader, {
      attachTo: document.body,
      props: { kind, name, state: 'Saved', menus: {} },
      slots: {
        toolbar: () =>
          h(ToolRow, () => [
            h(ToolGroup, { rank: 1 }, () => h('button', 'Align')),
            h(ToolGroup, { rank: 4 }, () => [
              h('button', { class: 'send' }, 'Send to'),
              h('button', h('span', { class: 'note-caption' }, 'Add to note')),
            ]),
          ]),
      },
    });
  }
  const w = show('sheet', 'Orders');
  await nextTick();
  expect(w.get('.send').isVisible()).toBe(true);
  expect(w.get('.note-caption').isVisible()).toBe(true);
  expect(w.get('.tool-group button').isVisible()).toBe(false);
  await w.get('.more').trigger('click');
  expect(w.get('.tool-group button').isVisible()).toBe(true);
  expect(w.findAll('.send')).toHaveLength(1);
  w.unmount();
  const next = show('sheet', 'Other');
  const notes = show('notes', 'Other');
  await nextTick();
  expect(next.get('.more').attributes('aria-expanded')).toBe('true');
  expect(notes.get('.more').attributes('aria-expanded')).toBe('false');
  expect(localStorage.getItem('quirehut-studio-layout')).not.toContain('Orders');
});

it('keeps a function search on screen and does not run a match during text composition', async () => {
  const run = vi.fn();
  const w = mount(StudioHeader, {
    attachTo: document.body,
    props: { kind: 'document', name: 'Letter', state: 'Saved', menus: { Edit: [{ label: 'Undo', keys: 'Ctrl+Z', run }] } },
  });
  const trigger = w.get('.search');
  vi.spyOn(trigger.element as HTMLElement, 'offsetLeft', 'get').mockReturnValue(window.innerWidth - 50);
  await trigger.trigger('click');
  await w.get('input').setValue('undo');
  expect(press('Enter', { isComposing: true })).toBe(false);
  expect(press('Escape', { isComposing: true })).toBe(false);
  expect(run).not.toHaveBeenCalled();
  const finder = w.get<HTMLElement>('.finder').element;
  vi.spyOn(finder, 'offsetWidth', 'get').mockReturnValue(340);
  window.dispatchEvent(new Event('resize'));
  await nextTick();
  expect(parseFloat(finder.style.left) + finder.offsetWidth).toBeLessThan(window.innerWidth);
  expect(document.activeElement).toBe(w.get('input').element);
  expect(w.get('kbd').text()).toBe('Ctrl+Z');
  press('ArrowDown');
  expect(document.activeElement?.getAttribute('aria-label')).toBe('Undo');
  press('Escape');
  expect(document.activeElement).toBe(trigger.element);
});

it('preserves the action icon, announces the shortcut and closes only the top menu on Escape', async () => {
  const run = vi.fn();
  const w = mount(ToolRow, {
    attachTo: document.body,
    slots: {
      default: () =>
        h(DropMenu, {
          label: 'Format',
          items: [
            { label: 'Unavailable', disabled: true, run },
            { label: 'Text', items: [{ label: 'Bold', icon: 'bold', keys: 'Ctrl+B', checked: true, run }] },
            { label: 'Table', icon: 'table', run },
          ],
        }),
    },
  });
  const trigger = w.get('button').element;
  trigger.focus();
  press('ArrowDown');
  await flushPromises();
  const text = document.activeElement!;
  expect(text.getAttribute('aria-label')).toBe('Text');
  expect(document.getElementById(trigger.getAttribute('aria-controls')!)).toBe(document.querySelector('.drop-panel'));
  press('ArrowRight');
  await flushPromises();
  const bold = document.activeElement!;
  expect(bold.getAttribute('aria-label')).toBe('Bold');
  expect(bold.querySelectorAll('svg')).toHaveLength(2);
  expect(document.getElementById(bold.getAttribute('aria-describedby')!)?.textContent).toBe('Ctrl+B');
  press('Escape');
  await nextTick();
  expect(document.activeElement).toBe(text);
  expect(trigger.getAttribute('aria-expanded')).toBe('true');
  press('Escape');
  await nextTick();
  expect(document.activeElement).toBe(trigger);
  expect(trigger.getAttribute('aria-expanded')).toBe('false');
  press('ArrowUp');
  await flushPromises();
  expect(document.activeElement?.getAttribute('aria-label')).toBe('Table');
  press('t');
  expect(document.activeElement?.getAttribute('aria-label')).toBe('Text');
  expect(press('t', { ctrlKey: true })).toBe(false);
  press('Escape');
  expect(run).not.toHaveBeenCalled();
});

it('anchors a delegated menu key to the focused row, even when every action is unavailable', async () => {
  const list = document.createElement('div');
  const item = document.createElement('button');
  list.append(item);
  document.body.append(list);
  vi.spyOn(item, 'getBoundingClientRect').mockReturnValue(new DOMRect(50, 10, 100, 30));
  const w = mount(ContextMenu, { attachTo: document.body, props: { label: 'Request' } });
  list.addEventListener('keydown', (event) => void w.vm.show(event, [{ label: 'Remove', disabled: true, run: vi.fn() }]));
  item.focus();
  expect(press('F10', { shiftKey: true })).toBe(true);
  await flushPromises();
  const menu = document.querySelector<HTMLElement>('.context-menu')!;
  expect([menu.style.left, menu.style.top]).toEqual(['62px', '40px']);
  expect(menu.contains(document.activeElement)).toBe(true);
  // A key in the same millisecond as the opening would be ignored.
  await new Promise((ok) => setTimeout(ok, 5));
  expect(press('Escape')).toBe(true);
  await nextTick();
  expect(document.activeElement).toBe(item);
  expect(menu.isConnected).toBe(false);
});
