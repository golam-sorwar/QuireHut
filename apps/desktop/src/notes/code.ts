import type { MdEdit } from '@/bindings/MdEdit';
import type { Lines } from '@/lib/markdown/text';

/** Where code stands in a note, so that nothing in it is taken for a task or a link. crates/broker/src/notebook/facts.rs
 * has the same rules. */
export class Fence {
  private mark = '';
  /** How many quotes it stands in. It ends with them. */
  private quotes = 0;
  /** Whether a line is code or one of the lines around it. The lines have to come one after the other. */
  holds(line: string): boolean {
    if (this.mark) {
      const [quotes, at] = unquoted(line, 0, this.quotes);
      if (quotes === this.quotes) {
        const rest = line.slice(at).trim();
        if (rest.startsWith(this.mark) && rest === this.mark[0]!.repeat(rest.length)) this.mark = '';
        return true;
      }
      this.mark = '';
    }
    if (!/```|~~~/.test(line)) return false;
    let [quotes, at] = unquoted(line, 0);
    for (let end; (end = past(/\s*(?:[-*+]|\d+[.)])(?=[ \t])/y, line, at));) {
      const [more, next] = unquoted(line, end);
      [quotes, at] = [quotes + more, next];
    }
    const [, mark, rest] = /^\s*(`{3,}|~{3,})([^]*)$/.exec(line.slice(at)) ?? [];
    // Three ticks with more ticks behind them are code within a line.
    if (!mark || (mark[0] === '`' && rest!.includes('`'))) return false;
    [this.mark, this.quotes] = [mark, quotes];
    return true;
  }
  /** When rewriting prose, protect indentation too, including inside quotes. */
  code(line: string): boolean {
    if (this.holds(line)) return true;
    let at = 0;
    for (let end; (end = past(/ {0,3}> ?/y, line, at));) at = end;
    return !!past(/ {4}| {0,3}\t/y, line, at);
  }
}
/** Where something ends that starts at a place, or 0. */
function past(what: RegExp, line: string, at: number): number {
  what.lastIndex = at;
  return what.test(line) ? what.lastIndex : 0;
}
/** How many signs of quotes, up to so many, stand at a place, and where the words behind them start. */
function unquoted(line: string, at: number, most = Infinity): [number, number] {
  let count = 0;
  for (let end; count < most && (end = past(/\s*>/y, line, at)); count++) at = end;
  return [count, at];
}
/** Where code stands within a line. It ends with as many ticks as it starts with, and a tick alone is only a tick. */
export function spans(line: string): [number, number][] {
  const runs = [...line.matchAll(/`+/g)].map((m) => [m.index, m.index + m[0].length] as const),
    ends = new Map<number, number[]>(),
    found: [number, number][] = [];
  // The nearest one stands last, where it is quickly taken away.
  for (let i = runs.length; i--;) {
    const [a, z] = runs[i]!;
    const same = ends.get(z - a);
    if (same) same.push(i);
    else ends.set(z - a, [i]);
  }
  for (let i = 0; i < runs.length;) {
    const [a, z] = runs[i]!;
    // A backslash takes the meaning from the first tick, but only outside of code.
    const from = /\\*$/.exec(line.slice(Math.max(0, a - 50), a))![0].length % 2 ? a + 1 : a,
      same = (z > from && ends.get(z - from)) || [];
    while (same.length && same.at(-1)! <= i) same.pop();
    const end = same.at(-1);
    if (end !== undefined) {
      found.push([from, runs[end]![1]]);
      i = end + 1;
    } else i++;
  }
  return found;
}
/** Links to other notes in the lines of a text, without those in code. `at` is where the words between the signs start. */
export function* links(lines: readonly string[]): Generator<{ line: number; at: number; words: string }> {
  const fence = new Fence();
  for (let line = 0; line < lines.length; line++) {
    const s = lines[line]!;
    if (fence.code(s) || !s.includes('[[')) continue;
    const code = spans(s);
    for (const m of s.matchAll(/\[\[([^[\]\r\n]{1,240})\]\]/g))
      if (!code.some(([a, z]) => m.index >= a && m.index < z)) yield { line, at: m.index + 2, words: m[1]! };
  }
}
const plain = (title: string) => title.trim().toLowerCase();
/** What gives the links of a note to itself its new title. The notes folder does the same with all other notes. */
export function renamed(l: Lines, from: string, to: string): MdEdit[] {
  const edits: MdEdit[] = [];
  for (const { line, at, words } of links(l.text)) {
    const name = /^[^|#]*/.exec(words)![0].trimEnd();
    if (!name.trim() || plain(name) !== plain(from)) continue;
    const start = l.start(line) + at;
    edits.push({ range: { start, end: start + name.length }, text: to });
  }
  return edits;
}
