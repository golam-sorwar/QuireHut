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
  const host = document.createElement('div');
  host.id = 'sheets';
  host.className = 'print-selection';
  if (document.getElementById('sheets')) throw new Error('Already printing');
  for (let col = firstColumn; col <= lastColumn; col += 8) {
    const table = document.createElement('table');
    table.createCaption().textContent = view.book.name + ' · ' + view.sheet.name;
    for (let i = firstRow; i <= lastRow; i++) {
      const row = document.createElement('tr');
      for (let j = col; j <= Math.min(col + 7, lastColumn); j++) {
        const cell = document.createElement('td');
        cell.textContent = view.text(view.rows[i - 1]!, view.columns[j - 1]!);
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
