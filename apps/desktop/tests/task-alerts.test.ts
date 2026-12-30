import { DOMWrapper, flushPromises, mount } from '@vue/test-utils';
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
async function planner(view: 'Today' | 'Board' | 'Calendar' = 'Today') {
  const app = mount(Planner, {
    props: { view, search: '', priority: '', beside: false, period: 'Month' },
    attachTo: document.body,
  });
  await flushPromises();
  return app;
}
const button = (app: ReturnType<typeof mount>, name: string) =>
  app.findAll('button').find((b) => b.text() === name || b.attributes('aria-label') === name)!;

const plan = (text: string, id = 'n'): NoteFile => ({
  id,
  title: 'Plan',
  text,
  revision: '1',
  tags: [],
  pinned: false,
  links: [],
  modified: 1,
});
async function press(label: string) {
  const control = [...document.querySelectorAll('button')].find((b) => b.textContent?.trim() === label);
  expect(control, label).toBeDefined();
  control!.click();
  await flushPromises();
}

it.each([
  ['Today', '.task .name', 'ContextMenu'],
  ['Calendar', '.event', 'F10'],
  ['Board', '.card .name', 'mouse'],
] as const)('opens the task menu in %s and moves only that task', async (view, selector, key) => {
  files.set('n', plan(`- [ ] Walk ${today()}\n- [ ] Write ${today()}`));
  const app = await planner(view);
  try {
    const target = app.get(selector);
    (target.element as HTMLElement).focus();
    if (key === 'mouse') await target.trigger('contextmenu');
    else await target.trigger('keydown', { key, shiftKey: key === 'F10' });
    await flushPromises();
    expect(document.activeElement?.closest('.context-menu')).toBeTruthy();
    await press('Later by one day');
    expect(files.get('n')!.text).toBe(`- [ ] Walk ${shift(today(), 1)}\n- [ ] Write ${today()}`);
  } finally {
    app.unmount();
  }
});

it('checks open tasks together in one note with one write and one undo, refusing a stale preview', async () => {
  const original = 'Before\r\n- [ ] First 2099-01-05 @weekly\r\n- [ ] Second\r\n- [x] Last';
  files.set('n', plan(original));
  files.set('other', plan('- [ ] Elsewhere', 'other'));
  const app = await planner('Board');
  try {
    const choose = async () => {
      await app.get('.card .name').trigger('contextmenu');
      await press('Choose several');
      expect(document.querySelectorAll<HTMLInputElement>('[role=dialog] input[type=checkbox]')).toHaveLength(3);
      // One note stays one write: the change of several now offers other notes too, so leave Elsewhere out.
      const set = async (text: string, on: boolean) => {
        const label = [...document.querySelectorAll<HTMLLabelElement>('[role=dialog] label.choice')].find((l) =>
          l.textContent?.includes(text),
        )!;
        const box = label.querySelector<HTMLInputElement>('input[type=checkbox]')!;
        if (box.checked !== on) {
          box.click();
          await flushPromises();
        }
      };
      await set('First', true);
      await set('Second', true);
      await set('Elsewhere', false);
      expect(document.querySelector('[role=dialog]')!.textContent).toContain('2099-01-12');
    };
    await choose();
    expect(count).toBe(0);
    await press('Apply 2 changes');
    expect(count).toBe(1);
    expect(files.get('n')!.text).toBe(
      'Before\r\n- [x] First 2099-01-05 @weekly\r\n- [ ] First 2099-01-12 @weekly\r\n- [x] Second\r\n- [x] Last',
    );
    await button(app, 'Undo').trigger('click');
    await flushPromises();
    expect(count).toBe(2);
    expect(files.get('n')!.text).toBe(original);
    await choose();
    files.set('n', { ...plan(original + '!'), revision: 'outside' });
    await press('Apply 2 changes');
    expect(count).toBe(2);
    expect(document.querySelector('[role=dialog] [role=alert]')!.textContent).toMatch(/changed/);
  } finally {
    app.unmount();
  }
});

it('does not batch a task with an alarm that the page has not loaded yet', async () => {
  const original = '- [ ] Walk 2099-01-06 10:00';
  files.set('n', plan(original));
  saved = [
    {
      id: 'task-walk',
      note: 'n',
      title: 'Walk',
      date: '2099-01-06',
      time: '10:00',
      zone: 'UTC',
      repeat: 'once',
      state: 'waiting',
      shown: [],
      laterUntil: null,
    },
  ];
  const app = await planner('Board');
  try {
    await app.get('.card').trigger('contextmenu');
    await press('Choose several');
    await press('Apply 1 change');
    expect(count).toBe(0);
    expect(document.querySelector('[role=dialog] [role=alert]')!.textContent).toMatch(/reminders/);
    expect(files.get('n')!.text).toBe(original);
  } finally {
    app.unmount();
  }
});

it('snoozes a due task without moving it, but not after an external edit', async () => {
  const original = '- [ ] Walk 2026-01-06 10:00';
  files.set('n', plan(original));
  saved = [
    {
      id: 'task-walk',
      note: 'n',
      title: 'Walk',
      date: '2026-01-06',
      time: '10:00',
      zone: 'UTC',
      repeat: 'once',
      state: 'due',
      shown: ['2026-01-06'],
      laterUntil: null,
    },
  ];
  await check();
  const app = await planner('Board');
  try {
    await app.get('.card').trigger('contextmenu');
    files.set('n', { ...plan(original + '!'), revision: 'outside' });
    await press('Snooze for one hour');
    expect(saved[0]!.state).toBe('due');
    files.set('n', plan(original));
    await app.get('.card').trigger('contextmenu');
    const start = Date.now();
    await press('Snooze for one hour');
    expect(saved[0]!.laterUntil).toBeGreaterThanOrEqual(start + 3600000);
    expect(count).toBe(0);
  } finally {
    app.unmount();
  }
});

it('adds a task from one line, shows what it understood first, and ticks task and alert as one thing', async () => {
  const app = await planner(),
    next = shift(today(), 1);
  const line = app.get('input[aria-label="Add a task in one line"]');
  await line.setValue('Call Aoife tomorrow at 3, every week');
  expect(app.get('#quick-add-found').text()).toMatch(/Call Aoife.*Tomorrow.*15:00.*Every week/s);
  expect(app.get('#quick-add-found').text()).toContain([next, shift(next, 7), shift(next, 14)].join(' · '));
  expect(files.size).toBe(0);
  await line.trigger('keydown', { key: 'Enter' });
  await flushPromises();
  const [note] = files.values();
  expect(saved[0]!.id).toMatch(/^task-line-[a-f\d-]{36}$/);
  const marker = ' @id:' + saved[0]!.id.slice('task-line-'.length);
  expect(note).toMatchObject({ title: 'Tasks', text: `- [ ] Call Aoife ${next} 15:00 @weekly${marker}\n` });
  expect(saved).toMatchObject([{ title: 'Call Aoife', date: next, time: '15:00', repeat: 'weekly', note: note!.id }]);
  // The next one goes into the same note, and without a time there is nothing to remind of.
  await line.setValue('Buy milk');
  await button(app, 'Add').trigger('click');
  await flushPromises();
  expect(files.size).toBe(1);
  expect(saved).toHaveLength(1);
  await button(app, 'Done · Call Aoife').trigger('click');
  await flushPromises();
  expect([...files.values()][0]!.text).toContain(
    `- [x] Call Aoife ${next} 15:00 @weekly${marker}\n- [ ] Call Aoife ${shift(next, 7)} 15:00 @weekly${marker}`,
  );
  await vi.waitFor(() => expect(saved[0]).toMatchObject({ date: shift(next, 7), state: 'waiting' }));
  app.unmount();
});
it('previews a high priority interval, schedules just the current alert and restores both with Undo', async () => {
  const app = await planner();
  try {
    const line = app.get('input[aria-label="Add a task in one line"]');
    await line.setValue('Water #plants 2096-01-31 at 9 every 2 months !high');
    expect(app.get('#quick-add-found').text()).toMatch(/High priority.*Every 2 months.*2096-01-31 · 2096-03-31 · 2096-05-31/);
    expect(files.size).toBe(0);
    await line.trigger('keydown', { key: 'Enter' });
    await flushPromises();
    const original = [...files.values()][0]!.text;
    expect(original).toMatch(/Water #plants 2096-01-31 09:00 !high @every:2months @id:/);
    expect(saved).toMatchObject([{ repeat: 'once', date: '2096-01-31' }]);
    await button(app, 'Done · Water #plants').trigger('click');
    await flushPromises();
    expect([...files.values()][0]!.text).toContain('2096-03-31 09:00 !high @every:2months:day=31');
    expect(saved).toMatchObject([{ repeat: 'once', date: '2096-03-31' }]);
    await button(app, 'Undo').trigger('click');
    await flushPromises();
    expect([...files.values()][0]!.text).toBe(original);
    expect(saved).toMatchObject([{ repeat: 'once', date: '2096-01-31' }]);
  } finally {
    app.unmount();
  }
});
it('edits a selected-weekday interval through its final occurrence and rereads the saved details', async () => {
  files.set('n', plan('- [ ] Workshop 2096-01-02 @weekly'));
  const app = await planner('Board');
  const field = (name: string) =>
    new DOMWrapper(document.querySelector<HTMLInputElement>(`[role=dialog] [aria-label="${name}"]`)!);
  try {
    await app.get('.card .name').trigger('click');
    await field('Repeat interval').setValue('2');
    await field('Monday').setValue(true);
    await field('Wednesday').setValue(true);
    await field('Repeat until').setValue('2096-01-16');
    expect(document.querySelector('[role=dialog]')!.textContent).toContain('2096-01-02 · 2096-01-04 · 2096-01-16');
    await press('Save task');
    expect(files.get('n')!.text).toBe('- [ ] Workshop 2096-01-02 @every:2weeks:on=MO,WE:until=2096-01-16');
    await app.get('.card .name').trigger('click');
    expect(field('Repeat interval').element.value).toBe('2');
    expect(field('Wednesday').element.checked).toBe(true);
    await press('Cancel');
    await app.vm.exportCalendar();
    expect(app.get('[role=alert]').text()).toMatch(/repeat/i);
    expect(send).not.toHaveBeenCalledWith('pickSave', expect.anything());
  } finally {
    app.unmount();
  }
});
it('groups upcoming open tasks under each date once, in time order', async () => {
  const first = shift(today(), 3),
    last = shift(today(), 5);
  files.set('n', {
    id: 'n',
    title: 'Plan',
    tags: [],
    links: [],
    pinned: false,
    modified: 1,
    revision: '1',
    text: `- [ ] Write ${last}\n- [ ] Eat ${first} 13:00\n- [ ] Start ${first} 09:00\n- [x] Done ${last}`,
  });
  const app = await planner();
  const upcoming = app.get('section[aria-label="Upcoming"]');
  expect(upcoming.findAll('h3 time').map((h) => h.attributes('datetime'))).toEqual([first, last]);
  expect(upcoming.findAll('.name').map((b) => b.text())).toEqual(['Start', 'Eat', 'Write']);
  app.unmount();
});

it('requires an explicit reminder-only action after an ambiguous Done', async () => {
  const line = '- [ ] Walk 2026-01-05 15:00';
  files.set('n', {
    id: 'n',
    title: 'Tasks',
    tags: [],
    pinned: false,
    links: [],
    revision: '1',
    modified: 1,
    text: line + '\n' + line,
  });
  saved = [
    {
      id: 'task-1',
      note: 'n',
      state: 'due',
      title: 'Walk',
      date: '2026-01-05',
      time: '15:00',
      zone: 'UTC',
      repeat: 'once',
      laterUntil: null,
      shown: ['2026-01-05'],
    },
  ];
  await check();
  const app = mount(DueList);
  await button(app, 'Done').trigger('click');
  await flushPromises();
  expect(app.get('[role=alert]').text()).toContain('Nothing was ticked');
  expect(saved[0]!.state).toBe('due');
  await button(app, 'End reminder only').trigger('click');
  await flushPromises();
  expect(saved[0]!.state).toBe('done');
  expect(files.get('n')!.revision).toBe('1');
  app.unmount();
});

it('rechecks the calendar preview and will not import the same dates twice', async () => {
  const before = send.getMockImplementation()!;
  send.mockImplementation(async (name, args) => {
    if (name === 'pickFiles') return [{ name: 'times.ics', handle: 'local' }];
    if (name === 'runTool')
      return 'BEGIN:VCALENDAR\nBEGIN:VEVENT\nUID:visit\nSUMMARY:Visit\nDTSTART:20990106\nRRULE:FREQ=DAILY;COUNT=2\nEND:VEVENT\nEND:VCALENDAR';
    return before(name, args);
  });
  const app = await planner();
  const preview = () => (app.vm as unknown as { importCalendar(): Promise<void> }).importCalendar();
  await preview();
  files.set('n', { id: 'n', title: 'Other', tags: [], pinned: false, links: [], revision: '1', modified: 1, text: 'Other' });
  await press('Import 2 tasks');
  expect(files.size).toBe(1);
  expect(document.body.textContent).toContain('preview the calendar again');
  await press('Cancel');
  await preview();
  await press('Import 2 tasks');
  expect(files.size).toBe(2);
  await preview();
  expect(document.body.textContent).toContain('Already in the notebook: 2');
  app.unmount();
});

it('reviews changed occurrences before updating an existing calendar note, with undo and stale-copy protection', async () => {
  const original = 'Words\n- [ ] Visit 2099-01-06 @uid:20990106.visit\n- [ ] Visit 2099-01-07 @uid:20990107.visit\n';
  files.set('n', plan(original));
  const before = send.getMockImplementation()!;
  send.mockImplementation(async (name, args) => {
    if (name === 'pickFiles') return [{ name: 'times.ics', handle: 'local' }];
    if (name === 'runTool')
      return 'BEGIN:VCALENDAR\nBEGIN:VEVENT\nUID:visit\nSUMMARY:Briefing\nDTSTART:20990106\nRRULE:FREQ=DAILY;COUNT=2\nEND:VEVENT\nEND:VCALENDAR';
    return before(name, args);
  });
  const app = await planner();
  const preview = () => (app.vm as unknown as { importCalendar(): Promise<void> }).importCalendar();
  try {
    await preview();
    const review = document.querySelector('[role=dialog]')!;
    expect(review.textContent).toContain('Visit');
    expect(review.textContent).toContain('Briefing');
    expect(count).toBe(0);
    await press('Update existing');
    expect(files.get('n')!.text).toBe(original.replaceAll('Visit', 'Briefing'));
    expect(count).toBe(1);
    await preview();
    expect(document.body.textContent).toContain('Already in the notebook: 2');
    await press('Cancel');
    await button(app, 'Undo').trigger('click');
    await flushPromises();
    expect(files.get('n')!.text).toBe(original);
    await preview();
    files.set('n', { ...plan(original), revision: 'outside' });
    await press('Update existing');
    expect(count).toBe(2);
    expect(document.body.textContent).toContain('preview the calendar again');
  } finally {
    app.unmount();
  }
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
