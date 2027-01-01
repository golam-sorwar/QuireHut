import { flushPromises, mount } from '@vue/test-utils';
import { beforeEach, expect, it, vi } from 'vitest';
import type { NoteFile } from '@/bindings/NoteFile';
import type { NotebookAsk } from '@/bindings/NotebookAsk';
import type { Reminder } from '@/bindings/Reminder';
import type { RemindersAsk } from '@/bindings/RemindersAsk';
import Planner from '@/notes/board/Planner.vue';
import { readTasks, taskLine } from '@/notes/board/tasks';
import { alerts } from '@/notes/reminders/schedule';
import { matchTasks } from '@/notes/reminders/tasks';

const { send } = vi.hoisted(() => ({ send: vi.fn() }));
vi.mock('@/lib/bridge', async (original) => ({
  ...(await original<typeof import('@/lib/bridge')>()),
  call: send,
  native: true,
  quietStart: vi.fn(),
}));
let files: Map<string, NoteFile>, written: Reminder[];
beforeEach(() => {
  localStorage.clear();
  files = new Map();
  written = [];
  alerts.value = [];
  send.mockImplementation(async (name: string, { ask }: { ask: NotebookAsk | RemindersAsk }) => {
    if (name === 'reminders') {
      if (ask.act === 'list') return [];
      const { reminder } = ask as Extract<RemindersAsk, { act: 'save' }>;
      if (ask.act === 'save') written.push(reminder);
      return reminder;
    }
    const own = ask as NotebookAsk;
    if (own.act === 'list') return { notes: [...files.values()], deleted: [] };
    if (own.act === 'read') return files.get(own.id);
    if (own.act === 'save') {
      const next = { ...own.note, id: own.note.id || 'new', revision: 'r' + (files.size + 1) };
      files.set(next.id, next);
      return next;
    }
  });
});
const key = '47d57217-d353-46c8-a66c-ad48a85185cb';
const other = 'b3b57217-d353-46c8-a66c-ad48a85185cb';
const plan = (text: string, id = 'n', title = 'Plan'): NoteFile => ({
  id,
  title,
  text,
  revision: '1',
  tags: [],
  pinned: false,
  links: [],
  modified: 1,
});
const noteWith = (line: string) => plan(line);

it('writes one place marker per task line and reads the place back without it in the title', () => {
  const line = taskLine({
    title: 'Walk',
    date: '2099-01-06',
    time: '',
    priority: 'normal',
    repeat: 'once',
    column: 'To do',
    place: key,
  });
  expect(line).toBe('- [ ] Walk 2099-01-06 @at:' + key);
  const task = readTasks(noteWith(line))[0]!;
  expect(task.place).toBe(key);
  expect(task.title).toBe('Walk');
  const unclear = readTasks(noteWith(`- [ ] Walk 2099-01-06 @at:${key} @at:${other}`))[0]!;
  expect(unclear.place).toBeUndefined();
  // With two markers the line is left for the person to fix instead of guessing one place.
  expect(unclear.title).toContain('@at:');
});

it('refuses a task place that is not a linked place key of the note', () => {
  expect(() =>
    taskLine({
      title: 'Walk',
      date: '2099-01-06',
      time: '',
      priority: 'normal',
      repeat: 'once',
      column: 'To do',
      place: 'orders.xlsx',
    }),
  ).toThrow('Choose a linked place from the note for this task.');
});

it('lets an edited task choose a linked place and writes the marker on its line', async () => {
  files.set('n', noteWith('- [ ] Walk 2099-01-06'));
  files.set('other', plan('plain', 'other', 'Other'));
  const raw = JSON.stringify({ version: 1, id: 'a'.repeat(32), key, name: 'orders.xlsx', sheet: 'Late', cells: 'B7' });
  files.set('n', { ...files.get('n')!, links: [raw] });
  const app = mount(Planner, {
    props: { view: 'Board', search: '', priority: '', beside: false, period: 'Month' },
    attachTo: document.body,
  });
  try {
    await flushPromises();
    await app.get('.card .name').trigger('contextmenu');
    const edit = [...document.querySelectorAll('button')].find((b) => b.getAttribute('aria-label') === 'Edit task…');
    expect(edit).toBeDefined();
    edit!.click();
    await flushPromises();
    const select = document.querySelector<HTMLSelectElement>('select[aria-label="Linked place"]')!;
    expect(select).toBeDefined();
    expect(select.textContent).toContain('orders.xlsx, Late, cell B7');
    select.value = key;
    select.dispatchEvent(new Event('change'));
    await flushPromises();
    const save = [...document.querySelectorAll('button')].find((b) => b.textContent?.trim() === 'Save task');
    save!.click();
    await flushPromises();
    expect(files.get('n')!.text).toBe('- [ ] Walk 2099-01-06 @at:' + key);
  } finally {
    app.unmount();
  }
});

const waiting = (place?: string): Reminder => ({
  id: 'task-line-' + key,
  title: 'Walk',
  date: '2099-01-06',
  time: null,
  zone: 'UTC',
  repeat: 'once',
  note: 'n',
  place,
  state: 'waiting',
  shown: [],
  laterUntil: null,
});

it('sends a line alert of its own task place when the reminder had none', async () => {
  const line = `- [ ] Walk 2099-01-06 @id:${key} @at:${other}`;
  alerts.value = [waiting()];
  await matchTasks(noteWith(line));
  await flushPromises();
  expect(written.map((r) => r.place)).toEqual([other]);
});

it('leaves a place that was chosen for the alert itself alone', async () => {
  const line = `- [ ] Walk 2099-01-06 @id:${key} @at:${other}`;
  alerts.value = [waiting(key)];
  await matchTasks(noteWith(line));
  await flushPromises();
  expect(written).toHaveLength(0);
});

it('follows a moved line when the alert still carries the place of the line it came from', async () => {
  const was = `- [ ] Walk 2099-01-06 @id:${key} @at:${key}`;
  const now = `- [ ] Walk 2099-01-06 @id:${key} @at:${other}`;
  alerts.value = [waiting(key)];
  await matchTasks(noteWith(now), { before: noteWith(was) });
  await flushPromises();
  expect(written.map((r) => r.place)).toEqual([other]);
});
