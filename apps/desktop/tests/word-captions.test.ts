import { enableAutoUnmount, flushPromises, mount } from '@vue/test-utils';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { savers } from '@/lib/store';
import WordReview from '@/words/WordReview.vue';
import { recount } from '@/words/numbering';
import type { Block } from '@/words/review';
import { caret, choose, write } from './word-hand';

const call = vi.hoisted(() => vi.fn());
vi.mock('@/lib/bridge', async (real) => ({ ...(await real<typeof import('@/lib/bridge')>()), call }));
enableAutoUnmount(afterEach);
beforeEach(() => localStorage.clear());

const line = (text: string): Block => ({ text, locked: false });
const picture = { ...line(''), picture: { data: '', description: 'River', width: 100 } };
const table = { ...line('Depth'), table: { rows: [['Depth']], header: true } };

async function documentWith(blocks: Block[]) {
  call.mockReset().mockImplementation(async (op, args) => {
    if (op === 'pickSave') return { grant: 'copy' };
    if (args.kind === 'words.draft') return null;
    if (args.kind === 'words.read') return { blocks, revision: 'start', comments: true };
    return { warnings: [] };
  });
  const ui = mount(WordReview, { props: { id: 'captions' }, attachTo: document.body, global: { stubs: { teleport: true } } });
  await flushPromises();
  async function open(name: 'Insert caption' | 'Cross-reference') {
    await ui.get('[data-title=Insert]').trigger('click');
    await ui.get(`[aria-label="${name}"]`).trigger('click');
    return ui.get('[role=dialog]');
  }
  async function saved(format = 'docx') {
    if (format === 'pdf') {
      await ui
        .findAll('button')
        .find((b) => b.text() === 'Save as PDF')!
        .trigger('click');
      await flushPromises();
    } else await savers.get('captions')!();
    return call.mock.calls.findLast(([, args]) => args.kind === 'words.save' && args.params.format === format)![1].params
      .blocks as Block[];
  }
  return { ui, open, saved };
}

it('numbers pictures and tables separately, leaving editable captions in the Word and PDF requests', async () => {
  const blocks = [line('See.'), picture, table, { ...picture, picture: { ...picture.picture, description: 'Banks' } }];
  const { ui, open, saved } = await documentWith(blocks);
  async function add(at: number, title: string, preview: string) {
    const dialog = await open('Insert caption');
    const target = dialog.get('select');
    expect(document.activeElement).toBe(target.element);
    await target.setValue(String(at));
    await dialog.get('[aria-label="Caption text"]').setValue(title);
    expect(dialog.text()).toContain(preview);
    await dialog.get('.primary').trigger('click');
    await flushPromises();
    expect(document.activeElement).toBe(ui.get(`[aria-label="Paragraph ${at + 2}"]`).element);
  }
  await add(1, ' River & hills ', 'Figure 1: River & hills');
  await write(ui.get('[aria-label="Paragraph 3"]'), 'Figure 1: River');
  await add(3, 'Depths', 'Table 1: Depths');
  await add(5, 'Banks', 'Figure 2: Banks');
  const copy = [blocks[0], picture, line('Figure 1: River'), table, line('Table 1: Depths'), blocks[3], line('Figure 2: Banks')];
  expect(await saved()).toEqual(copy);
  expect(await saved('pdf')).toEqual(copy);
  await ui.get('[aria-label=Undo]').trigger('click');
  expect(await saved()).toEqual(copy.slice(0, -1));
  await ui.get('[aria-label=Redo]').trigger('click');
  expect(await saved()).toEqual(copy);
});

it('uses the chosen visible caption after reopening and inserts only its label at the caret in one step', async () => {
  const intro = { ...line('See.'), source: 0, format: { italic: true } };
  const blocks = [intro, { ...line(''), locked: true }, line('Figure 1: River'), table, line('Table 1: Depths')];
  const { ui, open, saved } = await documentWith(blocks);
  await choose(ui.get('[aria-label="Paragraph 1"]'), 3);
  const dialog = await open('Cross-reference');
  expect(dialog.get('.primary').attributes('disabled')).toBeDefined();
  await dialog.get('select').setValue('4');
  expect(dialog.text()).toContain('Table 1: Depths');
  await dialog.get('form').trigger('submit');
  await flushPromises();
  const lineOne = ui.get('[aria-label="Paragraph 1"]');
  expect(document.activeElement).toBe(lineOne.element);
  expect(caret(lineOne)).toBe('See Table 1'.length);
  const copy = [{ ...intro, text: 'See Table 1.' }, ...blocks.slice(1)];
  expect(await saved()).toEqual(copy);
  expect(await saved('pdf')).toEqual(copy);
  await ui.get('[aria-label=Undo]').trigger('click');
  expect(await saved()).toEqual(blocks);
});

it.each(['Figure 1: Duplicate', 'Figure 3: Gap', 'Figure 02: Unclear', 'Figure 2: ', 'Figure 1. Other title'])(
  'refuses to extend or cite ambiguous numbering (%s) and does not reveal hidden text',
  async (other) => {
    const blocks = [
      line('See.'),
      line('Figure 1: First'),
      line(other),
      picture,
      { ...line('Figure 2: Private'), hidden: true, locked: true },
    ];
    const { ui, open, saved } = await documentWith(blocks);
    for (const name of ['Insert caption', 'Cross-reference'] as const) {
      const dialog = await open(name);
      if (name === 'Insert caption') await dialog.get('input').setValue('New title');
      expect(dialog.html()).not.toContain('Private');
      expect(dialog.text()).toContain('numbering');
      expect(dialog.get('.primary').attributes('disabled')).toBeDefined();
      await dialog.get('form').trigger('submit');
      await dialog.trigger('keydown', { key: 'Escape' });
    }
    expect(ui.get('[aria-label=Undo]').attributes('disabled')).toBeDefined();
    expect(await saved()).toEqual(blocks);
  },
);

it('never reassigns a number still mentioned in visible text or renumbers later captions', async () => {
  const blocks = [line('See Figure 2.'), picture, line('Body'), line('Figure 1: River'), picture, table];
  const { open, saved } = await documentWith(blocks);
  const dialog = await open('Insert caption');
  await dialog.get('input').setValue('New title');
  await dialog.get('select').setValue('1');
  expect(dialog.text()).toContain('after the last Figure');
  expect(dialog.get('.primary').attributes('disabled')).toBeDefined();
  await dialog.get('select').setValue('4');
  expect(dialog.text()).toContain('already mentioned');
  expect(dialog.get('.primary').attributes('disabled')).toBeDefined();
  await dialog.get('form').trigger('submit');
  await dialog.get('select').setValue('5');
  await dialog.get('form').trigger('submit');
  expect(await saved()).toEqual([...blocks, line('Table 1: New title')]);
});

it('keeps a selection, a link and existing captions intact and refuses untracked edits while suggesting', async () => {
  const blocks = [
    { ...line('Read this'), runs: [{ text: 'Read ', link: 'https://example.test' }, { text: 'this' }] },
    picture,
    line('Figure 1: River'),
  ];
  const { ui, open, saved } = await documentWith(blocks);
  for (const [from, to] of [
    [2, 2],
    [5, 9],
  ] as const) {
    await choose(ui.get('[aria-label="Paragraph 1"]'), from, to);
    const dialog = await open('Cross-reference');
    expect(dialog.get('.primary').attributes('disabled')).toBeDefined();
    await dialog.trigger('keydown', { key: 'Escape' });
  }
  const duplicate = await open('Insert caption');
  expect(duplicate.text()).toContain('already');
  await duplicate.trigger('keydown', { key: 'Escape' });
  await ui.get('[aria-label="Writing mode"]').setValue('suggest');
  const dialog = await open('Cross-reference');
  expect(dialog.text()).toContain('Switch to Editing');
  await dialog.get('form').trigger('submit');
  await dialog.trigger('keydown', { key: 'Escape' });
  expect(await saved()).toEqual(blocks);
});

it('counts caption numbers again when pasted paragraphs arrive before an existing caption', async () => {
  const blocks = [line('See.'), picture, line('Figure 1: River'), line('End')];
  const { ui, saved } = await documentWith(blocks);
  await ui.get('[aria-label="Edit paragraph 3"]').trigger('click');
  await flushPromises();
  await choose(ui.get('[aria-label="Paragraph 3"]'), 0);
  const event = new Event('paste', { cancelable: true, bubbles: true });
  Object.defineProperty(event, 'clipboardData', {
    value: { getData: (type: string) => (type === 'text/plain' ? 'Figure 1: Hills\n\n' : '') },
  });
  ui.get('[aria-label="Paragraph 3"]').element.dispatchEvent(event);
  await flushPromises();
  expect(ui.text()).toContain('counted again');
  expect((await saved()).map((b) => b.text)).toEqual(['See.', '', 'Figure 1: Hills', 'Figure 2: River', 'End']);
  await ui.get('[aria-label=Undo]').trigger('click');
  await flushPromises();
  expect((await saved()).map((b) => b.text)).toEqual(['See.', '', 'Figure 1: River', 'End']);
  ui.unmount();
});

it('counts remaining captions again after a caption goes away and leaves hidden words out', () => {
  const counted = recount([
    line('Intro'),
    line('Figure 1: River'),
    { ...line('Figure 9: Secret'), hidden: true, locked: true },
    line('Figure 3: Banks'),
    line('Table 2: Depths'),
  ]);
  expect(counted.blocks.map((b) => b.text)).toEqual([
    'Intro',
    'Figure 1: River',
    'Figure 9: Secret',
    'Figure 2: Banks',
    'Table 1: Depths',
  ]);
  expect(counted.captions).toBe(2);
  expect(counted.sources).toBe(0);
});
