import { flushPromises, mount } from '@vue/test-utils';
import { beforeEach, expect, it, vi } from 'vitest';

const { quickNote, onQuickClose } = vi.hoisted(() => ({ quickNote: vi.fn(), onQuickClose: vi.fn() }));
vi.mock('@/lib/bridge', async (real) => ({ ...(await real<object>()), quickNote, onQuickClose }));
const { default: QuickNoteWindow } = await import('@/views/QuickNoteWindow.vue');
let close: () => void;
beforeEach(() => {
  quickNote.mockReset().mockResolvedValue(undefined);
  onQuickClose.mockImplementation(async (f: () => void) => {
    close = f;
    return () => {};
  });
});

it('keeps the words when it is closed, with the first line as the title', async () => {
  const w = mount(QuickNoteWindow);
  await flushPromises();
  await w.get('textarea').setValue('Call Aoife\nabout the boat');
  close();
  await flushPromises();
  expect(quickNote).toHaveBeenCalledWith('Call Aoife', 'Call Aoife\nabout the boat', false);
  w.unmount();
});
it('keeps the words in the window when they could not be saved', async () => {
  quickNote.mockRejectedValue(new Error('disk'));
  const w = mount(QuickNoteWindow);
  await w.get('textarea').setValue('Do not lose this');
  await w.get('textarea').trigger('keydown', { key: 'Escape' });
  await flushPromises();
  expect(w.get('textarea').element.value).toBe('Do not lose this');
  expect(w.get('[role=alert]').text()).toContain('Couldn’t keep this note');
  quickNote.mockResolvedValue(undefined);
  await w
    .findAll('button')
    .find((b) => b.text() === 'Discard')!
    .trigger('click');
  await flushPromises();
  expect(quickNote).toHaveBeenLastCalledWith('', '', false);
  w.unmount();
});
