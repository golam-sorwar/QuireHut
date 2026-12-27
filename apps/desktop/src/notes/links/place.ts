export interface Place {
  key: string;
  id: string;
  name: string;
  page?: number;
  sheet?: string;
  cells?: string;
  quote?: string;
}

export type Location = Pick<Place, 'name' | 'page' | 'sheet' | 'cells' | 'quote'>;

export function label(place: Location) {
  const part = place.page
    ? 'page ' + place.page
    : place.cells && !place.cells.includes(':')
      ? 'cell ' + place.cells
      : place.cells;
  return [place.name, place.sheet, part].filter(Boolean).join(', ');
}

function cell(value: string) {
  const match = /^([A-Z]{1,3})([1-9]\d{0,6})$/.exec(value);
  if (!match) return false;
  const col = [...match[1]!].reduce((n, c) => n * 26 + c.charCodeAt(0) - 64, 0);
  return col <= 16384 && Number(match[2]) <= 5000000;
}
const fields = new Set(['version', 'key', 'id', 'name', 'page', 'sheet', 'cells', 'quote']);
const printable = (value: unknown): value is string => typeof value === 'string' && !/[\p{Cc}\p{Cs}]/u.test(value);

// Markdown headers can also have been written by another app. Never treat a link as a path or a command.
export function decodeLink(text: string): Place | undefined {
  if (typeof text !== 'string' || text.length > 4096) return;
  try {
    const data = JSON.parse(text);
    if (!data || data.version !== 1 || Object.keys(data).some((k) => !fields.has(k))) return;
    const { version, ...place } = data;
    const { key, id, name, page, sheet, cells, quote } = place;
    if (typeof key !== 'string' || !/^[a-f0-9]{8}(?:-[a-f0-9]{4}){3}-[a-f0-9]{12}$/i.test(key)) return;
    if (typeof id !== 'string' || !/^[a-f0-9]{32}$/i.test(id)) return;
    if (!printable(name) || !name.trim() || name.length > 1024 || /[\\/]/.test(name) || ['.', '..'].includes(name)) return;
    if (
      page !== undefined &&
      (!Number.isSafeInteger(page) || page < 1 || page > 0xffffffff || sheet !== undefined || cells !== undefined)
    )
      return;
    if (sheet !== undefined && (!printable(sheet) || sheet.length > 255)) return;
    if (cells !== undefined && (typeof cells !== 'string' || cells.split(':').length > 2 || !cells.split(':').every(cell)))
      return;
    if (quote !== undefined && (!printable(quote) || Array.from(quote).length > 200)) return;
    return place;
  } catch {
    return;
  }
}

export function excerpt(text?: string) {
  if (!text) return;
  let short = '';
  for (const point of text) {
    short += point;
    if (short.length >= 400) break;
  }
  return (
    Array.from(short.replace(/[\p{Cc}\p{Cs}\s]+/gu, ' ').trim())
      .slice(0, 200)
      .join('') || undefined
  );
}
