import { flushPromises, mount } from '@vue/test-utils';
import { beforeEach, expect, it, vi } from 'vitest';
import type { NoteFile } from '@/bindings/NoteFile';
import type { NotebookAsk } from '@/bindings/NotebookAsk';
import type { Reminder } from '@/bindings/Reminder';
import type { RemindersAsk } from '@/bindings/RemindersAsk';
import Planner from '@/notes/board/Planner.vue';
import { today } from '@/notes/board/tasks';
import { alerts } from '@/notes/reminders/schedule';

const { send } = vi.hoisted(() => ({ send: vi.fn() }));
vi.mock('@/lib/bridge', async (original) => ({
  ...(await original<typeof import('@/lib/bridge')>()),
  call: send,
  native: true,
  quietStart: vi.fn(),
}));
let files: Map<string, NoteFile>, saved: Reminder[], count: number;
beforeEach(() => {
  localStorage.clear();
  files = new Map();
  saved = [];
  count = 0;
  alerts.value = [];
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
async function planner() {
  const app = mount(Planner, {
    props: { view: 'Board', search: '', priority: '', beside: false, period: 'Month' },
    attachTo: document.body,
  });
  await flushPromises();
  return app;
}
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
async function press(label: string) {
  const control = [...document.querySelectorAll('button')].find((b) => b.textContent?.trim() === label);
  expect(control, label).toBeDefined();
  control!.click();
  await flushPromises();
}
async function batch(dialog: () => string, pick: (label: string) => boolean) {
  await press('Choose several');
  for (const label of [...document.querySelectorAll<HTMLElement>('[role=dialog] label.choice')]) {
    const box = label.querySelector<HTMLInputElement>('input[type=checkbox]')!;
    if (box.checked !== pick(label.textContent ?? '')) {
      box.click();
      await flushPromises();
    }
  }
  return dialog();
}
const undo = () => [...document.querySelectorAll('button')].find((b) => b.getAttribute('aria-label') === 'Undo task change');

it('applies a reviewed change across several notes as one group, and one Undo restores every note', async () => {
  files.set('n', plan(`- [ ] Walk ${today()}`));
  files.set('other', plan(`- [ ] Write ${today()}`, 'other', 'Other'));
  const app = await planner();
  try {
    await app.get('.card .name').trigger('contextmenu');
    const shown = await batch(
      () => document.querySelector('[role=dialog]')!.textContent ?? '',
      () => true,
    );
    expect(shown).toContain('Plan ·');
    expect(shown).toContain('Other ·');
    await press('Apply 2 changes');
    expect(count).toBe(2);
    expect(files.get('n')!.text).toBe(`- [x] Walk ${today()}`);
    expect(files.get('other')!.text).toBe(`- [x] Write ${today()}`);
    expect(undo()).toBeDefined();
    await undo()!.click();
    await flushPromises();
    expect(count).toBe(4);
    expect(files.get('n')!.text).toBe(`- [ ] Walk ${today()}`);
    expect(files.get('other')!.text).toBe(`- [ ] Write ${today()}`);
    expect(undo()).toBeUndefined();
  } finally {
    app.unmount();
  }
});

it('refuses a group that could move a task alarm and writes nothing', async () => {
  files.set('n', plan(`- [ ] Walk ${today()}`));
  files.set('other', plan(`- [ ] Write ${today()}`, 'other', 'Other'));
  saved = [
    {
      id: 'task-walk',
      note: 'n',
      title: 'Walk',
      date: today(),
      time: null,
      zone: 'UTC',
      repeat: 'once',
      state: 'waiting',
      shown: [],
      laterUntil: null,
    },
  ];
  const app = await planner();
  try {
    await app.get('.card .name').trigger('contextmenu');
    await batch(
      () => '',
      () => true,
    );
    await press('Apply 2 changes');
    expect(count).toBe(0);
    expect(document.querySelector('[role=dialog] [role=alert]')!.textContent).toMatch(/change one task at a time/);
    expect(files.get('n')!.text).toBe(`- [ ] Walk ${today()}`);
    expect(files.get('other')!.text).toBe(`- [ ] Write ${today()}`);
  } finally {
    app.unmount();
  }
});

it('allows a group when every alarm is a line alert that the change provably keeps', async () => {
  const own = '47d57217-d353-46c8-a66c-ad48a85185cb';
  const kept = `- [ ] Keep ${today()} @id:${own}`;
  files.set('n', plan(`${kept}\n- [ ] Walk ${today()}`));
  files.set('other', plan(`- [ ] Write ${today()}`, 'other', 'Other'));
  saved = [
    {
      id: 'task-line-' + own,
      note: 'n',
      title: 'Keep',
      date: today(),
      time: null,
      zone: 'UTC',
      repeat: 'once',
      state: 'waiting',
      shown: [],
      laterUntil: null,
    },
  ];
  const app = await planner();
  try {
    await app.get('.card .name').trigger('contextmenu');
    await batch(
      () => '',
      (label) => !label.includes('Keep'),
    );
    await press('Apply 2 changes');
    expect(count).toBe(2);
    expect(files.get('n')!.text).toBe(`${kept}\n- [x] Walk ${today()}`);
    expect(saved[0]!.id).toBe('task-line-' + own);
    expect(undo()).toBeDefined();
  } finally {
    app.unmount();
  }
});

it('refuses a group Undo when one note changed since the group was applied', async () => {
  files.set('n', plan(`- [ ] Walk ${today()}`));
  files.set('other', plan(`- [ ] Write ${today()}`, 'other', 'Other'));
  const app = await planner();
  try {
    await app.get('.card .name').trigger('contextmenu');
    await batch(
      () => '',
      () => true,
    );
    await press('Apply 2 changes');
    expect(count).toBe(2);
    files.set('other', { ...plan(`- [ ] Write ${today()}!`, 'other', 'Other'), revision: 'outside' });
    await undo()!.click();
    await flushPromises();
    expect(count).toBe(2);
    expect(files.get('n')!.text).toBe(`- [x] Walk ${today()}`);
    expect(app.text()).toMatch(/This note has changed/);
  } finally {
    app.unmount();
  }
});
