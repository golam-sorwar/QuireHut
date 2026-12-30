import { enableAutoUnmount, flushPromises, mount } from '@vue/test-utils';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { savers } from '@/lib/store';
import SpellingReview from '@/words/SpellingReview.vue';
import WordReview from '@/words/WordReview.vue';
import { wordEditor } from '@/words/editor';
import type { Block } from '@/words/review';
import { spellingIssues } from '@/words/spelling';

const call = vi.hoisted(() => vi.fn());
vi.mock('@/lib/bridge', async (real) => ({ ...(await real<typeof import('@/lib/bridge')>()), call }));
enableAutoUnmount(afterEach);
beforeEach(() => localStorage.clear());
const line = (text: string, more: Partial<Block> = {}): Block => ({ text, locked: false, ...more });

async function open(blocks: Block[]) {
  call.mockReset().mockImplementation(async (op, args) => {
    if (op === 'pickSave') return { grant: 'copy' };
    if (args?.kind === 'words.draft') return null;
    if (args?.kind === 'words.read') return { blocks, revision: 'start', comments: true };
    return { warnings: [] };
  });
  const ui = mount(WordReview, { props: { id: 'spelling' }, attachTo: document.body, global: { stubs: { teleport: true } } });
  await flushPromises();
  async function check() {
    await ui.get('[data-title=Tools]').trigger('click');
    await ui.get('[aria-label="Check spelling"]').trigger('click');
    return ui.get('[role=dialog]');
  }
  async function save() {
    await savers.get('spelling')?.();
    return call.mock.calls.filter(([, args]) => args.kind === 'words.save').at(-1)![1].params.blocks as Block[];
  }
  return { ui, check, save };
}

it('reviews one English typo at a time and sends only accepted changes to the Word copy', async () => {
  const runs = [{ text: '🖊 Adress ', format: { bold: true } }, { text: 'teh letter to TEH office.' }];
  const original = line('🖊 Adress teh letter to TEH office.', { runs });
  const { ui, check, save } = await open([original]);
  await ui.get('[aria-label="Writing mode"]').setValue('suggest');
  const dialog = await check();
  expect(dialog.text()).toContain('English');
  expect(dialog.get('del').text()).toBe('Adress');
  expect(dialog.get('ins').text()).toBe('Address');
  expect(dialog.get('.primary').text()).toContain('Suggest');
  await dialog.get('.primary').trigger('click');
  await dialog
    .findAll('button')
    .find((b) => b.text() === 'Ignore once')!
    .trigger('click');
  expect(dialog.get('ins').text()).toBe('THE');
  await dialog.get('.primary').trigger('click');
  expect(dialog.text()).toContain('No more');
  await dialog.trigger('keydown', { key: 'Escape' });
  expect((await save())[0]).toMatchObject({
    text: '🖊 Address teh letter to THE office.',
    runs: [{ text: '🖊 Address ', format: { bold: true } }, { text: 'teh letter to THE office.' }],
    before: original.text,
    beforeRuns: runs,
  });
  await ui.get('[aria-label=Undo]').trigger('click');
  expect((await save())[0]!.text).toBe('🖊 Address teh letter to TEH office.');
  await ui.get('[aria-label=Undo]').trigger('click');
  expect((await save())[0]).toEqual(original);
});

it('ignores a spelling only for this review and selects the next word without editing it', async () => {
  const blocks = [line('Teh report.'), line('🖊 teh “recieve!”')];
  const { ui, check, save } = await open(blocks);
  const dialog = await check();
  await dialog
    .findAll('button')
    .find((b) => b.text().startsWith('Ignore all'))!
    .trigger('click');
  expect(dialog.get('ins').text()).toBe('receive');
  await dialog
    .findAll('button')
    .find((b) => b.text() === 'Go to word')!
    .trigger('click');
  await flushPromises();
  expect(document.activeElement).toBe(ui.get('[aria-label="Paragraph 2"]').element);
  expect(document.getSelection()?.toString()).toBe('recieve');
  expect(await save()).toEqual(blocks);
  const again = await check();
  expect(again.get('del').text()).toBe('Teh');
  await again.get('.primary').trigger('click');
  await again.trigger('keydown', { key: 'Escape' });
  expect(await save()).toEqual([line('The report.'), blocks[1]]);
});

it('does not guess at unfamiliar words, links, identifiers, placeholders, protected text or review marks', () => {
  const blocks = [
    line('বাংলা привет colour José tEh xteh tehβ teh́ teh2 teh_alias foo@teh.org https://example.test/teh'),
    line('[[First teh name]] `value = teh` a.teh (seperate).'),
    line('teh', { locked: true }),
    line('teh', { hidden: true }),
    line('teh', { comment: 'Comment' }),
    line('teh', { before: 'the' }),
    line('teh', { table: { rows: [['teh']], header: false } }),
    line('teh', { contents: { title: 'teh', levels: 3 } }),
    line('teh teh teh teh teh', {
      runs: [
        { text: 'teh ', link: 'https://example.test' },
        { text: 'teh ', field: 'title' },
        { text: 'teh ', footnote: 'note' },
        { text: 'te', format: { bold: true } },
        { text: 'h teh' },
      ],
    }),
  ];
  expect([...spellingIssues(blocks, new Set())]).toEqual([
    { i: 1, at: blocks[1]!.text.indexOf('seperate'), word: 'seperate', replacement: 'separate' },
    { i: 8, at: 16, word: 'teh', replacement: 'the' },
  ]);
});

it('refuses a stale review and a correction that would exceed the Word text limit', async () => {
  const editor = wordEditor({ page: () => undefined, review: () => {}, suggested: () => {} });
  const blocks = [line('adress teh'), line('x'.repeat((2 << 20) - 10))];
  editor.loaded.value = { blocks, revision: 'start', comments: true };
  editor.blocks.value = blocks;
  const ui = mount(SpellingReview, { props: { editor }, attachTo: document.body });
  const apply = ui.get('.primary');
  await apply.trigger('click');
  expect(ui.text()).toContain('too large');
  expect(editor.blocks.value).toBe(blocks);
  await ui
    .findAll('button')
    .find((b) => b.text() === 'Ignore once')!
    .trigger('click');
  expect(apply.attributes('disabled')).toBeUndefined();
  const updated = [line('Review teh new paragraph')];
  editor.blocks.value = updated;
  await apply.trigger('click');
  expect(ui.text()).toContain('check again');
  expect(editor.blocks.value).toBe(updated);
  expect(editor.back.value).toEqual([]);
});
