import { sliceWindow } from '@/lib/data';

/** Rows and columns in the current view start at one. Both ends are included. */
export interface GridRange {
  firstRow: number;
  firstColumn: number;
  lastRow: number;
  lastColumn: number;
}

export function columnName(column: number) {
  let name = '';
  while (column > 0) {
    column--;
    name = String.fromCharCode(65 + (column % 26)) + name;
    column = Math.floor(column / 26);
  }
  return name;
}

export function gridText(area: GridRange, cell: (row: number, column: number) => string) {
  const lines: string[] = [];
  let length = 0;
  const { firstRow, lastRow, firstColumn, lastColumn } = area;
  // A sparse sheet can have a very large bounding rectangle.
  if ((lastRow - firstRow + 1) * (lastColumn - firstColumn + 1) > 5_000_000) return null;
  for (let r = firstRow; r <= lastRow; r++) {
    const line: string[] = [];
    for (let c = firstColumn; c <= lastColumn; c++) {
      const text = cell(r, c);
      const field = /[\t\n\r"]/.test(text) ? '"' + text.replaceAll('"', '""') + '"' : text;
      length += field.length + 1;
      if (length > 64 * 1024 * 1024) return null;
      line.push(field);
    }
    lines.push(line.join('\t'));
  }
  return lines.join('\r\n');
}

export const clamp = (n: number, min: number, max: number) => Math.max(min, Math.min(n, max));

/** Find the first column whose right edge is past the target. Index zero is the row heading. */
export function columnAt(edges: number[], x: number) {
  let l = 0,
    h = edges.length - 1;
  while (l < h) {
    const mid = Math.floor((l + h) / 2);
    if (edges[mid]! <= x) l = mid + 1;
    else h = mid;
  }
  return l;
}

/** Keep the scroll track within the height supported by desktop web views. Only the
 * thumb position is scaled; each rendered row keeps its actual height. */
export function rowWindow(count: number, height: number, viewport: number, scroll: number, frozen: number) {
  const total = (count + 1) * height;
  const track = Math.min(total, 12_000_000);
  const range = Math.max(0, track - viewport);
  const ratio = range ? (total - viewport) / range : 1;
  const top = Math.round(clamp(scroll, 0, range) * ratio);
  const fixed = Math.min(count, clamp(frozen, 0, Math.floor(viewport / height) - 2));
  const page = Math.max(1, Math.floor(viewport / height) - 1 - fixed);
  const window = sliceWindow(count - fixed, top, Math.max(0, viewport - (fixed + 1) * height), height, 2);
  const rows = Array.from({ length: fixed + 1 }, (_, i) => i);
  for (let i = window.start; i < window.end; i++) rows.push(fixed + i + 1);
  return { track, ratio, top, fixed, page, rows };
}
