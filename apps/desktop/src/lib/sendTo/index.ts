import type { OpenedFile } from '@/bindings/OpenedFile';
import type { Session } from '@/bindings/Session';
import type { Place } from '@/notes/links/place';
import type { DataTable } from '@/lib/data';

export type Rows = () => string[][] | undefined | Promise<string[][] | undefined>;
export interface Transfer {
  title?: string;
  file?: OpenedFile;
  page?: number;
  sheet?: string;
  cells?: string;
  quote?: string;
  session?: Session;
  sample?: string[][];
  reading?: Place['reading'];
  canLinkTable?: boolean;
  rows?: Rows;
  table?: Rows;
  text?: () => string;
  markdown?: () => string;
  picture?: () => Promise<string>;
  records?: () => DataTable | Promise<DataTable>;
  openSheet?: () => Promise<OpenedFile>;
  mock?: () => void;
}
export const labels = {
  note: 'Notes & Reminders',
  reminder: 'Reminder',
  document: 'Document Studio',
  linked: 'Document with a refreshable table',
  letters: 'Letters from a list',
  api: 'API Studio',
  spreadsheet: 'Spreadsheet Studio',
  mock: 'Mock server',
};
export type Destination = keyof typeof labels;
export function destinations(
  input: Partial<
    Record<'markdown' | 'table' | 'text' | 'place' | 'picture' | 'records' | 'letters' | 'api' | 'linked' | 'mock', boolean>
  >,
) {
  const result: Destination[] = [];
  if (input.place || input.text || input.table || input.picture) result.push('note');
  if (input.place && !input.table) result.push('reminder');
  if (input.markdown || input.table || input.text || input.picture) result.push('document');
  if (input.linked) result.push('linked');
  if (input.letters) result.push('letters');
  if (input.api) result.push('api');
  if (input.records) result.push('spreadsheet');
  if (input.mock) result.push('mock');
  return result;
}
export function checkedTable(rows?: string[][]) {
  if (!rows?.length || rows.length > 100) return;
  const width = rows[0]?.length;
  if (!width || width > 16 || rows.length * width > 1000) return;
  let length = 0;
  if (
    !rows.every(
      (row) => row.length === width && row.every((text) => typeof text === 'string' && (length += text.length) <= 128 * 1024),
    )
  )
    return;
  return rows.map((row) => [...row]);
}
export function tableText(rows: string[][]) {
  const safe = (s: string) => s.replace(/[\r\n]+/g, ' ').replace(/[\\|\[\]<>*_`~]/g, '\\$&');
  const line = (row: string[]) => '| ' + row.map(safe).join(' | ') + ' |';
  return [line(rows[0]!), line(rows[0]!.map(() => '---')), ...rows.slice(1).map(line)].join('\n');
}
export function picturePayload(value: string) {
  const header = 'data:image/png;base64,';
  if (!value.startsWith(header + 'iVBORw0KGgo') || value.length > header.length + 4 * Math.ceil(1048576 / 3)) return;
  try {
    const raw = atob(value.slice(header.length));
    if (raw.length <= 1048576 && raw.startsWith('\x89PNG\r\n\x1a\n')) return value;
  } catch {
    return;
  }
}
