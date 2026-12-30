import { ref } from 'vue';
import { tabVisible } from '@/lib/shortcuts';
import { flushPromises, mount } from '@vue/test-utils';
import { beforeEach, expect, it, vi } from 'vitest';
import EdgeBand from '@/words/EdgeBand.vue';
import PageNumbers from '@/words/PageNumbers.vue';
import WordReview from '@/words/WordReview.vue';
import {
  changed,
  edgeOf,
  emptyEdge,
  emptyLine,
  joined,
  keepStandard,
  marginsOf,
  modernBlocks,
  papersOf,
  plainPaper,
  sectionAt,
  setPaper,
  sizeOf,
  standardPaper,
  wrong,
} from '@/words/paper';
import {
  insertPiece,
  numbersIn,
  numberWord,
  readPieces,
  removeNumbers,
  setNumbers,
  setWatermark,
  unusedEven,
  stylePieces,
} from '@/words/edges';
import { merge, split } from '@/words/runs';
import type { Block, Line, Paper } from '@/words/review';
import { savers, settings } from '@/lib/store';

const call = vi.hoisted(() => vi.fn());
vi.mock('@/lib/bridge', async (real) => ({ ...(await real<typeof import('@/lib/bridge')>()), call }));
beforeEach(() => {
  localStorage.clear();
  settings.units = 'mm';
});
const paper = (own: Partial<Paper> = {}): Paper => ({ ...plainPaper(), ...own });
const edge = (line: Partial<Line>, own = {}) => ({ ...emptyEdge(), lines: [{ ...emptyLine(), ...line }], ...own });
const line = (text: string, own: Partial<Block> = {}): Block => ({ text, locked: false, ...own });
const words = (p: Paper, part: 'headers' | 'footers', kind: 'usual' | 'first' | 'even' = 'usual') =>
  p[part][kind]?.lines.map((l) =>
    [l.left, l.middle, l.right].map((z) => z.map((x) => (x.field ? `{${x.field}}` : x.text)).join('')),
  );

it('names the paper and the margins, and keeps what is unusual', () => {
  expect(sizeOf(paper())).toBe('A4');
  expect(sizeOf(paper({ width: 15840, height: 12240 }))).toBe('Letter');
  expect(sizeOf(paper({ width: 10000, height: 10000 }))).toBe('Custom');
  expect(marginsOf(paper(), false)).toBe('Normal');
  expect(marginsOf(paper({ left: 1441 }), false)).toBe('Custom');
  expect(changed(paper(), paper({ left: 1441 }))).toEqual({ left: 1441 });
});

it('explains why a value is not possible', () => {
  expect(wrong(paper())).toBe('');
  expect(wrong(paper({ left: 6000, right: 5000 }))).toMatch(/less than 20 mm/);
  expect(wrong(paper({ top: -8000, bottom: 8000 }))).toMatch(/Top and bottom/);
  expect(wrong(paper({ columns: 3, gap: 4000 }))).toMatch(/too narrow/);
  expect(wrong(paper({ top: NaN }))).toBe('Fill in every number.');
});

it('changes only what was changed in the other sections', () => {
  const blocks = [
    line('one', { paper: paper({ left: 500, origin: 1 }) }),
    line('two', { ends: paper({ width: 16838, height: 11906, left: 900, origin: 0 }) }),
    line('three'),
  ];
  const wide = papersOf(blocks, paper())[0]!;
  const next = setPaper(blocks, paper(), 0, 'all', { ...wide, width: 15840, height: 12240, top: 700 });
  const [first, last] = papersOf(next, paper());
  expect(first).toMatchObject({ width: 15840, height: 12240, left: 900, top: 700, origin: 0 });
  // The other section lies the other way, and keeps its own left margin.
  expect(last).toMatchObject({ width: 12240, height: 15840, left: 500, top: 700, origin: 1 });
  const one = setPaper(blocks, paper(), 2, 'section', { ...papersOf(blocks, paper())[1]!, top: 700 });
  expect(papersOf(one, paper()).map((p) => p.top)).toEqual([1440, 700]);
});

it('begins a new section at the cursor, with the headers of the one before', () => {
  const head = { usual: edge({ left: [{ text: 'Report' }] }) };
  const blocks = [line('one', { paper: paper({ headers: head, numberFrom: 4 }) }), line('two'), line('three')];
  const next = setPaper(blocks, paper(), 2, 'here', { ...blocks[0]!.paper!, width: 16838, height: 11906 });
  expect(next.map((b) => !!b.ends)).toEqual([false, true, false]);
  const all = papersOf(next, paper());
  expect(all.map((p) => p.width)).toEqual([11906, 16838]);
  expect(all[1]!.headers).toEqual({});
  expect(all[1]!.numberFrom).toBeUndefined();
  expect(edgeOf(all, 1, 'headers', 'usual')).toEqual(head.usual);
  expect(sectionAt(next, 2)).toBe(1);
  // A table cannot hold the end of a section, so it gets an empty line behind it.
  const table = [line('x', { table: { header: false, rows: [['x']] } }), line('y')];
  expect(setPaper(table, paper(), 1, 'here', paper({ top: 700 })).map((b) => b.text)).toEqual(['x', '', 'y']);
});

it('keeps the end of a section behind its last words, and the header when sections join', () => {
  const first = paper({ headers: { usual: edge({ left: [{ text: 'A' }] }) } }),
    second = paper({ headers: { usual: edge({ left: [{ text: 'B' }] }) }, origin: 1 }),
    third = paper({ origin: 2 });
  const blocks = [line('one', { ends: first, paper: third }), line('two', { ends: second }), line('three')];
  const [left, right] = split(blocks[1]!, 1);
  expect([left.ends, right.ends]).toEqual([undefined, second]);
  expect(merge(left, right).ends).toEqual(second);
  // Without the second section, the third one still shows its header.
  const gone = joined(blocks, [blocks[0]!, blocks[2]!], paper());
  const all = papersOf(gone, paper());
  expect(all).toHaveLength(2);
  expect(all[1]!.headers.usual).toEqual(second.headers.usual);
});

it('adds, changes and removes page numbers without touching other words', () => {
  const blocks = [line('one', { paper: paper({ footers: { usual: edge({ left: [{ text: 'Draft' }] }) } }) })];
  const setup = paper();
  let next = setNumbers(blocks, setup, {
    part: 'footers',
    side: 'right',
    look: 'of',
    format: 'lowerRoman',
    from: 3,
    skipFirst: true,
  });
  let p = papersOf(next, setup)[0]!;
  expect(words(p, 'footers')).toEqual([['Draft', '', 'Page {page} of {pages}']]);
  expect(words(p, 'footers', 'first')).toEqual([['Draft', '', '']]);
  expect(p).toMatchObject({ firstPage: true, numberFrom: 3, numberFormat: 'lowerRoman' });
  expect(numbersIn([p])).toEqual({ part: 'footers', side: 'right', look: 'of', format: 'lowerRoman', from: 3, skipFirst: true });
  next = setNumbers(next, setup, { part: 'headers', side: 'outside', look: 'plain', format: 'decimal', skipFirst: false });
  p = papersOf(next, setup)[0]!;
  expect(words(p, 'footers')).toEqual([['Draft', '', '']]);
  expect(words(p, 'headers')).toEqual([['', '', '{page}']]);
  expect(words(p, 'headers', 'even')).toEqual([['{page}', '', '']]);
  expect(next[0]!.book).toMatchObject({ evenPages: true });
  expect(numbersIn([p], next[0]!.book)).toMatchObject({ side: 'outside', look: 'plain', skipFirst: false });
  p = papersOf(removeNumbers(next, setup), setup)[0]!;
  expect(numbersIn([p], next[0]!.book)).toBeUndefined();
  expect([4, 9, 27].map((n) => numberWord(n, 'upperRoman'))).toEqual(['IV', 'IX', 'XXVII']);
  expect([1, 26, 27].map((n) => numberWord(n, 'lowerLetter'))).toEqual(['a', 'z', 'aa']);
});

it('changes how pages count only in the sections that counted like the first', async () => {
  const sections = (first?: string, second?: string, third?: string) => [
    line('one', { ends: paper({ numberFormat: first }), paper: paper({ numberFormat: third }) }),
    line('two', { ends: paper({ numberFormat: second }) }),
    line('three'),
  ];
  const formats = (blocks: Block[], format: string) =>
    papersOf(
      setNumbers(blocks, paper(), { part: 'footers', side: 'middle', look: 'plain', format, skipFirst: false }),
      paper(),
    ).map((p) => p.numberFormat);
  // Another place for the number leaves every way of counting alone.
  expect(formats(sections('lowerRoman', undefined, 'upperLetter'), 'lowerRoman')).toEqual([
    'lowerRoman',
    undefined,
    'upperLetter',
  ]);
  expect(formats(sections('lowerRoman', undefined, 'lowerRoman'), 'upperRoman')).toEqual(['upperRoman', undefined, 'upperRoman']);
  expect(formats(sections(undefined, undefined, 'lowerRoman'), 'upperLetter')).toEqual([
    'upperLetter',
    'upperLetter',
    'lowerRoman',
  ]);
  expect(formats(sections('numberInDash', 'lowerRoman', undefined), 'numberInDash')).toEqual([
    'numberInDash',
    'lowerRoman',
    undefined,
  ]);

  const { ui } = await setup(sections('lowerRoman', undefined, 'lowerRoman'));
  const number = async (format: string) => {
    ui.findAllComponents(EdgeBand)
      .find((e) => !e.props('copy') && e.props('part') === 'footers')!
      .vm.$emit('numbers');
    await flushPromises();
    ui.findComponent(PageNumbers).vm.$emit('apply', {
      part: 'footers',
      side: 'middle',
      look: 'plain',
      format,
      skipFirst: false,
    });
    await flushPromises();
  };
  await number('upperRoman');
  expect(ui.text()).toContain('Page numbers added. Sections that count their pages in another way still do.');
  await number('decimal');
  expect(ui.text()).toContain('Page numbers added.');
  expect(ui.text()).not.toContain('still do.');
  ui.unmount();
});

it('keeps the header and footer of even pages when the numbers go outside', () => {
  const head = (text: string) => ({ usual: edge({ left: [{ text }] }, { watermark: 'Draft' }) });
  const foot = (text: string) => ({ usual: edge({ middle: [{ text }] }) });
  const first = paper({ headers: head('Report'), footers: foot('Ltd') }),
    middle = paper({ origin: 1 }),
    last = paper({ headers: head('Annex'), footers: foot('End'), origin: 2 });
  const blocks = [line('one', { ends: first, paper: last }), line('two', { ends: middle }), line('three')];
  const setup = paper();
  const outside = { part: 'footers', side: 'outside', look: 'plain', format: 'decimal', skipFirst: false } as const;
  const next = setNumbers(blocks, setup, outside);
  const all = papersOf(next, setup);
  expect(next[0]!.book).toMatchObject({ evenPages: true });
  // Until now every page showed the usual ones, so the even pages go on with them.
  expect(all.map((p) => p.headers.even)).toEqual([first.headers.usual, undefined, last.headers.usual]);
  expect(all.map((p) => words(p, 'footers'))).toEqual([[['', 'Ltd', '{page}']], undefined, [['', 'End', '{page}']]]);
  expect(all.map((p) => words(p, 'footers', 'even'))).toEqual([[['{page}', 'Ltd', '']], undefined, [['{page}', 'End', '']]]);
  // A section without its own goes on with the section before, on even pages as on the others.
  expect(edgeOf(all, 1, 'headers', 'even')).toEqual(first.headers.usual);
  expect(edgeOf(all, 1, 'footers', 'even')).toBe(all[0]!.footers.even);
  // A document that had other even pages already keeps what it left empty on them.
  const on = papersOf(setNumbers(blocks, setup, outside, { mirrored: false, evenPages: true }), setup);
  expect(on.map((p) => p.headers.even)).toEqual([undefined, undefined, undefined]);
  expect(on.map((p) => words(p, 'footers', 'even'))).toEqual([[['{page}', 'Ltd', '']], undefined, undefined]);
});

it('keeps each section’s own running text when turning on even pages from the header', async () => {
  const first = paper({
    headers: { usual: edge({ left: [{ text: 'Part one' }] }) },
    footers: { usual: edge({ right: [{ text: 'Odd only' }] }), even: emptyEdge() },
  });
  const usual = edge({ left: [{ text: 'Part two' }, { text: '1', field: 'page' }] });
  const last = paper({ headers: { usual }, firstPage: true, footers: { first: edge({ right: [{ text: 'Opening' }] }) } });
  const { ui, saved } = await setup([line('One', { ends: first }), line('Two', { ends: paper() }), line('Three')], {
    setup: last,
  });
  const header = ui.findAllComponents(EdgeBand).find((e) => !e.props('copy') && e.props('part') === 'headers')!;
  await header.trigger('dblclick');
  header.vm.$emit('choice', 'evenPages', true);
  await flushPromises();
  const output = await saved();
  const sections = papersOf(output, last);
  expect(output[0]!.book?.evenPages).toBe(true);
  expect(sections.map((p) => p.headers.even)).toEqual([first.headers.usual, undefined, usual]);
  expect(sections[0]!.footers.even).toEqual(first.footers.even);
  expect(sections[2]!.footers.first).toEqual(last.footers.first);
  ui.unmount();
});

it('fills even pages that the file left empty when the numbers go outside', () => {
  // Word leaves such a part behind when even pages were different once.
  const empty = (part: string) => ({ ...emptyEdge(), part });
  const first = paper({
    headers: { usual: edge({ left: [{ text: 'Report' }] }), even: empty('rId8') },
    footers: { usual: edge({ middle: [{ text: 'Ltd' }] }), even: empty('rId9') },
  });
  const last = paper({ headers: { even: empty('rId10') }, origin: 1 });
  const blocks = [line('one', { ends: first, paper: last }), line('two')];
  const setup = paper();
  const outside = { part: 'footers', side: 'outside', look: 'plain', format: 'decimal', skipFirst: false } as const;
  const book = { mirrored: false, evenPages: false };
  const all = papersOf(setNumbers(blocks, setup, outside, book), setup);
  expect(all[0]!.headers.even).toEqual(first.headers.usual);
  expect(words(all[0]!, 'footers')).toEqual([['', 'Ltd', '{page}']]);
  expect(words(all[0]!, 'footers', 'even')).toEqual([['{page}', 'Ltd', '']]);
  // A section that goes on with the header before does so on even pages too.
  expect(all[1]!.headers).toEqual({});
  expect(edgeOf(all, 1, 'headers', 'even')).toEqual(first.headers.usual);
  expect(unusedEven(blocks, setup, book)).toEqual([]);
  // An old number alone is nothing to keep either.
  const numbered = paper({ footers: { ...first.footers, even: edge({ right: [{ text: '1', field: 'page' }] }) } });
  const again = [line('one', { paper: numbered })];
  expect(unusedEven(again, setup, book)).toEqual([]);
  expect(words(papersOf(setNumbers(again, setup, outside, book), setup)[0]!, 'footers', 'even')).toEqual([['{page}', 'Ltd', '']]);
});

it('puts words behind the text of the chosen sections only', () => {
  const blocks = [line('one', { ends: paper({ headers: { usual: edge({ left: [{ text: 'A' }] }) } }) }), line('two')];
  const next = setWatermark(blocks, paper(), (i) => i === 0, 'Draft');
  const all = papersOf(next, paper());
  expect(edgeOf(all, 0, 'headers', 'usual')).toMatchObject({ watermark: 'Draft' });
  // The second section showed the same header, and still does.
  expect(edgeOf(all, 1, 'headers', 'usual')!.watermark).toBeUndefined();
  expect(words(all[1]!, 'headers')).toEqual([['A', '', '']]);
  const none = papersOf(
    setWatermark(next, paper(), () => true, ''),
    paper(),
  );
  expect(none.every((p) => !p.headers.usual?.watermark)).toBe(true);
});

it('reads typed words back, with fields and looks where they were', () => {
  const old = [
    { text: 'Page ', format: { bold: true }, origin: 3 },
    { text: '1', field: 'page', origin: 9 },
  ];
  const el = document.createElement('div');
  el.innerHTML = '<span data-piece="0">Our page </span><span data-piece="1">iv</span> of all';
  expect(readPieces(el, old)).toEqual([{ ...old[0], text: 'Our page ' }, old[1], { text: ' of all' }]);
  expect(stylePieces(old, 1, 6, { italic: true })).toEqual([
    { text: 'P', format: { bold: true }, origin: 3 },
    { text: 'age ', format: { bold: true, italic: true }, origin: 3 },
    { ...old[1], format: { italic: true } },
  ]);
  expect(insertPiece(old, 2, { text: '5', field: 'pages' }).map((p) => p.text)).toEqual(['Pa', '5', 'ge ', '1']);
});

it('keeps tabs, breaks and fixed spaces that stand beside what is typed', () => {
  const old = [{ text: 'Name\tDate\u00a01\nEnd', origin: 4 }];
  const typed = (now: string) => {
    const el = document.createElement('div');
    el.innerHTML = '<span data-piece="0"></span>';
    el.firstElementChild!.textContent = now;
    return readPieces(el, old).map((p) => p.text);
  };
  expect(typed('Name\tDate\u00a01\nEnd')).toEqual(['Name\tDate\u00a01\nEnd']);
  expect(typed('Name Date 1 End.')).toEqual(['Name\tDate\u00a01\nEnd.']);
  expect(typed('Name Due\u00a0date 1 End')).toEqual(['Name\tDue date\u00a01\nEnd']);
  expect(typed('Name 1 End')).toEqual(['Name\t1\nEnd']);
  expect(typed('New')).toEqual(['New']);
});

it('says when page numbers do not fit in', async () => {
  const locked = edge({ left: [{ text: 'Table' }] }, { kept: true });
  const { ui } = await setup([line('One', { source: 0, paper: paper({ footers: { usual: locked } }) })]);
  ui.findAllComponents(EdgeBand)
    .find((e) => !e.props('copy') && e.props('part') === 'footers')!
    .vm.$emit('numbers');
  await flushPromises();
  ui.findComponent(PageNumbers).vm.$emit('apply', {
    part: 'footers',
    side: 'middle',
    look: 'plain',
    format: 'decimal',
    skipFirst: false,
  });
  await flushPromises();
  expect(ui.text()).toContain('No page numbers were added. The footer is full');
});

it('saves the header for even pages too when the numbers go outside', async () => {
  const head = edge({ left: [{ text: 'Report' }] });
  const { ui, saved } = await setup([line('One', { source: 0 })], { setup: paper({ headers: { usual: head } }) });
  ui.findAllComponents(EdgeBand)
    .find((e) => !e.props('copy') && e.props('part') === 'footers')!
    .vm.$emit('numbers');
  await flushPromises();
  ui.findComponent(PageNumbers).vm.$emit('apply', {
    part: 'footers',
    side: 'outside',
    look: 'plain',
    format: 'decimal',
    skipFirst: false,
  });
  await flushPromises();
  expect(ui.text()).toContain('Page numbers added.');
  expect(ui.text()).not.toContain('Even pages now show');
  const first = (await saved())[0]!;
  expect(first.book).toMatchObject({ evenPages: true });
  expect(first.paper!.headers).toEqual({ usual: head, even: head });
  expect(words(first.paper!, 'footers')).toEqual([['', '', '{page}']]);
  expect(words(first.paper!, 'footers', 'even')).toEqual([['{page}', '', '']]);
  ui.unmount();
});

it('keeps the page colour and the mirrored margins of a file when the numbers go outside', async () => {
  const book = { color: 'FFF8E7', mirrored: true, evenPages: false };
  const { ui, saved } = await setup([line('One', { source: 0 })], { book });
  ui.findAllComponents(EdgeBand)
    .find((e) => !e.props('copy') && e.props('part') === 'footers')!
    .vm.$emit('numbers');
  await flushPromises();
  ui.findComponent(PageNumbers).vm.$emit('apply', {
    part: 'footers',
    side: 'outside',
    look: 'plain',
    format: 'decimal',
    skipFirst: false,
  });
  await flushPromises();
  expect(ui.text()).toContain('Page numbers added.');
  expect((await saved())[0]!.book).toEqual({ ...book, evenPages: true });
  ui.unmount();
});

it('keeps a header that the file had for even pages, and says that it shows now', async () => {
  const head = edge({ left: [{ text: 'Report' }] }),
    old = edge({ right: [{ text: 'Chapter' }] }, { part: 'rId8' });
  const { ui, saved } = await setup([line('One', { source: 0 })], { setup: paper({ headers: { usual: head, even: old } }) });
  ui.findAllComponents(EdgeBand)
    .find((e) => !e.props('copy') && e.props('part') === 'footers')!
    .vm.$emit('numbers');
  await flushPromises();
  ui.findComponent(PageNumbers).vm.$emit('apply', {
    part: 'footers',
    side: 'outside',
    look: 'plain',
    format: 'decimal',
    skipFirst: false,
  });
  await flushPromises();
  expect(ui.text()).toContain(
    'Page numbers added. Even pages now show their own header, which the file already had. Check an even page.',
  );
  const first = (await saved())[0]!;
  expect(first.paper!.headers).toEqual({ usual: head, even: old });
  expect(words(first.paper!, 'footers', 'even')).toEqual([['{page}', '', '']]);
  ui.unmount();
});

it('numbers the even pages of a file that has its own, also in the middle', async () => {
  const usual = edge({ left: [{ text: 'Odd' }] }, { part: 'rId8' }),
    even = edge({ left: [{ text: 'Even' }] }, { part: 'rId9' });
  const book = { mirrored: false, evenPages: true };
  const { ui, saved } = await setup([line('One', { source: 0 })], { book, setup: paper({ footers: { usual, even } }) });
  ui.findAllComponents(EdgeBand)
    .find((e) => !e.props('copy') && e.props('part') === 'footers')!
    .vm.$emit('numbers');
  await flushPromises();
  ui.findComponent(PageNumbers).vm.$emit('apply', {
    part: 'footers',
    side: 'middle',
    look: 'plain',
    format: 'decimal',
    skipFirst: false,
  });
  await flushPromises();
  expect(ui.text()).toContain('Page numbers added.');
  const first = (await saved())[0]!;
  expect(words(first.paper!, 'footers')).toEqual([['Odd', '{page}', '']]);
  expect(words(first.paper!, 'footers', 'even')).toEqual([['Even', '{page}', '']]);
  // The settings of the file itself were not asked to change.
  expect(first.book).toBeUndefined();
  ui.unmount();
});

it('brings an unsaved copy of an older window to the new settings', () => {
  const [first] = modernBlocks([
    {
      ...line('Hello'),
      paper: { size: 'Letter', landscape: true, margin: 20, header: 'Top', footer: 'End', numbers: true },
    } as unknown as Block,
  ]);
  expect(first!.paper).toMatchObject({ width: 15840, height: 12240, top: 1134, left: 1134 });
  expect(words(first!.paper!, 'headers')).toEqual([['Top', '', '']]);
  expect(words(first!.paper!, 'footers')).toEqual([['End  {page}', '', '']]);
  const same = [line('new', { paper: paper() })];
  expect(modernBlocks(same)).toBe(same);
});

it('uses the standard of the person for new documents, unless it is broken', () => {
  expect(standardPaper()).toBeUndefined();
  keepStandard(paper({ left: 1700, headers: { usual: edge({ left: [{ text: 'secret' }] }) } }));
  expect(localStorage.getItem('words.paper')).not.toContain('secret');
  expect(standardPaper()).toMatchObject({ left: 1700, headers: {} });
  localStorage.setItem('words.paper', '{"left":99999}');
  expect(standardPaper()).toBeUndefined();
  localStorage.setItem('words.paper', '{');
  expect(standardPaper()).toBeUndefined();
});

async function setup(blocks: Block[], more = {}) {
  call.mockReset().mockImplementation(async (op, args) => {
    if (op === 'pickSave') return { grant: 'copy' };
    if (args?.kind === 'words.draft') return null;
    if (args?.kind === 'words.read') return { blocks, revision: 'check', comments: true, setup: paper(), ...more };
    return { warnings: [] };
  });
  const ui = mount(WordReview, { props: { id: 'pages' }, attachTo: document.body });
  await flushPromises();
  const saved = async () => {
    await savers.get('pages')?.();
    return call.mock.calls.filter(([, a]) => a.kind === 'words.save').at(-1)![1].params.blocks as Block[];
  };
  return { ui, saved };
}

it('ends a section behind a cover page with a line of its own', async () => {
  const blocks = [line('Cover', { source: 0, locked: true }), line('One', { source: 1 }), line('Two', { source: 2 })];
  const { ui, saved } = await setup(blocks, { styles: { blocks: [{ apart: true }, {}, {}] } });
  const divide = async (at: number) => {
    await ui.get(`[data-at="${at}"]`).trigger('focus');
    await ui.get(`[data-at="${at}"]`).trigger('click');
    (ui.vm as unknown as { $: { setupState: { sheets: { divide: () => void } } } }).$.setupState.sheets.divide();
    await flushPromises();
  };
  await divide(1);
  expect(ui.text()).toContain('New section.');
  expect(ui.text()).toContain('An empty line was added');
  let now = await saved();
  expect(now.map((b) => [b.text, !!b.ends, b.source])).toEqual([
    ['Cover', false, 0],
    ['', true, undefined],
    ['One', false, 1],
    ['Two', false, 2],
  ]);
  // A paragraph ends a section by itself.
  await divide(3);
  expect(ui.text()).not.toContain('An empty line');
  now = await saved();
  expect(now.map((b) => !!b.ends)).toEqual([false, true, true, false]);
  ui.unmount();
});

it('writes a header on the page, with undo and the tools for text', async () => {
  const { ui, saved } = await setup([line('One', { source: 0 })]);
  await ui.get('[aria-label=Header]').trigger('dblclick');
  await flushPromises();
  const zone = ui.get('[aria-label="Header, left"]');
  zone.element.textContent = 'Annual report';
  await zone.trigger('input');
  await zone.trigger('keyup');
  await ui.get('button[aria-label=Bold]').trigger('click');
  await flushPromises();
  await ui.findAll('.bar button').at(-1)!.trigger('click');
  let first = (await saved())[0]!;
  expect(first.paper!.headers.usual!.lines).toEqual([
    { left: [{ text: 'Annual report', format: { bold: true } }], middle: [], right: [] },
  ]);
  expect(ui.get('[aria-label=Header]').text()).toBe('Annual report');
  await ui.get('button[aria-label=Undo]').trigger('click');
  await ui.get('button[aria-label=Undo]').trigger('click');
  first = (await saved())[0]!;
  expect(first.paper?.headers.usual).toBeUndefined();
  ui.unmount();
});

it('asks for nothing it cannot keep, and shows a header it does not change', async () => {
  const kept = { ...emptyEdge(), part: 'rId4', kept: true, shown: 'Logo' };
  const { ui } = await setup([line('One', { source: 0 })], { setup: paper({ headers: { usual: kept } }) });
  await ui.get('[aria-label=Header]').trigger('dblclick');
  expect(ui.get('[aria-label=Header]').text()).toContain('It stays as it is in the file.');
  expect(ui.find('[aria-label="Header, left"]').exists()).toBe(false);
  await ui.get('[data-title=File]').trigger('click');
  await ui.get('[aria-label="Page setup"]').trigger('click');
  await flushPromises();
  const dialog = document.querySelector<HTMLElement>('[role=dialog]')!;
  const left = [...dialog.querySelectorAll('label')].find((l) => l.textContent!.startsWith('Left'))!.querySelector('input')!;
  expect(left.value).toBe('25.4');
  left.value = '180';
  left.dispatchEvent(new Event('input'));
  await flushPromises();
  expect(dialog.querySelector('[role=alert]')!.textContent).toMatch(/less than 20 mm/);
  expect(dialog.querySelector<HTMLButtonElement>('button[type=submit]')!.disabled).toBe(true);
  ui.unmount();
});

it('can remove trailing pages before the previous line measurements are replaced', async () => {
  const { flowsOf, pagesIn } = await import('@/words/sheets');
  const blocks = [line('Kept')];
  const book = { mirrored: false, evenPages: false };
  const result = pagesIn(blocks, [paper()], book, flowsOf(blocks, paper()), [[0, 7, 12]]);
  expect(result).toHaveLength(1);
  expect(result[0]?.number).toBe(1);
});

it('reflows an unchanged paragraph when an image makes the header taller', async () => {
  let resize = (_target: Element, _height: number) => {};
  vi.stubGlobal(
    'ResizeObserver',
    class {
      constructor(private callback: ResizeObserverCallback) {}
      observe(target: Element) {
        if (target.classList.contains('weighed')) {
          resize = (el, height) => this.callback([{ target: el, contentRect: { height } } as ResizeObserverEntry], this);
        }
      }
      unobserve() {}
      disconnect() {}
    },
  );
  const original = HTMLElement.prototype.getBoundingClientRect;
  const measure = vi.spyOn(HTMLElement.prototype, 'getBoundingClientRect').mockImplementation(function (this: HTMLElement) {
    if (this.hasAttribute('data-lines')) return new DOMRect(0, 0, 500, 300);
    return original.call(this);
  });
  const head = edge({ left: [{ text: 'Header' }] });
  try {
    const { ui } = await setup([line('One'), line('Two')], { setup: paper({ headers: { usual: head } }) });
    try {
      expect(ui.get('.status-bar').text()).toContain('Page 1 of 1');
      const target = ui.get('.weighed').element;
      resize(target, 500);
      await flushPromises();
      expect(ui.get('.status-bar').text()).toContain('Page 1 of 2');
      resize(target, 20);
      await flushPromises();
      expect(ui.get('.status-bar').text()).toContain('Page 1 of 1');
    } finally {
      ui.unmount();
    }
  } finally {
    measure.mockRestore();
    vi.unstubAllGlobals();
  }
});

it('waits for the document tab to be visible before measuring its pages', async () => {
  const visible = ref(false);
  call.mockReset().mockImplementation(async (_op, args) => {
    if (args?.kind === 'words.read') {
      return { blocks: [line('One'), line('Two', { format: { pageBreak: true } })], revision: 'check', comments: true };
    }
    return null;
  });
  const ui = mount(WordReview, {
    props: { id: 'hidden' },
    global: { provide: { [tabVisible]: visible } },
  });
  try {
    await flushPromises();
    expect(ui.findAll('.sheet')).toHaveLength(1);
    visible.value = true;
    await flushPromises();
    expect(ui.findAll('.sheet')).toHaveLength(2);
  } finally {
    ui.unmount();
  }
});
