import { fits } from '@/lib/sendTo/linkedTable';
export interface Place {
  table?: string[][];
  reading?: { delimiter: string; encoding: string };
  key: string;
  id: string;
  name: string;
  page?: number;
  request?: number;
  sheet?: string;
  cells?: string;
  quote?: string;
  /** What the card of a PDF shows: how many pages it has, and the first one as a picture of the notebook. */
  pages?: number;
  preview?: string;
  /** A copy of the file in the notebook. It moves with the notes and opens without the original. */
  copy?: string;
}

export type Location = Pick<Place, 'name' | 'page' | 'sheet' | 'cells' | 'quote' | 'request'>;

export function label(place: Location) {
  const part = place.request
    ? 'request ' + place.request
    : place.page
      ? 'page ' + place.page
      : place.cells && !place.cells.includes(':')
        ? 'cell ' + place.cells
        : place.cells;
  return [place.name, place.sheet === place.name ? undefined : place.sheet, part].filter(Boolean).join(', ');
}

function cell(value: string) {
  const match = /^([A-Z]{1,3})([1-9]\d{0,6})$/.exec(value);
  if (!match) return false;
  const col = [...match[1]!].reduce((n, c) => n * 26 + c.charCodeAt(0) - 64, 0);
  return col <= 16384 && Number(match[2]) <= 5000000;
}
const fields = new Set([
  'version',
  'key',
  'id',
  'name',
  'page',
  'sheet',
  'cells',
  'quote',
  'table',
  'reading',
  'request',
  'pages',
  'preview',
  'copy',
]);
const printable = (value: unknown): value is string => typeof value === 'string' && !/[\p{Cc}\p{Cs}]/u.test(value);

// Markdown headers can also have been written by another app. Never treat a link as a path or a command.
export function decodeLink(text: string): Place | undefined {
  if (typeof text !== 'string' || text.length > 20480) return;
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
    if (
      place.request !== undefined &&
      (!Number.isSafeInteger(place.request) ||
        place.request < 1 ||
        place.request > 10000 ||
        !/[.]api[.]json$/i.test(name) ||
        page !== undefined ||
        sheet !== undefined ||
        cells !== undefined ||
        quote !== undefined)
    )
      return;
    if (sheet !== undefined && (!printable(sheet) || sheet.length > 255)) return;
    if (cells !== undefined && (typeof cells !== 'string' || cells.split(':').length > 2 || !cells.split(':').every(cell)))
      return;
    if (quote !== undefined && (!printable(quote) || Array.from(quote).length > 200)) return;
    if (place.pages !== undefined && (!Number.isSafeInteger(place.pages) || place.pages < 1)) return;
    if (place.preview !== undefined && !/^assets\/[a-zA-Z0-9_-]+\.(?:png|jpe?g|webp)$/i.test(place.preview)) return;
    if (place.copy !== undefined && (!printable(place.copy) || !/^attachments\/[^\\/.][^\\/]{0,254}$/.test(place.copy))) return;
    if (place.table !== undefined ? !fits(cells, place.table) : text.length > 4096) return;
    if (place.reading !== undefined) {
      const o = place.reading;
      if (
        !place.table ||
        !o ||
        typeof o !== 'object' ||
        Object.keys(o).length !== 2 ||
        ![',', ';', '|', '\t'].includes(o.delimiter) ||
        !['utf-8', 'utf-8-bom', 'utf-16le', 'utf-16be', 'windows-1252', 'iso-8859-1'].includes(o.encoding)
      )
        return;
    }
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
