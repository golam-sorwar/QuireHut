import { fromTwips, LEAST as pageMinimum, twips, type Unit } from './paper';
import type { Paper } from './review';

/** The indents of a paragraph, in twentieths of a point. The first line is counted from the left one. */
export interface Indents {
  indent: number;
  right: number;
  first: number;
}
export type Mark = 'leftMargin' | 'rightMargin' | keyof Indents;
/** Text narrower than this can't be read or written in. */
const LEAST = 720;
const MOST = 5760;
const clamp = (n: number, least: number, most: number) => Math.min(Math.max(n, least), Math.max(least, most));

/** The step of the keyboard and of dragging: a millimetre, or a sixteenth of an inch. */
export const stepOf = (unit: Unit) => (unit === 'in' ? 90 : twips.mm);
/** The nearest place on the ruler. */
export const snap = (n: number, unit: Unit) => Math.round(Math.round(n / stepOf(unit)) * stepOf(unit));

/** What a mark says when it is moved to this place, in twips from the edge of the paper where lines begin. */
export function moved(mark: Mark, at: number, paper: Paper, now: Indents): number {
  const start = paper.left + paper.binding,
    end = paper.width - paper.right,
    text = end - start;
  // Match Page setup, including the space between columns.
  const minimum =
    paper.columns > 1 ? Math.max(pageMinimum, LEAST * paper.columns + (paper.columns - 1) * paper.gap) : pageMinimum;
  switch (mark) {
    case 'leftMargin':
      return clamp(at - paper.binding, 0, end - paper.binding - minimum);
    case 'rightMargin':
      return clamp(paper.width - at, 0, paper.width - start - minimum);
    case 'indent':
      // The first line goes along, and stays on the paper as well.
      return clamp(at - start, Math.max(0, -now.first), Math.min(MOST, text - now.right - Math.max(now.first, 0) - LEAST));
    case 'right':
      return clamp(end - at, 0, Math.min(MOST, text - now.indent - Math.max(0, now.first) - LEAST));
    case 'first':
      return clamp(at - start - now.indent, -now.indent, Math.min(MOST, text - now.right - now.indent - LEAST));
  }
}
/** Where a mark stands, in twips from the edge of the paper where lines begin. */
export function placeOf(mark: Mark, paper: Paper, now: Indents): number {
  const start = paper.left + paper.binding,
    end = paper.width - paper.right;
  return {
    leftMargin: start,
    rightMargin: end,
    indent: start + now.indent,
    first: start + now.indent + now.first,
    right: end - now.right,
  }[mark];
}
export interface Tick {
  at: number;
  /** A whole centimetre or inch. */
  label?: string;
  half?: boolean;
}
/** The lines of the ruler. It counts from the margin to both sides, as the text does. */
export function ticks(paper: Paper, unit: Unit): Tick[] {
  const whole = unit === 'in' ? 1440 : twips.cm,
    parts = unit === 'in' ? 8 : 2,
    zero = paper.left + paper.binding,
    list: Tick[] = [];
  for (let n = Math.ceil((-zero / whole) * parts); zero + (n / parts) * whole <= paper.width; n++) {
    const at = zero + (n / parts) * whole;
    if (at < 0) continue;
    if (n % parts) list.push({ at, half: (n * 2) % parts === 0 });
    else list.push({ at, label: n ? String((Math.abs(n) / parts) * (unit === 'mm' ? 10 : 1)) : '' });
  }
  return list;
}
export const said = (n: number, unit: Unit) => fromTwips(n, unit) + ' ' + unit;
