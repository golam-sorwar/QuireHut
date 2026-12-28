import { flushPromises, mount } from '@vue/test-utils';
import { expect, it, vi } from 'vitest';
import WordReview from '@/words/WordReview.vue';
import { savers } from '@/lib/store';
const call = vi.hoisted(() => vi.fn());
vi.mock('@/lib/bridge', async (real) => ({ ...(await real<typeof import('@/lib/bridge')>()), call }));
async function setup() {
  call.mockReset().mockImplementation(async (op, args) => {
    if (op === 'pickSave') return { grant: 'copy' };
    if (args?.kind === 'words.draft') return null;
    if (args?.kind === 'words.read')
      return {
        blocks: [
          { text: 'One two three', locked: false, source: 0 },
          { text: 'Second', locked: false, source: 1 },
        ],
        revision: 'check',
        comments: true,
      };
    return { warnings: [] };
  });
  const ui = mount(WordReview, { props: { id: 'select' }, attachTo: document.body });
  await flushPromises();
  return ui;
}
async function saved() {
  await savers.get('select')?.();
  return call.mock.calls.filter(([, a]) => a.kind === 'words.save').at(-1)?.[1].params.blocks;
}
it('formats a selected word and reverts a mixed edit as one action', async () => {
  const ui = await setup();
  const box = ui.get<HTMLTextAreaElement>('textarea[aria-label="Paragraph 1"]');
  box.element.setSelectionRange(4, 7);
  await box.trigger('select');
  await ui.get('[aria-label="Bold"]').trigger('click');
  const savedBlocks = await saved();
  expect(savedBlocks[0].runs.map((r: { text: string }) => r.text)).toEqual(['One ', 'two', ' three']);
  expect(savedBlocks[0].runs[1].format.bold).toBe(true);
  expect(ui.get('[contenteditable=true]').text()).toBe('One two three');
  await ui.get('[aria-label="Undo"]').trigger('click');
  expect(ui.get<HTMLTextAreaElement>('[aria-label="Paragraph 1"]').element.value).toBe('One two three');
  ui.unmount();
});
it('splits, joins and inserts a table at the caret without moving the next paragraph', async () => {
  const ui = await setup();
  const box = ui.get<HTMLTextAreaElement>('[aria-label="Paragraph 1"]');
  box.element.setSelectionRange(4, 4);
  await box.trigger('keydown', { key: 'Enter' });
  await flushPromises();
  expect((await saved()).map((b: { text: string }) => b.text)).toEqual(['One ', 'two three', 'Second']);
  const second = ui.get<HTMLTextAreaElement>('[aria-label="Paragraph 2"]');
  second.element.setSelectionRange(0, 0);
  await second.trigger('keydown', { key: 'Backspace' });
  await flushPromises();
  const joined = ui.get<HTMLTextAreaElement>('[aria-label="Paragraph 1"]');
  joined.element.setSelectionRange(4, 4);
  await joined.trigger('select');
  await ui.get('[aria-label="Insert table"]').trigger('click');
  const result = await saved();
  expect(result[0].text).toBe('One ');
  expect(result[1].table.rows.length).toBe(3);
  expect(result[2].text).toBe('two three');
  expect(result[3].source).toBe(1);
  ui.unmount();
});
it('activates a mixed paragraph from the keyboard without also splitting it', async () => {
  const ui = await setup();
  const box = ui.get<HTMLTextAreaElement>('[aria-label="Paragraph 1"]');
  box.element.setSelectionRange(4, 7);
  await box.trigger('select');
  await ui.get('[aria-label="Bold"]').trigger('click');
  await ui.get('[aria-label="Edit paragraph 2"]').trigger('click');
  const item = ui.get('[aria-label="Edit paragraph 1"]');
  const event = new KeyboardEvent('keydown', { key: 'Enter', bubbles: true, cancelable: true });
  const stop = vi.spyOn(event, 'stopPropagation');
  item.element.dispatchEvent(event);
  await flushPromises();
  expect(stop).toHaveBeenCalled();
  expect(ui.find('[aria-label="Paragraph 1"]').exists()).toBe(true);
  expect(await saved()).toHaveLength(2);
  ui.unmount();
});
it('pastes only literal data and never allows browser markup to enter the editor', async () => {
  const ui = await setup();
  const box = ui.get<HTMLTextAreaElement>('[aria-label="Paragraph 1"]');
  box.element.setSelectionRange(0, 3);
  await box.trigger('select');
  await ui.get('[aria-label="Italic"]').trigger('click');
  const paste = new Event('paste', { cancelable: true, bubbles: true });
  Object.defineProperty(paste, 'clipboardData', {
    value: { getData: (type: string) => (type === 'text/html' ? '<img src="local">' : '') },
  });
  ui.get('[aria-label="Paragraph 1"]').element.dispatchEvent(paste);
  expect(paste.defaultPrevented).toBe(true);
  expect((await saved())[0].text).toBe('One two three');
  ui.unmount();
});
it('copies a keyboard range across paragraphs and cuts it as one undoable change', async () => {
  const ui = await setup();
  const box = ui.get<HTMLTextAreaElement>('[aria-label="Paragraph 1"]');
  box.element.setSelectionRange(4, 4);
  await box.trigger('keydown', { key: 'ArrowDown', shiftKey: true });
  await flushPromises();
  // The paragraph is shown in a way that can be partly shaded now. The keyboard has to be with it.
  const line = ui.get('[aria-label="Paragraph 1"]');
  expect(document.activeElement).toBe(line.element);
  const clipboard = { setData: vi.fn() };
  await line.trigger('cut', { clipboardData: clipboard });
  expect(clipboard.setData).toHaveBeenCalledWith('text/plain', 'two three\nSecond');
  expect((await saved())[0].text).toBe('One ');
  await ui.get('[aria-label="Undo"]').trigger('click');
  expect(await saved()).toHaveLength(2);
  ui.unmount();
});
it('navigates to paragraph boundaries without jumping to the next item while selecting', async () => {
  const ui = await setup();
  const box = ui.get<HTMLTextAreaElement>('[aria-label="Paragraph 1"]');
  box.element.setSelectionRange(13, 13);
  await box.trigger('keydown', { key: 'ArrowRight', shiftKey: true });
  expect(ui.find('[aria-label="Paragraph 1"]').exists()).toBe(true);
  // Home belongs to the line and is left to the text field. With Ctrl it goes to the start of the document.
  const home = new KeyboardEvent('keydown', { key: 'Home', bubbles: true, cancelable: true });
  box.element.dispatchEvent(home);
  expect(home.defaultPrevented).toBe(false);
  await box.trigger('keydown', { key: 'Home', ctrlKey: true });
  await flushPromises();
  expect(ui.get<HTMLTextAreaElement>('[aria-label="Paragraph 1"]').element.selectionStart).toBe(0);
  ui.unmount();
});
it('restores the selected paragraph and caret when undoing a join', async () => {
  const ui = await setup();
  await ui.get('[aria-label="Edit paragraph 2"]').trigger('click');
  await flushPromises();
  const second = ui.get<HTMLTextAreaElement>('[aria-label="Paragraph 2"]');
  second.element.setSelectionRange(0, 0);
  await second.trigger('keydown', { key: 'Backspace' });
  await ui.get('[aria-label="Undo"]').trigger('click');
  await flushPromises();
  expect(ui.get<HTMLTextAreaElement>('[aria-label="Paragraph 2"]').element.selectionStart).toBe(0);
  ui.unmount();
});
