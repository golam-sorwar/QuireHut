import type { CellKind } from './transform';

export const sheetMarkers =
  'In the sheet, missing fields are blank. Rows with no fields show Missing. Empty text appears as "" and a null value as null. Read quoted cells as JSON strings, like "null".';

export function isSheetMarker(value: string) {
  const text = value.trim();
  return !text || text === 'null' || text === 'Missing' || text === 'Empty string' || text.startsWith('"');
}

/** Keep ordinary values usable as written. Quote the escape itself so even a literal '"null"' survives. */
export function sheetValue(kind: CellKind, value: string, emptyRow: boolean) {
  // A completely blank record would disappear at the end of a saved sheet.
  if (kind === 'missing') return emptyRow ? 'Missing' : '';
  if (kind === 'null') return 'null';
  return kind === 'string' && isSheetMarker(value) ? JSON.stringify(value) : value;
}
