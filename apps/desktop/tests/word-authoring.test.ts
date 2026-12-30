import { enableAutoUnmount, flushPromises, mount } from '@vue/test-utils';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { savers } from '@/lib/store';
import WordReview from '@/words/WordReview.vue';
import type { Block } from '@/words/review';
import { choose } from './word-hand';

const call = vi.hoisted(() => vi.fn());
vi.mock('@/lib/bridge', async (real) => ({ ...(await real<typeof import('@/lib/bridge')>()), call }));
enableAutoUnmount(afterEach);
beforeEach(() => localStorage.clear());

async function write(blocks: Block[]) {
  call.mockReset().mockImplementation(async (op, args) => {
    if (op === 'pickSave') return { grant: 'copy' };
    if (args?.kind === 'words.draft') return null;
    if (args?.kind === 'words.read') return { blocks, revision: 'start', comments: true };
    return { warnings: [] };
  });
  const ui = mount(WordReview, { props: { id: 'authoring' }, attachTo: document.body, global: { stubs: { teleport: true } } });
  await flushPromises();
  const saved = async () => {
    await savers.get('authoring')?.();
    return call.mock.calls.filter(([, args]) => args.kind === 'words.save').at(-1)![1].params.blocks as Block[];
  };
  return { ui, saved };
}

it('replaces only the chosen hit on the second preview page and sends it to Save copy', async () => {
  const text = 'one '.repeat(12);
  const { ui, saved } = await write([{ text, locked: false }]);
  await ui.get('[aria-label="Find and replace"]').trigger('click');
  await flushPromises();
  const search = ui.get('[aria-label="Find text"]');
  expect(document.activeElement).toBe(search.element);
  await search.setValue('one');
  await ui.get('[aria-label="Replace with"]').setValue('two');
  await ui.get('.preview').trigger('click');
  await ui.get('[role=dialog]').trigger('keydown', { key: 'Escape' });
  expect(ui.get('[aria-label="Paragraph 1"]').element.textContent).toBe(text);
  await ui.get('.preview').trigger('click');
  await ui
    .findAll('[role=dialog] button')
    .find((b) => b.text() === 'Next')!
    .trigger('click');
  expect(ui.findAll('.examples del')).toHaveLength(2);
  await ui.get('.examples button').trigger('click');
  expect((await saved())[0]!.text).toBe('one '.repeat(10) + 'two one ');
  await search.trigger('keydown', { key: 'Escape' });
  await flushPromises();
  expect(ui.find('.outline').exists()).toBe(false);
  expect(document.activeElement).toBe(ui.get('[aria-label="Paragraph 1"]').element);
});

it('inserts a symbol as a suggestion at the selected words, checks the document details and undoes once', async () => {
  const { ui, saved } = await write([{ text: '2 x 3', locked: false }]);
  await ui.get('[aria-label="Writing mode"]').setValue('suggest');
  await choose(ui.get('[aria-label="Paragraph 1"]'), 2, 3);
  await ui.get('[data-title=Insert]').trigger('click');
  await ui.get('[aria-label="Symbol"]').trigger('click');
  await ui.get('[aria-label="Multiplication sign"]').trigger('click');
  await flushPromises();
  expect((await saved())[0]).toMatchObject({ text: '2 × 3', before: '2 x 3' });
  await ui.get('[data-title=File]').trigger('click');
  await ui.get('[aria-label="Document details"]').trigger('click');
  const dialog = ui.get('[role=dialog]');
  expect(dialog.text()).toContain('5 characters');
  expect(dialog.text()).toContain('1 pending suggestion');
  await dialog.trigger('keydown', { key: 'Escape' });
  await ui.get('[aria-label=Undo]').trigger('click');
  expect(ui.get('[aria-label="Paragraph 1"]').text()).toBe('2 x 3');
});

it('checks the current document without exposing private contents or changing what will be saved', async () => {
  const blocks = [
    { text: 'Intro', locked: false, comment: 'Private reply' },
    { text: 'Proposed', locked: false, before: 'Original' },
    { text: 'Hidden [[Secret]]', locked: true, hidden: true },
    { text: '[[Client]]', locked: false },
    { text: 'Link', locked: false, runs: [{ text: 'Link', link: 'https://example.test/private' }] },
  ];
  const { ui, saved } = await write(blocks);
  await ui.get('[data-title=File]').trigger('click');
  await ui.get('[aria-label="Check before sharing"]').trigger('click');
  const dialog = ui.get('[role=dialog]');
  expect(dialog.text()).toContain('Comments: 1');
  expect(dialog.text()).toContain('Pending suggestions: 1');
  expect(dialog.text()).toContain('Hidden paragraphs: 1');
  expect(dialog.text()).toContain('Unfilled fields: 1');
  expect(dialog.text()).toContain('Paragraphs with links: 1');
  expect(dialog.text()).toContain('metadata');
  expect(dialog.text()).not.toMatch(/Private reply|Secret|Original|example\.test/);
  await dialog.get('[aria-label="Go to paragraph 4"]').trigger('click');
  await flushPromises();
  expect(document.activeElement).toBe(ui.get('[aria-label="Paragraph 4"]').element);
  expect(await saved()).toEqual(blocks);
});

it('inserts a visible field at the cursor and fills only editable matches in one suggested edit', async () => {
  const blocks = [
    { text: 'Dear !', locked: false },
    { text: '[[Client]]', locked: false, runs: [{ text: '[[Cli', format: { bold: true } }, { text: 'ent]]' }] },
    { text: '[[Client]]', locked: true },
    { text: '[[Private]]', locked: true, hidden: true },
    { text: '[[Client]]', locked: false, runs: [{ text: '[[Client]]', footnote: 'Note' }] },
  ];
  const { ui, saved } = await write(blocks);
  async function fields() {
    await ui.get('[data-title=Insert]').trigger('click');
    await ui.get('[aria-label="Repeated field"]').trigger('click');
    const dialog = ui.get('[role=dialog]');
    expect(dialog.html()).not.toContain('Private');
    await dialog.get('[aria-label="Field name"]').setValue('Client');
    return dialog;
  }
  await choose(ui.get('[aria-label="Paragraph 1"]'), 5, 5);
  await (await fields()).get('[aria-label="Insert field"]').trigger('click');
  await flushPromises();
  expect(ui.get('[aria-label="Paragraph 1"]').text()).toBe('Dear [[Client]]!');
  await ui.get('[aria-label="Writing mode"]').setValue('suggest');
  const dialog = await fields();
  await dialog.get('[aria-label="Field value"]').setValue('Lee $&');
  expect(dialog.text()).toContain('2 read-only');
  expect(dialog.text()).toContain('Fill all (2)');
  await dialog.get('.primary').trigger('click');
  const copy = await saved();
  expect(copy[0]).toMatchObject({ text: 'Dear Lee $&!', before: 'Dear [[Client]]!' });
  expect(copy[1]).toMatchObject({ runs: [{ text: 'Lee $&', format: { bold: true } }], before: '[[Client]]' });
  expect(copy.slice(2)).toEqual(blocks.slice(2));
  await ui.get('[aria-label=Undo]').trigger('click');
  expect(ui.get('[aria-label="Paragraph 1"]').text()).toBe('Dear [[Client]]!');
  expect(ui.get('[aria-label="Edit paragraph 2"]').text()).toBe('[[Client]]');
  expect((await saved()).slice(1)).toEqual(blocks.slice(1));
});
