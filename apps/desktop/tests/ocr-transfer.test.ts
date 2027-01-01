import { afterEach, expect, it, vi } from 'vitest';
import { enableAutoUnmount, flushPromises, mount } from '@vue/test-utils';
import type { OcrPage } from '@/bindings/OcrPage';
import * as bridge from '@/lib/bridge';
import * as tiles from '@/lib/tiles';
import { languages } from '@/lib/languages';
import { checked, settle, unsure } from '@/lib/review';
import { goBack, returns } from '@/lib/sendTo/route';
import { lineText, scanLines, scanTable, tableRange } from '@/lib/sendTo/scanTable';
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

/** Words at given places: [text, x, line, block]. Each letter is 6 points wide and each line 20 points high. */
function placed(...words: [text: string, x: number, line: number, block?: number][]): OcrPage {
  const blank = page([]);
  blank.words = words.map(([text, x, line, block = 0]) => ({
    text,
    line,
    block,
    space: true,
    confidence: 100,
    area: { x, y: 20 + line * 20, w: text.length * 6, h: 10 },
  }));
  return blank;
}
const table = (p: OcrPage) => scanTable(scanLines(p) ?? []);

it('keeps the words of a cell together and parts columns only where a gap goes through all lines', () => {
  // The reader saw the prices as a block of their own, as it does with wide gaps.
  const scan = placed(
    ['Order', 20, 0],
    ['list', 56, 0],
    ['Item', 20, 1],
    ['name', 50, 1],
    ['Sold', 200, 1],
    ['by', 230, 1],
    ['Red', 20, 2],
    ['tea', 44, 2],
    ['cup', 68, 2],
    ['North', 200, 2],
    ['Shop', 236, 2],
    ['Lamp', 20, 3],
    ['Page', 180, 5],
    ['1', 210, 5],
    ['Unit', 320, 1, 1],
    ['price', 350, 1, 1],
    ['1', 326, 2, 1],
    ['200.50', 338, 2, 1],
    ['0042', 320, 3, 1],
  );
  const lines = scanLines(scan)!;
  const { first, last } = tableRange(lines);
  expect(lines.filter((_, i) => i < first || i > last).map(lineText)).toEqual(['Order list', 'Page 1']);
  expect(scanTable(lines.slice(first, last + 1))).toEqual([
    ['Item name', 'Sold by', 'Unit price'],
    ['Red tea cup', 'North Shop', '1 200.50'],
    ['Lamp', '', '0042'],
  ]);
});

it('reads the same cells from a page that was scanned leaning or turned', () => {
  const rows = [
    ['Item name', 'Unit price'],
    ['Red tea', '12.50'],
    ['Blue lamp', '7.00'],
  ];
  const words = rows.flatMap((row, line) =>
    row.flatMap((cell, c) => {
      let x = 20 + c * 250;
      return cell.split(' ').map((text): [string, number, number, number] => {
        const word: [string, number, number, number] = [text, x, line, c];
        x += text.length * 6 + 4;
        return word;
      });
    }),
  );
  const straight = placed(...words);
  expect(table(straight)).toEqual(rows);
  const leaning = structuredClone(straight);
  for (const w of leaning.words) w.area.y += w.area.x * 0.02;
  expect(table(leaning)).toEqual(rows);
  const turned: OcrPage = { ...structuredClone(straight), turn: 90 };
  for (const w of turned.words) {
    const { x, y, w: wide, h } = w.area;
    // The place on the page as it lies, which is upright again after a quarter turn to the right.
    w.area = { x: y, y: turned.height - x - wide, w: h, h: wide };
  }
  expect(table(turned)).toEqual(rows);
});

it('keeps emptied cells in place and refuses an oversized table rather than dropping rows', () => {
  const rows = [
    ['A', 'B'],
    ['1', '2'],
    ['3', '4'],
  ];
  expect(table(settle(page(rows), 2, ''))).toEqual([rows[0], ['', '2'], rows[2]]);
  expect(table(page([...rows, ['5']]))).toEqual([...rows, ['5', '']]);
  expect(table(page(Array.from({ length: 101 }, () => ['A', 'B'])))).toBeUndefined();
  expect(table(page(Array.from({ length: 100 }, () => Array(11).fill('A'))))).toBeUndefined();
  expect(table(page([Array(17).fill('A'), Array(17).fill('B')]))).toBeUndefined();
  expect(
    table(
      page([
        ['A', 'B'],
        ['1', 'x'.repeat(32768)],
      ]),
    ),
  ).toBeUndefined();
  expect(table({ ...page(rows), vertical: true })).toBeUndefined();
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
  const view = await openReview(page([['Name']]));
  await view.get(approval).setValue(true);
  await view.get('[aria-label="Copy this page as"]').setValue('table');
  expect(view.text()).toContain('Choose the lines of the table');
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
