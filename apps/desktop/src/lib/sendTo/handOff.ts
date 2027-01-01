/** The one record of what moves between studios: how much it is, whether it fits, and how it is taken back. */
import { shallowReactive, watch } from 'vue';
import type { HandOff } from '@/bindings/HandOff';
import type { HandOffShape } from '@/bindings/HandOffShape';
import type { HandOffSize } from '@/bindings/HandOffSize';
import type { HandOffTarget } from '@/bindings/HandOffTarget';
import { closeTab, closing, notify, tabs } from '@/lib/store';
import { land, returns } from './route';

interface Room {
  rows: number;
  columns: number;
  cells: number;
  bytes: number;
}
const MB = 1 << 20;
const any = Infinity;
const small: Room = { rows: 100, columns: 16, cells: 1000, bytes: 128 << 10 };
const picture: Room = { rows: any, columns: any, cells: any, bytes: MB };
const list = (rows: number): Room => ({ rows, columns: any, cells: any, bytes: any });
const open = list(any);
const note = {
  text: { ...open, bytes: 2 * MB },
  // A table is written as Markdown, so its signs count too.
  table: { ...small, bytes: 512 << 10 },
  picture,
  link: open,
};
/** What each place takes. A shape that is missing here is never sent there. */
const rooms: Record<HandOffTarget, Partial<Record<HandOffShape, Room>>> = {
  note,
  reminder: note,
  document: { text: { ...open, rows: 10_000, bytes: 2 * MB }, table: small, picture },
  linked: { table: { rows: 50, columns: 16, cells: 200, bytes: 16 << 10 } },
  letters: { file: list(1000) },
  api: { file: list(10_000) },
  spreadsheet: { table: { rows: 1_048_576, columns: 16_384, cells: 5_000_000, bytes: 64 * MB }, file: open },
  mock: { table: { ...list(100_000) } },
};
/** The rows a list may have before it is sent to letters or to API Studio. */
export const listLimit = (target: 'letters' | 'api') => rooms[target].file!.rows;

const utf8 = new TextEncoder();
export const textSize = (text: string): HandOffSize => ({
  rows: text ? text.split(/\r\n?|\n/).length : 0,
  columns: text ? 1 : 0,
  // A text beyond every limit needs no exact count.
  bytes: text.length > 128 * MB ? text.length : utf8.encode(text).length,
});
export function tableSize(rows: readonly (readonly string[])[]): HandOffSize {
  let bytes = 0,
    columns = 0;
  for (const row of rows) {
    columns = Math.max(columns, row.length);
    for (const cell of row) bytes += utf8.encode(cell).length;
  }
  return { rows: rows.length, columns, bytes };
}

export const handOff = (record: Omit<HandOff, 'id'>): HandOff => ({ id: crypto.randomUUID(), ...record });
const count = (n: number) => n.toLocaleString();
const bytes = (n: number) => (n >= MB ? `${count(Math.round((n / MB) * 10) / 10)} MB` : `${count(Math.ceil(n / 1024))} KB`);
/** Why this does not fit, in words that say what would. Nothing when it fits. */
export function tooLarge({ target, shape, size }: Pick<HandOff, 'target' | 'shape' | 'size'>): string | undefined {
  const room = rooms[target][shape];
  if (!room) return 'This can’t be sent there.';
  const cells = size.rows * size.columns;
  if (size.rows <= room.rows && size.columns <= room.columns && cells <= room.cells && size.bytes <= room.bytes) return;
  if (shape === 'picture') return `This picture has ${bytes(size.bytes)}. Choose one of up to ${bytes(room.bytes)}.`;
  if (shape === 'text') {
    const most = room.rows < any ? `${count(room.rows)} lines and ${bytes(room.bytes)}` : bytes(room.bytes);
    return `This text has ${count(size.rows)} lines and ${bytes(size.bytes)}. Select a shorter passage of up to ${most}.`;
  }
  if (room.columns === any)
    return `This list has ${count(size.rows)} rows. Save a smaller one first, with up to ${count(room.rows)} rows.`;
  const has = `${count(size.rows)} ${size.rows === 1 ? 'row' : 'rows'} and ${count(size.columns)} ${size.columns === 1 ? 'column' : 'columns'}`;
  if (size.rows <= room.rows && size.columns <= room.columns && cells <= room.cells)
    return `These cells hold ${bytes(size.bytes)} of text. Choose fewer cells, with up to ${bytes(room.bytes)}.`;
  return `This has ${has}. Choose up to ${count(room.rows)} rows, ${count(room.columns)} columns and ${count(room.cells)} cells.`;
}

interface Sent {
  record: HandOff;
  /** Takes it back. Words mean that it could not be done, and why. */
  undo: () => Promise<string | undefined>;
  working?: boolean;
}
/** What arrived last in each tab. It lives only as long as the tab. */
export const sent = shallowReactive(new Map<string, Sent>());
export function remember(tab: string, record: HandOff, undo: Sent['undo']) {
  if (tabs.some((t) => t.id === tab)) sent.set(tab, { record, undo });
}
export async function takeBack(tab: string) {
  const item = sent.get(tab);
  if (!item || item.working) return;
  item.working = true;
  const route = returns.get(tab)?.at(-1);
  try {
    const problem = await item.undo().catch(() => 'Try again, or remove it there by hand.');
    if (problem !== undefined) {
      if (problem) notify('This could not be taken back', problem, 'error');
      return;
    }
    if (sent.get(tab) === item) sent.delete(tab);
    if (!route) return;
    returns.delete(tab);
    land(route);
  } finally {
    item.working = false;
  }
}
/** Closes the tab that was opened for it. Work that was done there since is asked about first, and staying is no fault. */
export function closeArrival(tab: string): Promise<string | undefined> {
  const there = () => tabs.some((t) => t.id === tab);
  if (!there()) return Promise.resolve(undefined);
  closeTab(tab);
  if (!there()) return Promise.resolve(undefined);
  return new Promise((resolve) => {
    const stop = watch([closing, () => tabs.length], () => {
      if (there() && closing.value?.id === tab) return;
      stop();
      resolve(there() ? '' : undefined);
    });
  });
}
