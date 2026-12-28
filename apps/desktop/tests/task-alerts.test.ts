import { flushPromises, mount } from '@vue/test-utils';
import { beforeEach, expect, it, vi } from 'vitest';
import type { NoteFile } from '@/bindings/NoteFile';
import type { NotebookAsk } from '@/bindings/NotebookAsk';
import type { Reminder } from '@/bindings/Reminder';
import type { RemindersAsk } from '@/bindings/RemindersAsk';
import Planner from '@/notes/board/Planner.vue';
import { shift, today } from '@/notes/board/tasks';
import AskStart from '@/notes/reminders/AskStart.vue';
import DueList from '@/notes/reminders/DueList.vue';
import { alerts, check, firstTimed, tomorrow } from '@/notes/reminders/schedule';
import { matchTasks } from '@/notes/reminders/tasks';

const { send, quiet } = vi.hoisted(() => ({ send: vi.fn(), quiet: vi.fn() }));
vi.mock('@/lib/bridge', async (original) => ({
  ...(await original<typeof import('@/lib/bridge')>()),
  call: send,
  native: true,
  quietStart: quiet,
}));
let files: Map<string, NoteFile>, saved: Reminder[], count: number;
beforeEach(() => {
  localStorage.clear();
  files = new Map();
  saved = [];
  count = 0;
  alerts.value = [];
  firstTimed.value = false;
  quiet.mockReset();
  send.mockImplementation(async (name: string, { ask }: { ask: NotebookAsk | RemindersAsk }) => {
    if (name === 'reminders') {
      if (ask.act === 'list') return saved;
      const { reminder } = ask as Extract<RemindersAsk, { act: 'save' }>;
      saved = [...saved.filter((r) => r.id !== reminder.id), reminder];
      return reminder;
    }
    const own = ask as NotebookAsk;
    if (own.act === 'list') return { notes: [...files.values()], deleted: [] };
    if (own.act === 'read') return files.get(own.id);
    if (own.act === 'save') {
      const next = { ...own.note, id: own.note.id || 'new' + ++count, revision: 'r' + ++count };
      files.set(next.id, next);
      return next;
    }
  });
});
async function planner(view: 'Today' | 'Board' = 'Today') {
  const app = mount(Planner, {
    props: { view, search: '', priority: '', beside: false, period: 'Month' },
    attachTo: document.body,
  });
  await flushPromises();
  return app;
}
const button = (app: ReturnType<typeof mount>, name: string) =>
  app.findAll('button').find((b) => b.text() === name || b.attributes('aria-label') === name)!;

it('adds a task from one line, shows what it understood first, and ticks task and alert as one thing', async () => {
  const app = await planner(),
    next = shift(today(), 1);
  const line = app.get('input[aria-label="Add a task in one line"]');
  await line.setValue('Call Aoife tomorrow at 3, every week');
  expect(app.get('#quick-add-found').text()).toMatch(/Call Aoife.*Tomorrow.*15:00.*Every week/s);
  expect(files.size).toBe(0);
  await line.trigger('keydown', { key: 'Enter' });
  await flushPromises();
  const [note] = files.values();
  expect(note).toMatchObject({ title: 'Tasks', text: `- [ ] Call Aoife ${next} 15:00 @weekly\n` });
  expect(saved).toMatchObject([{ title: 'Call Aoife', date: next, time: '15:00', repeat: 'weekly', note: note!.id }]);
  // The next one goes into the same note, and without a time there is nothing to remind of.
  await line.setValue('Buy milk');
  await button(app, 'Add').trigger('click');
  await flushPromises();
  expect(files.size).toBe(1);
  expect(saved).toHaveLength(1);
  await button(app, 'Done · Call Aoife').trigger('click');
  await flushPromises();
  expect([...files.values()][0]!.text).toContain(`- [x] Call Aoife ${next} 15:00 @weekly\n- [ ] Call Aoife ${shift(next, 7)}`);
  await vi.waitFor(() => expect(saved[0]).toMatchObject({ date: shift(next, 7), state: 'waiting' }));
  app.unmount();
});
it('lets a task be dragged from one day to another and moves its alert', async () => {
  const day = today();
  files.set('n', {
    id: 'n',
    title: 'Plan',
    text: `- [ ] Walk ${day} 23:59`,
    tags: [],
    links: [],
    pinned: false,
    modified: 1,
    revision: '1',
  });
  saved = [
    {
      id: 'task-1',
      title: 'Walk',
      date: day,
      time: '23:59',
      zone: 'UTC',
      repeat: 'once',
      note: 'n',
      state: 'waiting',
      laterUntil: null,
      shown: [],
    },
  ];
  await check();
  const app = await planner();
  await app.get('.task').trigger('dragstart');
  const target = app.get('section[aria-label="Tomorrow"]');
  await target.trigger('dragover');
  await target.trigger('drop');
  await flushPromises();
  expect(files.get('n')!.text).toBe(`- [ ] Walk ${shift(day, 1)} 23:59`);
  await vi.waitFor(() => expect(saved[0]!.date).toBe(shift(day, 1)));
  // A tick in the text of the note is the same tick.
  await matchTasks({ ...files.get('n')!, text: `- [x] Walk ${shift(day, 1)} 23:59` });
  expect(saved[0]!.state).toBe('done');
  app.unmount();
});
it('ticks the line in the note when its alert is done, and can wait for ten minutes or a day', async () => {
  files.set('n', {
    id: 'n',
    title: 'Plan',
    text: 'Words\n- [ ] Walk 2026-01-05 08:00\n',
    tags: [],
    links: [],
    pinned: false,
    modified: 1,
    revision: '1',
  });
  const alert: Reminder = {
    id: 'task-1',
    title: 'Walk',
    date: '2026-01-05',
    time: '08:00',
    zone: 'UTC',
    repeat: 'once',
    note: 'n',
    state: 'due',
    laterUntil: null,
    shown: ['2026-01-05'],
  };
  saved = [alert];
  await check();
  const app = mount(DueList, { attachTo: document.body });
  await button(app, 'Choose when to remind again: Walk').trigger('click');
  await flushPromises();
  const before = Date.now();
  [...document.querySelectorAll('button')].find((b) => b.getAttribute('aria-label') === 'In 10 minutes')!.click();
  await flushPromises();
  expect(saved[0]!.laterUntil! - before).toBeGreaterThanOrEqual(600000);
  expect(saved[0]!.laterUntil! - before).toBeLessThan(610000);
  await tomorrow(alert, Date.parse('2026-01-05T09:00:00Z'));
  expect(saved[0]!.laterUntil).toBe(Date.parse('2026-01-06T08:00:00Z'));
  saved = [alert];
  await check();
  await flushPromises();
  await button(app, 'Done').trigger('click');
  await flushPromises();
  expect(files.get('n')!.text).toBe('Words\n- [x] Walk 2026-01-05 08:00\n');
  expect(saved[0]!.state).toBe('done');
  app.unmount();
});
it('asks only once whether to start with the computer', async () => {
  quiet.mockResolvedValue({ available: true, enabled: false });
  const app = mount(AskStart, { attachTo: document.body });
  await flushPromises();
  expect(document.body.textContent).not.toContain('Start quietly');
  firstTimed.value = true;
  await flushPromises();
  expect(document.body.textContent).toContain('Start quietly with the computer?');
  [...document.querySelectorAll('button')].find((b) => b.textContent === 'No')!.click();
  await flushPromises();
  expect(quiet).toHaveBeenCalledTimes(1);
  app.unmount();
  const again = mount(AskStart, { attachTo: document.body });
  await flushPromises();
  expect(document.body.textContent).not.toContain('Start quietly');
  again.unmount();
});
