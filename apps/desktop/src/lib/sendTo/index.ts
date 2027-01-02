import { escaped } from '@/lib/markdown/inline';
import type { OpenedFile } from '@/bindings/OpenedFile';
import type { Session } from '@/bindings/Session';
import type { Place } from '@/notes/links/place';
import type { DataTable } from '@/lib/data';
import type { HandOffSize } from '@/bindings/HandOffSize';
import type { HandOffTarget } from '@/bindings/HandOffTarget';
import type { IconName } from '@/lib/icons';

export interface ExtraDestination {
  id: string;
  label: string;
  hint?: string;
  icon: IconName;
  run: () => void;
}

export type Rows = () => string[][] | undefined | Promise<string[][] | undefined>;
export interface Transfer {
  title?: string;
  file?: OpenedFile;
  page?: number;
  sheet?: string;
  cells?: string;
  scope?: {
    selected: number;
    visible: number;
    all: number;
    dirty?: boolean;
    blocked?: string;
    hiddenColumns?: number;
    read: (scope: 'selected' | 'visible') => Promise<number[]>;
  };
  quote?: string;
  session?: Session;
  sample?: string[][];
  reading?: Place['reading'];
  canLinkTable?: boolean;
  rows?: Rows;
  table?: Rows;
  text?: () => string;
  /** Selected source text. Escape it only for a note, never for a Word paragraph. */
  literalText?: () => string;
  markdown?: () => string;
  picture?: () => Promise<string>;
  records?: () => (DataTable & { kinds?: string[][] }) | Promise<DataTable>;
  openSheet?: () => Promise<OpenedFile>;
  /** Gives the way to take it back, when there is one. */
  mock?: () => void | (() => string | undefined);
  /** How large the rows for the mock server are. */
  mockSize?: HandOffSize;
  /** Looks for a table when the choices are shown, such as the one at the cursor. */
  findTable?: () => DataTable | undefined;
  /** Words of an open document. They can become a task, and there is no sense in sending them to a document again. */
  writing?: boolean;
  /** What a task made here is called. */
  taskWords?: () => string;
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
} as const satisfies Record<HandOffTarget, string>;
export type Destination = HandOffTarget;
export function destinations(
  input: Partial<
    Record<
      | 'markdown'
      | 'table'
      | 'text'
      | 'place'
      | 'picture'
      | 'records'
      | 'letters'
      | 'api'
      | 'linked'
      | 'mock'
      | 'cells'
      | 'writing',
      boolean
    >
  >,
) {
  const result: Destination[] = [];
  if (input.place || input.text || input.table || input.picture) result.push('note');
  if ((input.place && !input.table) || input.cells || (input.text && input.writing)) result.push('reminder');
  if (!input.writing && (input.markdown || input.table || input.text || input.picture)) result.push('document');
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
const safe = (s: string) => s.replace(/[\r\n]+/g, ' ').replace(/[\\|\[\]<>*_`~]/g, '\\$&');
export function tableText(rows: string[][]) {
  const line = (row: string[]) => '| ' + row.map(safe).join(' | ') + ' |';
  return [line(rows[0]!), line(rows[0]!.map(() => '---')), ...rows.slice(1).map(line)].join('\n');
}
/** Plain words for a note, in which no letter is taken for a sign of Markdown. */
export const plainText = (text: string) =>
  text
    .split(/\r\n?|\n/)
    .map((line) =>
      safe(line).replace(
        /^(\s*)([-+#=]|\d+[.)])/,
        (_, room: string, sign: string) => room + sign.slice(0, -1) + '\\' + sign.at(-1),
      ),
    )
    .join('\n\n')
    .replace(/\n{3,}/g, '\n\n')
    .trim();

// Same UTF-8 body boundary as crates/broker/src/notebook.rs. Reject before
// escaping a whole message, and recheck after inserting Markdown escapes.
export function literalNote(text: string): string | undefined {
  const maxBytes = 2 * 1024 * 1024;
  if (text.length > maxBytes) return;
  const body = escaped(text.replace(/\r\n?/g, '\n'))
    .replace(/[>&]/g, '\\$&')
    .replace(/^([ \t]*)([-+#]|\d+[.)])/gm, (_, room: string, sign: string) => room + sign.slice(0, -1) + '\\' + sign.at(-1));
  if (body.length <= maxBytes && new TextEncoder().encode(body).length <= maxBytes) return body;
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
