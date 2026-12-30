import { enableAutoUnmount, mount } from '@vue/test-utils';
import { afterEach, expect, it, vi } from 'vitest';
import OutlinePanel from '@/words/OutlinePanel.vue';
import { wordEditor } from '@/words/editor';
import { plainPaper } from '@/words/paper';
import type { Block } from '@/words/review';

vi.mock('@/lib/store', () => ({ settings: { author: 'Lee' } }));
enableAutoUnmount(afterEach);
const line = (text: string, more: Partial<Block> = {}): Block => ({ text, locked: false, ...more });

async function search(blocks: Block[], query: string, replacement: string) {
  const e = wordEditor({ page: () => undefined, review: () => {}, suggested: () => {} });
  e.blocks.value = blocks;
  e.loaded.value = { blocks, revision: 'r', comments: true };
  const ui = mount(OutlinePanel, { props: { editor: e }, attachTo: document.body });
  await ui.get('[aria-label="Find text"]').setValue(query);
  await ui.get('[aria-label="Replace with"]').setValue(replacement);
  const preview = () => ui.get('.outline .preview').trigger('click');
  const apply = () => ui.get('[role=dialog] .primary').trigger('click');
  return { e, ui, preview, apply };
}

it('uses the same case and whole-word rules for the hits, the preview and one undoable edit', async () => {
  const blocks = [line('café CAFÉ caféine'), line('Café', { locked: true }), line('café secret', { hidden: true })];
  const { e, ui, preview, apply } = await search(blocks, 'café', '$&');
  expect(ui.get('[role=status]').text()).toBe('2 matches');
  await ui.get('[aria-label="Match case"]').setValue(false);
  await ui.get('[aria-label="Whole words"]').setValue(true);
  expect(ui.text()).not.toContain('secret');
  expect(ui.get('.outline .preview').text()).toContain('(2)');
  await preview();
  expect(ui.get('[role=dialog]').text()).toContain('1 read-only');
  expect(ui.get('[role=dialog]').text()).toContain('Whole words');
  expect(ui.findAll('del').map((hit) => hit.text())).toEqual(['café', 'CAFÉ']);
  expect(ui.findAll('ins').map((hit) => hit.text())).toEqual(['$&', '$&']);
  expect(e.blocks.value).toBe(blocks);
  await apply();
  expect(e.blocks.value.map((b) => b.text)).toEqual(['$& $& caféine', 'Café', 'café secret']);
  e.undo();
  expect(e.blocks.value).toBe(blocks);
});

it('respects selection endpoints, spaces, literal punctuation and mixed runs in suggesting mode', async () => {
  const blocks = [line(' x. x.', { runs: [{ text: ' x. x', format: { bold: true } }, { text: '.' }] }), line(' x. x.')];
  const { e, ui, preview, apply } = await search(blocks, ' x.', ' *');
  e.span.value = { start: 0, from: 1, end: 1, to: 4 };
  e.mode.value = 'suggest';
  await ui.get('[aria-label="Search in"]').setValue('selection');
  await preview();
  expect(ui.get('[role=dialog]').text()).toContain('Selection');
  await apply();
  expect(e.blocks.value.map((b) => b.text)).toEqual([' x. *', ' * x.']);
  expect(e.blocks.value[0]).toMatchObject({ before: ' x. x.', author: 'Lee', runs: [{ text: ' x. *', format: { bold: true } }] });
  e.undo();
  expect(e.span.value).toEqual({ start: 0, from: 1, end: 1, to: 4 });
});

it('confines deletion to one section and refuses an outdated confirmation', async () => {
  const blocks = [line('aa', { ends: plainPaper() }), line('aaa')];
  const { e, ui, preview, apply } = await search(blocks, 'aa', '');
  e.index.value = 1;
  await ui.get('[aria-label="Search in"]').setValue('section');
  await preview();
  e.change([blocks[0]!, line('aa!')]);
  await apply();
  expect(e.blocks.value[1]!.text).toBe('aa!');
  expect(e.message.value).toMatch(/preview/i);
  await preview();
  await apply();
  expect(e.blocks.value.map((b) => b.text)).toEqual(['aa', '!']);
});

it('leaves footnote anchors, mixed links, tables and unchanged matches out of the edit', async () => {
  const notes = line('ab', { runs: [{ text: 'a' }, { text: 'b', footnote: 'note' }] });
  const mixed = line('ab', { runs: [{ text: 'a', link: 'https://example.test' }, { text: 'b' }] });
  const grid = line('ab', { table: { rows: [['ab']], header: true } });
  const blocks = [notes, mixed, grid, line('ab AB')];
  const { e, ui, preview, apply } = await search(blocks, 'ab', 'AB');
  await ui.get('[aria-label="Match case"]').setValue(false);
  await preview();
  expect(ui.findAll('del')).toHaveLength(1);
  await apply();
  expect(e.blocks.value).toEqual([notes, mixed, grid, line('AB AB')]);
});

it('jumps to the exact occurrence and never turns an empty selection into a wider search', async () => {
  const { e, ui } = await search([line('ABC abc ABC')], 'ABC', 'XYZ');
  const scope = ui.get('[aria-label="Search in"]');
  await scope.setValue('selection');
  expect(ui.get('.preview').attributes('disabled')).toBeDefined();
  expect(ui.get('[role=status]').text()).toContain('Select text');
  await scope.setValue('document');
  await ui.findAll('.entry')[1]!.trigger('click');
  expect(e.current()).toEqual({ start: 0, end: 0, from: 8, to: 11 });
  await scope.setValue('selection');
  expect(ui.get('.preview').text()).toContain('(1)');
});

it('rejects expansion past the text budget before building the replacement', async () => {
  const blocks = [line('a'.repeat(3000))];
  const { ui, e } = await search(blocks, 'a', '🖋'.repeat(200));
  expect(ui.get('.outline .preview').attributes('disabled')).toBeDefined();
  expect(ui.text()).toMatch(/too large/);
  expect(e.back.value).toEqual([]);
});
