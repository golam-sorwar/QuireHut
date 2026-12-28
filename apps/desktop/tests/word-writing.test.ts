import { flushPromises } from '@vue/test-utils';
import { beforeEach, expect, it, vi } from 'vitest';
import { wordEditor } from '@/words/editor';
import { slashMenu } from '@/words/slash';
import { refill } from '@/words/older';
import { templates } from '@/words/templates';
import { fromInput, headingSize, paragraph } from '@/words/layout';
import type { Block, Review } from '@/words/review';

vi.mock('@/lib/store', () => ({ settings: { author: 'Me' } }));
beforeEach(() => vi.useRealTimers());

function start(...texts: string[]) {
  const e = wordEditor({ page: () => undefined, review: () => {}, suggested: () => {} });
  const blocks: Block[] = texts.map((text, source) => ({ text, locked: false, source }));
  e.loaded.value = { blocks, revision: 'r', comments: true } as Review;
  e.blocks.value = blocks;
  e.saved.value = blocks;
  const words = () => e.blocks.value.map((b) => b.text);
  const type = (text: string) => {
    for (const c of text) {
      const now = e.selected.value!.text + c;
      e.span.value = { start: e.index.value, end: e.index.value, from: now.length, to: now.length };
      e.input(now);
    }
  };
  const select = (start: number, from: number, end: number, to: number) => {
    e.index.value = start;
    e.span.value = { start, end, from, to };
  };
  return { ...e, words, type, select };
}

it('takes typing back one word at a time, and a pause ends a word', () => {
  vi.useFakeTimers();
  const e = start('One');
  e.type(' two three');
  e.undo();
  expect(e.words()).toEqual(['One two ']);
  e.undo();
  e.undo();
  expect(e.words()).toEqual(['One']);
  e.undo(true);
  e.undo(true);
  e.undo(true);
  expect(e.words()).toEqual(['One two three']);
  e.type('a');
  vi.advanceTimersByTime(2000);
  e.type('b');
  e.undo();
  expect(e.words()).toEqual(['One two threea']);
});

it('keeps typing apart from a format change and from another paragraph', () => {
  const e = start('One', 'Two');
  e.type('a');
  e.mark({ bold: true });
  e.type('b');
  e.undo();
  expect(e.selected.value).toMatchObject({ text: 'Onea', format: { bold: true } });
  e.undo();
  expect(e.selected.value?.format?.bold).toBeUndefined();
  e.index.value = 1;
  e.type('x');
  e.undo();
  expect(e.words()).toEqual(['Onea', 'Two']);
});

it('indents a paragraph, and moves a list item a level instead', () => {
  const e = start('One');
  e.indent(-1);
  expect(e.selected.value?.format?.indent).toBeUndefined();
  e.indent(1);
  e.indent(1);
  expect(e.selected.value?.format?.indent).toBe(1440);
  e.indent(-1);
  e.indent(-1);
  expect(e.selected.value?.format?.indent).toBeUndefined();
  e.listStyle('bullet');
  e.indent(1);
  expect(e.selected.value?.list?.level).toBe(1);
});

it('clears the look of words, and keeps headings, links and page breaks', () => {
  const e = start('One two three', 'Title');
  e.select(0, 4, 0, 7);
  e.mark({ strike: true, position: 'superscript', color: 'C62828' });
  e.mark({ link: 'https://example.com' });
  e.select(0, 0, 0, 13);
  e.mark({ align: 'right', indent: 720, after: 0, pageBreak: true });
  e.clear();
  const first = JSON.parse(JSON.stringify(e.blocks.value[0]));
  expect(first.format).toEqual({ pageBreak: true });
  expect(first.runs[1]).toEqual({ text: 'two', format: {}, link: 'https://example.com' });
  e.select(1, 0, 1, 5);
  e.replace(1, { ...e.blocks.value[1]!, heading: 2, format: { bold: true, size: headingSize(2), color: '123456' } });
  e.clear();
  expect(JSON.parse(JSON.stringify(e.blocks.value[1]))).toMatchObject({ heading: 2, format: { bold: true, size: 16 } });
  expect(e.blocks.value[1]!.format?.color).toBeUndefined();
});

it('opens the insert list only for a "/" that begins a word', async () => {
  const e = start('One');
  const line = document.createElement('div');
  line.dataset.at = '0';
  line.tabIndex = 0;
  document.body.append(line);
  line.focus();
  const menu = slashMenu(e, () => document.body);
  e.type('/');
  await flushPromises();
  expect(menu.open.value).toBeUndefined();
  e.type(' /he');
  await flushPromises();
  expect(menu.query.value).toBe('he');
  menu.pick({ label: 'Heading 1', run: () => e.mark({ bold: true }) });
  expect(e.selected.value).toMatchObject({ text: 'One/ ', format: { bold: true } });
  e.type('/');
  await flushPromises();
  expect(menu.open.value).toBeDefined();
  menu.close();
  e.type('t');
  await flushPromises();
  expect(menu.open.value).toBeUndefined();
  line.remove();
});

it('fills an older unsaved copy with the looks it could not hold', () => {
  const file: Block[] = [
    { text: 'A', locked: false, source: 0, origin: 1, format: { strike: true, before: 120 } },
    { text: 'BC', locked: false, source: 1, runs: [{ text: 'BC', origin: 2, format: { position: 'subscript' } }] },
  ];
  const old: Block[] = [
    { text: 'A2', locked: false, source: 0, origin: 1, format: { bold: true } },
    {
      text: 'BC',
      locked: false,
      source: 1,
      runs: [
        { text: 'B', origin: 2 },
        { text: 'C', format: { bold: true } },
      ],
    },
    { text: 'New', locked: false },
  ];
  expect(refill(old, file)).toEqual([
    { text: 'A2', locked: false, source: 0, origin: 1, format: { bold: true, strike: true, before: 120 } },
    {
      text: 'BC',
      locked: false,
      source: 1,
      runs: [
        { text: 'B', origin: 2, format: { position: 'subscript' } },
        { text: 'C', format: { bold: true } },
      ],
    },
    { text: 'New', locked: false },
  ]);
});

it('has a ready start for a letter, a report, minutes, a CV and an invoice', () => {
  expect(templates.map((t) => t.name)).toEqual(['Letter', 'Report', 'Minutes', 'CV', 'Invoice']);
  for (const t of templates) {
    const blocks = fromInput({ name: t.name, blocks: t.make() });
    expect(blocks.length).toBeGreaterThan(8);
    expect(paragraph(blocks[0])).toBe(true);
    // Two documents from one start never share anything.
    expect(t.make()[0]).not.toBe(t.make()[0]);
    for (const b of blocks) if (b.table) expect(b.text).toBe(b.table.rows.map((r) => r.join('\t')).join('\n'));
  }
});
it('puts an older unsaved copy back in place when the file has bookmarks between paragraphs', () => {
  const line = (text: string, source: number, locked = false) => ({ text, source, locked });
  const file = [line('One', 0), line('Kept', 1, true), line('', 2, true), line('Two', 3)];
  // The older window counted a bookmark before the second and before the last paragraph.
  const old = [
    line('One more', 0),
    line('', 1, true),
    line('Kept', 2, true),
    line('', 3, true),
    line('', 4, true),
    line('Two', 5),
  ];
  expect(refill(old, file)).toEqual([line('One more', 0), line('Kept', 1, true), line('', 2, true), line('Two', 3)]);
  expect(refill([line('One', 0), line('Other', 1, true)], file)).toBeUndefined();
  expect(refill([line('One', 9)], file)).toBeUndefined();
});
