import { address, type SheetView } from './view';
import { sheetTable } from './save';

/** The two addresses alone do not describe a sorted or filtered range.
 * Resolve every visible position before handing it to Compare. */
export function chooseRange(view: SheetView, all: boolean) {
  const { firstRow, lastRow, firstColumn, lastColumn } = view.selection;
  const rows = (all ? view.rows : view.rows.slice(firstRow - 1, lastRow)).filter((row) => row > view.heading);
  const columns = all ? view.columns : view.columns.slice(firstColumn - 1, lastColumn);
  const from = address(view, firstRow, firstColumn),
    to = address(view, lastRow, lastColumn);
  const label = all ? 'All visible cells' : from === to ? from : from + ' to ' + to;
  return { rows, columns, label };
}

export function comparisonTable(view: SheetView, range: ReturnType<typeof chooseRange>) {
  const { rows, columns } = range;
  const table = sheetTable(view, rows, columns);
  let formulas = 0,
    missing = 0;
  // Retain the source flags and expressions for review. Only displayed
  // values take part in the comparison.
  for (const record of table.rows) {
    columns.forEach((column, index) => {
      const value = view.cell(record.sourceRow, column);
      if (value?.doubtful) (record.doubtful ??= []).push(index);
      if (value?.formula) {
        formulas++;
        if (!value.text) missing++;
        (record.formulas ??= Array(columns.length).fill(null))[index] = value.formula;
      }
    });
  }
  if (formulas)
    table.warnings.push({
      code: 'formulas_not_evaluated',
      detail: formulas + ' formula cell(s) were not evaluated. ' + missing + ' have no stored result.',
    });
  return table;
}
