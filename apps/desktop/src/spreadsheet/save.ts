import type { DataTable } from '@/bindings/DataTable';
import { columnName } from '@/components/grid/grid';
import type { SheetView } from './view';

/** Only the reader's notices are evidence. An XLSM name alone says nothing about its contents. */
export function workbookNotices(book: string[] = [], sheet: string[] = []) {
  // Show omissions from the current sheet before general workbook notices.
  const all = [...new Set([...sheet, ...book])];
  const warnings: string[] = [],
    other: string[] = [];
  const parts = new Set<string>();
  for (const text of all) {
    if (text.startsWith('Macros are not run.')) parts.add('macros');
    else if (text === 'External links are not updated.') parts.add('external links');
    else if (text === 'Data connections are not refreshed.') parts.add('data connections');
    else {
      other.push(text);
      continue;
    }
    warnings.push(text);
  }
  const list = parts.size ? new Intl.ListFormat('en-GB').format(parts) : '';
  return {
    all,
    other,
    warning: warnings.join(' '),
    found: list && `This workbook contains ${list}.`,
    kept: list && `The edited workbook keeps ${list}.`,
    omitted: list && `This copy leaves out ${list}.`,
  };
}

// The grid keeps physical addresses. Neither the title nor the headings are records.
export function rowNumbers(view: SheetView, visible = false) {
  return (visible ? view.rows : view.allRows).filter((r) => r > view.heading);
}
export function headings(view: SheetView, columns = view.columns) {
  const labels = columns.map((c) => view.text(view.heading, c) || 'Column ' + columnName(c));
  const taken = new Set(labels),
    seen = new Set<string>(),
    next = new Map<string, number>();
  return labels.map((label) => {
    if (!seen.has(label)) {
      seen.add(label);
      return label;
    }
    let i = next.get(label) ?? 2;
    while (taken.has(label + ' (' + i + ')')) i++;
    next.set(label, i + 1);
    const distinct = label + ' (' + i + ')';
    taken.add(distinct);
    return distinct;
  });
}

export function sheetTable(view: SheetView, ids = rowNumbers(view), columns = view.columns): DataTable {
  const headers = headings(view, columns);
  if (!headers.length || !ids.length) throw Error('Choose a heading followed by at least one row.');
  if (ids.length * headers.length > 5_000_000) throw Error('This table is too large. Filter the rows and save the visible rows.');
  const { book, sheet } = view;
  return {
    headers,
    columns: [],
    sourceName: book.name,
    sourceKind: book.kind === 'csv' || book.kind === 'tsv' || book.kind === 'xlsx' ? book.kind : 'clipboard',
    sheetName: sheet.name,
    availableSheets: [],
    delimiter: sheet.delimiter,
    encoding: sheet.encoding,
    dateConvention: view.table?.dateConvention ?? sheet.dateConvention,
    warnings: [],
    // Send displayed values only. A formula without a cached result stays empty.
    rows: ids.map((sourceRow) => ({ sourceRow, cells: columns.map((c) => view.text(sourceRow, c)) })),
  };
}

export function origins(view: SheetView) {
  return view.file ? [view.file.handle] : [];
}
