import { words, write } from './word-hand';
import { flushPromises, mount } from '@vue/test-utils';
import { expect, it, vi } from 'vitest';
import WordReview from '@/words/WordReview.vue';
import { unsaved, savers } from '@/lib/store';
import type { OpenedFile } from '@/bindings/OpenedFile';
import { compare, type Block } from '@/words/review';
const call = vi.hoisted(() => vi.fn());
vi.mock('@/lib/bridge', async (real) => ({ ...(await real<typeof import('@/lib/bridge')>()), call }));
const file = { handle: 'handle', name: 'Letter.docx' } as OpenedFile;
const lines = (...texts: string[]): Block[] => texts.map((text, source) => ({ text, source, locked: false }));
async function setup(versions?: { current: Block[]; older: Block[] }) {
  // An open margin is remembered for the next document, so each test starts with a new person.
  localStorage.clear();
  call.mockReset().mockImplementation(async (op, args) => {
    if (op === 'pickSave') return { grant: 'grant' };
    if (op === 'pickFiles') return [{ ...file, handle: 'older' }];
    if (args.kind === 'words.read')
      return {
        revision: 'check',
        comments: true,
        blocks: versions?.[args.handles[0] === 'older' ? 'older' : 'current'] ?? [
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
  await write(ui.get('[aria-label="Paragraph 1"]'), 'Tomorrow');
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
  expect(words(ui.get('[aria-label="Paragraph 1"]'))).toBe('Earlier');
  await action('Undo');
  await action('Accept');
  await write(ui.get('[aria-label="Paragraph 1"]'), 'Final');
  await action('Save as PDF');
  expect(call).toHaveBeenCalledWith(
    'runTool',
    expect.objectContaining({ kind: 'words.save', params: expect.objectContaining({ format: 'pdf' }) }),
  );
  expect(unsaved.get('words')?.()).toBe(true);
  ui.unmount();
});
it('shows changed positions without inventing replacements or changing the copy', async () => {
  const { ui, action } = await setup({ current: lines('Third', 'First', 'Second'), older: lines('First', 'Second', 'Third') });
  await action('Tools');
  await action('Compare with earlier DOCX');
  expect(ui.text()).toContain('Moved text');
  expect(ui.get('.review').text()).toContain('Paragraph 3 → 1');
  expect(ui.get('.review').text()).toContain('Third');
  await action('Next move');
  expect(ui.get('.review').text()).toContain('Paragraph 1 → 2');
  await action('Paragraph 1 → 2');
  expect(ui.get('textarea[aria-label="Comment"]').attributes('placeholder')).toContain('paragraph 2');
  expect(ui.find('.review del').exists()).toBe(false);
  expect(unsaved.get('words')?.()).toBe(false);
  await write(ui.get('[aria-label="Paragraph 2"]'), 'Changed');
  expect(ui.text()).not.toContain('Moved text');
  ui.unmount();
});
it('keeps moved text out of suggestions when another paragraph changed', async () => {
  const { ui, action } = await setup({ current: lines('B', 'A', 'After'), older: lines('A', 'B', 'Before') });
  await action('Tools');
  await action('Compare with earlier DOCX');
  expect(ui.findAll('.review del').map((el) => el.text())).toEqual(['Before']);
  expect(ui.get('.review').text()).toContain('Moved text');
  await action('Refuse');
  expect(ui.findAll('.para[data-at]').map(words)).toEqual(['B', 'A', 'Before']);
  ui.unmount();
});
it('does not pair repeated text even when one occurrence stayed in place', async () => {
  const { ui, action } = await setup({ current: lines('Same', 'Other', 'Same'), older: lines('Same', 'Same', 'Other') });
  for (const item of ['Compare with earlier DOCX', 'Restore paragraph from DOCX']) {
    await action('Tools');
    await action(item);
    expect(ui.text()).toContain('Repeated text');
    expect(ui.find('.review del, [role="dialog"]').exists()).toBe(false);
    expect(unsaved.get('words')?.()).toBe(false);
  }
  ui.unmount();
});
it('brings a missing paragraph back from the review margin as one undoable edit', async () => {
  const { ui, action } = await setup({ current: lines('First', 'Third'), older: lines('First', 'Second', 'Third') });
  await action('Tools');
  await action('Compare with earlier DOCX');
  expect(ui.get('.review').text()).toContain('Missing paragraph');
  expect(ui.get('.review').text()).toContain('Second');
  await action('Restore paragraph 2');
  expect(words(ui.get('[aria-label="Paragraph 2"]'))).toBe('Second');
  expect(unsaved.get('words')?.()).toBe(true);
  await action('Undo');
  expect(ui.find('[aria-label="Paragraph 3"]').exists()).toBe(false);
  expect(unsaved.get('words')?.()).toBe(false);
  ui.unmount();
});
it('shows a new paragraph in the review margin without inventing a suggestion', async () => {
  const { ui, action } = await setup({ current: lines('First', 'Second', 'Extra'), older: lines('First', 'Second') });
  await action('Tools');
  await action('Compare with earlier DOCX');
  expect(ui.get('.review').text()).toContain('New paragraph');
  expect(ui.get('.review').text()).toContain('Extra');
  expect(ui.find('.review del, .review ins').exists()).toBe(false);
  expect(unsaved.get('words')?.()).toBe(false);
  ui.unmount();
});
it('sends a restore without wording changes to the review margin and waits for Editing there', async () => {
  const { ui, action } = await setup({ current: lines('First', 'Third'), older: lines('First', 'Second', 'Third') });
  await ui.get('select[aria-label="Writing mode"]').setValue('suggest');
  await action('Tools');
  await action('Restore paragraph from DOCX');
  expect(ui.text()).toContain('brought back in the review margin');
  await action('Restore paragraph 2');
  expect(ui.text()).toContain('Switch to Editing to add the paragraph back');
  expect(ui.find('[aria-label="Paragraph 3"]').exists()).toBe(false);
  ui.unmount();
});
it('previews a single restore and keeps unrelated changes, comments and source identities through Undo and Redo', async () => {
  const current = lines('First now', 'Second now', 'Pending');
  current[1] = { ...current[1]!, comment: 'Keep this', format: { italic: true } };
  current[2] = { ...current[2]!, before: 'Previous', author: 'Writer' };
  const { ui, action } = await setup({ current, older: lines('First then', 'Second then', 'Previous') });
  await action('Tools');
  await action('Restore paragraph from DOCX');
  const choice = ui.get('select[aria-label="Paragraph to restore"]');
  expect(choice.findAll('option')).toHaveLength(2);
  await choice.setValue('1');
  expect(ui.get('[role="dialog"]').text()).toContain('Second then');
  expect(unsaved.get('words')?.()).toBe(false);
  await action('Restore text');
  expect(words(ui.get('[aria-label="Paragraph 2"]'))).toBe('Second then');
  await action('Undo');
  expect(words(ui.get('[aria-label="Edit paragraph 2"]'))).toBe('Second now');
  expect(unsaved.get('words')?.()).toBe(false);
  await action('Redo');
  expect(await savers.get('words')?.()).toBe(true);
  expect(call).toHaveBeenCalledWith(
    'runTool',
    expect.objectContaining({
      kind: 'words.save',
      handles: ['handle'],
      params: expect.objectContaining({
        blocks: [current[0], { ...current[1], text: 'Second then' }, current[2]],
      }),
    }),
  );
  ui.unmount();
});
it('refuses partial shifts, conflicting suggestions and changes to protected content', () => {
  expect(compare(lines('B', 'C'), lines('A', 'B'))).toMatch(/do not line up/);
  expect(compare(lines('Same', 'Other', 'Same'), lines('Same', 'Same'))).toMatch(/Repeated text/);
  for (const extra of [
    { before: 'Unrelated' },
    { locked: true },
    { hidden: true },
    { runs: [{ text: 'Now', footnote: 'Note' }] },
    { runs: [{ text: 'Now', link: 'https://example.org' }] },
  ]) {
    const current = [{ locked: false, text: 'Now', ...extra }];
    expect(typeof compare(current, lines('Then'))).toBe('string');
    expect(typeof compare(lines('Then'), current)).toBe('string');
  }
});
it('pairs a moved paragraph across a new and a missing one, and keeps protected and hidden text out', () => {
  expect(compare(lines('First', 'Third', 'Second', 'New'), lines('First', 'Second', 'Third'))).toEqual({
    changes: [],
    moves: [
      { from: 2, to: 1 },
      { from: 1, to: 2 },
    ],
    added: [3],
    removed: [],
  });
  expect(compare(lines('First', 'Third', 'Second'), lines('First', 'Second', 'Third', 'Gone'))).toEqual({
    changes: [],
    moves: [
      { from: 2, to: 1 },
      { from: 1, to: 2 },
    ],
    added: [],
    removed: [{ from: 3, at: 3, text: 'Gone' }],
  });
  expect(compare(lines('First', 'Third'), lines('First', 'Second', 'Third'))).toEqual({
    changes: [],
    moves: [{ from: 2, to: 1 }],
    added: [],
    removed: [{ from: 1, at: 1, text: 'Second' }],
  });
  // Copies with the same paragraphs still offer their wording as a suggestion.
  expect(compare(lines('First', 'B'), lines('First', 'C'))).toEqual({
    changes: [{ i: 1, text: 'C' }],
    moves: [],
    added: [],
    removed: [],
  });
  // A new or missing paragraph that is not plain words still stops the comparison.
  expect(compare([...lines('First'), { text: 'Now', locked: true }], lines('First'))).toMatch(/do not line up/);
  expect(compare(lines('First'), [...lines('First'), { text: 'Gone', locked: true }])).toMatch(/do not line up/);
  expect(compare(lines('First'), [...lines('First'), { text: 'Secret', hidden: true, locked: false }])).toMatch(/do not line up/);
  expect(compare([...lines('First'), { text: 'Hidden', hidden: true, locked: false }], lines('First'))).toMatch(/do not line up/);
});
it('will not apply an earlier preview to a newer edit', async () => {
  const { ui, action } = await setup();
  await action('Tools');
  await action('Restore paragraph from DOCX');
  await write(ui.get('[aria-label="Paragraph 1"]'), 'Newer edit');
  await action('Restore text');
  expect(ui.text()).toContain('The copy changed');
  expect(words(ui.get('[aria-label="Paragraph 1"]'))).toBe('Newer edit');
  await action('Undo');
  expect(unsaved.get('words')?.()).toBe(false);
  ui.unmount();
});
it('can cancel or suggest a restoration without replacing the current wording outright', async () => {
  const { ui, action } = await setup({
    current: [{ text: 'Original', locked: false, comment: 'Question', author: 'Editor' }],
    older: lines('Earlier'),
  });
  await ui.get('select[aria-label="Writing mode"]').setValue('suggest');
  await action('Tools');
  await action('Restore paragraph from DOCX');
  await action('Cancel');
  expect(unsaved.get('words')?.()).toBe(false);
  await action('Tools');
  await action('Restore paragraph from DOCX');
  await action('Suggest text');
  expect(ui.get('.review del').text()).toBe('Original');
  expect(ui.get('.review ins').text()).toBe('Earlier');
  await action('Refuse');
  expect(ui.get('.review .card-title').text()).toContain('Editor');
  expect(words(ui.get('[aria-label="Paragraph 1"]'))).toBe('Original');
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
