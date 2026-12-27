import { flushPromises, mount } from '@vue/test-utils';
import { expect, it, vi } from 'vitest';
import Letters from '@/words/Letters.vue';
import type { OpenedFile } from '@/bindings/OpenedFile';
const call = vi.hoisted(() => vi.fn());
vi.mock('@/lib/bridge', async (real) => ({ ...(await real<typeof import('@/lib/bridge')>()), call }));
const person = { text: 'Dear {{Name}}', locked: false };
async function setup() {
  let finish = () => {};
  call.mockReset().mockImplementation(async (op, args) => {
    if (op === 'pickFiles') return [{ name: 'Class.xlsx', handle: 'list' }];
    if (op === 'pickSave') return { grant: 'zip' };
    if (args.kind === 'words.list')
      return { listRevision: 'list-token', headers: ['Name', 'ID'], sheets: ['A', 'B'], sheet: 'A', count: 2, warnings: [] };
    if (args.kind === 'words.preview')
      return [
        { sourceRow: 2, lines: ['Dear Anne 0007'], missing: [], name: '0001-Anne.docx' },
        { sourceRow: 3, lines: ['Dear Bob'], missing: ['ID'], name: '0002-Bob.docx' },
      ];
    if (args.kind === 'words.letters')
      return new Promise((_resolve, reject) => {
        finish = () => reject({ code: 'cancelled' });
      });
    if (args.kind === 'devtools.cancelSheet') {
      finish();
      return true;
    }
  });
  const ui = mount(Letters, {
    props: { blocks: [person], index: 0, file: { handle: 'doc', name: 'form.docx' } as OpenedFile, revision: 'form-token' },
  });
  const action = async (label: string) => {
    const b = ui.findAll('button').find((v) => v.text() === label);
    expect(b, label).toBeDefined();
    await b!.trigger('click');
    await flushPromises();
  };
  await action('Choose spreadsheet');
  return { ui, action };
}
it('inserts a field at the caret and invalidates previews on a sheet switch', async () => {
  const { ui, action } = await setup();
  const text = ui.get('textarea[aria-label="Letter paragraph"]').element as HTMLTextAreaElement;
  text.setSelectionRange(0, 0);
  await action('ID');
  expect(ui.emitted('change')?.[0]).toEqual([0, '{{ID}}Dear {{Name}}']);
  await action('Preview letters');
  expect(ui.text()).toContain('Dear Anne 0007');
  await action('Next');
  expect(ui.text()).toContain('Dear Bob');
  await ui.get('select[aria-label="Sheet"]').setValue('B');
  await flushPromises();
  expect(ui.text()).not.toContain('Dear Bob');
  ui.unmount();
});
it('lists missing values, checks both source revisions and cancels the real worker job', async () => {
  const { ui, action } = await setup();
  await ui.get('select[aria-label="Output"]').setValue('separate');
  await action('Preview letters');
  expect(ui.text()).toContain('Row 3');
  const save = () => ui.findAll('button').find((v) => v.text() === 'Create 2 letters')!;
  expect(save().attributes('disabled')).toBeDefined();
  await ui.get('input[aria-label="Continue with missing values"]').setValue(true);
  await action('Create 2 letters');
  expect(call).toHaveBeenCalledWith('pickSave', { name: 'Letters.zip' });
  expect(call).toHaveBeenCalledWith(
    'runTool',
    expect.objectContaining({
      kind: 'words.letters',
      handles: ['doc', 'list'],
      saveGrant: 'zip',
      params: expect.objectContaining({ revision: 'form-token', listRevision: 'list-token', layout: 'separate' }),
    }),
  );
  await action('Cancel');
  expect(call).toHaveBeenCalledWith('runTool', { kind: 'devtools.cancelSheet', handles: [], params: { job: 'zip' } });
  ui.unmount();
});
