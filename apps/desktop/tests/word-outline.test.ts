import { enableAutoUnmount, mount } from '@vue/test-utils';
import { afterEach, expect, it } from 'vitest';
import { nextTick } from 'vue';
import OutlinePanel from '@/words/OutlinePanel.vue';
import { wordEditor } from '@/words/editor';
import { plainPaper } from '@/words/paper';
import type { Block } from '@/words/review';

enableAutoUnmount(afterEach);
const line = (text: string, more: Partial<Block> = {}): Block => ({ text, locked: false, ...more });
const heading = (text: string, level = 1) => line(text, { heading: level });
function outline(blocks: Block[]) {
  const e = wordEditor({ page: () => undefined, review: () => {}, suggested: () => {} });
  e.blocks.value = blocks;
  e.loaded.value = { blocks, revision: 'doc', comments: true };
  const ui = mount(OutlinePanel, { props: { editor: e } });
  const up = () => ui.get('[aria-label="Move section up"]');
  const down = () => ui.get('[aria-label="Move section down"]');
  return { ui, e, up, down };
}

it('moves a heading with nested text and restores the exact document and selection with Undo', async () => {
  const paper = plainPaper();
  paper.headers.first = { kept: true, lines: [], rule: false, shown: 'First' };
  const book = { mirrored: true, evenPages: true };
  const blocks = [
    { ...heading('A'), paper, book },
    heading('Sub', 2),
    line('Words', { runs: [{ text: 'Words', format: { italic: true } }] }),
    heading('B'),
    line('More'),
    heading('C'),
  ];
  const { ui, e, up, down } = outline(blocks);
  await ui.findAll('.entry')[1]!.trigger('click');
  expect(e.index.value).toBe(1);
  expect(down().attributes('disabled')).toBeDefined();
  await ui.findAll('.entry')[0]!.trigger('click');
  const selection = e.current();
  await down().trigger('click');
  expect(e.blocks.value.map((b) => b.text)).toEqual(['B', 'More', 'A', 'Sub', 'Words', 'C']);
  expect(e.blocks.value[0]).toMatchObject({ paper, book });
  expect(e.blocks.value.slice(1).some((b) => b.paper || b.book)).toBe(false);
  expect(e.blocks.value[4]).toEqual(blocks[2]);
  expect(e.index.value).toBe(2);
  e.undo();
  expect(e.blocks.value).toBe(blocks);
  expect(e.current()).toEqual(selection);
  e.undo(true);
  await up().trigger('click');
  expect(e.blocks.value).toEqual(blocks);
});

it('navigates page sections without headings, without exposing hidden text or swapping their headers', async () => {
  const { ui, e, down } = outline([
    heading('A'),
    line('Last', { ends: plainPaper() }),
    line('Private', { hidden: true }),
    heading('B'),
  ]);
  expect(down().attributes('disabled')).toBeDefined();
  expect(ui.text()).not.toContain('Private');
  await ui
    .findAll('.entry')
    .find((b) => b.text().includes('Section 2'))!
    .trigger('click');
  expect(e.index.value).toBe(2);
  expect(e.back.value).toHaveLength(0);
});

it('blocks swaps across the end of a section, an open answer or something of the file that goes over both', async () => {
  const { e, down } = outline([]);
  for (const more of [{ comment: 'comment' }, { before: '' }, { ends: plainPaper() }]) {
    for (const index of [1, 2]) {
      const blocks = [heading('A'), heading('B')];
      blocks.splice(index, 0, line('x', more));
      e.blocks.value = blocks;
      await nextTick();
      expect(down().attributes('disabled')).toBeDefined();
      await down().trigger('click');
      expect(e.blocks.value).toBe(blocks);
    }
  }
  const blocks = [heading('A'), line('x'), heading('B')].map((b, source) => ({ ...b, source }));
  e.loaded.value = { blocks, revision: 'doc', comments: true, styles: { blocks: [null, null, { tied: true }] } };
  e.blocks.value = blocks;
  await nextTick();
  expect(down().attributes('disabled')).toBeDefined();
  await down().trigger('click');
  expect(e.back.value).toHaveLength(0);
});

it('moves a section of a file with its table, picture and protected parts, each as it is', async () => {
  const parts: Block[] = [
    heading('A'),
    line('', { table: { rows: [['x']], header: false, original: true }, text: 'x' }),
    line('', { picture: { data: 'png', description: 'A', width: 60, original: true } }),
    line('Chart', { locked: true }),
    line('Private', { locked: true, hidden: true }),
    heading('B'),
    line('More'),
  ];
  const blocks = parts.map((b, source) => ({ ...b, source }));
  const { e, down } = outline(blocks);
  await nextTick();
  await down().trigger('click');
  expect(e.blocks.value.map((b) => b.source)).toEqual([5, 6, 0, 1, 2, 3, 4]);
  for (const b of e.blocks.value) expect(b).toEqual(blocks[b.source!]);
  e.undo();
  expect(e.blocks.value).toBe(blocks);
});

it('does not move sections while suggesting, writing a comment or editing a header', async () => {
  const { e, ui, down } = outline([heading('A'), heading('B')]);
  e.mode.value = 'suggest';
  await nextTick();
  expect(down().attributes('disabled')).toBeDefined();
  await down().trigger('click');
  e.mode.value = 'edit';
  e.draft.value = 'keep';
  await nextTick();
  expect(down().attributes('disabled')).toBeDefined();
  await down().trigger('click');
  e.draft.value = '';
  await ui.setProps({ inEdge: true });
  expect(down().attributes('disabled')).toBeDefined();
  await down().trigger('click');
  expect(e.back.value).toHaveLength(0);
});

it('counts caption numbers again when sections with captions change place, and takes it back with Undo', async () => {
  const blocks = [heading('First'), line('Figure 1: River'), heading('Second'), line('Figure 2: Banks')];
  const { ui, e, up } = outline(blocks);
  await ui.findAll('.entry')[1]!.trigger('click');
  await up().trigger('click');
  expect(e.blocks.value.map((b) => b.text)).toEqual(['Second', 'Figure 1: Banks', 'First', 'Figure 2: River']);
  expect(e.message.value).toContain('counted again');
  await e.undo();
  expect(e.blocks.value.map((b) => b.text)).toEqual(['First', 'Figure 1: River', 'Second', 'Figure 2: Banks']);
});
