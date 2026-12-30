import { afterEach, expect, it, vi } from 'vitest';
import { enableAutoUnmount, flushPromises, mount } from '@vue/test-utils';
import type { OcrPage } from '@/bindings/OcrPage';
import * as bridge from '@/lib/bridge';
import * as tiles from '@/lib/tiles';
import { languages } from '@/lib/languages';
import { checked, reviewTable, settle, unsure } from '@/lib/review';
import { goBack, returns } from '@/lib/sendTo/route';
import { activeId, running, tabs, unsaved } from '@/lib/store';
import { starting } from '@/spreadsheet/starting';
import { incoming } from '@/words/inbox';
import ReviewText from '@/views/ReviewText.vue';

const file = { name: 'Orders.pdf', bytes: 100, handle: 'scan', revision: '1', info: null, error: null };
function page(rows: string[][], index = 0): OcrPage {
  return {
    page: index,
    width: 400,
    height: 500,
    vertical: false,
    turn: 0,
    languages: ['eng'],
    script: '',
    words: rows.flatMap((row, line) =>
      row.map((text, column) => ({
        text,
        line,
        block: 0,
        space: true,
        confidence: text === 'O0123' ? 30 : 100,
        area: { x: column * 100, y: line * 20, w: 80, h: 10 },
      })),
    ),
  };
}

it('keeps the original engine mark separate from a human correction', () => {
  const original = page([['O0123']]);
  const corrected = settle(original, 0, '00123');
  expect(unsure(corrected.words[0]!)).toBe(false);
  expect(corrected.words[0]!.confidence).toBe(30);
  expect(checked([corrected])[0]!.words).toEqual([{ ...original.words[0], text: '00123' }]);
});

it('keeps emptied cells in place and refuses an uneven or oversized table rather than dropping rows', () => {
  const rows = [
    ['A', 'B'],
    ['1', '2'],
    ['3', '4'],
  ];
  expect(reviewTable(settle(page(rows), 2, ''))).toEqual([rows[0], ['', '2'], rows[2]]);
  expect(reviewTable(page([...rows, ['5']]))).toBeUndefined();
  expect(reviewTable(page(Array.from({ length: 101 }, () => ['A', 'B'])))).toBeUndefined();
  expect(reviewTable(page(Array.from({ length: 100 }, () => Array(11).fill('A'))))).toBeUndefined();
  expect(reviewTable(page([Array(17).fill('A'), Array(17).fill('B')]))).toBeUndefined();
  expect(
    reviewTable(
      page([
        ['A', 'B'],
        ['1', 'x'.repeat(32768)],
      ]),
    ),
  ).toBeUndefined();
});

afterEach(() => {
  vi.restoreAllMocks();
  languages.value = null;
  activeId.value = 'home';
  tabs.splice(1);
  unsaved.delete('review');
  running.delete('review');
  returns.clear();
  incoming.clear();
  starting.clear();
});
enableAutoUnmount(afterEach);

async function openReview(...pages: OcrPage[]) {
  tabs.push({ id: 'review', title: file.name, kind: 'tool', tool: 'review-ocr', files: [file] });
  activeId.value = 'review';
  languages.value = {
    models: [],
    engine: 'test',
    licence: '',
    installed: [{ id: 'eng', problem: '', tier: 'fast', bytes: 1, version: '1', neural: true, older: false, ours: true }],
  };
  vi.spyOn(tiles, 'tile').mockResolvedValue(null);
  vi.spyOn(bridge, 'call').mockImplementation(async (cmd, args) => {
    if (cmd === 'open') return { session: 'test', version: 1, info: { type: 'pdf', pages } } as never;
    if (cmd === 'recognise') return pages[(args as { page: number }).page] as never;
    if (cmd === 'runTool' && (args as { kind: string }).kind === 'sheet.new')
      return { ...file, name: 'Copy.xlsx', handle: 'new' } as never;
    if (cmd === 'close') return;
    throw Error(cmd);
  });
  const view = mount(ReviewText, {
    props: { id: 'review', files: [file] },
    attachTo: document.body,
    global: { stubs: { teleport: true, FileList: true, LanguageField: true, TileSurface: { template: '<div><slot /></div>' } } },
  });
  await view.get('form').trigger('submit');
  await flushPromises();
  return view;
}

const approval = 'input[type="checkbox"][aria-label="I checked this copy against the scan"]';
const send = 'button[aria-label="Send to"]';
async function sendTo(view: Awaited<ReturnType<typeof openReview>>, destination: string) {
  await view.get(approval).setValue(true);
  await view.get(send).trigger('click');
  await view
    .findAll('button')
    .find((b) => b.text().startsWith(destination))!
    .trigger('click');
  await flushPromises();
}

it('requires a check of the current copy, sends literal corrected text, and returns to the same scan and page', async () => {
  const view = await openReview(page([['First']]), page([['#Title', 'O0123'], ['**literal**']], 1));
  await view.get(approval).setValue(true);
  await view.get('[aria-label="Next page"]').trigger('click');
  await flushPromises();
  expect(view.text()).toContain('3 unchecked words');
  expect(view.get('[aria-label="O0123"]').attributes('aria-description')).toBe('Unchecked, uncertain');
  expect(view.get('[aria-label="#Title"]').attributes('aria-description')).toBe('Unchecked');
  expect(view.find(approval).exists()).toBe(false);
  expect(view.find(send).exists()).toBe(false);
  expect(view.get('input.input').element).toHaveProperty('value', 'O0123');
  await view.get('input.input').setValue('00123');
  expect(view.find(approval).exists()).toBe(false);
  await view.get('form').trigger('submit');
  expect(view.text()).toContain('2 unchecked words');
  expect(view.get('[aria-label="00123"]').attributes('aria-description')).toBe('Checked');
  expect(view.text()).toContain('#Title 00123');
  await sendTo(view, 'Document Studio');
  expect(incoming.get(activeId.value)?.name).toBe('Orders.pdf, page 2');
  expect(incoming.get(activeId.value)?.blocks?.map((b) => b.text)).toEqual(['#Title 00123', '**literal**']);
  goBack();
  await flushPromises();
  expect(activeId.value).toBe('review');
  expect(view.text()).toContain('Page 2 of 2');
  expect(document.activeElement).toBe(view.get(send).element);
  await view.get('[aria-label="Next unchecked word"]').trigger('click');
  await view.get('input.input').setValue('Changed');
  expect(view.find(send).exists()).toBe(false);
  await view.get('form').trigger('submit');
  expect(view.find(send).exists()).toBe(false);
});

it('opens the whole reviewed table in either studio and uses only explicitly chosen safe numbers in a workbook', async () => {
  const rows = [
    ['ID', 'Cost'],
    ['O0123', '12.50'],
    ['9007199254740993', '=1+1'],
    ['123', '00042'],
  ];
  const view = await openReview(page(rows));
  await view.get('input.input').setValue('00123');
  await view.get('form').trigger('submit');
  await view.get('[aria-label="Copy this page as"]').setValue('table');
  expect(view.findAll('tbody tr')).toHaveLength(3);
  await sendTo(view, 'Document Studio');
  const expected = [rows[0], ['00123', '12.50'], ...rows.slice(2)];
  expect(incoming.get(activeId.value)?.rows).toEqual(expected);
  goBack();
  await flushPromises();
  await view.get('[aria-label="Use numbers in column 2"]').setValue(true);
  expect(view.find(send).exists()).toBe(false);
  await sendTo(view, 'Spreadsheet Studio');
  const sheet = starting.get('new')!;
  expect(sheet.cells).toEqual(expected);
  expect(sheet.cells.slice(1).map((row, r) => row.map((v, c) => sheet.read(v, c, r + 1).kind))).toEqual([
    ['text', 'number'],
    ['text', 'text'],
    ['text', 'text'],
  ]);
  expect(sheet.read('12.50', 1, 1).style).toMatchObject({ decimals: 2 });
  goBack();
  expect(activeId.value).toBe('review');
});

it('explains when the full page does not fit a table and leaves text review available', async () => {
  const view = await openReview(page([['Name', 'Value'], ['one']]));
  await view.get(approval).setValue(true);
  await view.get('[aria-label="Copy this page as"]').setValue('table');
  expect(view.text()).toContain('same number of cells');
  expect(view.find(send).exists()).toBe(false);
  await view.get('[aria-label="Copy this page as"]').setValue('text');
  expect(view.find(send).exists()).toBe(false);
  expect(view.find(approval).exists()).toBe(true);
});

it('ignores an earlier reading that arrives after checking a newer copy of the same page', async () => {
  const view = await openReview(page([['First']]), page([['Current']], 1));
  let finish!: (value: OcrPage) => void;
  const late = new Promise<OcrPage>((resolve) => (finish = resolve));
  vi.mocked(bridge.call).mockImplementationOnce(() => late as never);
  await view.get('[aria-label="Next page"]').trigger('click');
  await view.get('[aria-label="Previous page"]').trigger('click');
  await view.get('[aria-label="Next page"]').trigger('click');
  await flushPromises();
  await view.get(approval).setValue(true);
  finish(page([['Outdated']], 1));
  await flushPromises();
  expect(view.text()).toContain('Current');
  expect(view.text()).not.toContain('Outdated');
  expect(view.find(send).exists()).toBe(true);
});
