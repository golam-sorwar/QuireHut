import { flushPromises, mount, type VueWrapper } from '@vue/test-utils';
import { defineComponent, h } from 'vue';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { NoteFile } from '@/bindings/NoteFile';
import type { NotebookAsk } from '@/bindings/NotebookAsk';
import type { Reminder } from '@/bindings/Reminder';
import type { RemindersAsk } from '@/bindings/RemindersAsk';
import { Lines } from '@/lib/markdown/text';
import Planner from '@/notes/board/Planner.vue';
import { readTasks, shift, today, update } from '@/notes/board/tasks';
import { useDraft } from '@/notes/notebook';
import { alerts, check, firstTimed, saveReminder } from '@/notes/reminders/schedule';
import { editTaskReminder, finishBoth, matchTasks } from '@/notes/reminders/tasks';
import { tickTasks } from '@/notes/write/ticks';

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
let app: VueWrapper | undefined;
afterEach(() => {
  app?.unmount();
  app = undefined;
  document.body.replaceChildren();
});
const note = (text: string, more: Partial<NoteFile> = {}): NoteFile => ({
  id: 'n',
  title: 'Tasks',
  text,
  tags: [],
  links: [],
  pinned: false,
  modified: 1,
  revision: '1',
  ...more,
});
const alert = (id: string, title: string, date: string, more: Partial<Reminder> = {}): Reminder => ({
  id: 'task-' + id,
  title,
  date,
  time: '15:00',
  zone: 'UTC',
  repeat: 'once',
  note: 'n',
  state: 'waiting',
  laterUntil: null,
  shown: [],
  ...more,
});
const brief = () => saved.map((r) => [r.id.slice(5), r.date, r.state].join(' ')).sort();
async function planner() {
  app = mount(Planner, {
    props: { view: 'Today', search: '', priority: '', beside: false, period: 'Month' },
    attachTo: document.body,
  });
  await flushPromises();
  return app.vm as unknown as { undo(): Promise<unknown>; redo(): Promise<unknown> };
}
const click = async (name: string) => {
  await app!
    .findAll('button')
    .find((b) => b.text() === name || b.attributes('aria-label') === name)!
    .trigger('click');
  await flushPromises();
};

describe('alerts of tasks with the same title', () => {
  const two = '- [ ] Call mum 2099-01-05 15:00\n- [ ] Call mum 2099-01-12 15:00\n';
  beforeEach(async () => {
    saved = [alert('1', 'Call mum', '2099-01-05'), alert('2', 'Call mum', '2099-01-12')];
    await check();
  });
  it.each([
    ['moving the second', two.replace('01-12', '01-20'), ['1 2099-01-05 waiting', '2 2099-01-20 waiting']],
    ['moving the first behind it', two.replace('01-05', '01-20'), ['1 2099-01-20 waiting', '2 2099-01-12 waiting']],
    ['ticking the first', two.replace('[ ]', '[x]'), ['1 2099-01-05 done', '2 2099-01-12 waiting']],
    ['deleting the first', two.split('\n')[1]!, ['1 2099-01-05 waiting', '2 2099-01-12 waiting']],
    [
      'ticking the first and moving the second',
      two.replace('[ ]', '[x]').replace('01-12', '01-20'),
      ['1 2099-01-05 done', '2 2099-01-20 waiting'],
    ],
    ['a new line above them', '- [ ] Call mum 2099-01-01 15:00\n' + two, ['1 2099-01-05 waiting', '2 2099-01-12 waiting']],
  ])('%s leaves the other one alone', async (_, text, want) => {
    await matchTasks(note(text), { before: note(two) });
    expect(brief()).toEqual(want);
  });
  it('recognises exact dates without a previous version but never adopts a replacement by elimination', async () => {
    await matchTasks(note(two.replace('01-12', '01-20')));
    expect(brief()).toEqual(['1 2099-01-05 waiting', '2 2099-01-12 waiting']);
    await matchTasks(note(two.replace('[ ]', '[x]').replace('01-12', '01-20')));
    expect(brief()).toEqual(['1 2099-01-05 done', '2 2099-01-12 waiting']);
  });
  it('Done on an alert ticks its own line', async () => {
    files.set('n', note('- [ ] Call mum 2099-01-12 15:00\n- [ ] Call mum 2026-01-05 15:00\n'));
    saved = [alert('1', 'Call mum', '2099-01-12'), alert('2', 'Call mum', '2026-01-05', { state: 'due', shown: ['2026-01-05'] })];
    await check();
    await finishBoth(alerts.value.find((r) => r.id === 'task-2')!);
    expect(files.get('n')!.text).toBe('- [ ] Call mum 2099-01-12 15:00\n- [x] Call mum 2026-01-05 15:00\n');
    expect(brief()).toEqual(['1 2099-01-12 waiting', '2 2026-01-05 done']);
  });
  it.each([
    ['two different dates', two],
    ['one other date', '- [ ] Call mum 2099-01-05 15:00'],
    ['two exact matches', '- [ ] Call mum 2026-01-05 15:00\n- [ ] Call mum 2026-01-05 15:00'],
    ['a checked and unchecked copy', '- [x] Call mum 2026-01-05 15:00\n- [ ] Call mum 2026-01-05 15:00'],
    ['a different repeat', '- [ ] Call mum 2026-01-05 15:00 @daily'],
  ])('Done leaves both the checklist and the alert for review with %s', async (_, text) => {
    files.set('n', note(text, { revision: 'external' }));
    saved = [alert('1', 'Call mum', '2026-01-05', { state: 'due', shown: ['2026-01-05'] })];
    await check();
    await expect(finishBoth(alerts.value[0]!)).rejects.toThrow(/review/i);
    expect(files.get('n')).toMatchObject({ text, revision: 'external' });
    expect(brief()).toEqual(['1 2026-01-05 due']);
  });
  it('does not complete or move an alert by title after an external change', async () => {
    saved = [alert('1', 'Call mum', '2099-01-05')];
    await check();
    await matchTasks(note('- [x] Call mum 2099-01-12 15:00'));
    await matchTasks(note('- [ ] Call mum 2099-01-12 15:00'));
    expect(brief()).toEqual(['1 2099-01-05 waiting']);
  });
  it('does not dismiss an alert when the note cannot be read', async () => {
    await expect(finishBoth(alerts.value[0]!)).rejects.toThrow();
    expect(brief()).toEqual(['1 2099-01-05 waiting', '2 2099-01-12 waiting']);
  });
  it('refuses a reminder edit that would make two older tasks indistinguishable', async () => {
    files.set('n', note(two));
    await expect(editTaskReminder({ ...alerts.value[0]!, date: '2099-01-12' }, '1')).rejects.toThrow(/review/i);
    expect(brief()).toEqual(['1 2099-01-05 waiting', '2 2099-01-12 waiting']);
    expect(files.get('n')!.text).toBe(two);
  });
  it('a line that gets another title keeps its alert', async () => {
    await matchTasks(note(two.replace('mum', 'dad')), { before: note(two) });
    expect(saved.find((r) => r.id === 'task-1')).toMatchObject({ title: 'Call dad', date: '2099-01-05' });
    expect(saved.find((r) => r.id === 'task-2')).toMatchObject({ title: 'Call mum', date: '2099-01-12' });
  });
});

describe('a reminder with a task id', () => {
  const id = '40000000-1111-4499-8511-000000000002';
  const line = `- [ ] Walk 2099-01-05 15:00 @id:${id}`;
  beforeEach(async () => {
    saved = [alert('line-' + id, 'Walk', '2099-01-05')];
    await check();
  });
  it('rechecks the revision before matching an external edit or saving a dialog', async () => {
    files.set('n', note(line, { revision: 'new' }));
    await matchTasks(note(line.replace('[ ]', '[x]')), { external: true });
    const edit = { ...alerts.value[0]!, title: 'Meet', time: '13:00', zone: 'Europe/Dublin' };
    await expect(editTaskReminder(edit, 'old')).rejects.toThrow(/review/i);
    expect(saved[0]).toMatchObject({ state: 'waiting', title: 'Walk' });
    expect(files.get('n')!.text).toBe(line);
    await editTaskReminder(edit, 'new');
    expect(files.get('n')!.text).toBe(line.replace('Walk', 'Meet').replace('15:00', '13:00'));
    expect(saved[0]).toMatchObject({ title: 'Meet', time: '13:00', zone: 'Europe/Dublin' });
  });
  it('finishes the latest due repeat after sleep without ringing again for each missed date', async () => {
    const start = shift(today(), -8);
    files.set('n', note(line.replace('2099-01-05', start) + ' @daily'));
    saved = [alert('line-' + id, 'Walk', start, { repeat: 'daily' })];
    await check();
    const latest = saved[0]!.shown.at(-1)!;
    await finishBoth(alerts.value[0]!);
    expect(saved[0]).toMatchObject({ date: shift(latest, 1), state: 'waiting' });
    expect(readTasks(files.get('n')!).map((t) => t.date)).toEqual([start, shift(latest, 1)]);
  });
  it('keeps a limited task rule through an alert edit and stops the alert at the last tick', async () => {
    const marked = line + ' @every:2days:until=2099-01-07';
    files.set('n', note(marked));
    await editTaskReminder({ ...alerts.value[0]!, time: '16:00' }, '1');
    expect(files.get('n')!.text).toContain('@every:2days:until=2099-01-07');
    await finishBoth(alerts.value[0]!);
    expect(saved).toMatchObject([{ state: 'waiting', date: '2099-01-07', time: '16:00', repeat: 'once' }]);
    await finishBoth(alerts.value[0]!);
    expect(saved).toMatchObject([{ state: 'done', repeat: 'once' }]);
    expect(readTasks(files.get('n')!).map((t) => t.column)).toEqual(['Done', 'Done']);
  });
  it('does not apply an old Done to either copy of a custom series', async () => {
    const marked = line + ' @every:2days:done';
    files.set('n', note(marked + '\n' + marked));
    await expect(finishBoth(alerts.value[0]!)).rejects.toThrow(/review/i);
    expect(count).toBe(0);
  });
  it('advances a delayed interval alert once past the missed days without changing the original rhythm', async () => {
    vi.useFakeTimers();
    try {
      vi.setSystemTime(new Date('2028-03-01T16:00:00Z'));
      const start = '2028-02-20';
      files.set('n', note(line.replace('2099-01-05', start) + ' @every:3days'));
      saved = [alert('line-' + id, 'Walk', start)];
      await check();
      await finishBoth(alerts.value[0]!);
      expect(saved).toMatchObject([{ date: '2028-03-03', state: 'waiting' }]);
      expect(readTasks(files.get('n')!).map((t) => t.date)).toEqual([start, '2028-03-03']);
    } finally {
      vi.useRealTimers();
    }
  });
  it('follows a rename, move and date change without taking another task of the old name', async () => {
    const edited = note(`- [ ] Walk 2099-01-05 15:00\nWords\n- [ ] Run 2099-02-02 16:00 @id:${id}`, { revision: 'external' });
    files.set('n', edited);
    await matchTasks(edited);
    expect(saved[0]).toMatchObject({ title: 'Run', date: '2099-02-02', time: '16:00' });
    await finishBoth(alerts.value[0]!);
    expect(files.get('n')!.text).toBe(edited.text.replace('[ ] Run', '[x] Run'));
    expect(saved[0]!.state).toBe('done');
  });
  it.each([line + '\n' + line, line + '\n' + line.replace('Walk', 'Run'), line.split(' @')[0]!, line.replace('@id:', '@after:')])(
    'refuses a missing or copied id: %s',
    async (text) => {
      const edited = note(text);
      files.set('n', edited);
      await matchTasks(edited);
      await expect(finishBoth(alerts.value[0]!)).rejects.toThrow(/review/i);
      expect(files.get('n')).toEqual(edited);
      expect(saved[0]).toMatchObject({ title: 'Walk', state: 'waiting' });
    },
  );
  it('preserves both ids on a rewrite and only finishes the task with its own reminder id', async () => {
    const after = '40000000-1111-4499-8511-000000000003';
    const n = note(line.replace('Walk', `Walk @after:${after}`) + `\n- [ ] Walk @id:${after}`);
    const task = readTasks(n)[0]!;
    expect(task).toMatchObject({ taskId: id, title: 'Walk', after });
    expect(update(n, task, { time: '16:00' }).text).toBe(n.text.replace('15:00', '16:00'));
    files.set('n', n);
    await finishBoth(alerts.value[0]!);
    expect(files.get('n')!.text).toBe(n.text.replace('[ ]', '[x]'));
  });
});

describe('a line that is written anew while its alert waits', () => {
  const line = '- [ ] Call mum 2099-01-05 15:00',
    around = (s: string) => `Words\n${s}\n- [ ] Post 2099-02-01 09:00\n`;
  /** Saves these texts of the line one after the other, as the note does at each pause. */
  const through = async (...texts: string[]) => {
    for (let i = 1; i < texts.length; i++) await matchTasks(note(around(texts[i]!)), { before: note(around(texts[i - 1]!)) });
  };
  beforeEach(async () => {
    saved = [alert('1', 'Call mum', '2099-01-05'), alert('2', 'Post', '2099-02-01', { time: '09:00' })];
    await check();
  });
  const first = () => saved.find((r) => r.id === 'task-1');
  it('rests while there is no date, and rings for the next one', async () => {
    await through(line, '- [ ] Call mum');
    expect(first()).toMatchObject({ state: 'done', title: 'Call mum' });
    await through('- [ ] Call mum', '- [ ] Call mum 2099-01-06 15:00');
    expect(first()).toMatchObject({ state: 'waiting', date: '2099-01-06', time: '15:00', laterUntil: null });
    expect(saved).toHaveLength(2);
    expect(saved.find((r) => r.id === 'task-2')).toMatchObject({ state: 'waiting', date: '2099-02-01' });
  });
  it('rings again for the same date, also after a restart and when the task was named anew meanwhile', async () => {
    await through(line, '- [ ] Call mum');
    alerts.value = [];
    await check();
    await through('- [ ] Call mum', '- [ ] Call grandmother', '- [ ] Call grandmother 2099-01-05 15:00');
    expect(first()).toMatchObject({ state: 'waiting', title: 'Call grandmother', date: '2099-01-05', laterUntil: null });
  });
  it('rests for good when nothing else is written, or the task is ticked', async () => {
    await through(line, '- [ ] Call mum', '- [x] Call mum');
    expect(first()!.state).toBe('done');
    // Another task with its title was there all the time, with a date nobody asked to be reminded of.
    const two = '- [ ] Call mum\n- [ ] Call mum 2099-03-01';
    await through(two, two + ' ');
    expect(first()!.state).toBe('done');
  });
  it.each([
    ['nine written out', '09:00', ' 09:00', ''],
    ['nine left out', null, '', ' 09:00'],
  ])('rings again for the same day with %s before', async (_, time, was, is) => {
    saved = [alert('1', 'Call mum', '2099-01-05', { time })];
    await check();
    await through('- [ ] Call mum 2099-01-05' + was, '- [ ] Call mum', '- [ ] Call mum 2099-01-05' + is);
    expect(first()).toMatchObject({ state: 'waiting', time: time ? null : '09:00', laterUntil: null });
  });
  it('does not wake for another task of that name after its own line was ticked or deleted', async () => {
    const other = '- [ ] Call mum 2099-01-06 15:00';
    await through(line, '- [ ] Call mum', '- [x] Call mum', '- [x] Call mum\n' + other);
    expect(first()!.state).toBe('done');
    // Opened again and with a date it is the same task as before.
    await through('- [x] Call mum\n' + other, '- [ ] Call mum\n' + other, '- [ ] Call mum 2099-01-07 15:00\n' + other);
    expect(first()).toMatchObject({ state: 'waiting', date: '2099-01-07' });
    await through('- [ ] Call mum 2099-01-07 15:00', '- [ ] Call mum', '', other);
    expect(first()!.state).toBe('done');
  });
  it('does not wake one that was finished', async () => {
    saved = [alert('1', 'Call mum', '2099-01-05', { state: 'done' })];
    await check();
    await through('- [ ] Call mum', '- [ ] Call mum 2099-01-06 15:00');
    expect(brief()).toEqual(['1 2099-01-05 done']);
  });
  it('goes with a title and a date that change in one save', async () => {
    await through(line, '- [ ] Call mum now 2099-01-06 16:00');
    expect(first()).toMatchObject({ state: 'waiting', title: 'Call mum now', date: '2099-01-06', time: '16:00' });
    // One that went and another somewhere else are two tasks.
    const [before, after] = ['- [ ] Call mum now 2099-01-06 16:00\n\nmore\n', '\nmore\n- [ ] Buy milk 2099-01-09 10:00\n\n'];
    await matchTasks(note(after), { before: note(before) });
    expect(first()).toMatchObject({ title: 'Call mum now', date: '2099-01-06' });
  });
  it('is right at the end wherever the person pauses while writing', async () => {
    // Every letter goes and comes one by one.
    const bare = '- [ ] Call mum';
    const steps: string[] = [];
    for (let n = line.length; n >= bare.length; n--) steps.push(line.slice(0, n));
    const next = '- [ ] Call mum 2099-01-16 17:30';
    for (let n = bare.length + 1; n <= next.length; n++) steps.push(next.slice(0, n));
    let seed = 7;
    const random = () => (seed = (seed * 1103515245 + 12345) % 2147483648) / 2147483648;
    const wrong: string[][] = [];
    for (let round = 0; round < 60; round++) {
      saved = [alert('1', 'Call mum', '2099-01-05'), alert('2', 'Post', '2099-02-01', { time: '09:00' })];
      await check();
      const share = round / 60;
      const pauses = steps.filter((_, i) => i === 0 || i === steps.length - 1 || random() < share);
      await through(...pauses);
      const r = first()!;
      if ([r.state, r.title, r.date, r.time].join() !== 'waiting,Call mum,2099-01-16,17:30')
        wrong.push([r.state, r.date, ...pauses]);
    }
    expect(wrong[0]).toBeUndefined();
  });
});

describe('a tick that is taken back', () => {
  const day = shift(today(), 1);
  it('brings the alert back with Undo, and ends it again with Redo', async () => {
    files.set('n', note(`- [ ] Walk ${day} 15:00\n`));
    saved = [alert('1', 'Walk', day)];
    await check();
    const board = await planner();
    await click('Done · Walk');
    await vi.waitFor(() => expect(brief()).toEqual([`1 ${day} done`]));
    await board.undo();
    await vi.waitFor(() => expect(brief()).toEqual([`1 ${day} waiting`]));
    await board.redo();
    await vi.waitFor(() => expect(brief()).toEqual([`1 ${day} done`]));
  });
  it('brings the alert back when the box is opened in the text, and one that rang is due again', async () => {
    saved = [alert('1', 'Walk', '2026-01-05', { state: 'done', shown: ['2026-01-05'] })];
    await check();
    await matchTasks(note('- [ ] Walk 2026-01-05 15:00'), { before: note('- [x] Walk 2026-01-05 15:00') });
    expect(brief()).toEqual(['1 2026-01-05 due']);
  });
  it('leaves an alert that was ended long ago alone while the note is changed', async () => {
    saved = [alert('1', 'Walk', '2026-01-05', { state: 'done' })];
    await check();
    await matchTasks(note('- [ ] Walk 2026-01-05 15:00\nmore'), { before: note('- [ ] Walk 2026-01-05 15:00') });
    expect(brief()).toEqual(['1 2026-01-05 done']);
  });
  it('takes the reminder of an added task back with it', async () => {
    files.set('n', note('- [ ] Old\n'));
    const board = await planner();
    await app!.get('input[aria-label="Add a task in one line"]').setValue('Call Aoife tomorrow at 3');
    await click('Add');
    await vi.waitFor(() => expect(saved).toHaveLength(1));
    await board.undo();
    expect(files.get('n')!.text).toBe('- [ ] Old\n');
    await vi.waitFor(() => expect(saved[0]!.state).toBe('done'));
    await board.redo();
    await vi.waitFor(() => expect(brief()[0]).toMatch(/waiting$/));
    expect(saved).toHaveLength(1);
  });
});

describe('a task that repeats', () => {
  const [open, done] = ['- [ ] Bins 2099-01-05 15:00 @weekly', '- [x] Bins 2099-01-05 15:00 @weekly'],
    next = '- [ ] Bins 2099-01-12 15:00 @weekly';
  beforeEach(async () => {
    saved = [alert('1', 'Bins', '2099-01-05', { repeat: 'weekly' })];
    await check();
  });
  it('gets its next date from a tick in the text, and gives it back', async () => {
    for (const end of ['\n', '\r\n']) {
      const text = ['Words', open, 'After'].join(end),
        l = new Lines(text),
        at = text.indexOf('Bins');
      l.apply(tickTasks(l, at)!.edits);
      expect(l.all()).toBe(['Words', done, next, 'After'].join(end));
      await matchTasks(note(l.all()), { before: note(text) });
      expect(saved[0]).toMatchObject({ date: '2099-01-12', state: 'waiting', repeat: 'weekly' });
      const ticked = l.all();
      l.apply(tickTasks(l, at)!.edits);
      expect(l.all()).toBe(text);
      await matchTasks(note(text), { before: note(ticked) });
      expect(saved[0]).toMatchObject({ date: '2099-01-05', state: 'waiting', repeat: 'weekly' });
    }
  });
  it('does the same on the board', () => {
    const before = note(open + '\n'),
      ticked = update(before, readTasks(before)[0]!, { column: 'Done' });
    expect(ticked.text).toBe([done, next, ''].join('\n'));
    expect(update(ticked, readTasks(ticked)[0]!, { column: 'To do' }).text).toBe(before.text);
    // A next one that somebody changed is theirs.
    const changed = { ...ticked, text: ticked.text.replace('01-12', '01-13') };
    expect(update(changed, readTasks(changed)[0]!, { column: 'To do' }).text).toBe(changed.text.replace('[x]', '[ ]'));
  });
  it('ticks several lines at once', () => {
    const l = new Lines(['- [ ] a', open, '- [x] b'].join('\n')),
      c = tickTasks(l, 0, l.length)!;
    l.apply(c.edits);
    expect(l.all()).toBe(['- [x] a', done, next, '- [x] b'].join('\n'));
    expect(c.selection).toEqual({ start: 0, end: l.length });
  });
  it('goes on when only the sign was written by hand', async () => {
    await matchTasks(note(done), { before: note(open) });
    expect(saved[0]).toMatchObject({ date: '2099-01-12', state: 'waiting', repeat: 'weekly' });
  });
});

it('keeps an alert with its note when that gets an id of its own', async () => {
  const old = 'a'.repeat(32),
    own = 'b'.repeat(32);
  files.set(old, note('- [ ] Walk 2099-01-05 15:00', { id: old, revision: 'import-1' }));
  saved = [alert('1', 'Walk', '2099-01-05', { note: old })];
  await check();
  const before = send.getMockImplementation()!;
  send.mockImplementation(async (name: string, arg: { ask: NotebookAsk }) => {
    if (name === 'notebook' && arg.ask.act === 'save') {
      files.delete(old);
      return before(name, { ask: { ...arg.ask, note: { ...arg.ask.note, id: own } } });
    }
    return before(name, arg);
  });
  const board = await planner();
  await click('Done · Walk');
  await vi.waitFor(() => expect(saved[0]).toMatchObject({ note: own, state: 'done' }));
  expect(app!.text()).not.toContain('Saved as a new note');
  await board.undo();
  await vi.waitFor(() => expect(saved[0]).toMatchObject({ note: own, state: 'waiting' }));
  // A dialog that was opened before still knows the first id.
  await saveReminder(alert('2', 'Else', '2099-01-06', { note: old }));
  expect(saved.at(-1)).toMatchObject({ title: 'Else', note: own });
});

it('asks about words that were written while the changed file was being opened', async () => {
  let release = () => {},
    slow = false,
    count = 0;
  const before = send.getMockImplementation()!;
  send.mockImplementation(async (name: string, arg: { ask: { act: string; text: string } }) => {
    if (name !== 'markdown') return before(name, arg);
    const frame = { state: { lineEnd: '\n' }, parts: [], headings: [], diagnostics: [], meta: [] };
    if (arg.ask.act !== 'new') return { answer: { type: 'frame', data: frame }, saved: true };
    if (slow) await new Promise<void>((r) => (release = r));
    return { session: 's' + ++count, name: 'Note.md', text: arg.ask.text, frame };
  });
  files.set('n', note('One\n'));
  let draft!: ReturnType<typeof useDraft>;
  app = mount(
    defineComponent(() => {
      draft = useDraft('t', () => {});
      return () => h('i');
    }),
  );
  await draft.edit(files.get('n'));
  files.set('n', note('One from outside\n', { revision: '2' }));
  slow = true;
  const looking = draft.look();
  await flushPromises();
  draft.desk.value!.edit({ edits: [{ range: { start: 3, end: 3 }, text: ' typed' }], selection: { start: 9, end: 9 } });
  release();
  await looking;
  expect(draft.desk.value!.lines.all()).toBe('One typed\n');
  expect(draft.theirs.value?.text).toBe('One from outside\n');
});
