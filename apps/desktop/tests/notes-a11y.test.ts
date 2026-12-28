import { enableAutoUnmount, flushPromises, mount } from '@vue/test-utils';
import { markRaw, nextTick, ref } from 'vue';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import type { Desk } from '@/lib/markdown/desk';
import { Lines, type Span } from '@/lib/markdown/text';
import type { MdChange } from '@/bindings/MdChange';
import type { Reminder } from '@/bindings/Reminder';
import { alerts } from '@/notes/reminders/schedule';
import DueList from '@/notes/reminders/DueList.vue';
import TodayList from '@/notes/today/TodayList.vue';
import TaskCalendar from '@/notes/calendar/TaskCalendar.vue';
import NoteLinks from '@/notes/links/NoteLinks.vue';
import NotesView from '@/views/NotesView.vue';
import type { Task } from '@/notes/board/tasks';
import { note } from './workspace-examples';

const { send, openLinked, openReminder } = vi.hoisted(() => ({
  send: vi.fn(),
  openLinked: vi.fn(),
  openReminder: vi.fn(),
}));
vi.mock('@/lib/bridge', async (real) => ({ ...(await real<typeof import('@/lib/bridge')>()), call: send }));
vi.mock('@/lib/store', async (real) => ({ ...(await real<typeof import('@/lib/store')>()), openReminder }));
vi.mock('@/notes/jump', () => ({ openLinked }));

enableAutoUnmount(afterEach);

let source = { ...note };

beforeEach(() => {
  vi.resetAllMocks();
  alerts.value = [];
  source = {
    ...note,
    text: 'Notes\n- [ ] Print group list 2026-03-30 !high\n- [ ] Move chairs 2026-03-30 !low\n- [ ] File receipts 2026-03-30',
  };
  send.mockImplementation(async (name, payload) => {
    if (name === 'reminders') {
      if (payload.ask.act === 'list') return alerts.value;
      if (payload.ask.act === 'save' || payload.ask.act === 'show') return payload.ask.reminder;
    }
    if (name === 'markdown') {
      if (payload.ask.act === 'new')
        return {
          session: crypto.randomUUID(),
          text: payload.ask.text,
          frame: { state: { lineEnd: '\n' }, parts: [], headings: [], diagnostics: [], meta: [] },
        };
      return undefined;
    }
    if (name === 'notebook') {
      if (payload.ask.act === 'list') return { notes: [{ ...source, text: 'Notes' }], deleted: [], folderName: 'Notebook' };
      if (payload.ask.act === 'read') return { ...source };
      if (payload.ask.act === 'save') {
        source = { ...payload.ask.note, revision: source.revision + '1' };
        return source;
      }
    }
    return null;
  });
});

it('opens the note context menu on .entry with Shift+F10 and ContextMenu keys', async () => {
  const wrapper = mount(NotesView, { attachTo: document.body, props: { id: 'notes' } });
  await flushPromises();
  const entry = wrapper.get('button.entry');
  (entry.element as HTMLButtonElement).focus();

  const shiftF10 = new KeyboardEvent('keydown', { key: 'F10', shiftKey: true, cancelable: true, bubbles: true });
  entry.element.dispatchEvent(shiftF10);
  await flushPromises();
  expect(shiftF10.defaultPrevented).toBe(true);
  expect(document.body.querySelector('.context-menu[aria-label="Note"]')).not.toBeNull();

  // Close with Escape and reopen via ContextMenu key
  document.body.querySelector('.context-menu')!.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }));
  await flushPromises();
  expect(document.body.querySelector('.context-menu[aria-label="Note"]')).toBeNull();

  const menuKey = new KeyboardEvent('keydown', { key: 'ContextMenu', cancelable: true, bubbles: true });
  entry.element.dispatchEvent(menuKey);
  await flushPromises();
  expect(menuKey.defaultPrevented).toBe(true);
  expect(document.body.querySelector('.context-menu[aria-label="Note"]')).not.toBeNull();
});

it('announces DueList snooze/done via role="status", restores focus, and labels repeated buttons', async () => {
  const r1: Reminder = {
    id: 'r1',
    note: note.id,
    title: 'Call dentist',
    date: '2026-03-30',
    time: '09:00',
    zone: 'UTC',
    repeat: 'once',
    state: 'due',
    laterUntil: null,
    shown: ['2026-03-30'],
    place: undefined,
  };
  const r2: Reminder = { ...r1, id: 'r2', title: 'Submit report' };
  alerts.value = [r1, r2];

  const wrapper = mount(DueList, { attachTo: document.body });
  await flushPromises();

  expect(wrapper.get('button[aria-label="Open Call dentist"]')).toBeDefined();
  expect(wrapper.get('button[aria-label="Remind later: Call dentist"]')).toBeDefined();
  expect(wrapper.get('button[aria-label="Mark done: Call dentist"]')).toBeDefined();

  // Snooze first reminder -> announces and focuses next row's Later button
  await wrapper.get('button[aria-label="Remind later: Call dentist"]').trigger('click');
  await flushPromises();
  await nextTick();
  const status = wrapper.get('[role="status"][aria-live="polite"]');
  expect(status.text()).toContain('Reminder snoozed: Call dentist');
  expect((document.activeElement as HTMLElement)?.getAttribute('aria-label')).toBe('Remind later: Submit report');

  // Mark last reminder done -> announces and focuses status fallback cleanly
  await wrapper.get('button[aria-label="Mark done: Submit report"]').trigger('click');
  await flushPromises();
  await nextTick();
  expect(status.text()).toContain('Reminder marked done: Submit report');
  expect(document.activeElement).toBe(status.element);
});

it('labels TodayList buttons, restores focus after task changes, and exposes priority text', async () => {
  const mkTask = (key: string, title: string, priority: Task['priority']): Task => ({
    key,
    note: note.id,
    source: 'Weekly plan',
    revision: 'r1',
    line: '- [ ] ' + title,
    offset: 0,
    end: 10,
    depth: 0,
    total: 0,
    completed: 0,
    anchor: 0,
    title,
    date: '2026-03-30',
    time: '',
    priority,
    repeat: 'once',
    column: 'To do',
  });
  const tasks = [mkTask('t1', 'Pay rent', 'high'), mkTask('t2', 'Water plants', 'low')];
  const wrapper = mount(TodayList, {
    props: { tasks, now: '2026-03-30' },
    attachTo: document.body,
  });

  // Explicit aria-labels on Done, Open, and Later
  expect(wrapper.get('button[aria-label="Done · Pay rent"]')).toBeDefined();
  expect(wrapper.get('button[aria-label="Open Weekly plan for Pay rent"]')).toBeDefined();
  expect(wrapper.get('button[aria-label="Later · Pay rent"]')).toBeDefined();

  // Visually hidden priority text (WCAG 1.4.1)
  const srTexts = wrapper.findAll('.sr').map((el) => el.text());
  expect(srTexts).toContain('High priority');
  expect(srTexts).toContain('Low priority');

  // Completing first task restores focus to next remaining row's Done button
  await wrapper.get('button[aria-label="Done · Pay rent"]').trigger('click');
  await wrapper.setProps({ tasks: [tasks[1]!] });
  await nextTick();
  expect((document.activeElement as HTMLElement)?.getAttribute('aria-label')).toBe('Done · Water plants');

  // Completing last task restores focus to the section heading
  await wrapper.get('button[aria-label="Done · Water plants"]').trigger('click');
  await wrapper.setProps({ tasks: [] });
  await nextTick();
  expect(document.activeElement?.tagName).toBe('H2');
});

it('restores focus on Planner board checkbox completion, keeps Edit menu Undo reachable, and renders priority text in Planner and TaskCalendar', async () => {
  const wrapper = mount(NotesView, { attachTo: document.body, props: { id: 'notes' } });
  await flushPromises();

  const boardBtn = wrapper.findAll('button').find((b) => b.text() === 'Board')!;
  await boardBtn.trigger('click');
  await flushPromises();

  // Priority text in Planner Board and compact TaskCalendar sidebar
  const srTexts = wrapper.findAll('.sr').map((el) => el.text());
  expect(srTexts.filter((t) => t === 'High priority').length).toBeGreaterThanOrEqual(1);
  expect(srTexts.filter((t) => t === 'Low priority').length).toBeGreaterThanOrEqual(1);

  // Tick checkbox on first task -> focus moves cleanly to next remaining checkbox in To do lane
  await wrapper.get('input[type="checkbox"][aria-label="Done · Print group list"]').trigger('click');
  await flushPromises();
  await nextTick();
  expect((document.activeElement as HTMLElement)?.getAttribute('aria-label')).toBe('Done · Move chairs');

  // Undo is reachable via the Edit menu and reverts the task change
  const editMenuBtn = wrapper.get('button[data-title="Edit"]');
  await editMenuBtn.trigger('click');
  await flushPromises();
  const undoItem = wrapper.find<HTMLButtonElement>('.menu-list button[aria-label="Undo task change"]').element;
  expect(undoItem).toBeDefined();
  expect(undoItem!.disabled).toBe(false);
  undoItem!.click();
  await flushPromises();
  expect(source.text).toContain('- [ ] Print group list 2026-03-30 !high');
});

it('renders visually hidden priority text on TaskCalendar compact upcoming items', () => {
  const tasks: Task[] = [
    {
      key: 'c1',
      note: note.id,
      source: 'Plan',
      revision: 'r1',
      line: '',
      offset: 0,
      end: 0,
      depth: 0,
      total: 0,
      completed: 0,
      anchor: 0,
      title: 'Urgent call',
      date: '2026-03-30',
      time: '10:00',
      priority: 'high',
      repeat: 'once',
      column: 'To do',
    },
    {
      key: 'c2',
      note: note.id,
      source: 'Plan',
      revision: 'r1',
      line: '',
      offset: 0,
      end: 0,
      depth: 0,
      total: 0,
      completed: 0,
      anchor: 0,
      title: 'Minor cleanup',
      date: '2026-03-31',
      time: '',
      priority: 'low',
      repeat: 'once',
      column: 'To do',
    },
  ];
  const wrapper = mount(TaskCalendar, {
    props: { tasks, now: '2026-03-30', period: 'Month', compact: true },
  });
  const srTexts = wrapper.findAll('.upcoming .sr').map((el) => el.text());
  expect(srTexts).toEqual(['High priority', 'Low priority']);
});

it('gives NoteLinks [[ suggestions listbox/option semantics, accepts on Enter, and does not hijack Tab', async () => {
  const lines = new Lines('See [[cam]]');
  const selection = ref<Span>({ start: 9, end: 9 });
  const version = ref(0);
  const desk = markRaw({
    lines,
    selection,
    version,
    edit: (change: MdChange) => {
      lines.apply(change.edits);
      selection.value = change.selection;
      version.value++;
      return true;
    },
    extras: ref([]),
  }) as unknown as Desk;

  const from = { ...note, id: 'a'.repeat(32), title: 'Kitchen message' };
  const to1 = { ...note, id: 'b'.repeat(32), title: 'Campus visit' };
  const to2 = { ...note, id: 'c'.repeat(32), title: 'Camera notes' };

  const wrapper = mount(NoteLinks, {
    props: { note: from, notes: [from, to1, to2], save: async () => true, desk },
  });

  const listbox = wrapper.get('[role="listbox"]');
  const options = wrapper.findAll('[role="option"]');
  expect(options).toHaveLength(2);
  expect(options[0]!.attributes('aria-selected')).toBe('true');
  expect(options[1]!.attributes('aria-selected')).toBe('false');
  expect(listbox.attributes('aria-activedescendant')).toBe(options[0]!.attributes('id'));

  // ArrowDown moves aria-selected and aria-activedescendant
  const down = new KeyboardEvent('keydown', { key: 'ArrowDown', cancelable: true });
  wrapper.vm.key(down);
  await nextTick();
  expect(down.defaultPrevented).toBe(true);
  expect(options[0]!.attributes('aria-selected')).toBe('false');
  expect(options[1]!.attributes('aria-selected')).toBe('true');
  expect(listbox.attributes('aria-activedescendant')).toBe(options[1]!.attributes('id'));

  // Tab is NOT hijacked (does not preventDefault and does not insert suggestion)
  const tab = new KeyboardEvent('keydown', { key: 'Tab', cancelable: true });
  wrapper.vm.key(tab);
  await nextTick();
  expect(tab.defaultPrevented).toBe(false);
  expect(desk.lines.all()).toBe('See [[cam]]');

  // Enter accepts the selected suggestion
  const enter = new KeyboardEvent('keydown', { key: 'Enter', cancelable: true });
  wrapper.vm.key(enter);
  await nextTick();
  expect(enter.defaultPrevented).toBe(true);
  expect(desk.lines.all()).toBe('See [[Camera notes]]');
});
