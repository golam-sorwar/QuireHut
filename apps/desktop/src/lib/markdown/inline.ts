/**
 * The words of one line as people read them, each with the place where it stands in the source.
 *
 * What this reader does not know stays visible as it is written, so nothing is ever hidden that is not understood.
 * `serialize(parse(s))` is always `s`: only what an edit touches is written anew.
 */
export type Look = 'strong' | 'em' | 'strike' | 'mark' | 'under' | 'sup' | 'sub' | 'code' | 'link';
/** Signs around words. Two leaves are inside the same pair when they hold the same object. */
export interface Mark {
  look: Look;
  open: string;
  close: string;
  /** Where a link leads. */
  to?: string;
}
export interface Leaf {
  /** As it is written. */
  src: string;
  /** As it is read. */
  text: string;
  /**
   * `text` can be divided anywhere. The others are one letter for the cursor: `sign` is a letter behind a backslash,
   * `picture`, `note` (a link to another note) and `break` (a new line inside a table cell).
   */
  kind: 'text' | 'sign' | 'picture' | 'note' | 'break';
  /** From the outer to the inner pair. */
  marks: Mark[];
  /** Column where it starts. */
  at: number;
  /** The address of a picture or the name of a note. */
  to?: string;
  /** A picture: the words below it, and its width in percent of the line. */
  caption?: string;
  width?: number;
  /** Written as an address, which is read as a link but has no signs of its own. */
  address?: boolean;
}
/** A line of this length is not text anybody formats. It is shown as it is written. */
const LONG = 20_000;

const code = /(`+)(?!`)([\s\S]*?[^`])\1(?!`)/y,
  picture = /!\[((?:[^\]\\[]|\\.)*)\]\(\s*(<[^<>\n]*>|[^\s()<>]*(?:\([^\s()]*\)[^\s()<>]*)*)(?:\s+("[^"\n]*"|'[^'\n]*'))?\s*\)/y,
  sized = /\{(?:[^{}\n]*\s)?width="?(\d{1,3})%"?(?:\s[^{}\n]*)?\}/y,
  target = /\]\(\s*(<[^<>\n]*>|[^\s()<>]*(?:\([^\s()]*\)[^\s()<>]*)*)(?:\s+(?:"[^"\n]*"|'[^'\n]*'))?\s*\)/y,
  wiki = /\[\[([^[\]|\r\n]{1,240})(?:\|([^[\]\r\n]{1,240}))?\]\]/y,
  angle = /<((?:https?|mailto):[^<>\s]+)>/y,
  address = /(?:https?:\/\/|mailto:)[^\s<>"'`|\\]+/y,
  formula = /\$\$?(?=[^\s$])[^$\n]*?[^\s$\\]\$\$?/y,
  html = /<(?:!--.*?-->|\/?[a-zA-Z][^<>\n]*>)/y;
/** Tags that are read as a look when both ends are there. */
const tags: [string, Look][] = [
  ['u', 'under'],
  ['sup', 'sup'],
  ['sub', 'sub'],
];
const sign = /[!-/:-@[-`{-~]/;
const at = (re: RegExp, s: string, i: number) => {
  re.lastIndex = i;
  return re.exec(s);
};
const bare = (to: string) => (to.startsWith('<') ? to.slice(1, -1) : to);

interface Run {
  ch: string;
  count: number;
  opens: boolean;
  closes: boolean;
  /** Its size at first, for the rule of three. */
  size: number;
}
type Part = Leaf & { run?: Run };
const isRoom = (c: string | undefined) => c === undefined || /\s/.test(c);
const isPoint = (c: string | undefined) => c !== undefined && /[\p{P}\p{S}]/u.test(c);
function run(s: string, i: number, n: number): Run {
  // A letter beyond the first 65,536 takes two places, so both halves are read together.
  const before = s[i - 1] === undefined ? undefined : Array.from(s.slice(Math.max(0, i - 2), i)).at(-1),
    after = s[i + n] === undefined ? undefined : Array.from(s.slice(i + n, i + n + 2))[0];
  const left = !isRoom(after) && (!isPoint(after) || isRoom(before) || isPoint(before)),
    right = !isRoom(before) && (!isPoint(before) || isRoom(after) || isPoint(after));
  const ch = s[i]!,
    low = ch === '_';
  return {
    ch,
    count: n,
    size: n,
    opens: left && (!low || !right || isPoint(before)),
    closes: right && (!low || !left || isPoint(after)),
  };
}

/** Finds the matching bracket of one that opens at a place, or -1. One look over the line answers for all of them. */
function brackets(s: string): (i: number) => number {
  const known = new Map<number, number>();
  let looks = 0;
  return (i) => {
    // Signs in a tag can hide a bracket from an earlier look. A line that needs many looks holds no links.
    if (!known.has(i) && looks++ < 16) {
      const open: number[] = [];
      for (let k = i; k < s.length; k++) {
        const c = s[k];
        if (c === '\\') k++;
        else if (c === '`') {
          const m = at(code, s, k);
          if (m) k += m[0].length - 1;
          else while (s[k + 1] === '`') k++;
        } else if (c === '[') {
          open.push(k);
          if (!known.has(k)) known.set(k, -1);
        } else if (c === ']' && open.length) known.set(open.pop()!, k);
      }
    }
    return known.get(i) ?? -1;
  };
}

function read(s: string, from: number, cell: boolean, deep: number): Leaf[] {
  const parts: Part[] = [];
  const closing = brackets(s),
    // A line full of opening tags is not searched again for each of them.
    pairs = tags.map(([tag, look]) => ({ look, open: `<${tag}>`, close: `</${tag}>`, last: s.lastIndexOf(`</${tag}>`) }));
  const add = (src: string, i: number, more: Partial<Part> = {}) =>
    parts.push({ src, text: src, kind: 'text', marks: [], at: from + i, ...more });
  /** Parts between two signs, read on their own. */
  const inside = (i: number, z: number, mark: Mark): boolean => {
    if (z <= i || deep > 6) return false;
    for (const l of read(s.slice(i, z), from + i, cell, deep + 1)) parts.push({ ...l, marks: [mark, ...l.marks] });
    return true;
  };
  let plain = 0,
    i = 0;
  const flush = () => {
    if (i > plain) add(s.slice(plain, i), plain);
  };
  /** Goes on behind what was just read. */
  const past = (n: number) => {
    i += n;
    plain = i;
  };
  while (i < s.length) {
    const c = s[i]!;
    let m: RegExpExecArray | null, pair: (typeof pairs)[number] | undefined;
    if (c === '\\' && i + 1 < s.length && sign.test(s[i + 1]!)) {
      flush();
      add(s.slice(i, i + 2), i, { text: s[i + 1]!, kind: 'sign' });
      past(2);
    } else if (c === '`') {
      m = at(code, s, i);
      if (!m) {
        while (s[i] === '`') i++;
        continue;
      }
      flush();
      const fence = m[1]!;
      let words = m[2]!,
        open = fence,
        close = fence;
      if (/^ .* $/.test(words) && words.trim()) {
        words = words.slice(1, -1);
        [open, close] = [fence + ' ', ' ' + fence];
      }
      const marks: Mark[] = [{ look: 'code', open, close }];
      let from = i + open.length;
      // In a cell a pipe has its backslash even inside of code. It is one letter there too.
      for (const bit of cell ? words.split(/(\\\|)/).filter(Boolean) : [words]) {
        add(bit, from, bit === '\\|' && cell ? { text: '|', kind: 'sign', marks } : { marks });
        from += bit.length;
      }
      past(m[0].length);
    } else if (c === '!' && s[i + 1] === '[' && (m = at(picture, s, i))) {
      flush();
      const size = at(sized, s, i + m[0].length),
        width = Number(size?.[1]),
        src = m[0] + (width >= 1 && width <= 100 ? size![0] : '');
      add(src, i, {
        kind: 'picture',
        text: m[1]!.replace(/\\(.)/g, '$1'),
        to: bare(m[2]!),
        ...(m[3] && m[3].length > 2 ? { caption: m[3].slice(1, -1).replace(/\\(.)/g, '$1') } : {}),
        ...(src === m[0] ? {} : { width }),
      });
      past(src.length);
    } else if (c === '[' && s[i + 1] === '[' && s[i - 1] !== '!' && (m = at(wiki, s, i))) {
      flush();
      add(m[0], i, { kind: 'note', text: m[2] ?? m[1]!, to: m[1]! });
      past(m[0].length);
    } else if (c === '[' && s[i - 1] !== '!') {
      const end = closing(i);
      m = end > i + 1 ? at(target, s, end) : null;
      if (m) {
        flush();
        if (inside(i + 1, end, { look: 'link', open: '[', close: m[0], to: bare(m[1]!) })) past(end - i + m[0].length);
        else i++;
      } else i++;
    } else if (c === '<') {
      if ((m = at(angle, s, i))) {
        flush();
        add(m[1]!, i + 1, { marks: [{ look: 'link', open: '<', close: '>', to: m[1]! }] });
        past(m[0].length);
      } else if (cell && (m = at(/<br\s*\/?>/iy, s, i))) {
        flush();
        add(m[0], i, { kind: 'break', text: '\n' });
        past(m[0].length);
      } else if (
        deep <= 6 &&
        (pair = pairs.find((p) => p.last > i + p.open.length && s.startsWith(p.open, i))) &&
        s.indexOf(pair.close, i) > i + pair.open.length
      ) {
        const { look, open, close } = pair,
          end = s.indexOf(close, i);
        flush();
        if (inside(i + open.length, end, { look, open, close })) past(end - i + close.length);
        else i++;
      } else if ((m = at(html, s, i))) i += m[0].length;
      else i++;
    } else if ((c === 'h' || c === 'm') && !/[\p{L}\p{N}]/u.test(s[i - 1] ?? ' ') && (m = at(address, s, i))) {
      flush();
      // A full stop behind an address ends the sentence. A bracket only belongs to it when one opened inside.
      let to = m[0].replace(/[.,;:!?*_~]+$/, '');
      while (to.endsWith(')') && to.split(')').length > to.split('(').length) to = to.slice(0, -1).replace(/[.,;:!?*_~]+$/, '');
      add(to, i, { address: true, to });
      past(to.length);
    } else if (c === '$' && (m = at(formula, s, i))) i += m[0].length;
    else if (c === '*' || c === '_' || ((c === '~' || c === '=') && s[i + 1] === c)) {
      let n = 1;
      while (s[i + n] === c) n++;
      if ((c === '~' || c === '=') && n !== 2) {
        i += n;
        continue;
      }
      flush();
      add(s.slice(i, i + n), i, { run: run(s, i, n) });
      past(n);
    } else i++;
  }
  flush();
  return joined(paired(parts));
}
/** Finds which signs belong together, as every reader of Markdown does. */
function paired(parts: Part[]): Leaf[] {
  const looks: Record<string, Look> = { '~': 'strike', '=': 'mark' };
  let stack: number[] = [];
  for (let k = 0; k < parts.length; k++) {
    const own = parts[k]!.run;
    if (!own) continue;
    while (own.closes && own.count) {
      let j = stack.length - 1;
      for (; j >= 0; j--) {
        const o = parts[stack[j]!]!.run!;
        if (o.ch !== own.ch) continue;
        const three = (o.closes || own.opens) && (o.size + own.size) % 3 === 0 && (o.size % 3 !== 0 || own.size % 3 !== 0);
        if (/[*_]/.test(o.ch) && three) continue;
        break;
      }
      if (j < 0) break;
      const from = stack[j]!,
        o = parts[from]!.run!,
        use = o.count >= 2 && own.count >= 2 ? 2 : 1,
        signs = o.ch.repeat(use);
      const mark: Mark = { look: looks[o.ch] ?? (use === 2 ? 'strong' : 'em'), open: signs, close: signs };
      for (let x = from + 1; x < k; x++) if (!parts[x]!.run || parts[x]!.run!.count) parts[x]!.marks.unshift(mark);
      o.count -= use;
      own.count -= use;
      stack = stack.slice(0, o.count ? j + 1 : j);
      // What is left of the closing sign stands behind the pair, so it moves on.
      parts[k]!.at += use;
    }
    if (own.opens && own.count) stack.push(k);
  }
  const out: Leaf[] = [];
  for (const { run: r, ...leaf } of parts) {
    if (r) {
      if (!r.count) continue;
      leaf.src = leaf.text = r.ch.repeat(r.count);
    }
    out.push(leaf);
  }
  return out;
}
export const sameMarks = (a: readonly Mark[], b: readonly Mark[]) => a.length === b.length && a.every((m, i) => m === b[i]);
/** Joins neighbours that look the same. */
export function joined(list: Leaf[]): Leaf[] {
  const out: Leaf[] = [];
  for (const l of list) {
    const last = out.at(-1);
    if (
      last &&
      last.kind === 'text' &&
      l.kind === 'text' &&
      !last.address &&
      !l.address &&
      last.at + last.src.length === l.at &&
      sameMarks(last.marks, l.marks)
    ) {
      last.src += l.src;
      last.text += l.text;
    } else if (l.src) out.push({ ...l });
  }
  return out;
}
export function parse(s: string, cell = false): Leaf[] {
  if (!s) return [];
  if (s.length > LONG) return [{ src: s, text: s, kind: 'text', marks: [], at: 0 }];
  return read(s, 0, cell, 0);
}

/** Writes leaves again. Gives the source and where the leaf with the number `caret` starts in it. */
export function write(list: readonly Leaf[]): { text: string; starts: number[] } {
  let text = '',
    open: Mark[] = [];
  const starts: number[] = [];
  const shut = (n: number) => {
    for (const m of open.splice(n).reverse()) text += m.close;
  };
  for (const l of list) {
    let same = 0;
    while (same < open.length && open[same] === l.marks[same]) same++;
    shut(same);
    for (const m of l.marks.slice(same)) {
      text += m.open;
      open.push(m);
    }
    starts.push(text.length);
    text += l.src;
  }
  open = [...open];
  const end = text.length;
  shut(0);
  starts.push(end);
  return { text, starts };
}
export const serialize = (list: readonly Leaf[]): string => write(list).text;
export const shownText = (list: readonly Leaf[]): string => list.map((l) => (l.kind === 'picture' ? '' : l.text)).join('');

/** Divides leaves at a column. One that can't be divided goes to the left when the column lies inside of it. */
export function cut(list: readonly Leaf[], column: number): [Leaf[], Leaf[]] {
  const left: Leaf[] = [],
    right: Leaf[] = [];
  for (const l of list) {
    if (l.at + l.src.length <= column) left.push(l);
    else if (l.at >= column) right.push(l);
    else if (l.kind !== 'text') left.push(l);
    else {
      const n = column - l.at;
      left.push({ ...l, src: l.src.slice(0, n), text: l.text.slice(0, n) });
      right.push({ ...l, src: l.src.slice(n), text: l.text.slice(n), at: column });
    }
  }
  return [left, right];
}
export const text = (words: string, marks: Mark[] = []): Leaf => ({ src: words, text: words, kind: 'text', marks, at: 0 });
/** Letters that would be read as signs get a backslash. */
export const escaped = (s: string): string => s.replace(/[\\`*_[\]<~=$|]/g, '\\$&').replace(/(https?):\/\//g, '$1\\://');
