import type { OpenedFile } from '@/bindings/OpenedFile';
import { call } from '@/lib/bridge';
import type { CopyReport } from '@/components/SavedCopy.vue';
import { plural } from '@/lib/format';
import { said, type Compared } from './earlier';

/** What a workbook holds besides cells, in words for one and for several. */
const parts: Record<string, (n: number) => string> = {
  charts: (n) => plural(n, 'chart'),
  pictures: (n) => plural(n, 'picture'),
  comments: (n) => `comments on ${plural(n, 'sheet')}`,
  tables: (n) => plural(n, 'table'),
  pivots: (n) => plural(n, 'pivot table'),
  macros: () => 'macros',
  links: (n) => plural(n, 'link to another workbook', 'links to other workbooks'),
  connections: () => 'data connections',
  objects: (n) => plural(n, 'embedded file'),
};
const start = (text: string) => text[0]!.toUpperCase() + text.slice(1);

/** Turns the comparison of the copy with the original into sentences. */
export function copyReport(found: Compared): CopyReport {
  const kept: string[] = [],
    changed: string[] = [],
    left: string[] = [];
  const several = found.sheets.length > 1;
  if (found.sheets.length) kept.push(plural(found.sheets.length, 'sheet'));
  for (const { what, now, then } of found.parts ?? []) {
    const name = parts[what];
    if (!name) continue;
    if (now < then) left.push(start(name(then - now)));
    if (now > then) changed.push('New: ' + name(now - then));
    if (Math.min(now, then)) kept.push(start(name(Math.min(now, then))));
  }
  left.push(...found.onlyThen.map((name) => `The sheet “${name}”`));
  changed.push(...found.onlyNow.map((name) => `New sheet “${name}”`));
  for (const s of found.sheets) {
    const at = (text: string) => (several ? `${s.name}: ${text}` : start(text));
    if (s.removed) left.push(at(plural(s.removed, 'row')));
    if (s.removedColumns) left.push(at(plural(s.removedColumns, 'column')));
    if (s.values) left.push(at(`${plural(s.values, 'formula')}. Only the results are in the copy.`));
    if (s.added) changed.push(at(plural(s.added, 'new row')));
    if (s.addedColumns) changed.push(at(plural(s.addedColumns, 'new column')));
    if (s.results) changed.push(at(`${plural(s.results, 'formula')} with a new result`));
    if (!s.count && !s.results && !s.added && !s.removed && !s.addedColumns && !s.removedColumns)
      kept.push(at('every value and formula'));
  }
  // A formula that became its result is told once above and not cell by cell.
  const cells = found.rows.filter((d) => !(d.was.formula && !d.now.formula && d.was.text === d.now.text));
  changed.push(...cells.map((d) => `${several ? d.sheet + '!' : ''}${d.cell}: ${said(d.was)} → ${said(d.now)}`));
  const values = found.sheets.reduce((n, s) => n + s.values, 0);
  const shown = found.rows.length;
  if (found.count > shown && found.count > values)
    changed.push(`More cells differ. In all it is ${plural(found.count, 'cell')}.`);
  const notes = [
    'The copy was read back and compared cell by cell with your original. Colours and other looks are not compared.',
  ];
  if (found.unread.length) notes.push(`Not compared, because they could not be read: ${found.unread.join(', ')}.`);
  if (!found.parts?.length) notes.push('Charts, pictures and comments are compared only between two Excel files that have them.');
  return { kept, changed, left, note: notes.join(' ') };
}

/** Reads a copy that was just saved, in a program of its own, so that the open workbook is not touched. */
export async function checkCopy(copy: OpenedFile, original: OpenedFile): Promise<CopyReport> {
  const ask = (kind: string, handles: string[], params: Record<string, unknown>) => call('runTool', { kind, handles, params });
  const base = { sheet: '', version: 1, preview: false, query: { filters: [], sort: [] } };
  try {
    const open = (await ask('table.open', [copy.handle], base)) as { state?: { revision: number } };
    const params = { ...base, revision: open.state?.revision, operation: 'earlier' };
    return copyReport((await ask('table.change', [copy.handle, original.handle], params)) as Compared);
  } finally {
    void ask('table.close', [copy.handle], {}).catch(() => {});
  }
}
