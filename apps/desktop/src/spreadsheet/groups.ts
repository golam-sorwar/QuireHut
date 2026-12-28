/** Rows or columns that fold away together, as the workbook counts them. */
export interface Group {
  first: number;
  last: number;
  level: number;
  folded: boolean;
}
export interface Groups {
  rows: Group[];
  columns: Group[];
  /** Whether the line that sums a group up stands before it, for rows and for columns. */
  before: [rows: boolean, columns: boolean];
  /** There are more groups than can be shown. */
  more?: boolean;
}
/** How wide one level is beside the rows, in pixels. */
export const STEP = 20;
export const depth = (list: readonly Group[]) => list.reduce((most, g) => Math.max(most, g.level), 0);

export interface Rail {
  /** The levels that run through this heading. */
  lines: number[];
  /** The groups that fold and open here. */
  buttons: Group[];
}
/**
 * What the heading of one row or column shows. `previous` and `next` are its neighbours on the screen, zero before the
 * first one and nothing after the last. The button of a group is beside it, or at the next line that can be seen.
 */
export function railOf(list: readonly Group[], before: boolean, at: number, previous: number, next: number | undefined): Rail {
  const buttons = list.filter((g) => {
    const place = before ? Math.max(1, g.first - 1) : g.last + 1;
    return (place > previous && place <= at) || (next === undefined && place > at);
  });
  return { lines: list.filter((g) => g.first <= at && at <= g.last).map((g) => g.level), buttons };
}
/** The group that the command folds or opens: the innermost one around the selection, or one that is folded beside it. */
export function groupAt(list: readonly Group[], before: boolean, first: number, last: number): Group | undefined {
  const inner = (l: Group[]) => l.sort((a, b) => b.level - a.level)[0];
  return (
    inner(list.filter((g) => g.first <= first && last <= g.last)) ??
    inner(list.filter((g) => (before ? g.first - 1 : g.last + 1) === first)) ??
    inner(list.filter((g) => g.folded && (g.last + 1 === first || g.first - 1 === last)))
  );
}
