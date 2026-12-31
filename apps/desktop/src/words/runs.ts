import { clipboardLooks } from './clipboard';
import { heading, paragraph, parts, tableBlock, type Appearance, type Picture } from './layout';
import { incomingLines } from './clean';
import type { Block } from './review';

export interface Piece {
  text: string;
  origin?: number;
  format?: Appearance;
  link?: string;
  footnote?: string;
  endnote?: string;
  /** Something in a header or footer that is worked out, such as the number of the page. */
  field?: string;
  /** A picture in a header or footer. One of the file is only shown, and stays as it is there. */
  picture?: Picture;
}
export interface Span {
  start: number;
  end: number;
  from: number;
  to: number;
}
export type Mark = Appearance & Pick<Piece, 'link' | 'footnote' | 'endnote'>;
export const note = (p: Piece) => p.footnote ?? p.endnote;

export function inline(format: Appearance = {}): Appearance {
  return parts(format)[1];
}
export function pieces(b: Block): Piece[] {
  return b.runs?.length ? b.runs : [{ text: b.text, origin: b.origin, format: inline(b.format) }];
}
function same(a: Piece, b: Piece) {
  return (
    !note(a) &&
    !a.field &&
    !b.field &&
    a.origin === b.origin &&
    a.link === b.link &&
    JSON.stringify(a.format ?? {}) === JSON.stringify(b.format ?? {})
  );
}
function assemble(b: Block, runs: Piece[]): Block {
  const merged: Piece[] = [];
  for (const r of runs) {
    if (!r.text && !note(r)) continue;
    const tail = merged.at(-1);
    if (tail && same(tail, r)) merged[merged.length - 1] = { ...r, text: tail.text + r.text };
    else merged.push(r);
  }
  const next = { ...b, text: merged.map((p) => p.text).join(''), format: parts(b.format)[0] };
  if (!merged.length) {
    delete next.runs;
    next.format = { ...next.format, ...inline(b.format) };
  } else next.runs = merged;
  return next;
}
export function portion(b: Block, start: number, end = b.text.length): Piece[] {
  let at = 0;
  const result: Piece[] = [];
  for (const p of pieces(b)) {
    const a = at;
    at += p.text.length;
    if (at <= start || a >= end) continue;
    const part = { ...p, text: p.text.slice(Math.max(0, start - a), end - a) };
    if (end < at) {
      delete part.footnote;
      delete part.endnote;
    }
    result.push(part);
  }
  return result;
}
export function pieceAt(b: Block, at: number): Piece {
  let pos = 0;
  return pieces(b).find((p) => (pos += p.text.length) > at) ?? pieces(b).at(-1)!;
}
export function pasteAt(b: Block, from: number, to: number, insert: Block): Block {
  if (!insert.runs?.length) return spliceText(b, from, to, insert.text);
  const runs = insert.runs.slice();
  const removed = portion(b, from, to).find(note);
  if (removed) runs[runs.length - 1] = { ...runs.at(-1)!, footnote: removed.footnote, endnote: removed.endnote };
  return assemble(b, [...portion(b, 0, from), ...runs, ...portion(b, to)]);
}
export function spliceText(b: Block, from: number, to: number, text: string): Block {
  if (!b.runs?.length) return { ...b, text: b.text.slice(0, from) + text + b.text.slice(to) };
  const origin = pieceAt(b, from === to ? Math.max(0, from - 1) : from);
  const removed = text ? portion(b, from, to).find(note) : undefined;
  const added = { ...origin, text, footnote: removed?.footnote, endnote: removed?.endnote };
  return assemble(b, [...portion(b, 0, from), added, ...portion(b, to)]);
}
/** Recover a single native edit after the browser has finished composition. */
export function typed(b: Block, text: string): Block {
  if (!b.runs?.length) return { ...b, text };
  let from = 0,
    to = b.text.length,
    end = text.length;
  while (from < to && from < end && b.text[from] === text[from]) from++;
  while (to > from && end > from && b.text[to - 1] === text[end - 1]) {
    to--;
    end--;
  }
  if (from && /[\uD800-\uDBFF]/.test(b.text[from - 1]!)) from--;
  if (to < b.text.length && /[\uDC00-\uDFFF]/.test(b.text[to]!)) {
    to++;
    end++;
  }
  return spliceText(b, from, to, text.slice(from, end));
}
export function applyStyle(b: Block, from: number, to: number, mark: Mark): Block {
  const { link, footnote, endnote, ...look } = mark;
  if (b.runs && Object.keys(mark).length === 1 && ('footnote' in mark || 'endnote' in mark)) {
    let at = 0;
    const index = b.runs.findIndex((p) => (at += p.text.length) === to);
    if (index !== -1) {
      const runs = b.runs.slice();
      runs[index] = { ...runs[index]!, ...('endnote' in mark ? { endnote } : { footnote }) };
      return { ...b, runs };
    }
  }
  if (!b.runs?.length && !('link' in mark) && !('footnote' in mark) && !('endnote' in mark) && from === 0 && to === b.text.length)
    return { ...b, format: { ...b.format, ...look } };
  const middle = portion(b, from, to);
  const marked = middle.map((piece, i) => {
    const part = { ...piece, format: { ...piece.format, ...look } };
    if ('link' in mark) part.link = link;
    if ('footnote' in mark && i === middle.length - 1) part.footnote = footnote;
    if ('endnote' in mark && i === middle.length - 1) part.endnote = endnote;
    return part;
  });
  return assemble(b, [...portion(b, 0, from), ...marked, ...portion(b, to)]);
}
/** A new paragraph with the style, list and settings of this one, and without words. */
function beside(b: Block): Block {
  const like = b.source ?? b.like;
  return {
    text: '',
    locked: false,
    format: { ...b.format },
    list: b.list,
    heading: b.heading,
    origin: b.origin,
    ...(like === undefined ? {} : { like }),
  };
}
function ending(b: Block, ends: Block['ends']): Block {
  if (b.ends === ends) return b;
  const next = { ...b };
  if (ends) next.ends = ends;
  else delete next.ends;
  return next;
}
/** The half with the words stays the paragraph of the file. */
export function split(b: Block, at: number): [Block, Block] {
  const other = beside(b);
  if (!at && b.text) {
    const kept = { ...b, format: { ...b.format, pageBreak: undefined } };
    for (const key of ['paper', 'book', 'about', 'styling'] as const) delete kept[key];
    return [b.runs?.length ? assemble(other, []) : other, kept];
  }
  const right: Block = { ...other, text: b.text.slice(at), format: { ...b.format, pageBreak: undefined } };
  const left = ending(b, undefined);
  // The end of a section stays behind the last of its words.
  if (b.ends) right.ends = b.ends;
  if (!b.runs?.length) return [{ ...left, text: b.text.slice(0, at) }, right];
  return [assemble(left, portion(b, 0, at)), assemble(right, portion(b, at))];
}
/** Without words of its own, a paragraph gives way to the other one and its look. */
export function merge(left: Block, right: Block): Block {
  if (!right.text) return ending(left, right.ends);
  if (!left.text) return right;
  const both = ending(left, right.ends);
  if (!left.runs?.length && !right.runs?.length && same(pieces(left)[0]!, pieces(right)[0]!))
    return { ...both, text: left.text + right.text };
  return assemble(both, [...pieces(left), ...pieces(right)]);
}
export function valid(blocks: Block[], range: Span, structural = false) {
  return (
    range.start >= 0 &&
    range.end < blocks.length &&
    range.start <= range.end &&
    blocks.slice(range.start, range.end + 1).every((b) => paragraph(b) && (!structural || (b.before === undefined && !b.comment)))
  );
}
export function cut(blocks: Block[], s: Span): Block[] | undefined {
  if (!valid(blocks, s, true)) return;
  const next = blocks.slice();
  const first = next[s.start]!,
    last = next[s.end]!;
  next.splice(
    s.start,
    s.end - s.start + 1,
    s.start === s.end ? spliceText(first, s.from, s.to, '') : merge(split(first, s.from)[0], split(last, s.to)[1]),
  );
  return next;
}
/** Pasted lines take the look of the paragraph they come into, as in Word. A heading is only one line long. */
export function pasteLines(target: Block, at: number, items: Block[]): Block[] {
  const [left, right] = split(target, at);
  const dress = (base: Block, item: Block) => (item.runs?.length ? assemble(base, item.runs) : { ...base, text: item.text });
  const plain = beside(target);
  delete plain.format!.pageBreak;
  if (plain.heading) {
    delete plain.like;
    Object.assign(plain, { ...heading(plain, 0), heading: undefined });
  }
  const last = items.length - 1;
  const lines = items.map((item, i) => {
    if (!i) return left.text ? merge(left, item) : dress(left, item);
    if (i < last || !right.text) return dress(plain, item);
    return item.text ? merge(dress({ ...right, runs: undefined }, item), right) : right;
  });
  return lines.map((b, i) => ending(b, i === last ? target.ends : undefined));
}
export function rangeStyle(blocks: Block[], s: Span, style: Mark): Block[] | undefined {
  if (!valid(blocks, s)) return;
  const next = blocks.slice();
  const [layout, mark] = parts(style) as [Appearance, Mark];
  const hasLayout = Object.keys(layout).length > 0,
    hasMark = Object.keys(mark).length > 0;
  for (let i = s.start; i <= s.end; i++) {
    const block = next[i]!;
    const formatted = hasMark
      ? applyStyle(block, i === s.start ? s.from : 0, i === s.end ? s.to : block.text.length, mark)
      : block;
    next[i] = hasLayout ? { ...formatted, format: { ...formatted.format, ...layout } } : formatted;
  }
  return next;
}
export function pasteBlocks(text: string, html = ''): Block[] {
  const rows = incomingLines(text, 'clipboard');
  if (!rows.length) return [];
  if (rows[0]?.includes('\t') && rows.length <= 100) {
    const cells = rows.map((s) => s.split('\t')),
      width = cells[0]!.length;
    if (width <= 16 && width * rows.length <= 1000 && cells.every((r) => r.length === width))
      return [tableBlock({ rows: cells, header: true })];
  }
  const plain = rows.map((text) => ({ text, locked: false }));
  return clipboardLooks(plain, html);
}
/** Counted as the Word file does it: by the list a line belongs to, or by its neighbours when it is new. */
export function markers(blocks: Block[]): string[] {
  let open: { kind: string; counts: number[] }[] = [];
  const known = new Map<number, number[]>();
  return blocks.map((b) => {
    if (!b.list) {
      open = [];
      return '';
    }
    const { level, kind, id } = b.list;
    const running = open[level]?.kind === kind ? open[level]!.counts : undefined;
    const counts = (id === undefined ? running : known.get(id)) ?? Array<number>(9).fill(0);
    if (id !== undefined) known.set(id, counts);
    open.length = Math.min(open.length, level);
    open[level] = { kind, counts };
    counts.fill(0, level + 1);
    counts[level]!++;
    return kind === 'bullet' ? ['•', '◦', '▪'][level % 3]! : counts[level] + '.';
  });
}
