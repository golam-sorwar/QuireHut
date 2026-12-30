import { flushPromises, mount, shallowMount } from '@vue/test-utils';
import { afterEach, expect, it, vi } from 'vitest';
import App from '@/App.vue';
import ModalDialog from '@/components/ModalDialog.vue';
import { activeId, closing, jobs, leaving, settings, show, tabs, unsaved, type Tab } from '@/lib/store';

afterEach(() => {
  activeId.value = 'home';
  tabs.splice(1);
  closing.value = null;
  leaving.value = null;
  unsaved.clear();
});

it('warns that closing a recovered scan discards unsaved work without promising an original', async () => {
  const title = 'Scanned page 001.png';
  const w = shallowMount(App, { attachTo: document.body, global: { stubs: { ModalDialog: false } } });
  try {
    closing.value = { id: 'scan', kind: 'document', title, session: { dirty: true } } as Tab;
    await w.vm.$nextTick();
    expect(w.get('.dialog p').text()).toContain(title);
    expect(w.get('.dialog p').text()).toContain('discards');
    expect(w.get('.dialog p').text()).not.toContain('on disk');
    await w.get('.dialog').trigger('keydown', { key: 'Escape' });
    leaving.value = { unsaved: [title], working: false, snapshot: '' };
    await w.vm.$nextTick();
    expect(w.get('.dialog p').text()).toContain(title);
    expect(w.get('.dialog p').text()).toContain('discards');
    expect(w.get('.dialog p').text()).not.toContain('on disk');
  } finally {
    w.unmount();
  }
});

it('includes the visible Running label and job count in its accessible name', () => {
  jobs.set('working', { job: 'working', state: 'running', items: [] });
  const w = shallowMount(App);
  try {
    const button = w.get('button[aria-label^="Running"]');
    expect(button.attributes('aria-label')).toBe('Running 1');
    expect(button.get('.count').text()).toBe('1');
  } finally {
    w.unmount();
    jobs.delete('working');
  }
});

it('names the pinned tools as a group and marks the open one', () => {
  const before = settings.pins;
  settings.pins = ['merge', 'data-studio'];
  tabs.push({ id: 'merge', kind: 'tool', title: 'Merge', tool: 'merge', files: [] });
  activeId.value = 'merge';
  const w = shallowMount(App);
  try {
    const group = w.get('nav.side ul[aria-labelledby="pinned"]');
    expect(w.get('#pinned').text()).toBe('Pinned');
    expect(group.findAll('button')).toHaveLength(2);
    expect(group.findAll('[aria-current="page"]').map((b) => b.attributes('aria-label'))).toEqual(['Merge']);
    expect(w.get('nav.side .low').find('button[aria-label="Settings"]').exists()).toBe(true);
  } finally {
    w.unmount();
    settings.pins = before;
  }
});

it('keeps the sidebar button beside the name, apart from the places', async () => {
  const before = settings.sidebarCollapsed;
  settings.sidebarCollapsed = false;
  const wide = vi
    .spyOn(window, 'matchMedia')
    .mockImplementation(() => Object.assign(new EventTarget(), { matches: false }) as MediaQueryList);
  const w = shallowMount(App);
  try {
    expect(w.get('nav.side .brand button').attributes('aria-label')).toBe('Collapse the sidebar');
    expect(w.find('nav.side ul button[aria-label$="the sidebar"]').exists()).toBe(false);
    settings.sidebarCollapsed = true;
    await w.vm.$nextTick();
    expect(w.get('nav.side .brand button').attributes('aria-label')).toBe('Expand the sidebar');
  } finally {
    w.unmount();
    wide.mockRestore();
    settings.sidebarCollapsed = before;
  }
});

it('gives a spreadsheet the width of the sidebar and the choice back afterwards', async () => {
  const before = settings.sidebarCollapsed;
  settings.sidebarCollapsed = false;
  const wide = vi
    .spyOn(window, 'matchMedia')
    .mockImplementation(() => Object.assign(new EventTarget(), { matches: false }) as MediaQueryList);
  tabs.push({ id: 'cells', kind: 'tool', title: 'Orders.xlsx', tool: 'data-studio', files: [] });
  activeId.value = 'cells';
  const w = shallowMount(App);
  try {
    expect(w.get('.app').classes()).toContain('collapsed');
    expect(w.find('nav.side .brand button').exists()).toBe(false);
    activeId.value = 'home';
    await w.vm.$nextTick();
    expect(w.get('.app').classes()).not.toContain('collapsed');
  } finally {
    w.unmount();
    wide.mockRestore();
    settings.sidebarCollapsed = before;
  }
});

it('keeps focus between visible enabled native and custom stops', async () => {
  const w = mount(ModalDialog, {
    attachTo: document.body,
    props: { title: 'Confirm' },
    slots: {
      default: `<select disabled autofocus></select>
      <button tabindex="-1">Skip</button>
      <div hidden><button>Hidden</button></div>
      <div tabindex="0" id="start">Preview</div>
      <button id="end">Cancel</button>
      <div inert><button>Inert</button></div>
      <textarea disabled></textarea>`,
    },
  });
  try {
    expect(document.activeElement?.id).toBe('start');
    await w.get('#start').trigger('keydown', { key: 'Tab', shiftKey: true });
    expect(document.activeElement?.id).toBe('end');
    await w.get('#end').trigger('keydown', { key: 'Tab' });
    expect(document.activeElement?.id).toBe('start');
  } finally {
    w.unmount();
  }
});

it('focuses an empty dialog and lets only the front dialog dismiss', async () => {
  const front = () => mount(ModalDialog, { attachTo: document.body, props: { title: 'Question' } });
  const first = front();
  const next = front();
  try {
    expect(document.activeElement).toBe(next.get('.dialog').element);
    await first.get('.dialog').trigger('keydown', { key: 'Escape' });
    expect(first.emitted('close')).toBeUndefined();
    await next.get('.dialog').trigger('keydown', { key: 'Escape' });
    expect(next.emitted('close')).toHaveLength(1);
  } finally {
    next.unmount();
    first.unmount();
  }
});

it('names duplicate work items, preserves keyboard switching and focuses the surviving neighbour after a close', async () => {
  for (let i = 0; i < 12; i++)
    tabs.push({ id: 't' + i, kind: 'tool', title: i < 2 ? 'Merge' : 'Work ' + i, tool: 'merge', files: [] });
  unsaved.set('t1', () => true);
  const w = shallowMount(App, { attachTo: document.body, global: { stubs: { ModalDialog: false } } });
  try {
    const nav = w.get('nav[aria-label="Open work"]');
    expect(nav.find('[aria-current]').exists()).toBe(false);
    const entries = () => nav.findAll<HTMLButtonElement>('.tab > button:first-child');
    const closes = () => nav.findAll<HTMLButtonElement>('.tab > button.x');
    expect(entries()[0]!.text()).toContain('1 of 2');
    expect(entries()[1]!.text()).toContain('2 of 2');
    expect(closes()[0]!.attributes('aria-label')).not.toBe(closes()[1]!.attributes('aria-label'));
    entries()[1]!.element.focus();
    await entries()[1]!.trigger('click');
    await flushPromises();
    expect(entries()[1]!.attributes('aria-current')).toBe('page');
    expect(document.activeElement).toBe(entries()[1]!.element);
    closes()[1]!.element.focus();
    await closes()[1]!.trigger('click');
    await w.get('.dialog').trigger('keydown', { key: 'Escape' });
    expect(document.activeElement).toBe(closes()[1]!.element);
    await closes()[1]!.trigger('click');
    await w.get('.dialog .danger').trigger('click');
    await flushPromises();
    expect(document.activeElement).toBe(entries()[1]!.element);
    expect(entries()[1]!.text()).toContain('Work 2');
    show('tools');
    await flushPromises();
    expect(document.activeElement?.id).toBe('main');
    expect(nav.find('[aria-current]').exists()).toBe(false);
  } finally {
    w.unmount();
  }
});

it('returns to main on the last close and leaves explicit destination focus alone', async () => {
  tabs.push({ id: 'merge', kind: 'tool', title: 'Merge', tool: 'merge', files: [] });
  activeId.value = 'merge';
  const w = shallowMount(App, { attachTo: document.body });
  try {
    await w.get('.tab .x').trigger('click');
    await flushPromises();
    expect(document.activeElement?.id).toBe('main');
    show('tools');
    await w.vm.$nextTick();
    const input = w.get('main').element.appendChild(document.createElement('input'));
    input.focus();
    await flushPromises();
    expect(document.activeElement).toBe(input);
  } finally {
    w.unmount();
  }
});

it('keeps all default keyboard shortcuts unique so no command shadows another', async () => {
  const { commands } = await import('@/lib/shortcuts');
  const seen = new Map<string, string>();
  for (const [name, [, binding]] of Object.entries(commands)) {
    expect(seen.get(binding), `Duplicate shortcut ${binding} for ${name} and ${seen.get(binding)}`).toBeUndefined();
    seen.set(binding, name);
  }
});

it('reads Alt shortcuts by the letter on the key where the system types another character', async () => {
  const { pressed } = await import('@/lib/shortcuts');
  const alt = (key: string, code: string) => pressed(new KeyboardEvent('keydown', { key, code, altKey: true, shiftKey: true }));
  expect(alt('◊', 'KeyV')).toBe('Alt+Shift+V');
  expect(alt('V', 'KeyV')).toBe('Alt+Shift+V');
  // The letter that a layout types wins over the place of its key.
  expect(alt('A', 'KeyQ')).toBe('Alt+Shift+A');
  expect(alt('ArrowLeft', 'ArrowLeft')).toBe('Alt+Shift+ArrowLeft');
});

it('gives a key to what was opened last when two commands share it', async () => {
  const { defineComponent, h } = await import('vue');
  const { settings } = await import('@/lib/store');
  const { useShortcuts } = await import('@/lib/shortcuts');
  const seen: string[] = [];
  const before = settings.shortcuts['md-view'];
  settings.shortcuts['md-view'] = 'Mod+J';
  const answering = (handlers: Parameters<typeof useShortcuts>[0]) =>
    mount(defineComponent(() => (useShortcuts(handlers), () => h('div'))));
  const frame = answering({ jobs: () => seen.push('window') });
  const work = answering({ 'md-view': () => seen.push('document') });
  const press = () => {
    for (const mod of [{ ctrlKey: true }, { metaKey: true }])
      window.dispatchEvent(new KeyboardEvent('keydown', { key: 'j', ...mod }));
  };
  press();
  expect(seen).toEqual(['document']);
  work.unmount();
  press();
  expect(seen).toEqual(['document', 'window']);
  frame.unmount();
  if (before === undefined) delete settings.shortcuts['md-view'];
  else settings.shortcuts['md-view'] = before;
});
