import { flushPromises, mount } from '@vue/test-utils';
import { expect, it, vi } from 'vitest';
import WordReview from '@/words/WordReview.vue';
import { incoming } from '@/words/inbox';
import DocumentStudio from '@/views/DocumentStudio.vue';
import { unsaved, savers } from '@/lib/store';
const call = vi.hoisted(() => vi.fn());
vi.mock('@/lib/bridge', async (real) => ({ ...(await real<typeof import('@/lib/bridge')>()), call }));
function setup() {
  call.mockReset().mockImplementation(async (op, args) => {
    if (op === 'pickSave') return { grant: 'grant' };
    if (args?.kind === 'words.pages') return { page: 1, count: 3, image: 'AA==', warnings: [] };
    if (args?.kind === 'words.read') return { revision: '', comments: true, blocks: [{ text: 'One', locked: false }] };
    return { warnings: [] };
  });
  const ui = mount(WordReview, { props: { id: 'words' } });
  return ui;
}
it('formats a heading, applies a page break, previews the current snapshot and keeps the Word copy dirty', async () => {
  const ui = setup();
  await flushPromises();
  await ui.get('[aria-label="Paragraph style"]').setValue('2');
  await ui.get('button[aria-label="Italic"]').trigger('click');
  await ui.get('button[aria-label="Page break before"]').trigger('click');
  await ui.get('button[aria-label="Show pages"]').trigger('click');
  await flushPromises();
  expect(ui.text()).toContain('1 of 3');
  expect(unsaved.get('words')?.()).toBe(true);
  expect(await savers.get('words')?.()).toBe(true);
  expect(call).toHaveBeenCalledWith(
    'runTool',
    expect.objectContaining({
      kind: 'words.save',
      params: expect.objectContaining({
        blocks: [expect.objectContaining({ heading: 2, format: expect.objectContaining({ italic: true, pageBreak: true }) })],
      }),
    }),
  );
  ui.unmount();
});
it('renders a hand-off as a real table and keeps link identifiers out of Word saves', async () => {
  setup().unmount();
  const rows = [
    ['Participant', 'Code'],
    ['Jo', '0004'],
  ];
  incoming.set('table', {
    name: 'Class',
    rows,
    place: { name: 'Class.xlsx', key: 'local-only', id: 'local-id', cells: 'A1:B2', table: rows },
  });
  const ui = mount(DocumentStudio, { props: { id: 'table', files: [] } });
  await vi.waitFor(() => expect(ui.text()).toContain('0004'));
  expect(ui.find('table').exists()).toBe(true);
  expect(unsaved.get('table')?.()).toBe(true);
  expect(await savers.get('table')?.()).toBe(true);
  const args = call.mock.calls.find(([, q]) => q?.kind === 'words.save')?.[1];
  expect(args.params.blocks.some((b: { table?: { rows: string[][] } }) => b.table?.rows[1]?.[1] === '0004')).toBe(true);
  expect(JSON.stringify(args)).not.toContain('local-id');
  ui.unmount();
});
it('saves table edits as exact text, merges cells with both values and restores them on undo', async () => {
  const ui = setup();
  await flushPromises();
  await ui.get('[aria-label="Insert table"]').trigger('click');
  await ui.get('textarea[aria-label="Row 1, column 1"]').setValue('Left');
  await ui.get('textarea[aria-label="Row 1, column 2"]').setValue('0009');
  await ui
    .findAll('button')
    .find((b) => b.text() === 'Merge right')!
    .trigger('click');
  expect((ui.get('[aria-label="Row 1, column 1"]').element as HTMLTextAreaElement).value).toBe('Left\n0009');
  await ui.get('button[title="Undo"]').trigger('click');
  expect((ui.get('[aria-label="Row 1, column 2"]').element as HTMLTextAreaElement).value).toBe('0009');
  expect(await savers.get('words')?.()).toBe(true);
  ui.unmount();
});
it('keeps 100 native textarea edits reversible in both directions', async () => {
  const ui = setup();
  await flushPromises();
  const edit = ui.get('textarea[aria-label="Paragraph 1"]');
  for (let i = 0; i < 100; i++) await edit.setValue('বই · 日本語 · العربية · 中文 · ' + i);
  for (let i = 0; i < 100; i++) await ui.get('[title="Undo"]').trigger('click');
  expect((edit.element as HTMLTextAreaElement).value).toBe('One');
  for (let i = 0; i < 100; i++) await ui.get('[title="Redo"]').trigger('click');
  expect((edit.element as HTMLTextAreaElement).value).toBe('বই · 日本語 · العربية · 中文 · 99');
  ui.unmount();
});

it('applies new page settings as one undoable change shared by PDF preview and DOCX save', async () => {
  const ui = setup();
  await flushPromises();
  await ui.get('[aria-label="Page setup"]').trigger('click');
  await flushPromises();
  const dialog = document.querySelector('[role=dialog]')!;
  const header = dialog.querySelector<HTMLInputElement>('[aria-label="Header"]')!;
  header.value = 'Library & Museum';
  header.dispatchEvent(new Event('input'));
  dialog.querySelector<HTMLInputElement>('[aria-label="Landscape"]')!.click();
  dialog.querySelector<HTMLElement>('button[type=submit]')!.click();
  await flushPromises();
  expect(unsaved.get('words')?.()).toBe(true);
  await ui.get('button[title="Undo"]').trigger('click');
  expect(unsaved.get('words')?.()).toBe(false);
  await ui.get('button[title="Redo"]').trigger('click');
  await ui.get('button[aria-label="Show pages"]').trigger('click');
  await flushPromises();
  expect(await savers.get('words')?.()).toBe(true);
  for (const kind of ['words.pages', 'words.save']) {
    expect(call).toHaveBeenCalledWith(
      'runTool',
      expect.objectContaining({
        kind,
        params: expect.objectContaining({
          blocks: [expect.objectContaining({ paper: expect.objectContaining({ header: 'Library & Museum', landscape: true }) })],
        }),
      }),
    );
  }
  ui.unmount();
});
