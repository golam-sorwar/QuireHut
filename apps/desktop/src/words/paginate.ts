/** One paragraph, table or picture, as it was measured on screen. All heights have the same unit. */
export interface Item {
  before: number;
  after: number;
  /** The heights of the parts that are never divided: lines of text, rows of a table, or a whole picture. */
  lines: number[];
  /** Stays on the page where the next one begins. */
  tied?: boolean;
  /** Begins on a new page. */
  breaks?: boolean;
  /** The page ends with it. */
  ends?: boolean;
  /** Text. Its first or last line never stands alone on a page. */
  text?: boolean;
  /** Text that is never divided. */
  whole?: boolean;
}
/** The line a page begins with, counted from the start of its item. */
export interface Turn {
  item: number;
  line: number;
  /** Where this line would stand if the page before had no end. */
  from: number;
  /** The room before it on the new page. */
  room: number;
}
export interface Laid {
  /** Where the last line of each page ends. */
  filled: number[];
  /** Where the second and all further pages begin. */
  turns: Turn[];
  /** The page each item begins on. */
  on: number[];
}
/** What the PDF also lets pass, in pixels. */
const SPARE = 0.14;
const sum = (list: readonly number[], from = 0, to = list.length) => {
  let n = 0;
  for (let i = from; i < Math.min(to, list.length); i++) n += list[i]!;
  return n;
};
/** The room that items tied to each other need, with the beginning of what follows them. */
function together(items: readonly Item[], from: number): number {
  let need = 0;
  for (let i = from; i < Math.min(items.length, from + 40); i++) {
    const it = items[i]!;
    if (i > from) need += it.before;
    if (it.tied) need += sum(it.lines) + it.after;
    else
      return need + (it.whole ? sum(it.lines) : it.text ? sum(it.lines, 0, it.lines.length === 3 ? 3 : 2) : (it.lines[0] ?? 0));
  }
  return need;
}
/** Shares out the items on pages with the rules of the PDF. `room` is the height for text on a page, counted from zero.
 * With `larger`, only the larger of the two rooms between paragraphs counts, and not their sum. */
export function paginate(items: readonly Item[], room: (page: number) => number, larger = false): Laid {
  const filled: number[] = [],
    turns: Turn[] = [],
    on: number[] = [];
  let y = 0,
    low = 0,
    fresh = true,
    soft = false,
    after = 0;
  const turn = (item: number, line: number, wrapped: boolean) => {
    filled.push(low);
    turns.push({ item, line, from: y, room: wrapped || line ? 0 : items[item]!.before });
    y = low = 0;
    after = 0;
    fresh = true;
    soft = wrapped;
  };
  items.forEach((it, i) => {
    const gap = () => {
      const before = fresh && soft ? 0 : it.before;
      return larger ? Math.max(after, before) : after + before;
    };
    const leave = (wrapped: boolean) => {
      y += gap();
      turn(i, 0, wrapped);
    };
    if (i && (items[i - 1]!.ends || (it.breaks && !(fresh && !soft)))) leave(false);
    const most = () => room(filled.length) + SPARE;
    if (it.tied && !fresh && !items[i - 1]?.tied) {
      const need = together(items, i);
      if (y + gap() + need > most() && need < most()) leave(true);
    }
    let from = 0;
    y += gap();
    on.push(filled.length);
    while (from < it.lines.length) {
      let fit = from,
        high = y;
      while (fit < it.lines.length && high + it.lines[fit]! <= most()) high += it.lines[fit++]!;
      let take = fit - from;
      if (fit < it.lines.length) {
        if (it.text) {
          if (fit === it.lines.length - 1 && take > 1) take--;
          if (!from && take === 1 && !fresh) take = 0;
        }
        if (it.whole && !from && !fresh) take = 0;
        if (!take && fresh) take = 1;
      }
      if (!take) {
        turn(i, from, true);
        if (!from) on[i] = filled.length;
        continue;
      }
      y += sum(it.lines, from, from + take);
      low = y;
      from += take;
      fresh = false;
      if (from < it.lines.length) turn(i, from, true);
    }
    if (it.lines.length) fresh = false;
    after = it.after;
  });
  filled.push(low);
  return { filled, turns, on };
}
