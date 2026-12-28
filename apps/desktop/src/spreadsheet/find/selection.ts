import type { SheetView } from '../view';
import { address } from '../view';
import { windowDo } from '@/lib/bridge';

export function scope(view: SheetView) {
  const { firstRow, lastRow, firstColumn, lastColumn } = view.selection;
  const rows = lastRow - firstRow + 1,
    columns = lastColumn - firstColumn + 1;
  const from = address(view, firstRow, firstColumn),
    to = address(view, lastRow, lastColumn);
  return { rows, columns, label: from === to ? from : from + ' to ' + to };
}

/** Prepare a separate print surface. Printing the virtual grid would omit
 * every row outside the window. */
export async function printSelection(view: SheetView) {
  const { firstRow, lastRow, firstColumn, lastColumn } = view.selection;
  return printRows(view.book.name + ' · ' + view.sheet.name, lastRow - firstRow + 1, lastColumn - firstColumn + 1, (r, c) =>
    view.text(view.rows[firstRow + r - 1]!, view.columns[firstColumn + c - 1]!),
  );
}
export async function printRows(
  title: string,
  height: number,
  width: number,
  read: (row: number, column: number) => string,
  headings?: string[],
  pageRows = 0,
) {
  const host = document.createElement('div');
  host.id = 'sheets';
  host.className = 'print-selection';
  if (document.getElementById('sheets')) throw new Error('Already printing');
  for (let start = 0; start < height; start += pageRows || height)
    for (let col = 0; col < width; col += 8) {
      const table = document.createElement('table');
      table.createCaption().textContent = title;
      if (headings) {
        const header = table.createTHead().insertRow();
        for (let j = col; j < Math.min(col + 8, width); j++) header.insertCell().textContent = headings[j] ?? '';
      }
      for (let i = start; i < Math.min(start + (pageRows || height), height); i++) {
        const row = document.createElement('tr');
        for (let j = col; j <= Math.min(col + 7, width - 1); j++) {
          const cell = document.createElement('td');
          cell.textContent = read(i, j);
          row.append(cell);
        }
        table.append(row);
      }
      host.append(table);
    }
  let timer: ReturnType<typeof setTimeout>;
  function done() {
    clearTimeout(timer);
    host.remove();
    window.removeEventListener('afterprint', done);
  }
  document.body.append(host);
  window.addEventListener('afterprint', done);
  try {
    await windowDo('print');
    if (host.isConnected) timer = setTimeout(done, 60000);
  } catch (e) {
    done();
    throw e;
  }
}
