/** What a line of a note is, so that its signs can be hidden while its words are shown. Nothing here changes text. */
import { item, width } from '@/lib/markdown/lists';
import type { Mood } from '@/lib/markdown/paint';
import { Moods, paint } from '@/lib/markdown/paint';
import * as tables from '@/lib/markdown/table';
import type { Lines } from '@/lib/markdown/text';

/** A note as its lines, with what goes on from one line to the next. */
export interface Text {
  l: Lines;
  mood: (line: number) => Mood;
  /** How a new line ends. */
  end: string;
  /** Tables that were found already, or lines that look like one and are shown as they are. Only for one text. */
  tables?: { from: number; to: number; table: tables.Table | null }[];
}
export interface Shape {
  kind: 'text' | 'head' | 'item' | 'code' | 'fence' | 'meta' | 'maths' | 'comment' | 'rule' | 'under';
  /** Column where the words start. Everything before it is a sign. */
  lead: number;
  /** How many quotes the line stands in, and the length of their signs. */
  quotes: number;
  quote: number;
  /** Room before the words or the sign of an item, as spaces. */
  room: number;
  level: number;
  /** The bullet or number of an item. */
  sign: string;
  /** Whether an item has a tick box, and whether it is ticked. */
  tick: boolean | null;
  /** Its words are shown exactly as they are written. */
  plain: boolean;
}
const quoteOf = (s: string) => /^((?:[ \t]*>[ ]?)*)/.exec(s)![1]!;
const rule = /^ {0,3}(?:(?:\*[ \t]*){3,}|(?:-[ \t]*){3,}|(?:_[ \t]*){3,})$/,
  under = /^ {0,3}(=+|-+)[ \t]*$/;
const FRONT = 400;
/** The last line of the properties at the top of a file, or -1. A line across the page is no such block. */
export function front(l: Lines): number {
  const first = /^(---|\+\+\+)\s*$/.exec(l.text[0]!)?.[1];
  if (!first) return -1;
  for (let i = 1; i < l.count && i < FRONT; i++)
    if (first === '---' ? /^(---|\.\.\.)\s*$/.test(l.text[i]!) : /^\+\+\+\s*$/.test(l.text[i]!)) return i;
  return -1;
}
/** A note as it is read here. `moods` are those of its lines, when they are known already. */
export function noteText(l: Lines, end: string, moods = new Moods(() => l.text)): Text {
  let of = moods;
  if (/^(---|\+\+\+)\s*$/.test(l.text[0]!) && front(l) < 0) {
    // A line across the page at the top opens no properties, so what follows it are normal words.
    const lines = ['', ...l.text.slice(1)];
    of = new Moods(() => lines);
  }
  return { l, end, mood: (line) => of.of(line), tables: [] };
}
/** The shape of a line on its own, without the line below it. */
function alone(t: Text, line: number): Shape {
  const s = t.l.text[line]!;
  const mood = t.mood(line);
  const quote = quoteOf(s),
    rest = s.slice(quote.length);
  const shape: Shape = {
    kind: 'text',
    lead: 0,
    quotes: quote.split('>').length - 1,
    quote: quote.length,
    room: 0,
    level: 0,
    sign: '',
    tick: null,
    plain: false,
  };
  const plain = (kind: Shape['kind'], lead = 0): Shape => ({ ...shape, kind, lead, plain: true });
  if (mood === 'y' || mood === 't' || (!line && front(t.l) > 0)) return plain('meta');
  if (mood[0] === 'f') return paint(s, mood).next ? plain('code') : plain('fence', s.length);
  if (mood === 'm') return plain('maths');
  if (mood === 'c') return plain('comment');
  const next = paint(s, '').next;
  if (next[0] === 'f') return plain('fence', s.indexOf(next.slice(1)) + next.length - 1);
  if (/^\s*\$\$/.test(s)) return plain('maths');
  if (next === 'c') return plain('comment');
  if (rule.test(rest)) return { ...shape, kind: 'rule', lead: s.length };
  const head = /^ {0,3}(#{1,6})[ \t]+/.exec(rest);
  if (head) return { ...shape, kind: 'head', level: head[1]!.length, lead: quote.length + head[0].length };
  const it = item(s);
  if (it && /[ \t]/.test(s[it.lead.length + it.sign.length] ?? ''))
    return {
      ...shape,
      kind: 'item',
      room: it.indent,
      sign: it.sign,
      tick: it.task ? !/\[ \]/.test(it.task) : null,
      lead: s.length - it.words.length,
    };
  const room = /^[ \t]*/.exec(rest)![0];
  return { ...shape, lead: quote.length + room.length, room: width(room) };
}
/** Whether words in this empty line would be underlined by the one below, which makes a heading of them. */
export function underlines(t: Text, line: number): boolean {
  const own = alone(t, line),
    next = t.l.text[line + 1];
  if (own.kind !== 'text' || t.l.text[line]!.slice(own.quote).trim() || !next || t.mood(line + 1)) return false;
  return alone(t, line + 1).quotes === own.quotes && under.test(next.slice(quoteOf(next).length));
}
/** Whether the line below underlines this one as a heading. */
function level(t: Text, line: number, own: Shape): number {
  if (own.kind !== 'text' || own.room > 3 || own.lead >= t.l.text[line]!.length || line + 1 >= t.l.count) return 0;
  const m = under.exec(t.l.text[line + 1]!.slice(quoteOf(t.l.text[line + 1]!).length));
  if (!m || alone(t, line + 1).quotes !== own.quotes) return 0;
  return m[1]![0] === '=' ? 1 : 2;
}
export function shapeOf(t: Text, line: number): Shape {
  const own = alone(t, line);
  if (own.kind === 'text') {
    const n = level(t, line, own);
    if (n) return { ...own, kind: 'head', level: n };
  }
  if ((own.kind === 'text' || own.kind === 'rule') && line && under.test(t.l.text[line]!.slice(own.quote))) {
    if (level(t, line - 1, alone(t, line - 1))) return { ...own, kind: 'under', lead: 0, plain: true };
  }
  return own;
}

const ROWS = 300,
  COLUMNS = 40;
/**
 * The table a line is part of. A very large one is shown as it is written, so that writing stays quick, and so is one
 * that runs into a list, code or a formula, because programs do not agree on where it ends.
 */
export function tableAt(t: Text, line: number): tables.Table | null {
  const s = t.l.text[line];
  if (s === undefined || t.mood(line)) return null;
  const known = t.tables?.find((k) => line >= k.from && line <= k.to);
  if (known) return known.table;
  if (!s.trim() || !near(t.l, line)) return null;
  const own = tables.around(t.l, line);
  if (!own) return null;
  let good = own.to - own.from <= ROWS && own.sides.length <= COLUMNS;
  for (let i = own.from; good && i <= own.to; i++)
    good = !t.mood(i) && !t.mood(i + 1) && !(i > own.from + 1 && item(t.l.text[i]!));
  const table = good ? own : null;
  t.tables?.push({ from: own.from, to: own.to, table });
  return table;
}
/** Whether a line can be part of a table at all: one of the lines beside it has to divide cells. */
const near = (l: Lines, line: number) =>
  l.text[line]!.includes('|') || !!l.text[line + 1]?.includes('|') || !!l.text[line - 1]?.trim();
/** Lines that only make sense together: a table, code, a formula or properties, with their first and last line. */
export interface Box {
  from: number;
  to: number;
  table?: tables.Table;
}
const FAR = 20_000;
export function boxAt(t: Text, line: number): Box | null {
  const table = tableAt(t, line);
  if (table) return { from: table.from, to: table.to, table };
  const own = shapeOf(t, line);
  if (own.kind === 'meta') return { from: 0, to: front(t.l) };
  if (!['code', 'fence', 'maths', 'comment'].includes(own.kind)) return null;
  let from = line,
    to = line;
  while (from > 0 && t.mood(from) && line - from < FAR) from--;
  while (to + 1 < t.l.count && t.mood(to + 1) && to - line < FAR) to++;
  return { from, to };
}

/** A stretch of words in which formatting stays: the words of a line, or a cell of a table. */
export interface Region {
  line: number;
  /** Columns in the line. */
  from: number;
  to: number;
  plain: boolean;
  table?: tables.Table;
  /** Number of the cell in its row. */
  cell?: number;
}
/** Columns of a cell. Spaces behind its last word only count up to the cursor, because tables are written with room. */
export function cellSpan(s: string, column: number, caret = -1): [number, number] {
  const list = tables.cells(s),
    c = list[column];
  if (!c) return [s.length, s.length];
  let last = c.end;
  while (last < s.length && /[ \t]/.test(s[last]!)) last++;
  return [c.start, caret > c.end && caret <= last ? caret : c.end];
}
export function regionAt(t: Text, offset: number): Region {
  let [line, column] = t.l.place(offset);
  const table = tableAt(t, line);
  if (table) {
    if (line === table.from + 1) [line, column] = [table.from, t.l.text[table.from]!.length];
    const s = t.l.text[line]!,
      list = tables.cells(s).slice(0, table.sides.length);
    let cell = list.findIndex((c, i) => column <= c.end || (list[i + 1] ? column < list[i + 1]!.start - 1 : true));
    if (cell < 0) cell = 0;
    const [from, to] = cellSpan(s, cell, column);
    return { line, from, to, plain: false, table, cell };
  }
  const own = shapeOf(t, line),
    size = t.l.text[line]!.length;
  return { line, from: Math.min(own.lead, size), to: size, plain: own.plain };
}
