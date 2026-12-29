import type { Filter } from './views';

/** A column with buttons for its values. The heading finds it again after a column was added before it. */
export interface Slicer {
  /** The column of the file. */
  col: number;
  name: string;
}
export const MOST_SLICERS = 8;
/** The column on the screen that a slicer belongs to, or 0 when it is hidden or gone. */
export function placeOf(slicer: Slicer, columns: number[], names: string[]) {
  const same = columns.indexOf(slicer.col) + 1;
  if (same && names[same - 1] === slicer.name) return same;
  return names.indexOf(slicer.name) + 1 || same;
}
const own = (f: Filter, col: number) => f.col === col && f.op === 'any';
export const chosenIn = (filters: Filter[], col: number) => filters.find((f) => own(f, col))?.values ?? [];
const low = (text: string) => text.toLowerCase();
/** The filters after a click on a value. One click chooses it alone, or takes it back when it was alone. */
export function clicked(filters: Filter[], col: number, value: string, several: boolean) {
  const before = chosenIn(filters, col),
    was = before.some((v) => low(v) === low(value));
  let values = was && before.length === 1 ? [] : [value];
  if (several) values = was ? before.filter((v) => low(v) !== low(value)) : [...before, value];
  return chose(filters, col, values);
}
export function chose(filters: Filter[], col: number, values: string[]) {
  const rest = filters.filter((f) => !own(f, col));
  return values.length ? [...rest, { col, op: 'any', values }] : rest;
}
