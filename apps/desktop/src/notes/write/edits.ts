/**
 * What keys do in a note that is shown finished. Every function gives one change of the source, or nothing.
 *
 * A change only rewrites the words it touches, so all other lines keep their bytes. The signs around the touched words
 * are written so that the result reads as it should; what can't be written like that stays as it was typed.
 */
import type { MdChange } from '@/bindings/MdChange';
import type { MdEdit } from '@/bindings/MdEdit';
import { cut, parse, text as plainLeaf, write, type Leaf, type Look, type Mark } from '@/lib/markdown/inline';
import * as lists from '@/lib/markdown/lists';
import * as tables from '@/lib/markdown/table';
import { change, Lines, moved, put, type Span } from '@/lib/markdown/text';
import { boxAt, noteText, regionAt, shapeOf, tableAt, underlines, type Box, type Region, type Shape, type Text } from './shapes';

/** What the next letter will look like when the text around it can't say so. */
export interface Pending {
  at: number;
  marks: Mark[];
}
export interface Result {
  change: MdChange;
  pending?: Pending;
}
const SIGNS = /[\\`*_[\]<>~=$|!]|https?:/;

// ---- words with their looks ----
const looksOf = (marks: readonly Mark[]) => [...new Set(marks.map((m) => m.look))].sort().join();
/** Every visible letter with its looks. Room has no look of its own. */
const letters = (list: readonly Leaf[]) =>
  list.flatMap((l) =>
    l.kind === 'picture' || l.kind === 'note'
      ? [l.src]
      : Array.from(l.text)
          .filter((c) => !/\s/.test(c))
          .map((c) => c + looksOf(l.marks)),
  );
function alike(a: readonly Leaf[], b: readonly Leaf[]): boolean {
  const [x, y] = [letters(a), letters(b)];
  return x.length === y.length && x.every((c, i) => c === y[i]);
}
const soft = (m: Mark) => !['code', 'link', 'under', 'sup', 'sub'].includes(m.look);
interface Draft {
  list: Leaf[];
  /** How many leaves stand before the cursor. */
  before: number;
}
/** Moves room, or points as well, out of the edges of formatted words. A sign beside room is no sign. */
function hoist({ list, before }: Draft, edge: RegExp): Draft {
  const out = list.map((l) => ({ ...l }));
  for (let turn = 0, again = true; again && turn < 40; turn++) {
    again = false;
    for (let k = 0; k < out.length; k++) {
      const l = out[k]!;
      if (l.kind !== 'text' && l.kind !== 'sign') continue;
      const [prev, next] = [out[k - 1]?.marks ?? [], out[k + 1]?.marks ?? []];
      const ends = l.marks.filter((m) => soft(m) && !next.includes(m)),
        starts = l.marks.filter((m) => soft(m) && !prev.includes(m));
      const letters = Array.from(l.text);
      let a = 0,
        z = letters.length;
      if (starts.length) while (a < z && edge.test(letters[a]!)) a++;
      if (ends.length) while (z > a && edge.test(letters[z - 1]!)) z--;
      if (a === 0 && z === letters.length) continue;
      again = true;
      const without = (gone: Mark[]) => l.marks.filter((m) => !gone.includes(m));
      if (l.kind === 'sign' || a === z) {
        l.marks = without(a ? starts : ends);
        continue;
      }
      const part = (s: string, marks: Mark[]): Leaf => ({ ...l, src: s, text: s, marks });
      const parts = [
        part(letters.slice(0, a).join(''), without(starts)),
        part(letters.slice(a, z).join(''), l.marks),
        part(letters.slice(z).join(''), without(ends)),
      ].filter((p) => p.src);
      out.splice(k, 1, ...parts);
      if (k < before) before += parts.length - 1;
      k += parts.length - 1;
    }
  }
  return { list: out, before };
}
/** Underscores are no signs inside a word, so touched ones become stars. */
function starred({ list, before }: Draft): Draft {
  const known = new Map<Mark, Mark>();
  const star = (m: Mark) => {
    if (!m.open.startsWith('_')) return m;
    if (!known.has(m)) known.set(m, { ...m, open: m.open.replace(/_/g, '*'), close: m.close.replace(/_/g, '*') });
    return known.get(m)!;
  };
  return { list: list.map((l) => ({ ...l, marks: l.marks.map(star) })), before };
}
/** Code whose words have the sign of code in them gets a longer one. */
function fenced(list: Leaf[]): Leaf[] {
  const known = new Map<Mark, Mark>();
  for (const l of list)
    for (const m of l.marks) {
      if (m.look !== 'code' || known.has(m)) continue;
      const words = list
        .filter((x) => x.marks.includes(m))
        .map((x) => x.src)
        .join('');
      const sign = m.open.trim();
      if (!words.includes('`')) continue;
      let n = 1;
      while (new RegExp('(^|[^`])`{' + n + '}(?!`)').test(words)) n++;
      const room = /^[`]|[`]$/.test(words) ? ' ' : '';
      if (sign.length !== n || room) known.set(m, { ...m, open: '`'.repeat(n) + room, close: room + '`'.repeat(n) });
    }
  return known.size ? list.map((l) => ({ ...l, marks: l.marks.map((m) => known.get(m) ?? m) })) : list;
}
/**
 * In a cell a pipe of code stands behind a backslash. Another one before it would make a pair of both, and the pipe
 * would divide the cell. Code knows no way to write that, so such a pipe stands between two pieces of code.
 */
function apart(list: Leaf[]): Leaf[] {
  let odd = false;
  return list.map((l, i) => {
    const code = l.marks.find((m) => m.look === 'code');
    if (!code || !list[i - 1]?.marks.includes(code)) odd = false;
    if (code && l.kind === 'sign' && odd) {
      odd = false;
      return { ...l, marks: l.marks.filter((m) => m !== code) };
    }
    const end = l.kind === 'text' ? /\\*$/.exec(l.src)![0].length : 0;
    odd = (end % 2 === 1) !== (odd && end === l.src.length);
    return l;
  });
}
/** Writes leaves so that they read as they are meant. `sure` is false when no way of writing them does. */
function settle(draft: Draft, cell: boolean, typed = false): { text: string; caret: number; sure: boolean } {
  const first = { ...draft, list: fenced(cell ? apart(draft.list) : draft.list) };
  const made = ({ list, before }: Draft) => {
    const w = write(list),
      last = list[before - 1];
    return { text: w.text, caret: last ? w.starts[before - 1]! + last.src.length : list.length ? w.starts[0]! : 0 };
  };
  const ways: ((d: Draft) => Draft)[] = [
    (d) => d,
    (d) => hoist(d, /\s/),
    (d) => starred(hoist(d, /\s/)),
    (d) => starred(hoist(d, /[\s\p{P}\p{S}]/u)),
  ];
  for (const way of ways) {
    const now = way(first),
      out = made(now);
    if (alike(now.list, parse(out.text, cell))) return { ...out, sure: true };
    if (typed) break;
  }
  return { ...made(typed ? first : hoist(first, /\s/)), sure: false };
}
/** The formatting of a letter that is written at a column, as every word processor decides it. */
function marksAt(left: readonly Leaf[], right: readonly Leaf[], column: number): Mark[] {
  const a = left.at(-1),
    z = right[0];
  const shared = (m: Mark) => !!z?.marks.includes(m);
  if (a && a.at + a.src.length === column) return a.marks.filter((m) => m.look !== 'link' || shared(m));
  if (!a && z?.at === column) return z.marks;
  return a ? a.marks.filter(shared) : [];
}
/** Gives waiting formatting the pair that stands beside it, also over room between them. */
function relinked(left: Leaf[], right: Leaf[], marks: Mark[]): Mark[] {
  const want = looksOf(marks);
  if (!want) return marks;
  for (let k = left.length - 1; k >= 0; k--) {
    const l = left[k]!;
    if (looksOf(l.marks) === want) {
      for (const x of left.slice(k + 1)) x.marks = l.marks;
      return l.marks;
    }
    if (l.text.trim() || l.kind !== 'text') break;
  }
  if (right[0] && looksOf(right[0].marks) === want) return right[0].marks;
  return marks.map((m) => ({ ...m }));
}
/** Words of code in a cell. Even there a pipe would divide the cell, but nothing else gets a sign. */
const codeLeaves = (words: string, marks: Mark[]): Leaf[] =>
  words
    .split(/(\|)/)
    .filter(Boolean)
    .map((s) => (s === '|' ? { ...plainLeaf('\\|', marks), text: s, kind: 'sign' } : plainLeaf(s, marks)));
/** Text for a cell. A line inside of it is written as `<br>`, and a pipe would divide the cell. */
function leaves(words: string, marks: Mark[], cell: boolean): Leaf[] {
  if (!words) return [];
  if (!cell) return [plainLeaf(words, marks)];
  if (marks.some((m) => m.look === 'code') && !/[\r\n]/.test(words)) return codeLeaves(words, marks);
  return words
    .split(/(\r\n|\n|\r|\||\\(?=$|\|))/)
    .filter(Boolean)
    .map((s) => {
      if (/^[\r\n]+$/.test(s)) return { ...plainLeaf('<br>', marks), text: '\n', kind: 'break' };
      if (s === '|' || s === '\\') return { ...plainLeaf('\\' + s, marks), text: s, kind: 'sign' };
      return plainLeaf(s, marks);
    });
}
const inRegion = (t: Text, r: Region) => parse(t.l.text[r.line]!.slice(r.from, r.to), !!r.table);
const clamp = (n: number, a: number, z: number) => Math.max(a, Math.min(n, z));
const same = (a: Region, b: Region) => a.line === b.line && a.cell === b.cell;

/** One edit that only covers what differs. It does not begin before `sure` unless something changed there. */
function differ(old: string, now: string, at: number, sure = Infinity): MdEdit | null {
  if (old === now) return null;
  const most = Math.min(old.length, now.length);
  let head = 0,
    tail = 0;
  while (head < most && head < sure && old[head] === now[head]) head++;
  while (tail < most - head && old[old.length - 1 - tail] === now[now.length - 1 - tail]) tail++;
  return { range: { start: at + head, end: at + old.length - tail }, text: now.slice(head, now.length - tail) };
}
const given = (edits: (MdEdit | null)[], caret: number, end = caret): MdChange =>
  change(
    edits.filter((e): e is MdEdit => !!e),
    caret,
    end,
  );

// ---- writing and deleting ----
/** Puts words in place of a selection inside one stretch of words. */
function inside(t: Text, r: Region, s: Span, words: string, pending?: Pending): Result {
  const base = t.l.start(r.line) + r.from,
    [a, z] = [clamp(s.start - base, 0, r.to - r.from), clamp(s.end - base, 0, r.to - r.from)];
  if (r.plain) return { change: put(base + a, base + z, words) };
  const old = t.l.text[r.line]!.slice(r.from, r.to),
    list = parse(old, !!r.table),
    [left] = cut(list, a),
    [, right] = cut(list, z);
  const asked = pending && s.start === s.end && pending.at === s.start;
  const marks = asked ? relinked(left, right, pending.marks) : marksAt(left, a === z ? right : cut(list, a)[1], a);
  const fresh = leaves(words, marks, !!r.table);
  const out = settle({ list: [...left, ...fresh, ...right], before: left.length + fresh.length }, !!r.table, SIGNS.test(words));
  const edit = differ(old, out.text, base, a),
    caret = base + out.caret;
  const result: Result = { change: given([edit], caret) };
  // Behind a space the signs already ended, but the next word still belongs to them.
  if (fresh.length || (a === z ? false : left.length)) {
    const [l2, r2] = cut(parse(out.text, !!r.table), out.caret);
    const wanted = fresh.length ? marks : (left.at(-1)?.marks ?? []);
    if (looksOf(marksAt(l2, r2, out.caret)) !== looksOf(wanted)) result.pending = { at: caret, marks: wanted };
  }
  return result;
}
const lineEnd = (l: Lines, line: number) => l.start(line) + l.text[line]!.length;
/** Edits that empty a part of a box and keep what holds it together. */
function emptied(t: Text, b: Box, start: number, end: number): MdEdit[] {
  const { l } = t,
    out: MdEdit[] = [];
  if (!b.table) {
    // The first and the last line are the signs of the box.
    const first = l.start(Math.min(b.from + 1, l.count - 1)),
      last = b.to > b.from ? lineEnd(l, Math.max(b.from, b.to - 1)) : first;
    const [a, z] = [clamp(start, first, last), clamp(end, first, last)];
    return z > a ? [{ range: { start: a, end: z }, text: '' }] : [];
  }
  for (let line = b.from; line <= b.to; line++) {
    if (line === b.from + 1) continue;
    const s = l.text[line]!,
      at = l.start(line);
    for (const c of tables.cells(s).slice(0, b.table.sides.length)) {
      const [x, y] = [at + c.start, at + c.end];
      const [a, z] = [clamp(start, x, y), clamp(end, x, y)];
      if (z <= a) continue;
      if (a === x && z === y) out.push({ range: { start: a, end: z }, text: '' });
      else {
        const list = parse(c.text, true),
          left = cut(list, a - x)[0],
          right = cut(list, z - x)[1];
        const now = settle({ list: [...left, ...right], before: left.length }, true).text;
        const e = differ(c.text, now, x);
        if (e) out.push(e);
      }
    }
  }
  return out;
}
/** Removes a selection over several lines. A table or code that is only partly selected stays what it is. */
function across(t: Text, s: Span, words: string, pending?: Pending): Result {
  const { l } = t,
    a = regionAt(t, s.start),
    b = regionAt(t, s.end);
  const whole = (box: Box) => s.start <= l.start(box.from) && s.end >= lineEnd(l, box.to);
  const [first, last] = [boxAt(t, a.line), boxAt(t, b.line)];
  const one = first && !whole(first) ? first : null,
    two = last && !whole(last) ? last : null;
  const shared = !!one && !!two && one.from === two.from;
  if (shared && !one.table) {
    // Inside of the same code nothing else has to be kept.
    const signs = [one.from, one.to].some((n) => n === a.line || n === b.line);
    if (!signs) return { change: put(s.start, s.end, words) };
  }
  if (one || two) {
    const edits: MdEdit[] = [];
    if (one) edits.push(...emptied(t, one, s.start, shared ? s.end : lineEnd(l, one.to)));
    if (!shared) {
      // What lies between, with the words of a line that is only partly selected.
      const from = one ? (one.to + 1 < l.count ? l.start(one.to + 1) : l.length) : s.start,
        to = two ? (two.from ? lineEnd(l, two.from - 1) : 0) : s.end;
      if (to > from) edits.push({ range: { start: from, end: to }, text: '' });
      if (two) edits.push(...emptied(t, two, l.start(two.from), s.end));
    }
    // Edits have to stand one after the other. If they ever don't, exactly what is selected goes away.
    if (edits.some((e, i) => i > 0 && e.range.start < edits[i - 1]!.range.end)) return { change: put(s.start, s.end, words) };
    const caret = moved(s.start, edits, false);
    if (!words) return { change: change(edits, caret) };
    return composed(t, [
      () => ({ change: change(edits, caret) }),
      (n) => typeText(n, { start: caret, end: caret }, words, pending),
    ]);
  }
  const start = l.start(a.line) + a.from,
    end = l.start(b.line) + b.to,
    x = clamp(s.start - start, 0, a.to - a.from),
    y = clamp(s.end - l.start(b.line) - b.from, 0, b.to - b.from);
  // A selection that begins before the signs of its first line takes them along.
  const from = s.start <= l.start(a.line) ? l.start(a.line) : start;
  if (from < start) return joinedLines(t, from, end, [], inRegion(t, b), y, words, []);
  if (a.plain || b.plain) return { change: put(s.start, s.end, words) };
  const left = cut(inRegion(t, a), x)[0];
  return joinedLines(t, start, end, left, inRegion(t, b), y, words, marksAt(left, [], x));
}
function joinedLines(
  t: Text,
  start: number,
  end: number,
  left: Leaf[],
  tail: Leaf[],
  at: number,
  words: string,
  marks: Mark[],
): Result {
  const right = cut(tail, at)[1],
    fresh = leaves(words, marks, false);
  const out = settle({ list: [...left, ...fresh, ...right], before: left.length + fresh.length }, false, SIGNS.test(words));
  const old = t.l.slice(start, end);
  return { change: given([differ(old, out.text, start)], start + out.caret) };
}
/** Puts words in place of a selection. They may have several lines. */
export function typeText(t: Text, s: Span, words: string, pending?: Pending): Result {
  const a = regionAt(t, s.start),
    b = regionAt(t, s.end);
  if (same(a, b) && a.plain && closes(t, a.line)) {
    // Words on the line that closes code or a formula would open it over everything below.
    if (!words) return { change: change([], s.start, s.end) };
    const end = lineEnd(t.l, a.line),
      next = t.l.text[a.line + 1]?.trim() ? t.end : '';
    return composed(t, [
      () => ({ change: put(end, end, t.end + next, end + t.end.length) }),
      (n, at) => typeText(n, { start: at, end: at }, words, pending),
    ]);
  }
  if (s.start === s.end && !a.plain && words.trim() && underlines(t, a.line))
    return composed(t, [
      () => ({ change: put(s.start, s.start, t.end + t.l.text[a.line]!.slice(0, a.from).trimEnd(), s.start) }),
      (n, at) => typeText(n, { start: at, end: at }, words, pending),
    ]);
  if (/[\r\n]/.test(words) && !a.table) return pasted(t, s, words);
  if (!same(a, b)) return across(t, s, words, pending);
  const base = t.l.start(a.line);
  if (s.start === s.end && !a.table && !a.plain) {
    const own = begun(t, a, s.start - base, words);
    if (own) return own;
    if (belongs(t, a.line) && words.trim()) {
      const at = s.start + t.end.length;
      return composed(t, [
        () => ({ change: put(s.start, s.start, t.end, at) }),
        (n) => typeText(n, { start: at, end: at }, words, pending),
      ]);
    }
  }
  // Nobody sees the signs before the first word, so writing starts behind them.
  return inside(t, a, { start: Math.max(s.start, base + a.from), end: Math.max(s.end, base + a.from) }, words, pending);
}
/** Whether a line is the last sign of code, a formula, properties or a heading, behind which other words begin. */
function closes(t: Text, line: number): boolean {
  const { kind } = shapeOf(t, line);
  if (kind === 'under') return true;
  if (kind !== 'fence' && kind !== 'maths' && kind !== 'meta') return false;
  const box = boxAt(t, line);
  if (!box || box.to !== line || box.from === line) return false;
  return kind !== 'maths' || /\$\$\s*$/.test(t.l.text[line]!);
}
/** Whether words in an empty line would become a part of the item, table or paragraph above it, which nobody can see. */
function belongs(t: Text, line: number): boolean {
  if (!line || t.l.text[line]!.trim()) return false;
  const above = t.l.text[line - 1]!;
  if (!above.trim() || /(?: {2}|\\)$/.test(above)) return false;
  return !!tableAt(t, line - 1) || ['text', 'item'].includes(shapeOf(t, line - 1).kind);
}
/** What becomes a list or a box as soon as its last sign is typed. */
function begun(t: Text, r: Region, column: number, words: string): Result | null {
  const s = t.l.text[r.line]!,
    own = shapeOf(t, r.line),
    base = t.l.start(r.line);
  if (own.kind !== 'text' || column !== s.length || words.length !== 1) return null;
  const all = s.slice(own.lead) + words;
  if (/^\[[ xX]?\] $/.test(all)) {
    const tick = /x/i.test(all) ? '- [x] ' : '- [ ] ';
    return { change: put(base + own.lead, base + s.length, tick) };
  }
  if (all === '```' || all === '$$') {
    const room = s.slice(0, own.lead),
      at = base + s.length + words.length;
    return { change: put(base + s.length, base + s.length, words + t.end + room + t.end + room + all, at) };
  }
  return null;
}
/** Words with several lines, which keep their own signs. */
function pasted(t: Text, s: Span, words: string): Result {
  const r = regionAt(t, s.start);
  const text = words.replace(/\r\n|\r|\n/g, t.end);
  const first = s.start === s.end ? undefined : () => typeText(t, s, '');
  const step = (n: Text, at: number): Result => {
    const own = regionAt(n, at);
    if (own.plain) return { change: put(at, at, text) };
    const base = n.l.start(own.line) + own.from,
      [left, right] = cut(inRegion(n, own), clamp(at - base, 0, own.to - own.from));
    const [a, z] = [settle({ list: left, before: left.length }, false).text, settle({ list: right, before: 0 }, false).text];
    return { change: put(base, base + own.to - own.from, a + text + z, base + a.length + text.length) };
  };
  if (!first) return step(t, clamp(s.start, t.l.start(r.line) + (r.plain ? 0 : r.from), Infinity));
  return composed(t, [first, (n, at) => step(n, at)]);
}
/** Makes several changes one after the other and gives them as one. */
export function composed(t: Text, steps: ((t: Text, at: number) => Result | null)[]): Result {
  const old = t.l.all(),
    l = new Lines(old);
  let last: Result = { change: change([], 0) };
  for (const step of steps) {
    const r = step(noteText(l, t.end), last.change.selection.start);
    if (!r) continue;
    l.apply(r.change.edits);
    last = r;
  }
  const { start, end } = last.change.selection;
  return { change: given([differ(old, l.all(), 0)], start, end), pending: last.pending };
}

// ---- Enter ----
/** Enter, or Shift and Enter when `near`: a new line in the same paragraph or cell. */
export function enter(t: Text, s: Span, near = false): Result | Span | null {
  if (s.end > s.start) {
    const gone = typeText(t, s, '');
    return composed(t, [
      () => gone,
      (n, at) => {
        const r = enter(n, { start: at, end: at }, near);
        return r && 'change' in r ? r : null;
      },
    ]);
  }
  const { l } = t,
    r = regionAt(t, s.start),
    base = l.start(r.line),
    column = clamp(s.start - base, r.from, l.text[r.line]!.length);
  s = { start: base + column, end: base + column };
  if (r.table) {
    if (near) return inside(t, r, s, '\n');
    const next = tables.row(l, s.start, s.end);
    return next && 'edits' in next ? { change: next } : next;
  }
  const own = shapeOf(t, r.line),
    line = l.text[r.line]!;
  if (r.plain) {
    const room = own.kind === 'code' ? /^[ \t]*/.exec(line.slice(0, column))![0] : '';
    return { change: put(s.start, s.end, t.end + room) };
  }
  // Signs around the cursor end on this line and begin again on the next one.
  const list = inRegion(t, r),
    [left, right] = cut(list, clamp(column, r.from, r.to) - r.from);
  if (left.length && right.length && left.at(-1)!.marks.some((m) => right[0]!.marks.includes(m))) {
    const a = settle({ list: left, before: left.length }, false),
      z = settle({ list: right, before: 0 }, false);
    const at = base + r.from + a.text.length;
    return composed(t, [() => ({ change: put(base + r.from, base + r.to, a.text + z.text, at) }), (n) => broken(n, at, near)]);
  }
  // At the end of formatted words the cursor may stand before their last sign.
  const at = right.length || !left.length ? s.start : base + r.to;
  return broken(t, at, near);
}
function broken(t: Text, at: number, near: boolean): Result | null {
  const { l } = t,
    line = l.line(at),
    own = shapeOf(t, line),
    s = l.text[line]!,
    column = at - l.start(line),
    end = lineEnd(l, line);
  if (near && own.kind !== 'head') {
    // Two spaces make it a new line for every reader. In a list it stays below the words of its item.
    const room = s.slice(0, own.quote) + ' '.repeat(own.kind === 'item' ? own.lead - own.quote : own.room),
      rest = /^[ \t]*/.exec(s.slice(column))![0].length;
    return { change: put(at, at + rest, (s.slice(own.lead, column).trim() ? '  ' : '') + t.end + room) };
  }
  if (own.kind === 'item' || (own.quotes && own.kind === 'text')) {
    const c = lists.enter(l, Math.max(at, l.start(line) + own.lead), Math.max(at, l.start(line) + own.lead));
    if (c) return { change: c };
  }
  const quote = s.slice(0, own.quote),
    gap = t.end + quote.trimEnd() + t.end + quote;
  if (own.kind === 'head' && column > own.lead && at < end && s.slice(column).trim()) {
    // Words of a heading that move to the next line stay a heading.
    const sign = s.slice(own.quote, own.lead);
    if (sign) return { change: put(at, at, gap + sign) };
  }
  if (own.kind === 'head' && column <= own.lead) {
    const start = l.start(line);
    return {
      change: put(
        start,
        start,
        quote + t.end + quote.trimEnd() + t.end,
        at + 2 * t.end.length + 2 * quote.length - (quote.length - quote.trimEnd().length),
      ),
    };
  }
  if (own.kind === 'rule' || own.kind === 'under') return { change: put(end, end, gap) };
  if (!s.slice(own.lead).trim()) return { change: put(at, at, t.end + s.slice(0, own.lead)) };
  const rest = /^[ \t]*/.exec(s.slice(column))![0].length;
  const next = l.text[line + 1];
  // Before a line that is empty already, one more is enough.
  const double = at + rest < end || next === undefined || next.slice(own.quote).trim() !== '' || line + 2 < l.count;
  return { change: put(at, at + rest, (double ? gap : t.end + quote) + ' '.repeat(own.room)) };
}

/** Tab: the next cell, or the next level of a list. `undefined` says that the key means nothing here. */
export function tab(t: Text, s: Span, by: 1 | -1): Result | Span | null | undefined {
  const { l } = t,
    r = regionAt(t, by > 0 ? s.end : s.start);
  if (r.table) {
    const table = r.table;
    if (by > 0 && r.line === table.to && r.cell === table.sides.length - 1) {
      // A new row is written behind the others, which all stay as they are.
      const last = lineEnd(l, table.to),
        lead = l.text[table.to]!.slice(0, /^(?:[ \t]*>[ ]?)*[ \t]*/.exec(l.text[table.to]!)![0].length);
      return {
        change: put(last, last, t.end + lead + '|' + '  |'.repeat(table.sides.length), last + t.end.length + lead.length + 2),
      };
    }
    const next = tables.step(l, l.start(r.line) + r.from, by);
    return next && !('edits' in next) ? next : null;
  }
  const c = r.plain ? lists.indent(l, s.start, s.end, by) : lists.shift(l, s.start, s.end, by);
  if (c) return { change: c };
  return r.plain || shapeOf(t, r.line).kind === 'item' ? null : undefined;
}

// ---- Backspace and Delete ----
export type Reach = 'letter' | 'word' | 'line';
const segments = typeof Intl.Segmenter === 'function' ? new Intl.Segmenter(undefined, { granularity: 'grapheme' }) : null;
const graphemes = (s: string) => (segments ? [...segments.segment(s)].map((x) => x.segment) : Array.from(s));
/** Where a deletion to one side ends, counted in the source of a stretch of words. */
function reach(list: readonly Leaf[], column: number, by: 1 | -1, how: Reach): number {
  const [left, right] = cut(list, column),
    side = by < 0 ? left : right;
  if (!side.length) return column;
  if (how === 'line') return by < 0 ? side[0]!.at : side.at(-1)!.at + side.at(-1)!.src.length;
  const step = (l: Leaf): number => {
    if (l.kind !== 'text') return l.src.length;
    const near = by < 0 ? l.src.slice(-60) : l.src.slice(0, 60);
    return graphemes(near).at(by < 0 ? -1 : 0)!.length;
  };
  if (how === 'letter') {
    const l = by < 0 ? side.at(-1)! : side[0]!;
    return by < 0 ? l.at + l.src.length - step(l) : l.at + step(l);
  }
  // Room first, then the word, over formatting inside of it.
  let words = false,
    n = column;
  const order = by < 0 ? [...side].reverse() : side;
  for (const l of order) {
    if (l.kind === 'picture' || l.kind === 'note') return words || n !== column ? n : by < 0 ? l.at : l.at + l.src.length;
    const chars = l.kind === 'text' ? Array.from(l.src) : [l.src];
    if (by < 0) chars.reverse();
    let at = by < 0 ? l.at + l.src.length : l.at;
    for (const c of chars) {
      const isWord = /[\p{L}\p{N}\p{M}_]/u.test(c);
      if (words && !isWord) return n;
      words ||= isWord;
      at += by * c.length;
      n = at;
    }
  }
  return n;
}
export function back(t: Text, s: Span, how: Reach = 'letter'): Result | Span | null {
  if (s.end > s.start) return typeText(t, s, '');
  const { l } = t,
    r = regionAt(t, s.start),
    base = l.start(r.line),
    column = s.start - base;
  if (!r.plain && column > r.from) {
    const list = inRegion(t, r),
      to = reach(list, Math.min(column, r.to) - r.from, -1, how);
    if (to < column - r.from) return inside(t, r, { start: base + r.from + to, end: s.start }, '');
  }
  if (r.table) return null;
  const own = shapeOf(t, r.line);
  if (
    r.plain &&
    column > (own.kind === 'fence' ? own.lead : 0) &&
    !(own.kind === 'fence' && own.lead === l.text[r.line]!.length)
  ) {
    const from =
      how === 'line' ? 0 : column - (graphemes(l.text[r.line]!.slice(Math.max(0, column - 60), column)).at(-1)?.length ?? 1);
    return { change: put(base + from, s.start, '') };
  }
  return atStart(t, r.line);
}
/** Backspace before the first word of a line. */
function atStart(t: Text, line: number): Result | Span | null {
  const { l } = t,
    own = shapeOf(t, line),
    s = l.text[line]!,
    start = l.start(line);
  if (own.kind === 'rule' || own.kind === 'under') return { change: put(start + own.quote, start + s.length, '') };
  if (own.kind === 'fence' || own.kind === 'code' || own.kind === 'maths' || own.kind === 'comment') {
    const box = boxAt(t, line)!;
    // Only a line that really closes the box has no words of its own.
    const closed = box.to > box.from && (shapeOf(t, box.to).kind === 'fence' || /^\s*\$\$\s*$/.test(l.text[box.to]!));
    const words = l.text
      .slice(box.from + 1, closed ? box.to : box.to + 1)
      .join('')
      .trim();
    // Code without any words goes away. Otherwise the cursor only moves, because the signs hold the code together.
    if (!words && box.to > box.from && line > box.from && own.kind !== 'comment')
      return { change: put(l.start(box.from), lineEnd(l, box.to), '') };
    if (line > box.from + 1 && line < box.to) return { change: put(lineEnd(l, line - 1), start, '') };
    if (line === box.from && !l.text[box.from]!.slice(own.lead).trim() && !words)
      return { change: put(l.start(box.from), lineEnd(l, box.to), '') };
    const at = line ? lineEnd(l, line - 1) : 0;
    return { start: at, end: at };
  }
  if (own.kind === 'item') {
    if (own.room) {
      const out = lists.shift(l, start + own.lead, start + own.lead, -1);
      if (out) return { change: out };
    }
    // Without its sign a line between items would belong to the words above it, unless a line stays empty.
    const quote = s.slice(0, own.quote),
      full = (i: number) => !!l.text[i]?.slice(own.quote).trim();
    const before = line > 0 && full(line - 1) ? quote.trimEnd() + t.end : '',
      after = full(line + 1) && s.slice(own.lead).trim() ? t.end + quote.trimEnd() : '';
    const words = s.slice(own.lead);
    return { change: put(start, start + s.length, before + quote + words + after, start + before.length + quote.length) };
  }
  if (own.kind === 'head' && own.lead > own.quote) return { change: put(start + own.quote, start + own.lead, '') };
  if (own.lead > own.quote) return { change: put(start + own.quote, start + own.lead, '') };
  if (own.quotes) {
    const less = s.slice(0, own.quote).replace(/[ \t]*>[ ]?$/, '');
    return { change: put(start + less.length, start + own.quote, '') };
  }
  return line ? upward(t, line) : null;
}
/** Joins a line without signs with the words above it. */
function upward(t: Text, line: number): Result | Span | null {
  const { l } = t,
    start = l.start(line),
    blank = !l.text[line]!.trim();
  let up = line - 1;
  const empty = (i: number) => {
    const o = shapeOf(t, i);
    return o.kind === 'text' && !o.quotes && !l.text[i]!.trim();
  };
  if (empty(up)) {
    // One empty line only divides two paragraphs. With more of them, one goes after the other.
    if (up === 0 || empty(up - 1)) return { change: put(l.start(up), l.start(up + 1), '') };
    up--;
  }
  const box = boxAt(t, up),
    above = shapeOf(t, up);
  if (box || above.kind === 'rule' || above.kind === 'under') {
    if (above.kind === 'rule' && !box) return { change: put(l.start(up), start, '') };
    const at = box?.table
      ? l.start(box.to) + (tables.cells(l.text[box.to]!)[box.table.sides.length - 1]?.end ?? 0)
      : lineEnd(l, up);
    // An empty line below goes away when something else still stands between the box and the next words.
    if (blank && line === up + 1 && line === l.count - 1) return { change: put(lineEnd(l, up), start, '', at) };
    return { start: at, end: at };
  }
  const r = regionAt(t, lineEnd(l, up)),
    from = l.start(up) + r.from,
    left = inRegion(t, r),
    right = blank ? [] : parse(l.text[line]!);
  const out = settle({ list: [...left, ...right], before: left.length }, false);
  const end = lineEnd(l, line),
    old = l.slice(from, end);
  return { change: given([differ(old, out.text, from)], from + (left.length ? out.caret : 0)) };
}
export function forward(t: Text, s: Span, how: Reach = 'letter'): Result | Span | null {
  if (s.end > s.start) return typeText(t, s, '');
  const { l } = t,
    r = regionAt(t, s.start),
    base = l.start(r.line),
    column = s.start - base;
  if (r.plain) {
    if (column >= l.text[r.line]!.length) {
      const box = boxAt(t, r.line);
      if (!box || r.line <= box.from || r.line + 1 >= box.to) return null;
      return { change: put(s.start, l.start(r.line + 1), '') };
    }
    const first = graphemes(l.text[r.line]!.slice(column, column + 60))[0]!;
    return { change: put(s.start, how === 'line' ? lineEnd(l, r.line) : s.start + first.length, '') };
  }
  const list = inRegion(t, r),
    to = reach(list, Math.max(0, column - r.from), 1, how);
  if (to > Math.max(0, column - r.from))
    return inside(t, r, { start: Math.max(s.start, base + r.from), end: base + r.from + to }, '');
  if (r.table || r.line + 1 >= l.count) return null;
  // The line below comes up, as if Backspace were pressed before its first word.
  let next = r.line + 1;
  const blank = (i: number) => !shapeOf(t, i).plain && !l.text[i]!.trim();
  if (blank(next) && next + 1 < l.count && !blank(next + 1) && l.text[r.line]!.trim()) next++;
  if (boxAt(t, next) || shapeOf(t, next).kind === 'rule')
    return blank(r.line) ? { change: put(base, l.start(r.line + 1), '') } : null;
  const below = shapeOf(t, next);
  if (!l.text[r.line]!.trim()) return { change: put(base, l.start(r.line + 1), '') };
  const done = across(t, { start: base + r.to, end: l.start(next) + Math.min(below.lead, l.text[next]!.length) }, '');
  return done;
}

// ---- formatting ----
const kinds: Record<Look, [string, string]> = {
  strong: ['**', '**'],
  em: ['*', '*'],
  strike: ['~~', '~~'],
  mark: ['==', '=='],
  under: ['<u>', '</u>'],
  sup: ['<sup>', '</sup>'],
  sub: ['<sub>', '</sub>'],
  code: ['`', '`'],
  link: ['[', ']()'],
};
const made = (look: Look): Mark => ({ look, open: kinds[look][0], close: kinds[look][1] });
/** Stretches of words that a selection touches. */
export function regions(t: Text, s: Span): (Region & Span)[] {
  const out: (Region & Span)[] = [],
    { l } = t;
  const [a, z] = [l.line(s.start), l.line(s.end)];
  for (let line = a; line <= z; line++) {
    const table = tableAt(t, line),
      base = l.start(line);
    if (table && line === table.from + 1) continue;
    const list: Region[] = table
      ? tables
          .cells(l.text[line]!)
          .slice(0, table.sides.length)
          .map((c, cell) => ({ line, from: c.start, to: c.end, plain: false, table, cell }))
      : [regionAt(t, base + l.text[line]!.length)];
    for (const r of list) {
      const start = clamp(s.start - base, r.from, r.to),
        end = clamp(s.end - base, r.from, r.to);
      if (end > start && !r.plain) out.push({ ...r, start, end });
    }
  }
  return out;
}
const visible = (l: Leaf) => l.kind === 'picture' || l.kind === 'note' || !!l.text.trim();
/** Looks that all selected words have. Without a selection, those of the next letter. */
export function looksAt(t: Text, s: Span, pending?: Pending): Set<Look> {
  if (s.start === s.end) {
    if (pending?.at === s.start) return new Set(pending.marks.map((m) => m.look));
    const r = regionAt(t, s.start);
    if (r.plain) return new Set();
    const column = clamp(s.start - t.l.start(r.line) - r.from, 0, r.to - r.from);
    return new Set(marksAt(...cut(inRegion(t, r), column), column).map((m) => m.look));
  }
  let all: Set<Look> | undefined;
  for (const r of regions(t, s).slice(0, 200)) {
    const list = cut(cut(inRegion(t, r), r.end - r.from)[0], r.start - r.from)[1].filter(visible);
    for (const l of list) {
      const own = new Set(l.marks.map((m) => m.look));
      all = all ? new Set([...all].filter((x: Look) => own.has(x))) : own;
    }
  }
  return all ?? new Set();
}
/** Formats a selection, or takes the format away when all of it has it. Without one, the next letter gets it. */
export function format(t: Text, s: Span, look: Look, pending?: Pending, to?: string): Result | { pending: Pending } | null {
  if (s.start === s.end) {
    const r = regionAt(t, s.start);
    if (r.plain || look === 'link') return null;
    const column = clamp(s.start - t.l.start(r.line) - r.from, 0, r.to - r.from);
    const now = pending?.at === s.start ? pending.marks : marksAt(...cut(inRegion(t, r), column), column);
    const marks = now.some((m) => m.look === look)
      ? now.filter((m) => m.look !== look)
      : look === 'code'
        ? [...now, made(look)]
        : [made(look), ...now];
    return { pending: { at: s.start, marks } };
  }
  const list = regions(t, s);
  if (!list.length) return null;
  const off = to === undefined && looksAt(t, s).has(look),
    edits: MdEdit[] = [];
  let first = -1,
    last = -1,
    by = 0;
  for (const r of list) {
    const old = t.l.text[r.line]!.slice(r.from, r.to),
      all = parse(old, !!r.table),
      base = t.l.start(r.line) + r.from;
    const [head, rest] = cut(all, r.start - r.from),
      [mid, tail] = cut(rest, r.end - r.from);
    if (!mid.length) continue;
    const now = formatted(head, mid, tail, look, off, !!r.table, to);
    const w = settle({ list: [...head, ...now, ...tail], before: head.length + now.length }, !!r.table);
    if (!w.sure) return null;
    const e = differ(old, w.text, base);
    // The same words are selected afterwards.
    const span = again(w.text, !!r.table, head, now);
    if (first < 0) first = base + by + span[0];
    last = base + by + span[1];
    if (e) {
      edits.push(e);
      by += e.text.length - (e.range.end - e.range.start);
    }
  }
  return edits.length ? { change: change(edits, first, last) } : null;
}
/** Where the words of some leaves stand after they were written again. */
function again(text: string, cell: boolean, head: Leaf[], mid: Leaf[]): [number, number] {
  const size = (list: Leaf[]) => list.reduce((n, l) => n + l.text.length, 0),
    [from, to] = [size(head), size(head) + size(mid)];
  const list = parse(text, cell);
  let n = 0,
    a = -1,
    z = text.length;
  for (const l of list) {
    const inner = (k: number) => (l.kind === 'text' ? l.at + k : k ? l.at + l.src.length : l.at);
    if (a < 0 && from < n + l.text.length) a = inner(from - n);
    if (to <= n + l.text.length) {
      z = inner(to - n);
      break;
    }
    n += l.text.length;
  }
  return [Math.max(0, a), z];
}
function formatted(head: Leaf[], mid: Leaf[], tail: Leaf[], look: Look, off: boolean, cell: boolean, to?: string): Leaf[] {
  if (off) {
    if (look !== 'code') return mid.map((l) => ({ ...l, marks: l.marks.filter((m) => m.look !== look) }));
    return mid.map((l) => {
      if (!l.marks.some((m) => m.look === 'code')) return l;
      const src = l.kind === 'sign' ? l.src : l.src.replace(/[\\`*_[\]<~=$]/g, '\\$&');
      return { ...l, src, marks: l.marks.filter((m) => m.look !== 'code') };
    });
  }
  const bare = mid.map((l) => ({ ...l, marks: l.marks.filter((m) => m.look !== look) }));
  if (look === 'code')
    return bare.flatMap((l) => {
      if (l.kind === 'picture' || l.kind === 'note' || l.kind === 'break') return [l];
      const marks = [...l.marks, code(bare)];
      return cell ? codeLeaves(l.text, marks) : [{ ...l, src: l.text, kind: 'text' as const, marks }];
    });
  // Signs that hold all of the selection stay outside. The new ones go inside of them and around everything else.
  let n = 0;
  const outer = bare[0]!.marks;
  while (n < outer.length && outer[n]!.look !== 'code' && bare.every((l) => l.marks[n] === outer[n])) n++;
  const link = to === undefined ? null : { look, open: '[', close: '](' + target(to) + ')', to };
  const beside = (l: Leaf | undefined) =>
    l?.marks.find((m, i) => i === n && m.look === look && l.marks.slice(0, n).every((x, k) => x === outer[k]));
  const mark = link ?? beside(head.at(-1)) ?? beside(tail[0]) ?? made(look);
  const joins = beside(tail[0]);
  if (joins && mark !== joins) for (const l of tail) l.marks = l.marks.map((m) => (m === joins ? mark : m));
  return bare.map((l) => ({ ...l, marks: [...l.marks.slice(0, n), mark, ...l.marks.slice(n)] }));
}
const codes = new WeakMap<Leaf[], Mark>();
function code(of: Leaf[]): Mark {
  if (!codes.has(of)) codes.set(of, made('code'));
  return codes.get(of)!;
}
/** An address as it can stand in a link. */
export function target(to: string): string {
  const plain = to.trim().replace(/[\r\n]+/g, '');
  return /[\s()<>]/.test(plain) ? '<' + plain.replace(/[<>]/g, (c) => (c === '<' ? '%3C' : '%3E')) + '>' : plain;
}
/** Gives a link another address, or takes the link away and keeps its words when there is none. */
export function relink(t: Text, offset: number, to: string | null): Result | null {
  const r = regionAt(t, offset),
    own = leafAt(t, offset),
    old = own?.marks.find((m) => m.look === 'link');
  if (!old || !own) return null;
  const base = t.l.start(r.line) + r.from,
    all = inRegion(t, r),
    mark = all
      .flatMap((l) => l.marks)
      .find((m) => m.look === 'link' && m.open === old.open && all.some((l) => l.at + base === own.start && l.marks.includes(m)));
  if (!mark) return null;
  const title = /\s+(?:"[^"\n]*"|'[^'\n]*')\s*\)$/.exec(mark.close)?.[0] ?? ')';
  const fresh: Mark = { look: 'link', open: '[', close: '](' + target(to ?? '') + title, to: to ?? '' };
  const list = all.map((l) => ({
    ...l,
    marks: to === null ? l.marks.filter((m) => m !== mark) : l.marks.map((m) => (m === mark ? fresh : m)),
  }));
  const w = settle({ list, before: 1 }, !!r.table);
  const e = differ(t.l.text[r.line]!.slice(r.from, r.to), w.text, base);
  return e ? { change: change([e], to === null ? own.start - old.open.length : own.start) } : null;
}
/** Puts lines of their own below the line with the cursor, or in its place when it is empty. */
export function block(t: Text, offset: number, words: string, from = words.length, to = from): Result {
  const { l } = t,
    at = l.line(offset),
    line = boxAt(t, at)?.to ?? at,
    empty = line === at && !l.text[line]!.trim();
  const full = (i: number) => i >= 0 && i < l.count && !!l.text[i]!.trim();
  const text = words.replace(/\n/g, t.end),
    by = t.end.length - 1,
    breaks = (n: number) => words.slice(0, n).split('\n').length - 1;
  const before = empty ? (full(line - 1) ? t.end : '') : t.end + t.end,
    // Behind the last line there has to be room to go on writing.
    after = line === l.count - 1 ? t.end + t.end : full(line + 1) ? t.end : '';
  const [a, z] = [empty ? l.start(line) : lineEnd(l, line), lineEnd(l, line)],
    base = a + before.length;
  return { change: put(a, z, before + text + after, base + from + breaks(from) * by, base + to + breaks(to) * by) };
}
export type Kind = 'bullets' | 'numbers' | 'tasks' | 'quote' | 1 | 2 | 3 | 0;
/** Makes headings, items or a quote of the selected lines, or plain paragraphs when they are that already. */
export function kindOf(t: Text, s: Span, want: Kind): Result | null {
  const { l } = t,
    [a, z] = [l.line(s.start), l.line(s.end)];
  const kinds = {
    bullets: (x: Shape) => x.tick === null && !/\d/.test(x.sign),
    numbers: (x: Shape) => /\d/.test(x.sign),
    tasks: (x: Shape) => x.tick !== null,
  };
  const list: { line: number; x: Shape; blank: boolean; free: boolean }[] = [];
  for (let line = a; line <= z; line++) {
    const x = shapeOf(t, line);
    const free = !tableAt(t, line) && !x.plain && x.kind !== 'rule';
    list.push({ line, x, blank: free && !l.text[line]!.slice(x.lead).trim() && x.kind === 'text', free });
  }
  const own = list.filter((i) => i.free && (!i.blank || a === z));
  if (!own.length) return null;
  const is = (x: Shape) =>
    typeof want === 'number'
      ? x.kind === 'head' && x.level === want
      : want === 'quote'
        ? x.quotes > 0
        : x.kind === 'item' && kinds[want](x);
  const off = want === 0 || own.every((i) => is(i.x)),
    listed = !off && typeof want !== 'number' && want !== 'quote';
  const out: string[] = [],
    /** Each line keeps its own end. */
    ends: string[] = [];
  const add = (line: string, end = t.end) => {
    out.push(line);
    ends.push(end || t.end);
  };
  let n = 1,
    caret = 0,
    first = -1;
  const size = () => out.reduce((sum, line, i) => sum + line.length + ends[i]!.length, 0);
  list.forEach((i, k) => {
    const old = l.text[i.line]!,
      next = own.find((o) => o.line > i.line);
    // Paragraphs that become a list stand close together, and items that become paragraphs do not.
    if (i.blank && a !== z && listed && out.length && next && first >= 0) return;
    if (!own.includes(i)) return add(old, l.ends[i.line]);
    const quote = old.slice(0, i.x.quote),
      words = old.slice(i.x.lead),
      room = ' '.repeat(i.x.kind === 'item' ? i.x.room : 0);
    let sign = '';
    if (want === 'quote')
      sign = off
        ? quote.replace(/[ \t]*>[ ]?$/, '') + old.slice(i.x.quote, i.x.lead)
        : quote + '> ' + old.slice(i.x.quote, i.x.lead);
    else if (off) sign = quote;
    else if (typeof want === 'number') sign = quote + '#'.repeat(want) + ' ';
    else sign = quote + room + (want === 'bullets' ? '- ' : want === 'tasks' ? '- [ ] ' : n++ + '. ');
    const full = (line: number) => line >= 0 && line < l.count && !!l.text[line]!.slice(i.x.quote).trim();
    const apart = off && want !== 'quote' && i.x.kind === 'item';
    if (apart && (out.length ? !!out.at(-1)!.slice(quote.length).trim() : full(i.line - 1))) add(quote.trimEnd());
    const at = size();
    if (first < 0) first = at + sign.length;
    caret = at + sign.length + clamp(s.end - l.start(i.line) - i.x.lead, 0, words.length);
    add(sign + words, l.ends[i.line]);
    if (
      k === list.length - 1 &&
      full(i.line + 1) &&
      (apart || (listed && shapeOf(t, i.line + 1).kind === 'text' && i.x.kind !== 'item'))
    )
      add(quote.trimEnd());
  });
  // The line below a heading that is written with one goes away together with the look it gives.
  let end = lineEnd(l, z);
  if (list.at(-1)!.x.kind === 'head' && list.at(-1)!.x.lead === list.at(-1)!.x.quote && want !== 'quote' && z + 1 < l.count)
    end = lineEnd(l, z + 1);
  const start = l.start(a),
    e = differ(l.slice(start, end), out.map((line, i) => line + (i < out.length - 1 ? ends[i] : '')).join(''), start);
  return e ? { change: change([e], start + (s.start === s.end ? caret : first), start + caret) } : null;
}
/** What stands directly before or behind the cursor in its line. */
export function beside(t: Text, offset: number, by: 1 | -1): (Leaf & Span) | null {
  const r = regionAt(t, offset);
  if (r.plain) return null;
  const base = t.l.start(r.line) + r.from,
    [left, right] = cut(inRegion(t, r), offset - base);
  const leaf = by < 0 ? left.at(-1) : right[0];
  return leaf ? { ...leaf, start: base + leaf.at, end: base + leaf.at + leaf.src.length } : null;
}
/** The leaf at a place, with where it stands: a link, a picture or a note under the cursor. */
export function leafAt(t: Text, offset: number): (Leaf & Span) | null {
  const r = regionAt(t, offset);
  if (r.plain) return null;
  const base = t.l.start(r.line) + r.from,
    list = inRegion(t, r);
  const on = list.filter((l) => offset - base >= l.at && offset - base <= l.at + l.src.length);
  // At a shared edge the cursor stands at the start of the next picture, just as it does after a click.
  const leaf =
    on.findLast((l) => l.kind === 'note' || l.kind === 'picture') ??
    on.find((l) => l.address || l.marks.some((m) => m.look === 'link'));
  if (!leaf) return null;
  const mark = leaf.marks.find((m) => m.look === 'link');
  if (!mark) return { ...leaf, start: base + leaf.at, end: base + leaf.at + leaf.src.length };
  const own = list.filter((l) => l.marks.includes(mark));
  return { ...leaf, to: mark.to, start: base + own[0]!.at, end: base + own.at(-1)!.at + own.at(-1)!.src.length };
}
/** What a selection puts on the clipboard: the source, in which words that were cut out of formatted ones are whole again. */
export function copied(t: Text, s: Span): string {
  const { l } = t,
    a = regionAt(t, s.start),
    b = regionAt(t, s.end);
  const [from, to] = [l.start(a.line), l.start(b.line)];
  const x = s.start - from - a.from,
    y = s.end - to - b.from;
  const part = (list: Leaf[]) => write(list).text;
  const starts = !a.plain && x > 0 && x < a.to - a.from,
    ends = !b.plain && y > 0 && y < b.to - b.from;
  if (same(a, b)) {
    if (!starts && !ends) return l.slice(s.start, s.end);
    return l.slice(s.start, Math.max(s.start, from + a.from)) + part(cut(cut(inRegion(t, b), y)[0], Math.max(0, x))[1]);
  }
  // Only the first and the last words can be cut. All lines between them are copied as they are written.
  const first = starts ? part(cut(inRegion(t, a), x)[1]) : l.slice(s.start, from + a.to),
    last = ends ? part(cut(inRegion(t, b), y)[0]) : l.slice(to + b.from, s.end);
  return first + l.slice(from + a.to, to + b.from) + last;
}
