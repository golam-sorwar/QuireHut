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

export const AUTO_FIT_ROWS = 200;
export const AUTO_FIT_COLUMNS = 200;
export const MIN_AUTO_COLUMN_WIDTH = 60;
export const MAX_AUTO_COLUMN_WIDTH = 280;
export const CELL_PADDING_X = 16;

const CURRENCY_OR_WIDE_SYMBOL = /[$€£¥₹₩%+=()#]/;
const NARROW_CHAR = /[.,:;!'| /\-]/;

export function measureTextWidth(text: string, fontSize = 13) {
  let width = 0;
  const limit = Math.min(text.length, 512);
  for (let i = 0; i < limit; i++) {
    const ch = text[i]!;
    const code = ch.charCodeAt(0);
    if (code >= 48 && code <= 57) width += fontSize * 0.58;
    else if (NARROW_CHAR.test(ch)) width += fontSize * 0.3;
    else if (CURRENCY_OR_WIDE_SYMBOL.test(ch)) width += fontSize * 0.64;
    else if (code > 255) width += fontSize;
    else if (code >= 65 && code <= 90) width += fontSize * 0.64;
    else width += fontSize * 0.55;
  }
  return width;
}

const PLAIN_NUMBER = /^[+-]?(?:0|[1-9]\d*)(?:\.\d+)?(?:[Ee][+-]?\d+)?%?$/;
const GROUPED_US_NUMBER = /^[+-]?(?:[$€£¥₹₩]\s*)?(?:\d{1,3}(?:,\d{3})+|\d+)(?:\.\d+)?(?:\s*%|[$€£¥₹₩])?$/;
const GROUPED_EU_NUMBER = /^[+-]?(?:[$€£¥₹₩]\s*)?(?:\d{1,3}(?:\.\d{3})+)(?:,\d+)?(?:\s*%|[$€£¥₹₩])?$/;
const DECIMAL_EU_NUMBER = /^[+-]?(?:[$€£¥₹₩]\s*)?(?:0|[1-9]\d*),\d+(?:\s*%|[$€£¥₹₩])?$/;
const SPACE_GROUPED_NUMBER = /^[+-]?(?:[$€£¥₹₩]\s*)?(?:[1-9]\d{0,2}(?:[ \u00a0]\d{3})+)(?:[.,]\d+)?(?:\s*%|[$€£¥₹₩])?$/;
const ACCOUNTING_NUMBER = /^\(\s*(?:[$€£¥₹₩]\s*)?(?:(?:0|[1-9]\d*)(?:\.\d+)?|[1-9]\d{0,2}(?:,\d{3})+(?:\.\d+)?)\s*\)$/;
const LEADING_ZERO_ID = /^[+-]?(?:[$€£¥₹₩]\s*)?0\d+(?:\s*%|[$€£¥₹₩])?$/;
const ISO_DATE = /^\d{4}-\d{2}-\d{2}(?:[T ]\d{2}:\d{2}(?::\d{2}(?:\.\d+)?)?(?:Z|[+-]\d{2}:?\d{2})?)?$/;
const NUMERIC_DATE =
  /^(?:\d{1,2}[/.\-]\d{1,2}[/.\-]\d{2,4}|\d{4}[/.]\d{1,2}[/.]\d{1,2})(?: \d{1,2}:\d{2}(?::\d{2})?(?: ?[AaPp][Mm])?)?$/;
const MONTH_NAME_DATE =
  /^(?:\d{1,2}[ \-/](?:Jan|Feb|Mar|Apr|May|Jun|Jul|Aug|Sep|Sept|Oct|Nov|Dec)[a-z]*[ \-/]\d{2,4}|(?:Jan|Feb|Mar|Apr|May|Jun|Jul|Aug|Sep|Sept|Oct|Nov|Dec)[a-z]*\.? \d{1,2},? \d{2,4})$/i;

export function isNumberOrDate(text: string) {
  const s = text.trim();
  if (!s || s.length > 128) return false;
  if (ISO_DATE.test(s) || NUMERIC_DATE.test(s) || MONTH_NAME_DATE.test(s)) return true;
  // Preserve leading-zero text identifiers such as 000127 as plain text.
  if (LEADING_ZERO_ID.test(s)) return false;
  return (
    PLAIN_NUMBER.test(s) ||
    GROUPED_US_NUMBER.test(s) ||
    GROUPED_EU_NUMBER.test(s) ||
    DECIMAL_EU_NUMBER.test(s) ||
    SPACE_GROUPED_NUMBER.test(s) ||
    ACCOUNTING_NUMBER.test(s)
  );
}

export function overflowHashes(pixelWidth: number, fontSize = 13, hashWidth?: number) {
  const inner = Math.max(0, pixelWidth - CELL_PADDING_X);
  const step = hashWidth && hashWidth > 0 ? hashWidth : fontSize * 0.62;
  return '#'.repeat(Math.max(1, Math.floor(inner / step)));
}

export function formatCellOverflow(
  text: string,
  pixelWidth: number,
  fontSize = 13,
  options?: { measure?: (value: string) => number; hashWidth?: number; force?: boolean },
) {
  if (!text || (!options?.force && !isNumberOrDate(text))) return { text, overflowed: false };
  const needed = options?.measure ? options.measure(text) : measureTextWidth(text, fontSize);
  const available = Math.max(0, pixelWidth - CELL_PADDING_X);
  if (needed > available) return { text: overflowHashes(pixelWidth, fontSize, options?.hashWidth), overflowed: true };
  return { text, overflowed: false };
}

export function autoFitColumn(
  cell: (row: number, column: number) => string,
  rowCount: number,
  column: number,
  label: string,
  options?: {
    maxRows?: number;
    min?: number;
    max?: number;
    empty?: number;
    fontSize?: number;
    measure?: (value: string) => number;
  },
) {
  const fontSize = options?.fontSize ?? 13;
  const measure = options?.measure ?? ((value: string) => measureTextWidth(value, fontSize));
  const min = options?.min ?? MIN_AUTO_COLUMN_WIDTH;
  const max = options?.max ?? MAX_AUTO_COLUMN_WIDTH;
  const limit = Math.min(rowCount, options?.maxRows ?? AUTO_FIT_ROWS);
  let widest = measure(label) + 32;
  let hasContent = false;
  for (let row = 1; row <= limit && widest < max; row++) {
    const value = cell(row, column);
    if (!value) continue;
    hasContent = true;
    widest = Math.max(widest, measure(value) + 24);
  }
  if (!hasContent && options?.empty != null) return clamp(Math.max(Math.ceil(widest), options.empty), min, max);
  return clamp(Math.ceil(widest), min, max);
}

/** A cell and the distance from its corner, in the size of 100 %. */
export interface Spot {
  row: number;
  column: number;
  x: number;
  y: number;
}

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
