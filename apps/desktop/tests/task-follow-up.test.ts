import { enableAutoUnmount, flushPromises, mount } from '@vue/test-utils';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import type { NoteFile } from '@/bindings/NoteFile';
import type { OpenedFile } from '@/bindings/OpenedFile';
import type { Reminder } from '@/bindings/Reminder';
import AddToNote from '@/notes/links/AddToNote.vue';
import { reminderInput } from '@/lib/sendTo/route';
import { followLine, followUps } from '@/notes/links/followUp';
import { decodeLink } from '@/notes/links/place';
import NoteReminder from '@/notes/reminders/NoteReminder.vue';
import { alerts } from '@/notes/reminders/schedule';
import { readTasks } from '@/notes/board/tasks';
import { writeCalendar } from '@/notes/calendar/ics';

const { call, openReminder } = vi.hoisted(() => ({ call: vi.fn(), openReminder: vi.fn() }));
vi.mock('@/lib/bridge', async (real) => ({ ...(await real<typeof import('@/lib/bridge')>()), call }));
vi.mock('@/lib/store', async (real) => ({ ...(await real<typeof import('@/lib/store')>()), openReminder }));
enableAutoUnmount(afterEach);

const file = { name: 'orders.csv', handle: 'h', revision: 'r', bytes: 1, error: null, info: null } as OpenedFile;
const table = '| Order | Problem |\n| --- | --- |\n| 17 | Late since 2026-01-02 |\n| 18 | @daily missing |';
let notes: NoteFile[], reminders: Reminder[], writes: number;
beforeEach(() => {
  notes = [];
  reminders = [];
  writes = 0;
  alerts.value = [];
  openReminder.mockReset();
  call.mockReset().mockImplementation(async (name: string, { ask }) => {
    if (name === 'linkFile') return 'a'.repeat(32);
    if (name === 'reminders') {
      if (ask.act === 'list') return structuredClone(reminders);
      const r = JSON.parse(JSON.stringify(ask.reminder));
      reminders = [...reminders.filter((x) => x.id !== r.id), r];
      return r;
    }
    if (ask.act === 'list') return { notes: notes.map((n) => ({ ...n, text: '' })), deleted: [] };
    if (ask.act === 'readMany') return notes.filter((n) => ask.ids.includes(n.id));
    if (ask.act === 'read') return notes.find((n) => n.id === ask.id);
    if (ask.act === 'save') {
      writes++;
      const saved = { ...ask.note, id: ask.note.id || 'n' + writes, revision: 'r' + writes };
      notes = [saved, ...notes.filter((n) => n.id !== saved.id)];
      return saved;
    }
    return null;
  });
});
async function dialog(body = table, onAdded?: (note: NoteFile, key?: string) => void) {
  // Each call stands for a program that was started again: nothing is known but the saved notes.
  const app = mount(AddToNote, {
    props: { file, sheet: 'orders.csv', cells: 'A1:B3', body: async () => body, onAdded },
    global: { stubs: { teleport: true } },
    attachTo: document.body,
  });
  app.vm.start();
  await flushPromises();
  await app
    .findAll('label')
    .find((l) => l.text().includes('Make tasks'))!
    .get('input')
    .setValue(true);
  await flushPromises();
  return app;
}
const allTasks = () => notes.flatMap(readTasks);

it('makes one task for each chosen row, linked to its place, and never a second one', async () => {
  let app = await dialog();
  expect(app.findAll('.tasks label')).toHaveLength(2);
  await app.get('input[type=date]').setValue('2099-05-04');
  await app.get('input[type=time]').setValue('10:30');
  await app.get('form').trigger('submit');
  await flushPromises();
  const [first, second] = allTasks();
  // Words of the file never become the date or a rule of the task.
  expect(first).toMatchObject({ title: '17 · Late since 2026/01/02', date: '2099-05-04', time: '10:30', repeat: 'once' });
  expect(second).toMatchObject({ title: '18 · daily missing', repeat: 'once' });
  expect(first!.place).toBe(decodeLink(notes[0]!.links[0]!)!.key);
  expect(reminders).toHaveLength(2);
  app.unmount();

  app = await dialog();
  expect(app.text()).toContain('Already linked in');
  expect(app.text()).toContain('Nothing is added a second time');
  await app.get('form').trigger('submit');
  await flushPromises();
  expect(writes).toBe(1);
  expect(openReminder).toHaveBeenLastCalledWith(notes[0]!.id);
  app.unmount();

  // One more row brings one more task, into the same note and with the same link.
  app = await dialog(table + '\n| 19 | Wrong size |');
  await app.get('form').trigger('submit');
  await flushPromises();
  expect(notes).toHaveLength(1);
  expect(notes[0]!.links).toHaveLength(1);
  expect(allTasks().map((t) => t.title)).toEqual([first!.title, second!.title, '19 · Wrong size']);
  // A calendar file has each of them once, with the id that a later file has too.
  const ics = writeCalendar(allTasks());
  expect(ics.match(/BEGIN:VEVENT/g)).toHaveLength(2);
  expect(ics).toContain('UID:' + first!.taskId);
  expect(ics).not.toContain('QuireHut');
});

it('asks for no reminder of the place when its tasks ring already', async () => {
  const ask = (note: NoteFile, key?: string) => (reminderInput.value = { id: note.id, key });
  let app = await dialog(table, ask);
  await app.get('input[type=date]').setValue('2099-05-04');
  await app.get('input[type=time]').setValue('10:30');
  await app.get('form').trigger('submit');
  await flushPromises();
  expect(reminders).toHaveLength(2);
  expect(reminderInput.value).toBeUndefined();
  app.unmount();

  app = await dialog(table, ask);
  await app.get('form').trigger('submit');
  await flushPromises();
  expect(reminderInput.value).toBeUndefined();
  app.unmount();

  // Without a time nothing rings yet, so the question stays.
  notes = [];
  reminders = [];
  alerts.value = [];
  app = await dialog(table, ask);
  await app.get('form').trigger('submit');
  await flushPromises();
  expect(reminderInput.value).toMatchObject({ id: notes[0]!.id });
  reminderInput.value = undefined;
});

it('tells rows, sheets and files apart and refuses words that would change the task', () => {
  const at = { name: 'a.csv', sheet: 'S' };
  const ids = [
    followUps(table, at, true),
    followUps(table, { ...at, sheet: 'T' }, true),
    followUps(table, { name: 'b.csv' }, true),
  ];
  expect(new Set(ids.flat().map((t) => t.id)).size).toBe(6);
  expect(followUps(table, at, false)).toHaveLength(3);
  expect(followUps('Ask Anna\nabout the hall', at, true)).toMatchObject([{ title: 'Ask Anna about the hall' }]);
  expect(followUps('| | |\n| --- | --- |\n| | |', at, true)).toEqual([]);
  expect(followLine({ id: ids[0]![0]!.id, title: 'Call' }, '', '')).toMatch(/^- \[ \] Call @id:[0-9a-f-]{36}$/);
});

it('changes the reminder of a place instead of adding a second one', async () => {
  const key = '47d57217-d353-46c8-a66c-ad48a85185cb';
  const link = JSON.stringify({ version: 1, key, id: 'a'.repeat(32), name: 'orders.csv' });
  const note = { id: 'n', title: 'Orders', text: '', tags: [], pinned: false, links: [link], revision: 'r', modified: 0 };
  const app = mount(NoteReminder, { props: { note, save: async () => true }, attachTo: document.body });
  const send = async () => {
    await app.vm.open(key, 'Order 17');
    await flushPromises();
    document.querySelector('form')!.dispatchEvent(new Event('submit'));
    await flushPromises();
  };
  await send();
  await send();
  expect(reminders).toHaveLength(1);
  expect(reminders[0]).toMatchObject({ title: 'Order 17', place: key });
});
