import { flushPromises, mount } from '@vue/test-utils';
import { beforeEach, expect, it, vi } from 'vitest';

const { quickNote, quickDraft, onQuickClose } = vi.hoisted(() => ({
  quickNote: vi.fn(),
  quickDraft: vi.fn(),
  onQuickClose: vi.fn(),
}));
vi.mock('@/lib/bridge', async (real) => ({ ...(await real<object>()), quickNote, quickDraft, onQuickClose }));
const { default: QuickNoteWindow } = await import('@/views/QuickNoteWindow.vue');
let close: () => void;
beforeEach(() => {
  quickNote.mockReset().mockResolvedValue(true);
  quickDraft.mockReset().mockResolvedValue(null);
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
  expect(quickNote).toHaveBeenCalledWith('Call Aoife', 'Call Aoife\nabout the boat', false, '');
  w.unmount();
});
it('keeps the words in the window when they could not be saved', async () => {
  quickNote.mockRejectedValue(new Error('disk'));
  const w = mount(QuickNoteWindow);
  await flushPromises();
  await w.get('textarea').setValue('Do not lose this');
  await w.get('textarea').trigger('keydown', { key: 'Escape' });
  await flushPromises();
  expect(w.get('textarea').element.value).toBe('Do not lose this');
  expect(w.get('[role=alert]').text()).toContain('Couldn’t keep this note');
  quickNote.mockResolvedValue(true);
  await w
    .findAll('button')
    .find((b) => b.text() === 'Discard')!
    .trigger('click');
  await flushPromises();
  expect(quickNote).toHaveBeenLastCalledWith('', '', false, '');
  w.unmount();
});

it('restores the last checkpoint after a failed save and a restart, without saving it again on load', async () => {
  let copy = { text: '', revision: '' };
  quickDraft.mockImplementation(async (edit?: typeof copy) => {
    if (edit) copy = { text: edit.text, revision: 'first' };
    return copy;
  });
  quickNote.mockRejectedValueOnce(new Error('no folder'));
  const w = mount(QuickNoteWindow);
  await flushPromises();
  await w.get('textarea').setValue('Buy tea');
  close();
  await flushPromises();
  expect(copy.text).toBe('Buy tea');
  expect(quickNote).toHaveBeenCalledWith('Buy tea', 'Buy tea', false, 'first');
  expect(w.get('[role=alert]').text()).toContain('Couldn’t keep');
  w.unmount();
  const again = mount(QuickNoteWindow);
  await flushPromises();
  expect(again.get('textarea').element.value).toBe('Buy tea');
  expect(again.get('[role=status]').text()).toContain('Recovered');
  // A quit or update just after launch cannot publish a recovered note to a different notebook.
  close();
  await flushPromises();
  expect(quickNote).toHaveBeenCalledTimes(1);
  await again.get('.primary').trigger('click');
  await flushPromises();
  expect(quickNote).toHaveBeenCalledTimes(2);
  expect(quickNote).toHaveBeenLastCalledWith('Buy tea', 'Buy tea', false, 'first');
  again.unmount();
});

it('does not send text for recovery when it is off, and keeps the text if discard fails', async () => {
  const w = mount(QuickNoteWindow);
  await flushPromises();
  await w.get('textarea').setValue('Only here');
  quickNote.mockRejectedValueOnce(new Error('could not discard'));
  await w
    .findAll('button')
    .find((b) => b.text() === 'Discard')!
    .trigger('click');
  await flushPromises();
  expect(w.get('textarea').element.value).toBe('Only here');
  expect(quickDraft.mock.calls).toEqual([[]]);
  expect(quickNote).toHaveBeenCalledWith('', '', false, '');
  w.unmount();
});

it('waits for the pending checkpoint before discarding and ignores repeated close requests', async () => {
  let finish!: () => void;
  quickDraft.mockResolvedValueOnce({ text: '', revision: '' }).mockImplementationOnce(
    () =>
      new Promise((resolve) => {
        finish = () => resolve({ text: 'Keep', revision: 'old' });
      }),
  );
  const w = mount(QuickNoteWindow);
  await flushPromises();
  await w.get('textarea').setValue('Keep');
  await flushPromises();
  await w
    .findAll('button')
    .find((b) => b.text() === 'Discard')!
    .trigger('click');
  close();
  expect(quickNote).not.toHaveBeenCalled();
  expect(w.get('textarea').element.readOnly).toBe(true);
  finish();
  await flushPromises();
  expect(quickNote.mock.calls).toEqual([['', '', false, 'old']]);
  expect(w.get('textarea').element.value).toBe('');
  w.unmount();
});

it('does not save twice when removing a completed note’s recovery copy needs another try', async () => {
  quickDraft.mockResolvedValueOnce({ text: 'Keep', revision: 'r' });
  quickNote.mockResolvedValueOnce(false);
  const w = mount(QuickNoteWindow);
  await flushPromises();
  await w.get('.primary').trigger('click');
  await flushPromises();
  expect(w.get('[role=alert]').text()).toContain('saved');
  close();
  await flushPromises();
  expect(quickNote.mock.calls).toEqual([
    ['Keep', 'Keep', false, 'r'],
    ['', '', false, 'r'],
  ]);
  w.unmount();
});

it('flushes the latest edit before closing, even when the first checkpoint is still writing', async () => {
  let finish!: () => void;
  quickDraft
    .mockResolvedValueOnce({ text: '', revision: '' })
    .mockImplementationOnce(
      () =>
        new Promise((resolve) => {
          finish = () => resolve({ text: 'A', revision: 'one' });
        }),
    )
    .mockResolvedValueOnce({ text: 'AB', revision: 'two' });
  const w = mount(QuickNoteWindow);
  await flushPromises();
  await w.get('textarea').setValue('A');
  await flushPromises();
  await w.get('textarea').setValue('AB');
  close();
  expect(quickNote).not.toHaveBeenCalled();
  finish();
  await flushPromises();
  expect(quickDraft).toHaveBeenLastCalledWith({ text: 'AB', revision: 'one' });
  expect(quickNote.mock.calls).toEqual([['AB', 'AB', false, 'two']]);
  w.unmount();
});

it('resumes recovery after opting back in without replacing a different copy', async () => {
  const w = mount(QuickNoteWindow);
  await flushPromises();
  await w.get('textarea').setValue('Only here');
  quickDraft.mockResolvedValueOnce({ text: '', revision: '' }).mockResolvedValueOnce({ text: 'Only here', revision: 'mine' });
  window.dispatchEvent(new Event('focus'));
  await flushPromises();
  expect(quickDraft).toHaveBeenLastCalledWith({ text: 'Only here', revision: '' });
  quickDraft.mockResolvedValueOnce({ text: 'From somewhere else', revision: 'other' });
  window.dispatchEvent(new Event('focus'));
  await flushPromises();
  expect(w.get('textarea').element.value).toBe('Only here');
  expect(w.get('[role=status]').text()).toContain('left in place');
  close();
  await flushPromises();
  expect(quickNote).toHaveBeenCalledWith('Only here', 'Only here', false, '');
  w.unmount();
});

it('reports a recovery write failure without blocking a normal save', async () => {
  quickDraft.mockResolvedValueOnce({ text: '', revision: '' }).mockRejectedValue(new Error('no space'));
  const w = mount(QuickNoteWindow);
  await flushPromises();
  await w.get('textarea').setValue('Wait');
  await flushPromises();
  expect(w.get('[role=status]').text()).toContain('Couldn’t keep a recovery copy');
  close();
  await flushPromises();
  expect(quickNote).toHaveBeenCalledWith('Wait', 'Wait', false, '');
  w.unmount();
});
