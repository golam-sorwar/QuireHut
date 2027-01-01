import { enableAutoUnmount, mount } from '@vue/test-utils';
import { defineComponent, h, nextTick } from 'vue';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { glance } from '@/notes/organize';
import ContextMenu from '@/components/work/ContextMenu.vue';
import EmptyScreen from '@/components/work/EmptyScreen.vue';
import SidePanel from '@/components/work/SidePanel.vue';
import StatusBar from '@/components/work/StatusBar.vue';
import ToolButton from '@/components/work/ToolButton.vue';
import ToolGroup from '@/components/work/ToolGroup.vue';
import ToolRow from '@/components/work/ToolRow.vue';
import { oneOnly, remembered, usePanels } from '@/components/work/panels';
import { fitting } from '@/components/work/tools';

enableAutoUnmount(afterEach);
beforeEach(() => localStorage.clear());
afterEach(() => document.body.replaceChildren());

it('takes the least important tools out of a narrow row first, a whole rank at a time', () => {
  const row = [
    { rank: 0, width: 100 },
    { rank: 1, width: 200 },
    { rank: 2, width: 50 },
    { rank: 2, width: 60 },
    { rank: 3, width: 80 },
  ];
  expect([...fitting(row, 490)]).toEqual([]);
  expect([...fitting(row, 410)]).toEqual([3]);
  expect([...fitting(row, 400)]).toEqual([3, 2]);
  expect([...fitting(row, 10)]).toEqual([3, 2, 1]);
});

it('stays open when the opened row has a little more room without its lines', async () => {
  const open = (el: Element) => !!el.closest('.tool-row.all');
  vi.spyOn(HTMLElement.prototype, 'clientWidth', 'get').mockReturnValue(225);
  vi.spyOn(HTMLElement.prototype, 'offsetWidth', 'get').mockImplementation(function (this: HTMLElement) {
    if (this.style.display === 'none') return 0;
    if (this.matches('.separator')) return open(this) ? 0 : 1;
    return this.matches('.tool-group') ? 110 - (open(this) ? 10 : 0) : 0;
  });
  const frame = async () => {
    await new Promise((done) => requestAnimationFrame(done));
    await nextTick();
  };
  const w = mount(ToolRow, {
    slots: { default: () => [h(ToolGroup, { rank: 1 }), h('span', { class: 'separator' }), h(ToolGroup, { rank: 2 })] },
    attachTo: document.body,
  });
  for (let i = 0; i < 4; i++) await frame();
  const seen = new Set<boolean>();
  await w.get('button').trigger('click');
  for (let i = 0; i < 12; i++) {
    await frame();
    seen.add(w.classes('all') && w.find('button').exists());
  }
  vi.restoreAllMocks();
  expect([...seen]).toEqual([true]);
});

it('names a tool by its icon and puts the shortcut in the tooltip', () => {
  const w = mount(ToolButton, { props: { name: 'Undo', icon: 'undo', combo: 'Mod+Z', on: true } });
  expect(w.attributes('aria-label')).toBe('Undo');
  expect(w.attributes('title')).toMatch(/^Undo \(.*Z\)$/);
  expect(w.attributes('aria-pressed')).toBe('true');
});

it('changes the zoom in steps, stops at both ends and fits the width', async () => {
  const fit = vi.fn();
  const w = mount(StatusBar, {
    props: { zoom: 137, fit, 'onUpdate:zoom': (zoom: number | undefined) => w.setProps({ zoom }) },
    slots: { default: '12 words' },
  });
  expect(w.text()).toContain('12 words');
  await w.get('[aria-label="Zoom in"]').trigger('click');
  expect(w.props('zoom')).toBe(150);
  await w.get('[aria-label="Zoom out"]').trigger('click');
  expect(w.props('zoom')).toBe(120);
  await w.get('select').setValue('200');
  expect(w.get('[aria-label="Zoom in"]').attributes('disabled')).toBeDefined();
  await w.get('select').setValue('fit');
  expect(fit).toHaveBeenCalledOnce();
  expect(w.get('select').element.value).toBe('200');
});

it('leaves out the zoom where there is nothing to zoom', () => {
  expect(mount(StatusBar).find('select').exists()).toBe(false);
});

it('keeps the layout for the next time and starts afresh from a damaged store', () => {
  remembered<number>('size.sheet', 320).value = 400;
  expect(remembered<number>('size.sheet', 320).value).toBe(400);
  expect(remembered('size.sheet', false).value).toBe(false);
  localStorage.setItem('quirehut-studio-layout', '{');
  expect(remembered<number>('size.sheet', 320).value).toBe(320);
});

it('leaves one panel open in a narrow window, the one opened last', async () => {
  let room = oneOnly + 100;
  let panels!: ReturnType<typeof usePanels<'outline' | 'review'>>;
  mount(
    defineComponent(() => {
      panels = usePanels('test', ['outline', 'review'], () => room);
      return () => h('div');
    }),
  );
  panels.set('outline', true);
  panels.set('review', true);
  expect([panels.state.outline.value, panels.state.review.value]).toEqual([true, true]);
  room = oneOnly - 1;
  window.dispatchEvent(new Event('resize'));
  expect([panels.state.outline.value, panels.state.review.value]).toEqual([false, true]);
  panels.toggle('outline');
  expect([panels.state.outline.value, panels.state.review.value]).toEqual([true, false]);
  panels.toggle('outline');
  expect(panels.state.outline.value).toBe(false);
});

it('resizes a docked side panel from the keyboard within its limits and remembers it', async ({ onTestFinished }) => {
  const wide = vi
    .spyOn(window, 'matchMedia')
    .mockReturnValue(Object.assign(new EventTarget(), { matches: false }) as MediaQueryList);
  onTestFinished(() => wide.mockRestore());
  const w = mount(SidePanel, { props: { title: 'Filter', size: 'sheet' } });
  const edge = w.get('[role=separator]');
  await edge.trigger('keydown', { key: 'ArrowLeft' });
  expect(edge.attributes('aria-valuenow')).toBe('336');
  for (let i = 0; i < 20; i++) await edge.trigger('keydown', { key: 'ArrowRight' });
  expect(edge.attributes('aria-valuenow')).toBe('240');
  w.unmount();
  const again = mount(SidePanel, { props: { title: 'Clean', size: 'sheet' } });
  expect(again.get('[role=separator]').attributes('aria-valuenow')).toBe('240');
});

it('opens a right-click menu at the pointer in the colour of its studio and gives the focus back', async () => {
  const run = vi.fn();
  const box = document.createElement('div');
  box.dataset.studio = 'notes';
  const row = document.createElement('button');
  box.append(row);
  document.body.append(box);
  row.focus();
  const w = mount(ContextMenu, { attachTo: box, props: { label: 'Note' } });
  row.addEventListener('contextmenu', (e) => void w.vm.show(e, [{ label: 'Pin', run }]));
  const event = new MouseEvent('contextmenu', { bubbles: true, cancelable: true, clientX: 40, clientY: 50 });
  row.dispatchEvent(event);
  await nextTick();
  await nextTick();
  expect(event.defaultPrevented).toBe(true);
  const menu = document.querySelector<HTMLElement>('.context-menu')!;
  expect(menu.dataset.studio).toBe('notes');
  const pin = menu.querySelector('button')!;
  expect(document.activeElement).toBe(pin);
  // A key in the same millisecond as the opening would be ignored.
  await new Promise((ok) => setTimeout(ok, 5));
  pin.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }));
  await nextTick();
  expect(document.querySelector('.context-menu')).toBeNull();
  expect(document.activeElement).toBe(row);
  row.dispatchEvent(new MouseEvent('contextmenu', { bubbles: true, cancelable: true, clientX: 40, clientY: 50 }));
  await nextTick();
  await nextTick();
  document.querySelector<HTMLElement>('.context-menu button')!.click();
  expect(run).toHaveBeenCalledOnce();
});

it('says what is so and what to do next in every state', () => {
  const wait = mount(EmptyScreen, { props: { kind: 'loading', sentence: 'Opening notes…' } });
  expect(wait.attributes('aria-busy')).toBe('true');
  expect(wait.find('button').exists()).toBe(false);
  const failed = mount(EmptyScreen, {
    props: { kind: 'error', sentence: 'Could not open this file.', detail: 'Line 3 has no closing quote.' },
  });
  expect(failed.attributes('role')).toBe('alert');
  expect(failed.text()).toContain('Line 3');
});

describe('the line a note is known by', () => {
  // The same cases as in crates/broker/src/notebook.rs, so that both lists agree.
  it.each([
    ['Garden', '# Garden\n\nWhat to do *before* spring.', 'What to do before spring.'],
    ['Garden', '# Garden\n', 'Garden'],
    ['Shopping', '- [ ] **Milk** and [[Bread]]', 'Milk and Bread'],
    ['Hours', '| --- | ---: |\n| Work | 6 |', 'Work 6'],
    ['Mine', 'snake_case stays', 'snake_case stays'],
    ['Empty', '\n---\n', ''],
  ])('%s: %j', (title, text, line) => expect(glance(title, text)).toBe(line));
});
