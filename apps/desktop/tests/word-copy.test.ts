import { enableAutoUnmount, flushPromises, mount } from '@vue/test-utils';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { savers, unsaved } from '@/lib/store';
import WordReview from '@/words/WordReview.vue';
import { refill } from '@/words/older';
import type { Block, Review } from '@/words/review';
import { choose, write } from './word-hand';

const call = vi.hoisted(() => vi.fn());
vi.mock('@/lib/bridge', async (real) => ({ ...(await real<typeof import('@/lib/bridge')>()), call }));
enableAutoUnmount(afterEach);
beforeEach(() => localStorage.clear());

async function open(blocks: Block[], styles?: Review['styles']) {
  call.mockReset().mockImplementation(async (op, args) => {
    if (op === 'pickSave') return { grant: 'copy' };
    if (args?.kind === 'words.read') return { blocks, revision: 'start', comments: true, styles };
    if (args?.kind === 'words.pages') return { count: 4, page: 1, image: '', warnings: [] };
    if (args?.kind === 'words.draft') return null;
    return { warnings: [] };
  });
  const ui = mount(WordReview, { props: { id: 'copy' }, attachTo: document.body, global: { stubs: { teleport: true } } });
  await flushPromises();
  const settings = async () => {
    await ui.get('[data-title=Format]').trigger('click');
    await ui.get('[aria-label="Paragraph settings"]').trigger('click');
    return ui.get('[role=dialog]');
  };
  const lastCopy = () => call.mock.calls.filter(([, args]) => args?.kind === 'words.save').at(-1)?.[1];
  return { ui, settings, lastCopy };
}

it('does not turn fixed heights in older drafts into multiples, or discard a chosen multiple', () => {
  const file = [{ text: 'One', source: 0, locked: false }];
  const old = [
    { ...file[0]!, format: { spacing: 300, after: 120 } },
    { text: 'Two', like: 0, locked: false, format: { spacing: 360 } },
  ];
  const restored = refill(old, file, 3, { blocks: [{ lineTwips: 300 }] })!;
  expect(restored[0]!.format).toEqual({ after: 120 });
  expect(restored[1]!.format).toEqual({ spacing: 360 });
});

it('preserves a fixed line height and inherited indent when only the paragraph gap changes', async () => {
  const block = { text: 'One', source: 0, locked: false, format: JSON.parse('{"indent":null,"spacing":null,"after":0}') };
  const { ui, settings, lastCopy } = await open([block], {
    blocks: [{ para: { lineHeight: '15pt', indentLeftPt: 30 }, lineTwips: 300 }],
  });
  const dialog = await settings();
  expect(dialog.get('[aria-label="Line spacing (multiple)"]').attributes('placeholder')).toBe('Exactly 15 pt');
  await dialog.get('[aria-label="Space after (pt)"]').setValue('5.25');
  await dialog.get('form').trigger('submit');
  await flushPromises();
  expect((ui.get('[aria-label="Paragraph 1"] span').element as HTMLElement).style.lineHeight).toBe('15pt');
  expect(ui.get('[data-block]').html()).toContain('padding-inline-start: 30pt');
  await savers.get('copy')?.();
  expect(lastCopy().params.blocks[0].format).toEqual({ ...block.format, after: 105 });
});

it('changes only chosen paragraph settings across a mixed selection and undoes them together', async () => {
  const blocks: Block[] = [
    { text: 'First', source: 0, locked: false, format: { before: 0, right: 90, align: 'center' }, origin: 8 },
    {
      text: 'Second',
      source: 1,
      locked: false,
      format: { before: 60, right: 90 },
      runs: [{ text: 'Second', link: 'https://example.org/' }],
    },
    { text: 'Private', locked: true, hidden: true },
  ];
  const { ui, settings, lastCopy } = await open(blocks, {
    blocks: [{ para: { lineHeight: '15pt' }, runs: { 8: { lineHeight: '15pt' } } }],
  });
  const line = ui.get('[aria-label="Paragraph 1"]');
  await choose(line, 2);
  await line.trigger('keydown', { key: 'ArrowDown', shiftKey: true });
  await flushPromises();
  const dialog = await settings();
  expect(dialog.get('[aria-label="Space before (pt)"]').attributes('placeholder')).toBe('Mixed');
  expect((dialog.get('[aria-label="End indent (pt)"]').element as HTMLInputElement).value).toBe('4.5');
  await dialog.get('[aria-label="Start indent (pt)"]').setValue('22.5');
  await dialog.get('[aria-label="First line (pt)"]').setValue('-11.25');
  await dialog.get('[aria-label="Space after (pt)"]').setValue('0');
  await dialog.get('[aria-label="Line spacing (multiple)"]').setValue('1.25');
  await dialog.get('form').trigger('submit');
  await flushPromises();
  expect((line.get('span').element as HTMLElement).style.lineHeight).toBe('1.25');
  await savers.get('copy')?.();
  const updated = { indent: 450, first: -225, after: 0, spacing: 300 };
  expect(lastCopy().params.blocks).toEqual(blocks.map((b, i) => (i < 2 ? { ...b, format: { ...b.format, ...updated } } : b)));
  await ui.get('[aria-label=Undo]').trigger('click');
  await savers.get('copy')?.();
  expect(lastCopy().params.blocks).toEqual(blocks);
});

it('refuses unsupported numbers and indents that push words outside the column, and cancels without edits', async () => {
  const { settings } = await open([{ text: 'Test', locked: false, format: { indent: 360 } }]);
  const dialog = await settings();
  for (const [name, value] of [
    ['Space before (pt)', '73'],
    ['First line (pt)', '-19'],
    ['Line spacing (multiple)', '0.4'],
    ['End indent (pt)', 'invalid'],
  ] as const) {
    const field = dialog.get(`[aria-label="${name}"]`);
    await field.setValue(value);
    expect(dialog.get('button[type=submit]').attributes('disabled')).toBeDefined();
    expect(dialog.get('[role=status]').text()).not.toBe('');
    await field.setValue('');
  }
  await dialog.get('[aria-label="Space after (pt)"]').setValue('7.5');
  await dialog.trigger('keydown', { key: 'Escape' });
  expect(unsaved.get('copy')?.()).toBe(false);
});

it('opens the range from Export without saving and keeps the full copy command separate', async () => {
  const { ui, lastCopy } = await open([{ text: 'Test', locked: false }]);
  await ui.get('[data-title=File]').trigger('click');
  await ui.get('[aria-label=Export]').trigger('click');
  await ui.get('[aria-label="Choose PDF pages"]').trigger('click');
  await flushPromises();
  const field = ui.get('[aria-label="PDF pages to save"]');
  expect(document.activeElement).toBe(field.element);
  expect(lastCopy()).toBeUndefined();
  await field.setValue('2');
  await ui
    .findAll('button')
    .find((b) => b.text() === 'Save full PDF')!
    .trigger('click');
  await flushPromises();
  expect(lastCopy().params.format).toBe('pdf');
  expect(lastCopy().params).not.toHaveProperty('pages');
});

it('exports only explicit pages of the current PDF preview and leaves the complete Word copy unsaved', async () => {
  const { ui, lastCopy } = await open([{ text: 'Draft', locked: false }]);
  await ui.get('[aria-label="PDF preview"]').trigger('click');
  await flushPromises();
  const panel = ui.get('[aria-label="PDF layout"]');
  const field = panel.get('[aria-label="PDF pages to save"]');
  const submit = panel.get('button[type=submit]');
  for (const value of ['', '0', '2-1', '1,', '5', 'all', '2,,3']) {
    await field.setValue(value);
    expect(submit.attributes('disabled')).toBeDefined();
  }
  await field.setValue('1, 3-4');
  expect(submit.attributes('disabled')).toBeUndefined();
  expect(ui.text()).toContain('Save full PDF');
  await write(ui.get('[aria-label="Paragraph 1"]'), 'Revised');
  expect(submit.attributes('disabled')).toBeDefined();
  await panel.get('form').trigger('submit');
  expect(call.mock.calls.some(([op]) => op === 'pickSave')).toBe(false);
  await panel
    .findAll('button')
    .find((b) => b.text() === 'Update preview')!
    .trigger('click');
  await flushPromises();
  expect(submit.attributes('disabled')).toBeDefined();
  await field.setValue('3-4, 1, 3');
  expect(panel.text()).toContain('Keep 1, 3-4 in document order');
  await panel.get('form').trigger('submit');
  await flushPromises();
  expect(lastCopy()).toMatchObject({
    saveGrant: 'copy',
    params: { format: 'pdf', pages: [1, 3, 4], pageCount: 4, revision: 'start', blocks: [{ text: 'Revised' }] },
  });
  expect(unsaved.get('copy')?.()).toBe(true);
  await savers.get('copy')?.();
  expect(lastCopy().params.format).toBe('docx');
  expect(lastCopy().params).not.toHaveProperty('pages');
});
