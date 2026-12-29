import { words as shown, write } from './word-hand';
import { flushPromises, mount } from '@vue/test-utils';
import { beforeEach, expect, it, vi } from 'vitest';
import { activeId, openFiles, tabs, reopen, closing, openTool, several, batchFiles, settings } from '@/lib/store';
import type { OpenedFile } from '@/bindings/OpenedFile';
import DocumentStudio from '@/views/DocumentStudio.vue';
const call = vi.hoisted(() => vi.fn());
vi.mock('@/lib/bridge', async (real) => ({ ...(await real<typeof import('@/lib/bridge')>()), call }));
const file = { handle: 'paper', name: 'Letter.docx', info: { type: 'document', format: 'docx' } } as OpenedFile;
const preview = {
  session: { info: { type: 'pdf' }, dirty: false, session: 'private', warnings: [] },
  name: file.name,
  warnings: [],
};
/** Word files open for writing, so the reader is shown with another kind. */
const odt = { ...file, name: 'Letter.odt' };
function reader(file = odt) {
  return mount(DocumentStudio, {
    props: { id: 'reader', files: [file] },
    global: {
      stubs: {
        PdfEditor: {
          props: { tab: Object, preview: Boolean },
          template: '<h1>{{tab.title}} {{preview ? "Preview" : "Editor"}}</h1><slot name="previewActions" />',
        },
      },
    },
  });
}
beforeEach(() => {
  tabs.splice(1);
  activeId.value = 'home';
  closing.value = null;
  settings.keepRecents = false;
  call.mockReset().mockResolvedValue(null);
});
it('waits for the save question and opens each document once under its real name', async () => {
  closing.value = tabs[0]!;
  const work = openFiles([file, { ...file, name: 'Slides.pptx', handle: 'slides' }]);
  expect(tabs).toHaveLength(1);
  closing.value = null;
  await work;
  expect(tabs.slice(1)).toMatchObject([
    { title: file.name, tool: 'document-studio', files: [file] },
    { title: 'Slides.pptx', tool: 'document-studio' },
  ]);
  await reopen({ file, id: 'r', name: file.name, folder: '', at: 1, what: 'opened' });
  expect(tabs).toHaveLength(3);
  expect(activeId.value).toBe(tabs[1]!.id);
  openTool('office-to-pdf', [file]);
  expect(tabs.at(-1)).toMatchObject({ tool: 'office-to-pdf' });
});
it('opens a spreadsheet only in Spreadsheet Studio, whatever its kind', async () => {
  for (const [i, ending] of ['ods', 'xlsx', 'csv'].entries()) {
    await openFiles([{ handle: ending, name: `Budget.${ending}`, info: null } as unknown as OpenedFile]);
    expect(tabs.slice(1 + i)).toMatchObject([{ title: `Budget.${ending}`, tool: 'data-studio' }]);
  }
});
it('offers only documents in the file window', async () => {
  call.mockResolvedValue([]);
  const ui = mount(DocumentStudio, { props: { id: 'start', files: [] } });
  await flushPromises();
  const open = ui.findAll('button').find((b) => /^(Open|Choose)/.test(b.text()));
  await open!.trigger('click');
  await flushPromises();
  const only = call.mock.calls.find(([name]) => name === 'pickFiles')?.[1].only as string[];
  expect(only).toEqual(expect.arrayContaining(['docx', 'odt', 'txt']));
  for (const other of ['pdf', 'md', 'ods', 'xlsx', 'csv', 'png']) expect(only).not.toContain(other);
  ui.unmount();
});
it('uses a read-only PDF reader and releases it on close', async () => {
  call.mockResolvedValueOnce(preview);
  const ui = reader();
  await flushPromises();
  expect(ui.text()).toContain('Letter.odt Preview');
  expect(call).toHaveBeenCalledWith('officePreview', { ask: { act: 'open', handle: 'paper' } });
  ui.unmount();
  expect(call).toHaveBeenCalledWith('close', { session: 'private' });
});
it('cancels work on close and disposes a late result', async () => {
  let finish!: (v: unknown) => void;
  call.mockReturnValueOnce(new Promise((r) => (finish = r)));
  const ui = reader();
  expect(ui.text()).toContain('Cancel');
  ui.unmount();
  expect(call).toHaveBeenCalledWith('officePreview', { ask: { act: 'cancel', handle: 'paper' } });
  finish(preview);
  await flushPromises();
  expect(call).toHaveBeenCalledWith('close', { session: 'private' });
});
it('offers a retry when a preview cannot open', async () => {
  call.mockRejectedValueOnce({ code: 'damaged', detail: 'broken document' }).mockResolvedValueOnce(preview);
  const ui = reader();
  await flushPromises();
  expect(ui.text()).toContain('Try again');
  await ui.get('button').trigger('click');
  await flushPromises();
  expect(ui.text()).toContain('Letter.odt Preview');
  ui.unmount();
});
it('offers Batch before opening six tabs and carries all six files', async () => {
  const files = Array.from({ length: 6 }, (_, i) => ({ ...file, handle: 'paper' + i }));
  const opened = openFiles(files);
  expect(several.value?.count).toBe(6);
  expect(tabs).toHaveLength(1);
  several.value!.done('batch');
  await opened;
  expect(batchFiles.value).toEqual(files);
  expect(tabs.at(-1)).toMatchObject({ kind: 'batch' });
  expect(call).not.toHaveBeenCalled();
});

const words = {
  revision: 'r',
  comments: true,
  notes: [],
  blocks: [{ source: 0, text: 'Dear reader,', locked: false }],
};
it('opens a Word file ready to write in, and keeps the words while the original pages are shown', async () => {
  call.mockImplementation(async (name, p) =>
    name === 'officePreview' && p.ask.act === 'open' ? preview : p?.kind === 'words.read' ? words : null,
  );
  const ui = reader(file);
  await vi.dynamicImportSettled();
  await flushPromises();
  expect(call).not.toHaveBeenCalledWith('officePreview', expect.anything());
  await write(ui.get('[aria-label="Paragraph 1"]'), 'Dear reader, hello');
  const menu = async (title: string, name: string) => {
    await ui.get('[data-title="' + title + '"]').trigger('click');
    await ui
      .get('.functions')
      .findAll('button')
      .find((b) => b.text().startsWith(name))!
      .trigger('click');
    await flushPromises();
  };
  await menu('View', 'Original pages');
  expect(ui.text()).toContain('Letter.docx Preview');
  expect(ui.find('[role="dialog"]').exists()).toBe(false);
  await ui.get('.write').trigger('click');
  expect(shown(ui.get('[aria-label="Paragraph 1"]'))).toBe('Dear reader, hello');
  ui.unmount();
});
it('shows the pages of a Word file that cannot be edited here, and says why', async () => {
  call.mockImplementation(async (name, p) => {
    if (p?.kind === 'words.read') throw { code: 'damaged', detail: 'x' };
    return name === 'officePreview' && p.ask.act === 'open' ? preview : null;
  });
  const ui = reader(file);
  await vi.dynamicImportSettled();
  await flushPromises();
  expect(ui.text()).toContain('Letter.docx Preview');
  expect(ui.get('.notice').text()).toMatch(/\w/);
  expect(ui.find('.write').exists()).toBe(false);
  ui.unmount();
});
