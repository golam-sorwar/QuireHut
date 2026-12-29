/** A rule for one column. On the screen columns count as they are shown, in a saved view as they are in the file. */
export interface Filter {
  col: number;
  op: string;
  value?: string;
  /** For “any”: texts as the cells show them. An empty one stands for empty cells. */
  values?: string[];
  /** For “any”: years, months or days, such as 2024 or 2024-03-15. */
  days?: string[];
}
export interface Sort {
  col: number;
  /** By size. Without an answer the cells of the column decide. */
  number?: boolean;
  desc: boolean;
}
export interface SavedView {
  id: string;
  name: string;
  filters: Filter[];
  sort: Sort[];
  /** The headings of its columns when it was saved. Only a view on this computer has them. */
  headings?: Record<number, string>;
}
/** The views that the workbook itself has. */
export interface FileViews {
  list: SavedView[];
  /** Views that only Excel can show. */
  more: number;
}
/** The view as the worker writes it into the workbook. */
export interface WrittenView {
  area: number[];
  filters: Filter[];
  sort: Sort[];
}
export const MOST_VIEWS = 100;

/** Rules and order with the columns of the file. */
export function saved(filters: Filter[], sort: Sort[], columns: number[], names: string[]) {
  const at = <T extends { col: number }>(one: T): T => ({ ...one, col: columns[one.col - 1]! });
  const headings = Object.fromEntries([...filters, ...sort].map((one) => [columns[one.col - 1]!, names[one.col - 1] ?? '']));
  return { filters: filters.map(at), sort: sort.map(at), headings };
}
/** A saved view with the columns on the screen. Nothing when one of them is hidden, gone or another one now. */
export function shown(view: SavedView, columns: number[], names: string[]) {
  let whole = true;
  const at = <T extends { col: number }>(one: T): T => {
    const col = columns.indexOf(one.col) + 1,
      name = view.headings?.[one.col];
    whole &&= !!col && (name === undefined || name === names[col - 1]);
    return { ...one, col };
  };
  const out = { filters: view.filters.map(at), sort: view.sort.map(at) };
  return whole ? out : undefined;
}
const words = (f: Filter) =>
  JSON.stringify([f.col, f.op, f.value ?? '', [...(f.values ?? [])].sort(), [...(f.days ?? [])].sort()]);
/** Whether two views show the same rows in the same order, whichever rule was made first. */
export function same(a: { filters: Filter[]; sort: Sort[] }, b: { filters: Filter[]; sort: Sort[] }) {
  const order = (list: Sort[]) => list.map((s) => `${s.col}${s.desc ? 'v' : '^'}`).join();
  return a.filters.map(words).sort().join('\n') === b.filters.map(words).sort().join('\n') && order(a.sort) === order(b.sort);
}
const conditions: Record<string, string> = {
  equals: 'is',
  display: 'is',
  contains: 'contains',
  empty: 'is empty',
  filled: 'is not empty',
  greater: 'is more than',
  less: 'is less than',
  duplicate: 'appears more than once',
  before: 'is before',
  after: 'is after',
  month: 'is in',
  quarter: 'is in',
  year: 'is in',
  colour: 'has the colour',
};
/** A rule in words, without the name of its column. */
export function said(f: Filter) {
  if (f.op !== 'any') return [conditions[f.op] ?? f.op, f.value].filter(Boolean).join(' ');
  const all = [...(f.values ?? []).map((v) => v || 'empty'), ...(f.days ?? [])];
  return 'is ' + all.slice(0, 3).join(', ') + (all.length > 3 ? ` or ${all.length - 3} more` : '');
}
/** A name that no other view has, such as View 2. */
export function newName(taken: string[]) {
  const used = new Set(taken.map((n) => n.toLowerCase()));
  for (let i = 1; ; i++) if (!used.has('view ' + i)) return 'View ' + i;
}
/** A number for a view in the form Excel writes it. */
export const newId = () => '{' + crypto.randomUUID().toUpperCase() + '}';

/** Views from this computer. Whatever is damaged is left out. */
export function readViews(raw: unknown): SavedView[] {
  if (!Array.isArray(raw)) return [];
  const object = (v: unknown): v is Record<string, unknown> => !!v && typeof v === 'object' && !Array.isArray(v);
  const column = (v: unknown) => object(v) && Number.isSafeInteger(v.col) && (v.col as number) > 0;
  const texts = (v: unknown) =>
    v === undefined || (Array.isArray(v) && v.length <= 1000 && v.every((t) => typeof t === 'string'));
  const rule = (f: unknown) => {
    const one = f as Record<string, unknown>;
    return (
      column(f) &&
      typeof one.op === 'string' &&
      (one.value === undefined || typeof one.value === 'string') &&
      texts(one.values) &&
      texts(one.days)
    );
  };
  return raw
    .slice(0, MOST_VIEWS)
    .filter(
      (v): v is SavedView =>
        object(v) &&
        typeof v.id === 'string' &&
        typeof v.name === 'string' &&
        Array.isArray(v.filters) &&
        v.filters.length <= 32 &&
        v.filters.every(rule) &&
        Array.isArray(v.sort) &&
        v.sort.length <= 5 &&
        v.sort.every((s) => column(s) && typeof s.desc === 'boolean') &&
        (v.headings === undefined || object(v.headings)),
    );
}
