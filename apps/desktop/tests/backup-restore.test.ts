import { enableAutoUnmount, flushPromises, mount } from '@vue/test-utils';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { stoppedRestore } from '@/notes/notebook';
import RestoreNotes from '@/notes/share/RestoreNotes.vue';
import TwoVersions from '@/notes/share/TwoVersions.vue';

const call = vi.hoisted(() => vi.fn());
vi.mock('@/lib/bridge', async (real) => ({ ...(await real<typeof import('@/lib/bridge')>()), call }));
const { AppError } = await import('@/lib/bridge');
const { default: NotesView } = await import('@/views/NotesView.vue');
enableAutoUnmount(afterEach);

const entry = (name: string, state: string, kind = 'note') => ({ name, kind, bytes: 1, digest: 'd', state });
const asked: Record<string, unknown>[] = [];
let stale = false;
beforeEach(() => {
  asked.length = 0;
  stale = false;
  call.mockReset().mockImplementation(async (name: string, args: { ask?: Record<string, unknown> }) => {
    if (name === 'pickFiles') return [{ handle: 'zip', name: 'Notes.zip' }];
    if (name === 'reminders') return [];
    if (name !== 'notebook') return null;
    asked.push(args.ask!);
    switch (args.ask!.act) {
      case 'previewRestore':
        return {
          token: 'plan',
          entries: [
            entry('New.md', 'new'),
            entry('Same.md', 'same'),
            entry('One.md', 'conflict'),
            entry('Two.md', 'conflict'),
            entry('reminders.json', 'conflict', 'reminders'),
          ],
          unread: 0,
          missing: 1,
          leftOut: 2,
        };
      case 'restoreBackup':
        if (stale) throw new AppError({ code: 'inputChanged' });
        return { token: 'done', count: { notes: 3, files: 0, both: 1, reminders: 1 }, remindersFailed: false };
      case 'undoRestore':
        return { remindersLeft: 2 };
      default:
        return null;
    }
  });
});
const page = () => document.body;
const press = async (label: string) => {
  const button = [...page().querySelectorAll('button')].find((b) => b.textContent!.trim() === label);
  if (!button) throw new Error('No button ' + label + ' in ' + page().textContent);
  button.click();
  await flushPromises();
};
const acts = () => asked.map((a) => a.act);

it('shows what a backup changes, keeps both unless told otherwise, and offers one undo', async () => {
  const app = mount(RestoreNotes, { props: { book: 'k', save: async () => true }, attachTo: document.body });
  app.vm.open();
  await flushPromises();
  await press('Choose a ZIP…');
  expect(page().textContent).toContain('1 to add · 1 already here · 3 different');
  expect(page().textContent).toContain('2 files in the ZIP cannot be used');
  const boxes = [...page().querySelectorAll('select')].filter((s) => s.getAttribute('aria-label') !== 'For all');
  expect(boxes.map((b) => b.value)).toEqual(['keepBoth', 'keepBoth', 'keepBoth']);
  expect(acts()).toEqual(['previewRestore']);
  boxes[1]!.value = 'useBackup';
  boxes[1]!.dispatchEvent(new Event('change'));
  await press('Restore');
  expect(asked.at(-1)).toEqual({
    act: 'restoreBackup',
    token: 'plan',
    choices: { 'One.md': 'keepBoth', 'Two.md': 'useBackup', 'reminders.json': 'keepBoth' },
  });
  expect(page().textContent).toContain('Restored 3 notes, 0 other files, 1 reminder. Kept both versions of 1.');
  expect(app.emitted('changed')).toHaveLength(1);
  await press('Undo restore');
  await press('Take back the restore');
  expect(asked.at(-1)).toEqual({ act: 'undoRestore', token: 'done' });
  expect(app.vm.batch).toBeUndefined();
  expect(page().textContent).toContain('as it was before, except for 2 reminders that changed since the restore and stayed.');
});

it('says what became of a restore that was stopped, and lets a person try again', async () => {
  let restore: object | undefined = { state: 'waiting', count: 2 };
  call.mockImplementation(async (name: string, { ask }: { ask?: Record<string, unknown> } = {}) => {
    if (name === 'reminders') return [];
    if (name !== 'notebook') return null;
    asked.push(ask!);
    if (ask!.act === 'list') return { notes: [], deleted: [], restore };
    return ask!.act === 'preferences' ? { book: 'k', searches: [] } : null;
  });
  const app = mount(NotesView, { props: { id: 'notes' }, attachTo: document.body });
  await flushPromises();
  expect(app.text()).toContain('2 files could not be put back yet');
  restore = { state: 'ended', count: 1 };
  await press('Try again');
  expect(app.text()).toContain('1 file changed in the meantime and stayed');
  await press('Dismiss');
  expect(app.text()).not.toContain('A restore was stopped');
});

it('lets a person keep the notebook as it is when a restore cannot be taken back', async () => {
  let refuse = true;
  let restore: object | undefined = { state: 'unreadable', count: 0 };
  call.mockImplementation(async (name: string, { ask }: { ask?: Record<string, unknown> } = {}) => {
    if (name === 'reminders') return [];
    if (name !== 'notebook') return null;
    asked.push(ask!);
    if (ask!.act === 'list') return { notes: [], deleted: [], restore };
    if (ask!.act === 'leaveRestore') {
      if (refuse) throw new AppError({ code: 'permissionDenied' });
      restore = undefined;
    }
    return ask!.act === 'preferences' ? { book: 'k', searches: [] } : null;
  });
  const app = mount(NotesView, { props: { id: 'notes' }, attachTo: document.body });
  await flushPromises();
  await press('Keep the notebook as it is…');
  expect(page().textContent).toContain('kept-note-restore');
  await press('Cancel');
  expect(acts()).not.toContain('leaveRestore');
  await press('Keep the notebook as it is…');
  await press('Keep the notebook as it is');
  expect(page().querySelector('[role="dialog"] [role="alert"]')).not.toBeNull();
  refuse = false;
  await press('Keep the notebook as it is');
  expect(page().querySelector('[role="dialog"]')).toBeNull();
  expect(app.text()).not.toContain('A restore was stopped');
});

it('says a stopped restore again after another restore, also when it reads the same as one that was dismissed', async () => {
  const usual = call.getMockImplementation()!;
  stale = true;
  call.mockImplementation(async (name: string, args: { ask?: Record<string, unknown> } = {}) => {
    if (name !== 'notebook') return usual(name, args);
    if (args.ask?.act === 'list') return { notes: [], deleted: [], restore: { state: 'ended', count: 1 } };
    return args.ask?.act === 'preferences' ? { book: 'k', searches: [] } : usual(name, args);
  });
  const app = mount(NotesView, { props: { id: 'notes' }, attachTo: document.body });
  await flushPromises();
  await press('Dismiss');
  expect(app.text()).not.toContain('A restore was stopped');
  app.findComponent(RestoreNotes).vm.open();
  await flushPromises();
  await press('Choose a ZIP…');
  await press('Restore');
  expect(app.text()).toContain('A restore was stopped');
});

it('says where to look after an undo was stopped, and where words are that nothing else shows', () => {
  expect(stoppedRestore({ state: 'undoStopped', count: 0 })).toMatch(/Deleted.*version history/);
  expect(stoppedRestore({ state: 'ended', count: 1, words: true })).toContain('kept-note-restore');
  expect(stoppedRestore({ state: 'ended', count: 1 })).not.toContain('kept-note-restore');
});

it('writes nothing while a draft is unsaved and asks for a new look after the notebook changed', async () => {
  const save = vi.fn(async () => false);
  const app = mount(RestoreNotes, { props: { book: 'k', save }, attachTo: document.body });
  app.vm.open();
  await flushPromises();
  await press('Choose a ZIP…');
  await press('Restore');
  expect(acts()).toEqual(['previewRestore']);
  expect(page().textContent).toContain('Save the current note');
  save.mockResolvedValue(true);
  stale = true;
  await press('Restore');
  expect(page().textContent).toContain('Review the backup again');
  await press('Review again');
  expect(acts()).toEqual(['previewRestore', 'restoreBackup', 'previewRestore']);
  // A restore that failed can have left something to say, so the list is read again.
  expect(app.emitted('changed')).toHaveLength(1);
  await press('Cancel');
  expect(acts().at(-1)).toBe('closeRestore');
});

it('keeps both versions of a synced note until one is chosen, and never deletes before the other is saved', async () => {
  const file = (id: string, text: string) => ({
    id,
    text,
    title: 'Plan',
    tags: [],
    links: [],
    pinned: false,
    revision: (id === 'b' ? 'import-' : '') + id,
    modified: 0,
  });
  let refuse = true;
  call.mockImplementation(async (_: string, { ask }) => {
    asked.push(ask);
    if (ask.act === 'read') return ask.id === 'a' ? file('a', 'Mine') : file('b', 'Theirs');
    if (ask.act === 'save') {
      if (refuse) throw new AppError({ code: 'inputChanged' });
      return { ...ask.note, revision: 'next' };
    }
    return null;
  });
  const props = { first: 'a', second: 'b', names: { a: 'Plan.md', b: 'Plan (conflicted copy).md' } };
  const app = mount(TwoVersions, { props, attachTo: document.body });
  await flushPromises();
  expect(page().textContent).toContain('Mine');
  expect(page().textContent).toContain('Plan (conflicted copy).md');
  expect(acts()).toEqual(['read', 'read']);
  await press('Use the second');
  expect(acts()).not.toContain('delete');
  expect(page().textContent).toContain('Compare the versions once more');
  refuse = false;
  await press('Use the second');
  expect(asked.at(-2)).toMatchObject({ act: 'save', note: { id: 'a', text: 'Theirs', revision: 'a' } });
  expect(asked.at(-1)).toEqual({ act: 'delete', id: 'b', revision: 'import-b' });
  expect(app.emitted('done')).toEqual([['a']]);
});
