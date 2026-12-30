import { mount, flushPromises } from '@vue/test-utils';
import { it, expect, onTestFinished, vi } from 'vitest';
import { ref } from 'vue';
import { write } from './word-hand';
import WordReview from '@/words/WordReview.vue';
import WordTable from '@/words/WordTable.vue';
import { linkOf } from '@/words/layout';
import { useWordRecovery } from '@/words/recovery';
const call = vi.hoisted(() => vi.fn());
vi.mock('@/lib/bridge', async (real) => ({ ...(await real<typeof import('@/lib/bridge')>()), call }));
const file = { handle: 'doc', name: 'Report.docx', revision: 'a', bytes: 123, info: null, error: null };
const acts = () => call.mock.calls.filter(([, args]) => args?.kind === 'words.draft').map(([, args]) => args.params.act);

function documentCopy(linked: boolean, delay?: Promise<void>) {
  vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] });
  onTestFinished(() => {
    vi.useRealTimers();
  });
  let stored = '';
  call.mockReset().mockImplementation(async (op, args) => {
    if (args?.kind === 'words.read')
      return {
        revision: 'a',
        comments: true,
        blocks: [
          { text: 'Original', locked: false },
          ...(linked ? [{ text: '007', locked: false, table: { rows: [['007']], header: false } }] : []),
        ],
        tableSources: linked ? [{ at: 1, id: 'a'.repeat(32), name: 'Costs.xlsx', sheet: 'June', cells: 'B3' }] : [],
      };
    if (args?.kind === 'words.draft') {
      if (args.params.act === 'read') return stored ? JSON.parse(stored) : null;
      if (args.params.act === 'save') {
        await delay;
        stored = JSON.stringify(args.params.snapshot);
      } else stored = '';
      return true;
    }
    if (op === 'placeStatus') return 'found';
    return [];
  });
  async function open(id = 'doc') {
    const ui = mount(WordReview, { props: { id, file: { ...file, handle: id } } });
    onTestFinished(() => ui.unmount());
    await flushPromises();
    return ui;
  }
  return { open, stored: () => stored };
}

it.each(['completed', 'delayed'])('does not offer an undone paragraph on reopening after a %s checkpoint', async (when) => {
  let finish!: () => void;
  const delay = new Promise<void>((resolve) => {
    finish = resolve;
  });
  const doc = documentCopy(false, when === 'delayed' ? delay : undefined);
  const ui = await doc.open();
  await write(ui.get('[aria-label="Paragraph 1"]'), 'Undone');
  await vi.advanceTimersByTimeAsync(1600);
  expect(acts()).toEqual(['read', 'save']);
  if (when === 'completed') expect(doc.stored()).toContain('Undone');
  await ui.get('[aria-label="Undo"]').trigger('click');
  await flushPromises();
  expect(ui.get('[aria-label="Paragraph 1"]').text()).toBe('Original');
  ui.unmount();
  finish();
  const reopened = await doc.open();
  expect(reopened.find('[role="dialog"]').exists()).toBe(false);
  expect(acts()).toEqual(['read', 'save', 'clear', 'read']);
});

it('does not clear before a checkpoint or while Undo leaves another edit', async () => {
  const doc = documentCopy(false);
  const ui = await doc.open();
  const paragraph = () => ui.get('[aria-label="Paragraph 1"]');
  const undo = () => ui.get('[aria-label="Undo"]').trigger('click');
  await write(paragraph(), 'Brief edit');
  await undo();
  await vi.advanceTimersByTimeAsync(1600);
  expect(acts()).toEqual(['read']);
  await write(paragraph(), 'Keep this');
  await vi.advanceTimersByTimeAsync(1600);
  await write(paragraph(), 'Remove this');
  await undo();
  await flushPromises();
  expect(paragraph().text()).toBe('Keep this');
  expect(acts()).toEqual(['read', 'save']);
  expect(doc.stored()).toContain('Keep this');
});

it('never clears another tab’s checkpoint for the same file revision', async () => {
  const doc = documentCopy(false);
  const first = await doc.open('first'),
    second = await doc.open('second');
  await write(first.get('[aria-label="Paragraph 1"]'), 'First edit');
  await vi.advanceTimersByTimeAsync(1600);
  await write(second.get('[aria-label="Paragraph 1"]'), 'Second edit');
  await vi.advanceTimersByTimeAsync(1600);
  await first.get('[aria-label="Undo"]').trigger('click');
  await flushPromises();
  expect(acts()).toEqual(['read', 'read', 'save', 'save']);
  expect(doc.stored()).toContain('Second edit');
  await second.get('[aria-label="Undo"]').trigger('click');
  await flushPromises();
  expect(doc.stored()).toBe('');
});

it('leaves a checkpoint that another tab is deciding whether to recover', async () => {
  const doc = documentCopy(false);
  const first = await doc.open('first');
  await write(first.get('[aria-label="Paragraph 1"]'), 'Pending');
  await vi.advanceTimersByTimeAsync(1600);
  const second = await doc.open('second');
  expect(second.get('[role="dialog"]').text()).not.toContain('spreadsheet');
  await first.get('[aria-label="Undo"]').trigger('click');
  await flushPromises();
  expect(doc.stored()).toContain('Pending');
  await second.get('[role="dialog"] .primary').trigger('click');
  expect(second.get('[aria-label="Paragraph 1"]').text()).toBe('Pending');
  expect(second.get('.status[role="status"]').text()).not.toContain('spreadsheet');
});

it('explains values-only recovery before and after restoring a table without guessing its private link', async () => {
  const doc = documentCopy(true);
  const ui = await doc.open();
  const source = linkOf(ui.getComponent(WordTable).props('grid'));
  expect(source?.name).toBe('Costs.xlsx');
  await write(ui.get('[aria-label="Paragraph 1"]'), 'New text');
  await vi.advanceTimersByTimeAsync(1600);
  expect(doc.stored()).toContain('007');
  expect(doc.stored()).not.toMatch(/aaaaaaaa|Costs\.xlsx|June|B3/);
  ui.unmount();
  const reopened = await doc.open();
  const grid = () => reopened.getComponent(WordTable).props('grid');
  expect(linkOf(grid())?.id).toBe(source?.id);
  const notice = /spreadsheet.*values only.*refresh/i;
  expect.soft(reopened.get('[role="dialog"]').text()).toMatch(notice);
  await reopened.get('[role="dialog"] .primary').trigger('click');
  await flushPromises();
  expect(grid().rows).toEqual([['007']]);
  expect(linkOf(grid())).toBeUndefined();
  expect.soft(reopened.get('.status[role="status"]').text()).toMatch(notice);
  await reopened.get('[aria-label="Undo"]').trigger('click');
  expect(linkOf(grid())?.id).toBe(source?.id);
  await flushPromises();
  expect(doc.stored()).toBe('');
  expect(call).not.toHaveBeenCalledWith('rememberTables', expect.anything());
});

it('leaves an earlier recovery decision alone even if the read takes longer than a checkpoint', async () => {
  vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] });
  const current = ref<{ blocks: string[] } | null>(null);
  let finish!: () => void;
  call.mockReset().mockReturnValueOnce(
    new Promise((resolve) => {
      finish = () => resolve({ blocks: ['Earlier'] });
    }),
  );
  const ui = mount({
    setup: () => useWordRecovery({ id: 'doc', file }, () => current.value, vi.fn()),
    template: '<p>{{available}}</p>',
  });
  onTestFinished(() => {
    vi.useRealTimers();
    ui.unmount();
  });
  current.value = { blocks: ['Temporary'] };
  await vi.advanceTimersByTimeAsync(1600);
  current.value = null;
  await flushPromises();
  finish();
  await flushPromises();
  expect(ui.text()).toBe('true');
  expect(acts()).toEqual(['read']);
});

it('offers a previous document and clears the queued write after saving', async () => {
  vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] });
  const old = { revision: 'a', blocks: [{ text: 'বাংলা' }], index: 0, draft: '' };
  const restore = vi.fn(),
    current = ref<typeof old | null>(null);
  call.mockReset().mockResolvedValueOnce(old).mockResolvedValue(true);
  let recovery!: ReturnType<typeof useWordRecovery>;
  const wrapper = mount({
    setup: () => {
      recovery = useWordRecovery({ id: 'doc' }, () => current.value, restore);
      return recovery;
    },
    template: '<p>{{available}}</p>',
  });
  await flushPromises();
  expect(wrapper.text()).toBe('true');
  expect(restore).not.toHaveBeenCalled();
  recovery.resume();
  expect(restore).toHaveBeenCalledWith(old);
  current.value = { ...old, draft: 'مرحبا' };
  await vi.advanceTimersByTimeAsync(2500);
  await flushPromises();
  expect(call.mock.calls.at(-1)?.[1].params.snapshot.draft).toBe('مرحبا');
  current.value = { ...old, draft: 'pending' };
  await wrapper.vm.$nextTick();
  recovery.discard();
  await vi.advanceTimersByTimeAsync(2600);
  await flushPromises();
  expect(call.mock.calls.at(-1)?.[1].params.act).toBe('clear');
  wrapper.unmount();
  vi.useRealTimers();
});
it('gives concurrent unsaved Word tabs independent checkpoints and reuses a released slot', async () => {
  call.mockReset().mockResolvedValue(null);
  const start = (id: string) => mount({ setup: () => useWordRecovery({ id }, () => null, vi.fn()), template: '<p/>' });
  const a = start('a'),
    b = start('b');
  await flushPromises();
  const slots = () => call.mock.calls.filter(([, a]) => a.params.act === 'read').map(([, a]) => a.params.slot);
  expect(slots()).toEqual([0, 1]);
  a.unmount();
  await flushPromises();
  const c = start('c');
  await flushPromises();
  expect(slots()).toEqual([0, 1, 0]);
  c.unmount();
  b.unmount();
});
