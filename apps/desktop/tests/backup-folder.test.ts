import { flushPromises, mount } from '@vue/test-utils';
import { afterEach, expect, it, vi } from 'vitest';
import BackupNotes from '@/notes/share/BackupNotes.vue';

const call = vi.hoisted(() => vi.fn());
vi.mock('@/lib/bridge', async (real) => ({ ...(await real<typeof import('@/lib/bridge')>()), call }));
enableAutoUnmount(afterEach);
import { enableAutoUnmount } from '@vue/test-utils';

afterEach(() => call.mockReset());

const notes = [
  { id: 'a', title: 'Plan', tags: ['folder/Work'] },
  { id: 'b', title: 'Diary', tags: ['folder/Home'] },
  { id: 'c', title: 'Loose', tags: [] },
];

it('offers every folder of notes and exports only the chosen one after a fresh review', async () => {
  const previews: (string | undefined)[] = [];
  const tokens: string[] = [];
  call.mockImplementation(async (name, args) => {
    if (name !== 'notebook') return {};
    const { act, folder } = args.ask;
    if (act === 'list') return { notes, deleted: [] };
    if (act === 'previewBackup') {
      previews.push(folder);
      return {
        token: 't' + previews.length,
        folder: 'Notes',
        notes: folder ? 1 : 3,
        pictures: 0,
        bytes: 12,
        unread: 0,
        missing: 0,
        names: ['Plan.md'],
      };
    }
    if (act === 'backup') {
      tokens.push(args.ask.token);
      return {};
    }
    return {};
  });
  const app = mount(BackupNotes, { props: { book: 'k', blocked: false }, attachTo: document.body });
  await flushPromises();
  const box = app.get('[aria-label="Notes to export"]');
  expect(box.findAll('option').map((o) => o.text())).toEqual(['The whole notebook', 'Home', 'Work']);
  expect(previews).toEqual([undefined]);
  expect(app.text()).toContain('3 notes');
  await box.setValue('Work');
  await flushPromises();
  expect(previews).toEqual([undefined, 'Work']);
  expect(app.text()).toContain('Work · Notes · 1 note');
  await app.get('button.btn.primary').trigger('click');
  await flushPromises();
  expect(call).toHaveBeenCalledWith('pickSave', { name: 'Notes-backup.zip' });
  expect(tokens).toEqual(['t2']);
  expect(app.text()).toContain('Saved');
});
