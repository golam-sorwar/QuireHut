/**
 * Builds the finished look of lines, and remembers which letter on the screen stands for which one in the source.
 *
 * The page is only ever made from the source. Text is put in as text, never as markup, and nothing is loaded from
 * outside, so an opened file can't do anything here.
 */
import { parse, type Leaf, type Look, type Mark } from '@/lib/markdown/inline';
import { cells } from '@/lib/markdown/table';
import { shapeOf, tableAt, type Shape, type Text as Note } from './shapes';

/** Letters on the screen and their columns in the source. */
export interface Bit {
  node: Text;
  /** Column of its first letter. */
  at: number;
  /** Length in the source. */
  size: number;
  /** It is one letter for the cursor, however many are shown. */
  whole: boolean;
}
/** A line or a cell. */
export interface Holder {
  el: HTMLElement;
  /** Counted from the first line of its unit. */
  row: number;
  from: number;
  to: number;
  bits: Bit[];
}
/** What is drawn at once: one line, or a table. */
export interface Unit {
  from: number;
  to: number;
  /** Two units with the same sign look the same. */
  sign: string;
  el: HTMLElement;
  holders: Holder[];
}
export interface Shows {
  /** Fills a box with a picture from the notebook. */
  picture: (box: HTMLElement, address: string, alt: string) => void;
}
export type Plan = Pick<Unit, 'from' | 'to' | 'sign'> & { make: () => Unit };

const names: Record<Look, string> = {
  strong: 'strong',
  em: 'em',
  strike: 's',
  mark: 'mark',
  under: 'u',
  sup: 'sup',
  sub: 'sub',
  code: 'code',
  link: 'span',
};
const NOTHING = '\u200b';
function words(host: HTMLElement, list: readonly Leaf[], shift: number, shows: Shows): Bit[] {
  const bits: Bit[] = [];
  let open: { mark: Mark; el: HTMLElement }[] = [];
  const bit = (into: HTMLElement, s: string, at: number, size: number, whole: boolean) => {
    const node = document.createTextNode(s);
    into.append(node);
    bits.push({ node, at: shift + at, size, whole });
  };
  for (const l of list) {
    let same = 0;
    while (same < open.length && open[same]!.mark === l.marks[same]) same++;
    open = open.slice(0, same);
    for (const mark of l.marks.slice(same)) {
      const el = document.createElement(names[mark.look]);
      if (mark.look === 'link') {
        el.className = 'to';
        el.title = mark.to ?? '';
      }
      (open.at(-1)?.el ?? host).append(el);
      open.push({ mark, el });
    }
    const into = open.at(-1)?.el ?? host;
    if (l.kind === 'picture') {
      const box = document.createElement('span');
      box.className = 'pic';
      box.contentEditable = 'false';
      bit(into, NOTHING, l.at, 0, true);
      into.append(box);
      if (l.width) box.style.width = l.width + '%';
      const image = l.caption ? box.appendChild(document.createElement('span')) : box;
      if (l.caption) {
        box.classList.add('captioned');
        box.appendChild(document.createElement('small')).textContent = l.caption;
      }
      shows.picture(image, l.to ?? '', l.text);
      bit(into, NOTHING, l.at + l.src.length, 0, true);
    } else if (l.kind === 'note' || l.address) {
      const el = document.createElement('span');
      el.className = l.address ? 'to' : 'wiki';
      into.append(el);
      bit(el, l.text, l.at, l.src.length, !l.address);
    } else bit(into, l.text, l.at, l.src.length, l.kind !== 'text');
  }
  // A new line at the very end only has height when something stands behind it.
  if (list.at(-1)?.kind === 'break') host.append(document.createElement('br'));
  if (!bits.length) host.append(document.createElement('br'));
  return bits;
}

/** Whether an empty line only keeps two paragraphs apart. With more of them, those between are lines to write in. */
export function isGap(t: Note, line: number): boolean {
  const empty = (i: number) => i >= 0 && i < t.l.count && !t.l.text[i]!.trim() && !t.mood(i);
  if (!empty(line) || !line || line === t.l.count - 1) return false;
  return !empty(line - 1) || (!empty(line + 1) && empty(line - 1) && empty(line - 2));
}
/** Room for the sign of an item and for everything below it, measured in letters of the source. */
const indent = (x: Shape) => (x.kind === 'item' ? x.room + x.sign.length + 1 : x.room);

/** Plans everything that shows lines from `a` up to but not including `z`. `caret` is a line that is never a gap. */
export function plan(t: Note, a: number, z: number, caret: number, shows: Shows): Plan[] {
  const out: Plan[] = [];
  for (let line = a; line < z; line++) {
    const table = tableAt(t, line);
    if (table) {
      const { from, to, sides, lead } = table;
      const quotes = lead.split('>').length - 1;
      out.push({
        from,
        to,
        sign: 'table ' + quotes + sides.join() + '\n' + t.l.text.slice(from, to + 1).join('\n'),
        make: () => tableBox(t, from, to, sides, quotes, shows),
      });
      line = to;
      continue;
    }
    const s = t.l.text[line]!,
      x = shapeOf(t, line),
      gap = line !== caret && isGap(t, line);
    const boxed = ['code', 'fence', 'meta', 'maths', 'comment'].includes(x.kind);
    // The first and the last line of a box have round corners.
    const top = boxed && !t.mood(line),
      end = boxed && (line === t.l.count - 1 || !t.mood(line + 1));
    const about = [x.kind, x.level, x.quotes, x.sign, x.tick, indent(x), x.lead, gap, top, end].join(' ');
    out.push({
      from: line,
      to: line,
      sign: about + '\n' + s,
      make: () => lineBox(line, s, x, { gap, top, end }, about + '\n' + s, shows),
    });
  }
  return out;
}
function lineBox(
  line: number,
  s: string,
  x: Shape,
  how: { gap: boolean; top: boolean; end: boolean },
  sign: string,
  shows: Shows,
): Unit {
  const el = document.createElement('div');
  el.className = 'ln ' + x.kind;
  const unit: Unit = { from: line, to: line, sign, el, holders: [] };
  const held = (bits: Bit[], from: number) => unit.holders.push({ el, row: 0, from, to: s.length, bits });
  if (x.quotes) {
    el.classList.add('quoted');
    el.style.setProperty('--quotes', String(Math.min(x.quotes, 12)));
  }
  if (how.gap || x.kind === 'rule' || x.kind === 'under') {
    el.contentEditable = 'false';
    if (how.gap) el.classList.add('gap');
    if (x.kind === 'rule') el.append(document.createElement('hr'));
    held([], how.gap ? Math.min(x.lead, s.length) : s.length);
    return unit;
  }
  if (x.kind === 'head') {
    el.classList.add('h' + x.level);
    el.setAttribute('role', 'heading');
    el.setAttribute('aria-level', String(x.level));
  }
  if (indent(x)) el.style.setProperty('--in', String(Math.min(indent(x), 60)));
  if (x.kind === 'item') {
    if (x.tick === null) el.dataset.sign = /\d/.test(x.sign) ? x.sign : x.room >= 2 ? '◦' : '•';
    else {
      const box = document.createElement('input');
      box.type = 'checkbox';
      box.checked = x.tick;
      box.tabIndex = -1;
      box.contentEditable = 'false';
      box.setAttribute('aria-label', s.slice(x.lead).trim() || 'Checklist item');
      el.classList.add('task');
      el.classList.toggle('done', x.tick);
      el.append(box);
    }
    if (/\d/.test(x.sign)) el.classList.add('number');
  }
  if (how.top) el.classList.add('top');
  if (how.end) el.classList.add('end');
  const lead = Math.min(x.lead, s.length),
    rest = s.slice(lead);
  const list: Leaf[] = x.plain ? (rest ? [{ src: rest, text: rest, kind: 'text', marks: [], at: 0 }] : []) : parse(rest);
  held(words(el, list, lead, shows), lead);
  return unit;
}
function tableBox(t: Note, from: number, to: number, sides: string[], quotes: number, shows: Shows): Unit {
  const el = document.createElement('div'),
    table = document.createElement('table');
  el.className = 'ln tabled';
  if (quotes) {
    el.classList.add('quoted');
    el.style.setProperty('--quotes', String(Math.min(quotes, 12)));
  }
  const holders: Holder[] = [];
  for (let line = from; line <= to; line++) {
    if (line === from + 1) continue;
    const s = t.l.text[line]!,
      tr = document.createElement('tr'),
      list = cells(s);
    sides.forEach((side, c) => {
      const own = list[c],
        td = document.createElement(line === from ? 'th' : 'td');
      if (side) td.style.textAlign = side === 'centre' ? 'center' : side;
      if (own)
        holders.push({
          el: td,
          row: line - from,
          from: own.start,
          to: own.end,
          bits: words(td, parse(own.text, true), own.start, shows),
        });
      else {
        // The row is shorter than the table. It is shown, but there is nothing to write into.
        td.contentEditable = 'false';
        td.className = 'none';
      }
      tr.append(td);
    });
    table.append(tr);
  }
  el.append(table);
  return { from, to, sign: '', el, holders };
}

/** The place on the screen for a column of a line. */
export function nodeAt(u: Unit, line: number, column: number): [Node, number] {
  const own = u.holders.filter((h) => h.row === line - u.from),
    h = own.find((x) => column <= x.to) ?? own.at(-1) ?? u.holders.at(-1);
  if (!h) return [u.el, 0];
  const b = h.bits.find((x) => column <= x.at + x.size) ?? h.bits.at(-1);
  if (!b) return [h.el, 0];
  const n = column - b.at;
  if (n <= 0) return [b.node, 0];
  return [b.node, b.whole ? (n >= b.size ? b.node.length : 0) : Math.min(n, b.node.length)];
}
/** The line and column for a place on the screen. `was` is where the cursor stood before, as a column of the same line. */
export function placeOf(u: Unit, node: Node, offset: number, was = -1): [number, number] {
  let first: Bit | undefined, last: Bit | undefined, own: Holder | undefined;
  const point = document.createRange();
  point.setStart(node, offset);
  for (const h of u.holders) {
    for (const b of h.bits) {
      if (b.node === node) {
        if (!b.whole) return [u.from + h.row, b.at + Math.min(offset, b.size)];
        const inner = offset > 0 && offset < b.node.length;
        // A cursor that moves into something that is one letter comes out on its other side.
        const end = inner ? (was === b.at ? true : was === b.at + b.size ? false : offset * 2 >= b.node.length) : offset > 0;
        return [u.from + h.row, end ? b.at + b.size : b.at];
      }
    }
    const inside = h.el === node || h.el.contains(node);
    if (inside || (!own && node.contains(h.el) && point.comparePoint(h.el, 0) >= 0)) {
      own = h;
      for (const b of h.bits) {
        if (point.comparePoint(b.node, 0) >= 0) {
          first = b;
          break;
        }
        last = b;
      }
      break;
    }
  }
  own ??= u.holders.at(-1);
  if (!own) return [u.from, 0];
  const column = first ? first.at : last ? last.at + last.size : own.bits.length ? own.to : own.from;
  return [u.from + own.row, column];
}
