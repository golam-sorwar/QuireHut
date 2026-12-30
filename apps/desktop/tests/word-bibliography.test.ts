import { enableAutoUnmount, flushPromises, mount } from '@vue/test-utils';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { savers } from '@/lib/store';
import WordReview from '@/words/WordReview.vue';
import type { Block } from '@/words/review';
import { choose, write } from './word-hand';

const call = vi.hoisted(() => vi.fn());
vi.mock('@/lib/bridge', async (real) => ({ ...(await real<typeof import('@/lib/bridge')>()), call }));
enableAutoUnmount(afterEach);
beforeEach(() => localStorage.clear());

async function documentWith(blocks: Block[]) {
  call.mockReset().mockImplementation(async (op, args) => {
    if (op === 'pickSave') return { grant: 'copy' };
    if (args.kind === 'words.draft') return null;
    if (args.kind === 'words.read') return { blocks, revision: 'start', comments: true };
    return { warnings: [] };
  });
  const ui = mount(WordReview, { props: { id: 'sources' }, attachTo: document.body, global: { stubs: { teleport: true } } });
  await flushPromises();
  async function open() {
    await ui.get('[data-title=Insert]').trigger('click');
    await ui.get('[aria-label="Sources and references"]').trigger('click');
    return ui.get('[role=dialog]');
  }
  async function saved() {
    await savers.get('sources')!();
    return call.mock.calls.findLast(([, args]) => args.kind === 'words.save')![1].params.blocks as Block[];
  }
  return { ui, open, saved };
}

it('adds a citation and editable reference together without replacing nearby words or objects', async () => {
  const blocks = [
    { text: 'See this.', locked: false, source: 0, format: { italic: true } },
    { text: 'Keep me', locked: true, source: 1 },
  ];
  const { ui, open, saved } = await documentWith(blocks);
  await choose(ui.get('[aria-label="Paragraph 1"]'), 8);
  const dialog = await open();
  const title = dialog.get('[aria-label="Source title"]');
  expect(document.activeElement).toBe(title.element);
  await title.setValue('  The river & its banks  ');
  await dialog.get('[aria-label="Author or organisation"]').setValue('林');
  await dialog.get('[aria-label="Year"]').setValue('2025');
  await dialog.get('[aria-label="Publisher or web address"]').setValue('https://example.test/book');
  const reference = '[1] 林 (2025). The river & its banks. https://example.test/book';
  expect(dialog.text()).toContain(reference);
  await dialog.get('.primary').trigger('click');
  await flushPromises();
  expect(document.activeElement).toBe(ui.get('[aria-label="Paragraph 1"]').element);
  const copy = await saved();
  expect(copy).toHaveLength(4);
  expect(copy[0]).toEqual({ ...blocks[0], text: 'See this [1].' });
  expect(copy[1]).toEqual(blocks[1]);
  expect(copy[2]).toMatchObject({ heading: 1, text: 'References', locked: false });
  expect(copy[3]).toEqual({ text: reference, locked: false });
  await ui.get('[aria-label=Undo]').trigger('click');
  expect(await saved()).toEqual(blocks);
  await ui.get('[aria-label=Redo]').trigger('click');
  const edit = await open();
  await edit.get('[aria-label=Source]').setValue('1');
  expect(edit.get('button[type=submit]').text()).toBe('Edit on page');
  await edit.get('button[type=submit]').trigger('click');
  await flushPromises();
  expect(document.activeElement).toBe(ui.get('[aria-label="Paragraph 4"]').element);
  await write(ui.get('[aria-label="Paragraph 4"]'), '[1] Corrected title.');
  expect((await saved())[3]!.text).toBe('[1] Corrected title.');
});

it('reuses visible sources after reopening, appends once and never replaces a selection', async () => {
  const blocks = [
    { text: 'Read on', locked: false, source: 0 },
    { text: 'References', heading: 1, locked: false, source: 1 },
    { text: '[1] First.', locked: false, source: 2 },
  ];
  const { ui, open, saved } = await documentWith(blocks);
  await choose(ui.get('[aria-label="Paragraph 1"]'), 0, 4);
  const dialog = await open();
  const title = dialog.get('[aria-label="Source title"]');
  await title.setValue('  ');
  expect(dialog.get('button[type=submit]').attributes('disabled')).toBeDefined();
  await title.setValue('First');
  expect(dialog.text()).toContain('already');
  expect(dialog.get('button[type=submit]').attributes('disabled')).toBeDefined();
  await title.setValue('Second?');
  expect(dialog.get('.primary').attributes('disabled')).toBeDefined();
  await dialog.get('button[type=submit]').trigger('click');
  expect(await saved()).toEqual([...blocks, { text: '[2] Second?', locked: false }]);
  await ui.get('[aria-label="Edit paragraph 1"]').trigger('click');
  await choose(ui.get('[aria-label="Paragraph 1"]'), 7);
  const cite = await open();
  await cite.get('[aria-label=Source]').setValue('2');
  await cite.get('.primary').trigger('click');
  const copy = await saved();
  expect(copy.map((b) => b.text)).toEqual(['Read on [2]', 'References', '[1] First.', '[2] Second?']);
  expect(copy.slice(1, 3)).toEqual(blocks.slice(1));
});

it('does not expose hidden sources or guess how to extend an unfamiliar list', async () => {
  const blocks = [
    { text: 'Read on', locked: false },
    { text: 'References', heading: 1, locked: false },
    { text: '[1] Private.', locked: true, hidden: true },
    { text: '[4] Other.', locked: false },
  ];
  const { open, saved } = await documentWith(blocks);
  const dialog = await open();
  expect(dialog.html()).not.toContain('Private');
  expect(dialog.text()).toContain('numbered');
  expect(dialog.find('form').exists()).toBe(false);
  await dialog.trigger('keydown', { key: 'Escape' });
  expect(await saved()).toEqual(blocks);
});

it('keeps links intact, cancels an unfinished source and refuses untracked changes while suggesting', async () => {
  const blocks = [{ text: 'Read on', locked: false, runs: [{ text: 'Read on', link: 'https://example.test' }] }];
  const { ui, open, saved } = await documentWith(blocks);
  await choose(ui.get('[aria-label="Paragraph 1"]'), 4);
  const dialog = await open();
  await dialog.get('[aria-label="Source title"]').setValue('First');
  expect(dialog.get('.primary').attributes('disabled')).toBeDefined();
  await dialog.trigger('keydown', { key: 'Escape' });
  expect(await saved()).toEqual(blocks);
  await ui.get('[aria-label="Writing mode"]').setValue('suggest');
  const second = await open();
  expect((second.get('[aria-label="Source title"]').element as HTMLInputElement).value).toBe('');
  await second.get('[aria-label="Source title"]').setValue('Second');
  expect(second.text()).toContain('Switch to Editing');
  expect(second.get('button[type=submit]').attributes('disabled')).toBeDefined();
  await second.get('form').trigger('submit');
  await second.trigger('keydown', { key: 'Escape' });
  expect(ui.get('[aria-label=Undo]').attributes('disabled')).toBeDefined();
  expect(await saved()).toEqual(blocks);
});

it('counts source numbers again when an entry arrives between existing ones', async () => {
  const blocks = [
    { text: 'Read on', locked: false },
    { text: 'References', heading: 1, locked: false },
    { text: '[1] First.', locked: false },
    { text: '[2] Second.', locked: false },
  ];
  const { ui, saved } = await documentWith(blocks);
  await ui.get('[aria-label="Edit paragraph 4"]').trigger('click');
  await flushPromises();
  await choose(ui.get('[aria-label="Paragraph 4"]'), 0);
  const event = new Event('paste', { cancelable: true, bubbles: true });
  Object.defineProperty(event, 'clipboardData', {
    value: { getData: (type: string) => (type === 'text/plain' ? '[2] Inserted.\n\n' : '') },
  });
  ui.get('[aria-label="Paragraph 4"]').element.dispatchEvent(event);
  await flushPromises();
  expect(ui.text()).toContain('counted again');
  expect((await saved()).map((b) => b.text)).toEqual(['Read on', 'References', '[1] First.', '[2] Inserted.', '[3] Second.']);
  await ui.get('[aria-label=Undo]').trigger('click');
  await flushPromises();
  expect((await saved()).map((b) => b.text)).toEqual(['Read on', 'References', '[1] First.', '[2] Second.']);
  ui.unmount();
});
