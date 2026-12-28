import { flushPromises, mount } from '@vue/test-utils';
import { expect, it, vi } from 'vitest';
import WordReview from '@/words/WordReview.vue';
import { unsaved, savers } from '@/lib/store';
import type { OpenedFile } from '@/bindings/OpenedFile';
const call = vi.hoisted(() => vi.fn());
vi.mock('@/lib/bridge', async (real) => ({ ...(await real<typeof import('@/lib/bridge')>()), call }));
const file = { handle: 'handle', name: 'Letter.docx' } as OpenedFile;
async function setup() {
  // An open margin is remembered for the next document, so each test starts with a new person.
  localStorage.clear();
  call.mockReset().mockImplementation(async (op, args) => {
    if (op === 'pickSave') return { grant: 'grant' };
    if (op === 'pickFiles') return [{ ...file, handle: 'older' }];
    if (args.kind === 'words.read')
      return {
        revision: 'check',
        comments: true,
        blocks: [
          { text: args.handles[0] === 'older' ? 'Earlier' : 'Original', locked: false },
          { locked: true, text: 'Table' },
        ],
      };
    return { warnings: [] };
  });
  const ui = mount(WordReview, { props: { id: 'words', file } });
  await flushPromises();
  const action = async (label: string) => {
    const button = ui.findAll('button').find((b) => b.text() === label || b.attributes('aria-label') === label);
    expect(button, label).toBeDefined();
    await button!.trigger('click');
    await flushPromises();
  };
  return { ui, action };
}
it('edits a copy, keeps protected blocks and passes only the chosen grant and source handle', async () => {
  const { ui, action } = await setup();
  expect(ui.text()).toContain('Kept as it is');
  await ui.get('select[aria-label="Writing mode"]').setValue('suggest');
  await ui.get('textarea[aria-label="Paragraph 1"]').setValue('Tomorrow');
  await ui.get('textarea[aria-label="Comment"]').setValue('Why?');
  await action('Add comment');
  expect(unsaved.get('words')?.()).toBe(true);
  expect(await savers.get('words')?.()).toBe(true);
  expect(call).toHaveBeenCalledWith('pickSave', { name: 'Letter (edited).docx' });
  expect(call).toHaveBeenCalledWith(
    'runTool',
    expect.objectContaining({
      kind: 'words.save',
      saveGrant: 'grant',
      handles: ['handle'],
      params: expect.objectContaining({
        format: 'docx',
        revision: 'check',
        blocks: [
          expect.objectContaining({ before: 'Original', text: 'Tomorrow', comment: 'Why?' }),
          { locked: true, text: 'Table' },
        ],
      }),
    }),
  );
  expect(unsaved.get('words')?.()).toBe(false);
  ui.unmount();
  expect(savers.has('words')).toBe(false);
});
it('reviews changes against an earlier copy, undoes a refusal and keeps DOCX dirty after PDF export', async () => {
  const { ui, action } = await setup();
  await action('Tools');
  await action('Compare with earlier DOCX');
  await action('Refuse');
  expect((ui.get('textarea[aria-label="Paragraph 1"]').element as HTMLTextAreaElement).value).toBe('Earlier');
  await action('Undo');
  await action('Accept');
  await ui.get('textarea[aria-label="Paragraph 1"]').setValue('Final');
  await action('Save as PDF');
  expect(call).toHaveBeenCalledWith(
    'runTool',
    expect.objectContaining({ kind: 'words.save', params: expect.objectContaining({ format: 'pdf' }) }),
  );
  expect(unsaved.get('words')?.()).toBe(true);
  ui.unmount();
});
it('displays imported review authors, dates and anchored comments and allows accepting an imported change', async () => {
  call.mockReset().mockResolvedValue({
    revision: 'token',
    comments: false,
    blocks: [{ locked: true, text: 'Tomorrow', before: 'Today', author: 'Ava' }],
    notes: [{ index: 0, author: 'Dan', text: 'When exactly?' }],
  });
  const ui = mount(WordReview, { props: { id: 'imported', file } });
  await flushPromises();
  expect(ui.text()).toContain('Ava');
  expect(ui.text()).toContain('Dan');
  expect(ui.text()).toContain('When exactly?');
  await ui
    .findAll('button')
    .find((b) => b.text() === 'Accept')!
    .trigger('click');
  expect(ui.text()).not.toContain('Today');
  expect(ui.text()).toContain('When exactly?');
  expect(unsaved.get('imported')?.()).toBe(true);
  ui.unmount();
});
it('protects a draft comment from moving to an earlier paragraph through undo', async () => {
  const { ui, action } = await setup();
  await action('Insert');
  await action('Add paragraph');
  // The margin stays closed until something is in it or a person asks for it.
  expect(ui.find('textarea[aria-label="Comment"]').exists()).toBe(false);
  await ui.get('button[title="Changes and comments"]').trigger('click');
  await ui.get('textarea[aria-label="Comment"]').setValue('Only for paragraph three');
  await action('Undo');
  expect(ui.find('[aria-label="Paragraph 3"]').exists()).toBe(true);
  await action('Add comment');
  expect(await savers.get('words')?.()).toBe(true);
  expect(call).toHaveBeenCalledWith(
    'runTool',
    expect.objectContaining({
      kind: 'words.save',
      params: expect.objectContaining({
        blocks: [
          expect.objectContaining({ text: 'Original' }),
          expect.objectContaining({ locked: true }),
          expect.objectContaining({ comment: 'Only for paragraph three' }),
        ],
      }),
    }),
  );
  ui.unmount();
});
