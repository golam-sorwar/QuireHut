import { replaceMatches, resolve } from '@/words/review';
import { expect, it } from 'vitest';
import { applyStyle, cut, merge, pasteAt, pasteBlocks, spliceText, split, rangeStyle } from '@/words/runs';
import type { Block } from '@/words/review';
const mixed: Block = {
  text: 'One two three',
  locked: false,
  source: 8,
  runs: [{ text: 'One ' }, { text: 'two', origin: 57, format: { bold: true } }, { text: ' three' }],
};
it('styles only the selected text and preserves its other properties and source', () => {
  const marked = applyStyle(mixed, 4, 6, { italic: true, color: 'abc123' });
  expect(marked.runs?.map((r) => r.text)).toEqual(['One ', 'tw', 'o', ' three']);
  expect(marked.runs?.[1]).toMatchObject({ origin: 57, format: { bold: true, italic: true, color: 'abc123' } });
  expect(marked.runs?.[2]?.format).toEqual({ bold: true });
  expect(marked.source).toBe(8);
  expect(mixed.runs).toHaveLength(3);
});
it('keeps each note on the last selected letter across styles, typing and paragraph breaks', () => {
  const foot = applyStyle(mixed, 0, 3, { footnote: 'Here' });
  const both = applyStyle(foot, 2, 7, { endnote: 'There' });
  const after = spliceText(both, 7, 7, '!');
  const [left, right] = split(applyStyle(after, 5, 6, { italic: true }), 6);
  expect(left.runs?.filter((p) => p.footnote || p.endnote)).toEqual([expect.objectContaining({ text: 'One', footnote: 'Here' })]);
  expect(right.runs?.filter((p) => p.endnote)).toEqual([expect.objectContaining({ text: 'o', endnote: 'There' })]);
  const again = pasteAt(merge(left, right), 4, 7, { text: 'two', locked: false, runs: [{ text: 't' }, { text: 'wo' }] });
  expect(again.runs?.find((p) => p.endnote)?.endnote).toBe('There');
  const removed = applyStyle(again, 0, 7, { endnote: undefined });
  expect(removed.runs?.some((p) => p.endnote)).toBe(false);
  expect(removed.runs?.find((p) => p.footnote)?.footnote).toBe('Here');
});
it('keeps script runs intact across typing, splitting and joining', () => {
  const typed = spliceText(mixed, 5, 6, 'বাংলা العربية');
  expect(typed.runs?.[1]?.text).toBe('tবাংলা العربيةo');
  const [first, second] = split(typed, 4);
  expect(first.source).toBe(8);
  expect(second.source).toBeUndefined();
  expect(merge(first, second).text).toBe(typed.text);
  expect(second.runs?.[0]?.format?.bold).toBe(true);
});
it('allows a range to span paragraphs but never cross protected objects', () => {
  const data = [mixed, { text: 'Last', locked: false }];
  const range = { start: 0, end: 1, from: 4, to: 2 };
  const result = rangeStyle(data, range, { underline: true })!;
  expect(result[0]!.runs?.[0]?.format?.underline).toBeFalsy();
  expect(result[1]!.runs?.[0]?.format?.underline).toBe(true);
  expect(cut(data, range)?.[0]?.text).toBe('One st');
  expect(cut([...data, { text: 'Object', locked: true }], { ...range, end: 2 })).toBeUndefined();
});
it('accepts spreadsheet cells as literal values and keeps line breaks as paragraphs', () => {
  expect(pasteBlocks('Price\tCode\r\n=1\t0004\r\n')[0]?.table?.rows).toEqual([
    ['Price', 'Code'],
    ['=1', '0004'],
  ]);
  expect(pasteBlocks('বাংলা\nالعربية').map((p) => p.text)).toEqual(['বাংলা', 'العربية']);
});
it('keeps formatting, linked text and notes between replacements, including changes spanning runs', () => {
  const block: Block = {
    text: 'day two day',
    locked: false,
    runs: [
      { text: 'd', format: { italic: true } },
      { text: 'ay ' },
      { text: 'two', origin: 57, format: { bold: true }, footnote: 'Read later', link: 'https://example.test/' },
      { text: ' day', format: { underline: true } },
    ],
  };
  const next = replaceMatches(block, 'day', 'sun', true, 'Lee');
  expect(next.text).toBe('sun two sun');
  expect(next.runs?.[0]).toMatchObject({ text: 'sun', format: { italic: true } });
  expect(next.runs?.[2]).toEqual(block.runs?.[2]);
  expect(next.runs?.[3]).toMatchObject({ text: ' sun', format: { underline: true } });
  expect(resolve(next, false)).toEqual(block);
  expect(replaceMatches(block, 'week', 'line', false, 'Lee')).toBe(block);
});
it('applies copied inline styles only to selected pieces while keeping paragraph settings local', () => {
  const [styled] = rangeStyle([mixed], { start: 0, end: 0, from: 4, to: 7 }, { italic: true, spacing: 300 })!;
  expect(styled?.format).toMatchObject({ spacing: 300 });
  expect(styled?.runs?.[0]?.format?.italic).toBeFalsy();
  expect(styled?.runs?.[1]?.format).toEqual({ bold: true, italic: true });
});
