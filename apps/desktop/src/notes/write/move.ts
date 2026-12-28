/** Moves a paragraph, an item with everything inside of it, a table or code to another place among the lines. */
import type { MdEdit } from '@/bindings/MdEdit';
import * as lists from '@/lib/markdown/lists';
import { change, moved, type Lines } from '@/lib/markdown/text';
import { composed, type Result } from './edits';
import { boxAt, shapeOf, type Text } from './shapes';

export interface Block {
  from: number;
  to: number;
}
const blank = (l: Lines, line: number) => line < 0 || line >= l.count || !l.text[line]!.trim();
/** The lines that belong together around a line, or nothing for an empty one. */
export function blockAt(t: Text, line: number): Block | null {
  const { l } = t;
  if (line < 0 || line >= l.count) return null;
  const box = boxAt(t, line);
  if (box) return { from: box.from, to: box.to };
  if (blank(l, line)) return null;
  const own = shapeOf(t, line);
  if (own.kind === 'item') return { from: line, to: lists.lastOf(l, line) };
  if (own.kind === 'rule') return { from: line, to: line };
  let [from, to] = [line, line];
  const same = (i: number) => {
    if (blank(l, i) || boxAt(t, i)) return false;
    const x = shapeOf(t, i);
    return x.kind === 'under' || (x.kind === 'text' && x.quotes === own.quotes);
  };
  if (own.kind === 'head') {
    if (same(line + 1) && shapeOf(t, line + 1).kind === 'under') to++;
    return { from, to };
  }
  if (own.kind === 'under') return { from: line - 1, to: line };
  while (same(from - 1) && shapeOf(t, from - 1).kind !== 'under') from--;
  while (same(to + 1) && shapeOf(t, to + 1).kind !== 'under') to++;
  return { from, to };
}
/** Puts a block before a line, which can be the one behind the last. Only the lines it leaves and meets can change. */
export function moveTo(t: Text, block: Block, before: number): Result | null {
  const { l } = t,
    { from, to } = block;
  const own = shapeOf(t, from);
  let at = Math.max(0, Math.min(before, l.count));
  // An item goes behind everything inside of the one above it, not between an item and its own words.
  if (own.kind === 'item') while (at < l.count && !blank(l, at) && shapeOf(t, at).room > own.room) at++;
  // A heading and the line that underlines it are one thing.
  if (at < l.count && shapeOf(t, at).kind === 'under') at++;
  const inside = at < l.count ? boxAt(t, at) : null;
  if (inside && at > inside.from) at = inside.to + 1;
  if (at >= from && at <= to + 1) return null;
  // Over empty lines alone nothing moves.
  if (l.text.slice(at > to ? to + 1 : at, at > to ? at : from).every((line) => !line.trim())) return null;
  /** Whether two lines need an empty one between them to stay what they are. */
  const apart = (a: number, z: number) => {
    if (blank(l, a) || blank(l, z)) return false;
    const [x, y] = [shapeOf(t, a), shapeOf(t, z)];
    if (x.kind === 'head' || x.kind === 'under' || (y.kind === 'head' && y.lead > y.quote)) return false;
    return !(own.kind === 'item' && (x.kind === 'item' || x.room > 0) && y.kind === 'item');
  };
  const words = l.slice(l.start(from), l.start(to) + l.text[to]!.length),
    endOf = (line: number) => l.start(line) + l.text[line]!.length;
  const edits: MdEdit[] = [];
  const down = at > to;
  // The empty lines between the block and what it goes over stay between both.
  let [first, last] = [from, to];
  if (down) while (last + 1 < at && blank(l, last + 1)) last++;
  else while (first - 1 >= at && blank(l, first - 1)) first--;
  let gap = down ? l.slice(endOf(to), endOf(last)) : l.slice(first ? endOf(first - 1) : 0, endOf(from - 1));
  if (!gap && apart(down ? at - 1 : to, down ? from : at)) gap = t.end;
  // What stands together afterwards may need a line between it, which is one of those that would go.
  if (down ? apart(from - 1, last + 1) : apart(first - 1, to + 1)) [first, last] = [from, to];
  const gone: MdEdit =
    last + 1 < l.count
      ? { range: { start: l.start(first), end: l.start(last + 1) }, text: '' }
      : { range: { start: first ? endOf(first - 1) : 0, end: endOf(last) }, text: '' };
  let put: MdEdit, shift: number;
  if (at === l.count) {
    // Behind the last line, which has no end of its own. An empty one takes the block.
    const empty = blank(l, l.count - 1) && l.count > 1;
    const lead = empty ? (blank(l, l.count - 2) ? '' : gap) : t.end + gap;
    put = { range: { start: l.length, end: l.length }, text: lead + words + (empty ? t.end : '') };
    shift = lead.length;
  } else {
    const lead = blank(l, at - 1) ? '' : down ? gap : apart(at - 1, from) ? t.end : '',
      tail = blank(l, at) ? '' : down ? (blank(l, at - 1) ? gap : apart(to, at) ? t.end : '') : gap;
    put = { range: { start: l.start(at), end: l.start(at) }, text: lead + words + t.end + tail };
    shift = lead.length;
  }
  edits.push(...(down ? [gone, put] : [put, gone]));
  if (edits[0]!.range.end > edits[1]!.range.start) return null;
  const start = moved(put.range.start, down ? [gone] : [], false) + shift + Math.min(own.lead, l.text[from]!.length);
  const done: Result = { change: change(edits, start) };
  if (own.kind !== 'item' || !/\d/.test(own.sign)) return done;
  const begin = startOf(t, Math.min(from, at), own.room);
  return composed(t, [
    () => done,
    (n, caret) => {
      const list = lists.numbers(n.l, n.l.line(caret), false, begin);
      return list.length ? { change: change(list, moved(caret, list)) } : null;
    },
  ]);
}
/** The number a list starts with when its first item is about to change places. */
function startOf(t: Text, line: number, room: number): number | undefined {
  const number = (i: number) => {
    const x = shapeOf(t, i);
    return x.kind === 'item' && x.room === room && /\d/.test(x.sign) ? parseInt(x.sign) : null;
  };
  const own = number(line);
  if (own === null) return;
  for (let i = line - 1; i >= 0 && !blank(t.l, i); i--) {
    if (number(i) !== null) return;
    if (shapeOf(t, i).room <= room) break;
  }
  // A list in which every item has the same number goes on like that.
  for (let i = line + 1; i < t.l.count && !blank(t.l, i); i++) if (number(i) !== null) return number(i) === own ? undefined : own;
  return own;
}
/** Moves the block with the cursor over the one before or behind it. */
export function step(t: Text, offset: number, by: 1 | -1): Result | null {
  const { l } = t,
    own = blockAt(t, l.line(offset));
  if (!own) return null;
  if (shapeOf(t, own.from).kind === 'item') {
    const c = lists.moveLines(l, offset, offset, by);
    if (c) return { change: c };
  }
  let line = by < 0 ? own.from - 1 : own.to + 1;
  while (line >= 0 && line < l.count && blank(l, line)) line += by;
  let other = blockAt(t, line);
  if (!other) return null;
  // Going up means over the whole item, also when it ends with others inside of it.
  for (let i = other.from - 1; by < 0 && i >= 0 && !blank(l, i); i--) {
    const wider = blockAt(t, i);
    if (wider && wider.to >= other.to && wider.from < other.from) other = wider;
  }
  return moveTo(t, own, by < 0 ? other.from : other.to + 1);
}
